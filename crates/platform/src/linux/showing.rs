//! What a programme that is open is doing. Browsers tell the desktop this over
//! MPRIS, the same way that the keys for music on a keyboard work, so nothing of
//! the service's own is touched.

use crate::{Press, Showing};
use std::{collections::HashMap, fs, sync::OnceLock, time::Duration};
use zbus::{
    blocking::{Connection, Proxy, connection, fdo::DBusProxy},
    names::BusName,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue},
};

const START: &str = "org.mpris.MediaPlayer2.";
const PLACE: &str = "/org/mpris/MediaPlayer2";
const SECOND: f64 = 1_000_000.0;

fn bus() -> Option<&'static Connection> {
    static BUS: OnceLock<Connection> = OnceLock::new();
    if let Some(bus) = BUS.get() {
        return Some(bus);
    }
    let bus = connection::Builder::session().ok()?.method_timeout(Duration::from_secs(2)).build().ok()?;
    Some(BUS.get_or_init(|| bus))
}

fn parent(of: u32) -> Option<u32> {
    // The name is in brackets, and may hold anything. The parent is second after it.
    fs::read_to_string(format!("/proc/{of}/stat")).ok()?.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// Whether this program is the one we started, or was started by it.
fn is_ours(mut program: u32, ours: u32) -> bool {
    for _ in 0..12 {
        if program == ours {
            return true;
        }
        match parent(program) {
            Some(before) if before > 1 => program = before,
            _ => return false,
        }
    }
    false
}

fn player(id: u32) -> Option<Proxy<'static>> {
    let bus = bus()?;
    let all = DBusProxy::new(bus).ok()?;
    let ours = |name: &str| BusName::try_from(name).ok().and_then(|name| all.get_connection_unix_process_id(name).ok()).is_some_and(|program| is_ours(program, id));
    let name = all.list_names().ok()?.into_iter().map(|name| name.to_string()).find(|name| name.starts_with(START) && ours(name))?;
    Proxy::new(bus, name, PLACE, "org.mpris.MediaPlayer2.Player").ok()
}

fn track(about: &HashMap<String, OwnedValue>) -> Option<OwnedObjectPath> {
    about.get("mpris:trackid")?.try_clone().ok()?.try_into().ok()
}

/// Nothing until something has been played in it.
pub fn showing(id: u32) -> Option<Showing> {
    let player = player(id)?;
    let playing = player.get_property::<String>("PlaybackStatus").ok()?;
    let about: HashMap<String, OwnedValue> = player.get_property("Metadata").unwrap_or_default();
    // Some give it with a sign, and some without.
    let length = about.get("mpris:length").and_then(|length| i64::try_from(length).ok().or_else(|| u64::try_from(length).ok().map(|length| length as i64))).unwrap_or(0);
    let at = player.get_property::<i64>("Position").unwrap_or(0);
    (playing != "Stopped").then(|| Showing { playing: playing == "Playing", at: at as f64 / SECOND, length: length as f64 / SECOND, can_skip: player.get_property("CanSeek").unwrap_or(false) })
}

/// Whether it was told. It may still not do it.
pub fn press_show(id: u32, press: Press) -> bool {
    let Some(player) = player(id) else { return false };
    match press {
        Press::Play => player.call::<_, _, ()>("Play", &()).is_ok(),
        Press::Pause => player.call::<_, _, ()>("Pause", &()).is_ok(),
        Press::Skip(seconds) => {
            if player.call::<_, _, ()>("Seek", &((seconds * SECOND) as i64)).is_ok() {
                return true;
            }
            // Others only know how to go to a place.
            let about: HashMap<String, OwnedValue> = player.get_property("Metadata").unwrap_or_default();
            let at = player.get_property::<i64>("Position").unwrap_or(0) + (seconds * SECOND) as i64;
            track(&about).is_some_and(|track| player.call::<_, _, ()>("SetPosition", &(ObjectPath::from(track), at.max(0))).is_ok())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_that_we_started_are_ours() {
        let mut child = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        let me = std::process::id();
        assert!(is_ours(child.id(), child.id()) && is_ours(child.id(), me) && !is_ours(me, child.id()) && !is_ours(1, me));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(showing(0), None);
        assert!(!press_show(0, Press::Pause));
    }

    /// Run by hand, with a real browser and a film that is not locked:
    /// `SHOW_BROWSER=/path/to/chromium SHOW_PAGE=film.html xvfb-run dbus-run-session cargo test -p companion_platform a_real -- --ignored`
    #[test]
    #[ignore = "needs a display, a browser and a film"]
    fn a_real_browser_is_paused_and_moved() {
        let folder = tempfile::tempdir().unwrap();
        let mut browser = std::process::Command::new(std::env::var("SHOW_BROWSER").unwrap())
            .args(["--no-sandbox", "--no-first-run", "--autoplay-policy=no-user-gesture-required"])
            .arg(format!("--user-data-dir={}", folder.path().display()))
            .arg(format!("--app=file://{}", std::env::var("SHOW_PAGE").unwrap()))
            .spawn()
            .unwrap();
        let id = browser.id();
        let wait = |what: &str, ready: &dyn Fn(Showing) -> bool| {
            for _ in 0..100 {
                if let Some(now) = showing(id).filter(|now| ready(*now)) {
                    return now;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("{what}: {:?}", showing(id));
        };
        let first = wait("it plays", &|now| now.playing && now.at > 0.5 && now.length > 60.0);
        assert!(first.can_skip, "{first:?}");
        assert!(press_show(id, Press::Skip(30.0)));
        wait("it moves on", &|now| now.at > first.at + 25.0);
        assert!(press_show(id, Press::Pause));
        let still = wait("it waits", &|now| !now.playing);
        std::thread::sleep(Duration::from_secs(1));
        assert!((showing(id).unwrap().at - still.at).abs() < 0.3);
        assert!(press_show(id, Press::Play));
        wait("it goes on", &|now| now.playing);
        browser.kill().unwrap();
        browser.wait().unwrap();
    }
}

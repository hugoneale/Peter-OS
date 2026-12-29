//! What a programme that is open is doing. Windows knows this for the keys for
//! music on a keyboard, so nothing of the service's own is touched.

use super::around::Com;
use crate::{Press, Showing};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};

/// Windows counts in ten-millionths of a second, from the year 1601.
const SECOND: f64 = 10_000_000.0;
const FROM_1601: f64 = 11_644_473_600.0;

/// The one from the page engine, and never the user's own music program.
fn session() -> Option<Session> {
    let all = Manager::RequestAsync().ok()?.join().ok()?.GetSessions().ok()?;
    let ours: Vec<Session> = all
        .into_iter()
        .filter(|one| one.SourceAppUserModelId().is_ok_and(|name| {
            let name = name.to_string_lossy().to_lowercase();
            name.contains("companion") || name.contains("webview")
        }))
        .collect();
    ours.iter().find(|one| status(one) == Some(Status::Playing)).or(ours.first()).cloned()
}

fn status(session: &Session) -> Option<Status> {
    session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()
}

fn place(session: &Session) -> Option<(f64, f64)> {
    let line = session.GetTimelineProperties().ok()?;
    let start = line.StartTime().ok()?.duration as f64;
    let (at, end) = (line.Position().ok()?.duration as f64 - start, line.EndTime().ok()?.duration as f64 - start);
    // It is only told now and then, so the time since then is added.
    let told = line.LastUpdatedTime().ok()?.universal_time as f64 / SECOND - FROM_1601;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
    let since = if status(session) == Some(Status::Playing) && told > 0.0 { (now - told).clamp(0.0, 600.0) } else { 0.0 };
    Some(((at / SECOND + since).min(end / SECOND), end / SECOND))
}

/// Nothing until something has been played in it. There is one such page at most.
pub fn showing(_: u32) -> Option<Showing> {
    let _com = Com::new();
    let session = session()?;
    let playing = status(&session)?;
    let (at, length) = place(&session).unwrap_or((0.0, 0.0));
    let can_skip = session.GetPlaybackInfo().and_then(|about| about.Controls()).and_then(|controls| controls.IsPlaybackPositionEnabled()).unwrap_or(false);
    (playing == Status::Playing || playing == Status::Paused).then_some(Showing { playing: playing == Status::Playing, at, length, can_skip })
}

/// Whether it was told. It may still not do it.
pub fn press_show(_: u32, press: Press) -> bool {
    let _com = Com::new();
    let Some(session) = session() else { return false };
    let told = match press {
        Press::Play => session.TryPlayAsync(),
        Press::Pause => session.TryPauseAsync(),
        Press::Skip(seconds) => {
            let Some((at, length)) = place(&session) else { return false };
            session.TryChangePlaybackPositionAsync(((at + seconds).clamp(0.0, length.max(0.0)) * SECOND) as i64)
        }
    };
    told.and_then(|told| told.join()).unwrap_or(false)
}

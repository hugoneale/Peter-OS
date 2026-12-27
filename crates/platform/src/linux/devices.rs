//! Things plugged into the computer. Drives, cards and discs come from UDisks,
//! phones and cameras from GNOME's own file service (gio), and wireless devices
//! from BlueZ. All three are part of Fedora Workstation.

use super::command;
use crate::{Device, DeviceKind, DiscMusic, DiscSong, JoinStep, Result, UNREADABLE_DISC};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    fs,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use zbus::{
    blocking::{Connection, Proxy, connection, fdo::ObjectManagerProxy},
    zvariant::{ObjectPath, OwnedValue, Value},
};

const UDISKS: &str = "org.freedesktop.UDisks2";
const BLUEZ: &str = "org.bluez";

type Properties = HashMap<String, OwnedValue>;
type Objects = BTreeMap<String, HashMap<String, Properties>>;

/// One connection is kept, because BlueZ stops looking when it closes.
pub(super) fn bus() -> Option<&'static Connection> {
    static BUS: OnceLock<Connection> = OnceLock::new();
    if let Some(bus) = BUS.get() {
        return Some(bus);
    }
    // Joining a device waits for a person, so calls may take a while.
    let bus = connection::Builder::system().ok()?.method_timeout(Duration::from_secs(100)).build().ok()?;
    Some(BUS.get_or_init(|| bus))
}

fn objects(service: &'static str, root: &'static str) -> Objects {
    let found = || {
        let manager = ObjectManagerProxy::builder(bus()?).destination(service).ok()?.path(root).ok()?.build().ok()?;
        manager.get_managed_objects().ok()
    };
    let named = |interfaces: HashMap<zbus::names::OwnedInterfaceName, Properties>| interfaces.into_iter().map(|(name, of)| (name.to_string(), of)).collect();
    found().unwrap_or_default().into_iter().map(|(path, interfaces)| (path.to_string(), named(interfaces))).collect()
}

fn call(service: &'static str, path: &str, interface: &'static str, method: &'static str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> zbus::Result<()> {
    let bus = bus().ok_or(zbus::Error::InterfaceNotFound)?;
    Proxy::new(bus, service, path.to_owned(), interface)?.call_method(method, body).map(|_| ())
}

fn text(of: &Properties, name: &str) -> String {
    match of.get(name).map(|value| &**value) {
        Some(Value::Str(text)) => text.trim().to_owned(),
        Some(Value::ObjectPath(path)) => path.to_string(),
        _ => String::new(),
    }
}

fn yes(of: &Properties, name: &str) -> bool {
    matches!(of.get(name).map(|value| &**value), Some(Value::Bool(true)))
}

fn number(of: &Properties, name: &str) -> u64 {
    match of.get(name).map(|value| &**value) {
        Some(Value::U64(n)) => *n,
        Some(Value::U32(n)) => u64::from(*n),
        Some(Value::U8(n)) => u64::from(*n),
        _ => 0,
    }
}

/// Places are sent as bytes ending in a zero.
fn first_place(of: &Properties) -> Option<PathBuf> {
    let places: Vec<Vec<u8>> = of.get("MountPoints")?.try_clone().ok()?.try_into().ok()?;
    let mut bytes = places.into_iter().next()?;
    bytes.retain(|byte| *byte != 0);
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

/// Everything connected now. This can take a moment, so never call it from the screen.
pub fn devices() -> Vec<Device> {
    let mut all = drives(&objects(UDISKS, "/org/freedesktop/UDisks2"));
    all.extend(phones_and_cameras());
    all.extend(wireless(&objects(BLUEZ, "/")));
    all.extend(wired_controls(&fs::read_to_string("/proc/bus/input/devices").unwrap_or_default()));
    all
}

fn drives(objects: &Objects) -> Vec<Device> {
    let mut found = Vec::new();
    for (path, block, interfaces) in objects.iter().filter_map(|(path, all)| Some((path, all.get("org.freedesktop.UDisks2.Block")?, all))) {
        let Some(drive) = objects.get(&text(block, "Drive")).and_then(|all| all.get("org.freedesktop.UDisks2.Drive")) else { continue };
        let (bus, optical) = (text(drive, "ConnectionBus"), yes(drive, "Optical"));
        let outside = yes(drive, "Removable") || yes(drive, "MediaRemovable") || bus == "usb" || bus == "sdio";
        if !outside || yes(block, "HintIgnore") || yes(block, "HintSystem") {
            continue;
        }
        let media = text(drive, "Media");
        let music = number(drive, "OpticalNumAudioTracks") > 0;
        let kind = match () {
            () if music => DeviceKind::MusicDisc,
            () if optical => DeviceKind::Disc,
            () if bus == "sdio" || media.starts_with("flash") => DeviceKind::Card,
            // Sticks say that they are removable, and hard drives in a box do not.
            () if yes(drive, "Removable") => DeviceKind::Stick,
            () => DeviceKind::Drive,
        };
        let files = interfaces.get("org.freedesktop.UDisks2.Filesystem");
        let has_parts = interfaces.contains_key("org.freedesktop.UDisks2.PartitionTable");
        let is_part = interfaces.contains_key("org.freedesktop.UDisks2.Partition");
        let trouble = match () {
            () if files.is_some() || music => None,
            () if text(block, "IdUsage") == "crypto" => Some("This drive is locked with a password. Please open it on the normal desktop first.".to_owned()),
            () if optical && yes(drive, "OpticalBlank") => Some("This disc is empty.".to_owned()),
            // A card reader with nothing in it, or the outside of a drive with parts.
            () if number(block, "Size") == 0 || has_parts || is_part || optical => continue,
            () => Some("I can't read this. It may be damaged, or made for a different kind of computer. Nothing on it has been changed.".to_owned()),
        };
        let label = text(block, "IdLabel");
        let model = format!("{} {}", text(drive, "Vendor"), text(drive, "Model"));
        let name = [label.as_str(), model.trim()].into_iter().find(|name| !name.is_empty()).unwrap_or(kind.name()).to_owned();
        let mut device = Device::new(format!("udisks:{path}"), kind, name);
        device.place = files.and_then(first_place);
        device.size = Some(number(block, "Size")).filter(|size| *size > 0);
        device.free = device.place.as_deref().and_then(free_space);
        device.read_only = yes(block, "ReadOnly");
        device.drive = Some(text(block, "IdUUID")).filter(|id| !id.is_empty());
        device.trouble = trouble;
        found.push(device);
    }
    found
}

pub fn free_space(place: &Path) -> Option<u64> {
    let space = rustix::fs::statvfs(place).ok()?;
    Some(space.f_bavail * space.f_frsize)
}

/// Opens a device's files, and returns where they are.
pub fn open_device(device: &Device) -> Result<PathBuf> {
    if let Some(why) = &device.trouble {
        return Err(why.clone());
    }
    if let Some(place) = &device.place {
        return Ok(place.clone());
    }
    if device.kind == DeviceKind::MusicDisc {
        return open_music_disc(device);
    }
    if let Some(path) = device.id.strip_prefix("udisks:") {
        let no_options: HashMap<&str, Value<'_>> = HashMap::new();
        let mount = || -> zbus::Result<String> {
            let bus = bus().ok_or(zbus::Error::InterfaceNotFound)?;
            Proxy::new(bus, UDISKS, path.to_owned(), "org.freedesktop.UDisks2.Filesystem")?.call("Mount", &(no_options,))
        };
        return mount().map(PathBuf::from).map_err(|_| {
            format!("I could not open “{}”. Take it out, wait a moment and put it in again. Nothing on it has been changed.", device.name)
        });
    }
    let Some(address) = device.id.strip_prefix("gio:") else { return Err("There are no files on this device.".into()) };
    let waiting = if device.kind == DeviceKind::Phone {
        format!("“{}” has not agreed yet. Unlock the phone, look at its screen, and press Allow or Trust. Then press Open again.", device.name)
    } else {
        format!("“{}” is not answering. Check that it is switched on, then press Open again.", device.name)
    };
    mount_with_gio(address).ok_or(waiting)
}

fn mount_with_gio(address: &str) -> Option<PathBuf> {
    // This fails if it is already open, so only the answer below counts.
    let _ = command("gio").args(["mount", address]).status();
    let answer = command("gio").env("LC_ALL", "C").args(["info", address]).stdout(Stdio::piped()).output().ok()?;
    let place = PathBuf::from(String::from_utf8_lossy(&answer.stdout).lines().find_map(|line| line.trim().strip_prefix("local path: "))?);
    // A locked phone opens, but shows nothing inside.
    fs::read_dir(&place).ok()?.next()?.ok()?;
    Some(place)
}

fn open_music_disc(device: &Device) -> Result<PathBuf> {
    let path = device.id.strip_prefix("udisks:").unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    mount_with_gio(&format!("cdda://{name}/")).ok_or_else(|| UNREADABLE_DISC.into())
}

/// The songs on a music disc that is open here. GNOME shows each as "Track 1.wav".
pub fn disc_music(place: &Path) -> Result<DiscMusic> {
    let mut songs: Vec<(u32, DiscSong)> = fs::read_dir(place)
        .map_err(|_| UNREADABLE_DISC.to_owned())?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let number = path.file_name()?.to_str()?.strip_suffix(".wav")?.trim_start_matches(|letter: char| !letter.is_ascii_digit()).parse().ok()?;
            let seconds = entry.metadata().map_or(0, |about| about.len().saturating_sub(44) / 176_400) as u32;
            Some((number, DiscSong { path, title: format!("Song {number}"), by: String::new(), seconds }))
        })
        .collect();
    if songs.is_empty() {
        return Err(UNREADABLE_DISC.into());
    }
    songs.sort_by_key(|(number, _)| *number);
    Ok(DiscMusic { songs: songs.into_iter().map(|(_, song)| song).collect(), ..DiscMusic::default() })
}

/// Makes a device safe to pull out.
pub fn remove_device(device: &Device) -> Result<()> {
    let busy = |_| format!("“{}” is still being used. Close anything you opened from it, then try again.", device.name);
    if let Some(address) = device.id.strip_prefix("gio:") {
        return match command("gio").args(["mount", "-u", address]).status() {
            Ok(status) if status.success() || device.place.is_none() => Ok(()),
            _ => Err(busy(())),
        };
    }
    let Some(path) = device.id.strip_prefix("udisks:") else { return Err("This can simply be unplugged.".into()) };
    if device.kind == DeviceKind::MusicDisc {
        let name = path.rsplit('/').next().unwrap_or_default();
        let _ = command("gio").args(["mount", "-u", &format!("cdda://{name}/")]).status();
    }
    let all = objects(UDISKS, "/org/freedesktop/UDisks2");
    let of = |path: &str| all.get(path).and_then(|all| all.get("org.freedesktop.UDisks2.Block"));
    let Some(drive) = of(path).map(|block| text(block, "Drive")) else { return Ok(()) };
    let no_options: HashMap<&str, Value<'_>> = HashMap::new();
    // One drive can hold several parts, and all of them must be closed.
    for (other, interfaces) in &all {
        let open = interfaces.get("org.freedesktop.UDisks2.Filesystem").and_then(first_place).is_some();
        if open && of(other).is_some_and(|block| text(block, "Drive") == drive) {
            call(UDISKS, other, "org.freedesktop.UDisks2.Filesystem", "Unmount", &(&no_options,)).map_err(|_| busy(()))?;
        }
    }
    // The files are safe by now. Switching the drive off as well is only polite.
    let about = all.get(&drive).and_then(|all| all.get("org.freedesktop.UDisks2.Drive"));
    let method = if about.is_some_and(|drive| yes(drive, "CanPowerOff")) { "PowerOff" } else { "Eject" };
    let _ = call(UDISKS, &drive, "org.freedesktop.UDisks2.Drive", method, &(&no_options,));
    Ok(())
}

// ---- Phones and cameras ----------------------------------------------------

fn phones_and_cameras() -> Vec<Device> {
    let answer = command("gio").env("LC_ALL", "C").args(["mount", "-li"]).stdout(Stdio::piped()).output();
    let list = answer.map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned()).unwrap_or_default();
    let mut found = read_gio(&list);
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default().join("gvfs");
    for device in found.iter_mut().filter(|device| device.connected) {
        device.place = place_in(&folder, device.id.trim_start_matches("gio:"));
    }
    for device in &mut found {
        device.connected = true;
    }
    found
}

/// Reads what `gio mount -li` prints. `connected` says whether it is open already.
fn read_gio(list: &str) -> Vec<Device> {
    let mut found: Vec<Device> = Vec::new();
    let mut name = "";
    for line in list.lines().map(str::trim) {
        if let Some((kind, rest)) = line.split_once("): ") {
            if kind.starts_with("Volume(") {
                name = rest;
            } else if kind.starts_with("Mount(") {
                let address = rest.rsplit(" -> ").next().unwrap_or_default().trim_end_matches('/');
                if let Some(device) = found.iter_mut().find(|device| device.id.trim_start_matches("gio:") == address) {
                    device.connected = true;
                }
            }
        }
        let Some(address) = line.strip_prefix("activation_root=").map(|address| address.trim_end_matches('/')) else { continue };
        let apple = name.contains("iPhone") || name.contains("iPad");
        let kind = match address.split("://").next() {
            Some("mtp" | "afc") => DeviceKind::Phone,
            Some("gphoto2") if apple => DeviceKind::Phone,
            Some("gphoto2") => DeviceKind::Camera,
            _ => continue,
        };
        // An iPhone is listed twice, and the first one with photographs is used.
        if let Some(same) = found.iter_mut().find(|device| device.name == name) {
            if address.starts_with("gphoto2") {
                same.id = format!("gio:{address}");
            }
            continue;
        }
        let mut device = Device::new(format!("gio:{address}"), kind, name);
        device.connected = false;
        found.push(device);
    }
    found
}

/// GNOME shows "mtp://Pixel_7" as a folder called "mtp:host=Pixel_7".
fn place_in(folder: &Path, address: &str) -> Option<PathBuf> {
    let (kind, host) = address.split_once("://")?;
    let place = folder.join(format!("{kind}:host={host}"));
    place.is_dir().then_some(place)
}

// ---- Keyboards, mice and headphones ----------------------------------------

/// Reads `/proc/bus/input/devices`. Only things on a USB lead are listed, so the
/// buttons built into the computer are not.
fn wired_controls(list: &str) -> Vec<Device> {
    let mut found: Vec<Device> = Vec::new();
    for part in list.split("\n\n") {
        let line = |start: &str| part.lines().find_map(|line| line.strip_prefix(start)).unwrap_or_default().trim();
        let Some(port) = line("P: Phys=").strip_prefix("usb-").and_then(|port| port.split("/input").next()) else { continue };
        let handlers = line("H: Handlers=");
        let kind = match () {
            () if handlers.contains("mouse") => DeviceKind::Mouse,
            // A full set of keys, not only the volume buttons on a headset.
            () if handlers.contains("kbd") && line("B: EV=") == "120013" => DeviceKind::Keyboard,
            () => continue,
        };
        let id = format!("usb:{port}:{}", kind.name());
        if !found.iter().any(|device| device.id == id) {
            found.push(Device::new(id, kind, line("N: Name=").trim_matches('"')));
        }
    }
    found
}

fn wireless(objects: &Objects) -> Vec<Device> {
    let mut found = Vec::new();
    for (path, interfaces) in objects {
        let Some(about) = interfaces.get("org.bluez.Device1") else { continue };
        let name = [text(about, "Alias"), text(about, "Name")].into_iter().find(|name| !name.is_empty()).unwrap_or_default();
        let known = yes(about, "Paired");
        // Without a name of its own it is called by its number, which helps nobody.
        let nameless = text(about, "Name").is_empty();
        if name.is_empty() || nameless && !known {
            continue;
        }
        let kind = match text(about, "Icon").as_str() {
            "audio-headphones" | "audio-headset" | "audio-card" => DeviceKind::Headphones,
            "input-keyboard" => DeviceKind::Keyboard,
            "input-mouse" | "input-tablet" => DeviceKind::Mouse,
            _ => DeviceKind::Other,
        };
        let mut device = Device::new(format!("bluez:{path}"), kind, name);
        device.wireless = true;
        device.known = known;
        device.connected = yes(about, "Connected");
        device.battery = interfaces.get("org.bluez.Battery1").map(|battery| number(battery, "Percentage") as u8);
        found.push(device);
    }
    found
}

fn adapter() -> Result<String> {
    let all = objects(BLUEZ, "/");
    all.into_iter()
        .find(|(_, interfaces)| interfaces.contains_key("org.bluez.Adapter1"))
        .map(|(path, _)| path)
        .ok_or_else(|| "This computer has no Bluetooth, so only devices with a lead can be used.".into())
}

/// Starts or stops looking for new wireless devices. They then appear in `devices`.
pub fn look_for_wireless(on: bool) -> Result<()> {
    let adapter = adapter()?;
    if !on {
        let _ = call(BLUEZ, &adapter, "org.bluez.Adapter1", "StopDiscovery", &());
        return Ok(());
    }
    let set = || -> zbus::Result<()> {
        let bus = bus().ok_or(zbus::Error::InterfaceNotFound)?;
        let proxy = Proxy::new(bus, BLUEZ, adapter.clone(), "org.bluez.Adapter1")?;
        if !proxy.get_property::<bool>("Powered")? {
            proxy.set_property("Powered", true)?;
        }
        Ok(())
    };
    set().map_err(|_| "Bluetooth is switched off, and I could not switch it on. Look for a switch or button on the computer.".to_owned())?;
    match call(BLUEZ, &adapter, "org.bluez.Adapter1", "StartDiscovery", &()) {
        Err(zbus::Error::MethodError(name, ..)) if name.ends_with("InProgress") => Ok(()),
        Err(_) => Err("I could not start looking. Please try again.".into()),
        Ok(()) => Ok(()),
    }
}

type Ask = dyn Fn(JoinStep) -> bool + Send + Sync;

/// BlueZ asks this about codes. It only answers while the user is joining a device.
#[derive(Clone, Default)]
struct Agent(Arc<Mutex<Option<Arc<Ask>>>>);

impl Agent {
    fn ask(&self, step: JoinStep) -> zbus::fdo::Result<()> {
        let ask = self.0.lock().unwrap().clone();
        if ask.is_some_and(|ask| ask(step)) { Ok(()) } else { Err(zbus::fdo::Error::AccessDenied("not agreed".into())) }
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    fn release(&self) {}
    fn cancel(&self) {}

    #[zbus(name = "DisplayPasskey")]
    fn display_passkey(&self, _device: ObjectPath<'_>, code: u32, _typed: u16) -> zbus::fdo::Result<()> {
        self.ask(JoinStep::TypeCode(format!("{code:06}")))
    }

    #[zbus(name = "DisplayPinCode")]
    fn display_pin_code(&self, _device: ObjectPath<'_>, code: String) -> zbus::fdo::Result<()> {
        self.ask(JoinStep::TypeCode(code))
    }

    #[zbus(name = "RequestConfirmation")]
    async fn request_confirmation(&self, _device: ObjectPath<'_>, code: u32) -> zbus::fdo::Result<()> {
        self.ask(JoinStep::SameCode(format!("{code:06}")))
    }

    #[zbus(name = "RequestAuthorization")]
    fn request_authorization(&self, _device: ObjectPath<'_>) -> zbus::fdo::Result<()> {
        // The user has just pressed Connect on this one.
        if self.0.lock().unwrap().is_some() { Ok(()) } else { Err(zbus::fdo::Error::AccessDenied("not asked for".into())) }
    }

    #[zbus(name = "AuthorizeService")]
    fn authorize_service(&self, _device: ObjectPath<'_>, _service: String) -> zbus::fdo::Result<()> {
        self.request_authorization(ObjectPath::from_static_str_unchecked("/"))
    }
}

/// Joins a wireless device to the computer. Waits for the user, so call it from
/// another thread. `ask` shows a step, and says whether to carry on.
pub fn join_wireless(device: &Device, ask: impl Fn(JoinStep) -> bool + Send + Sync + 'static) -> Result<()> {
    const PLACE: &str = "/companion/agent";
    static AGENT: OnceLock<Agent> = OnceLock::new();
    let path = device.id.strip_prefix("bluez:").ok_or("This device does not need connecting.")?;
    let failed = |_: zbus::Error| format!("I could not connect “{}”. Check that it is switched on, close by, and showing that it is ready to pair.", device.name);
    let bus = bus().ok_or("Bluetooth is not working on this computer.")?;
    if !device.known {
        let agent = AGENT.get_or_init(Agent::default);
        let _ = bus.object_server().at(PLACE, agent.clone());
        *agent.0.lock().unwrap() = Some(Arc::new(ask));
        let place = ObjectPath::from_static_str_unchecked(PLACE);
        let _ = call(BLUEZ, "/org/bluez", "org.bluez.AgentManager1", "RegisterAgent", &(&place, "KeyboardDisplay"));
        let paired = call(BLUEZ, path, "org.bluez.Device1", "Pair", &());
        *agent.0.lock().unwrap() = None;
        let _ = call(BLUEZ, "/org/bluez", "org.bluez.AgentManager1", "UnregisterAgent", &(&place,));
        paired.map_err(failed)?;
        // So that it comes back by itself next time it is switched on.
        let _ = Proxy::new(bus, BLUEZ, path.to_owned(), "org.bluez.Device1").and_then(|proxy| proxy.set_property("Trusted", true).map_err(Into::into));
    }
    call(BLUEZ, path, "org.bluez.Device1", "Connect", &()).map_err(failed)
}

pub fn leave_wireless(device: &Device) -> Result<()> {
    let path = device.id.strip_prefix("bluez:").ok_or("This can simply be unplugged.")?;
    call(BLUEZ, path, "org.bluez.Device1", "Disconnect", &()).map_err(|_| format!("I could not disconnect “{}”.", device.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_phones_and_cameras() {
        let list = "Drive(0): SD Reader\n  Type: GProxyDrive\nVolume(0): Pixel 7\n  Type: GProxyVolume (GProxyVolumeMonitorMTP)\n  ids:\n   unix-device: '/dev/bus/usb/001/009'\n  activation_root=mtp://Google_Pixel_7_1234/\n  can_mount=1\n  Mount(0): Pixel 7 -> mtp://Google_Pixel_7_1234/\n    Type: GProxyShadowMount\nVolume(1): Margaret's iPhone\n  activation_root=afc://0000/\nVolume(2): Margaret's iPhone\n  activation_root=gphoto2://Apple_iPhone/\nVolume(3): Canon EOS\n  activation_root=gphoto2://Canon/\nVolume(4): Data\n  uuid=1\n";
        let found: Vec<_> = read_gio(list).into_iter().map(|d| (d.kind, d.name, d.id, d.connected)).collect();
        assert_eq!(found, [
            (DeviceKind::Phone, "Pixel 7".into(), "gio:mtp://Google_Pixel_7_1234".into(), true),
            (DeviceKind::Phone, "Margaret's iPhone".into(), "gio:gphoto2://Apple_iPhone".into(), false),
            (DeviceKind::Camera, "Canon EOS".into(), "gio:gphoto2://Canon".into(), false),
        ]);
    }

    #[test]
    fn lists_each_keyboard_and_mouse_once() {
        let list = "I: Bus=0011\nN: Name=\"AT Translated Set 2 keyboard\"\nP: Phys=isa0060/serio0/input0\nH: Handlers=sysrq kbd event3\nB: EV=120013\n\nI: Bus=0003\nN: Name=\"Logitech Keyboard\"\nP: Phys=usb-0000:00:14.0-1/input0\nH: Handlers=sysrq kbd event5\nB: EV=120013\n\nI: Bus=0003\nN: Name=\"Logitech Keyboard Consumer Control\"\nP: Phys=usb-0000:00:14.0-1/input1\nH: Handlers=kbd event6\nB: EV=1f\n\nI: Bus=0003\nN: Name=\"Optical Mouse\"\nP: Phys=usb-0000:00:14.0-2/input0\nH: Handlers=mouse0 event7\nB: EV=17\n";
        let found: Vec<_> = wired_controls(list).into_iter().map(|d| d.name).collect();
        assert_eq!(found, ["Logitech Keyboard", "Optical Mouse"]);
    }
}

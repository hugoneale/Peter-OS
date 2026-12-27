//! Things plugged into the computer. Drives and discs are read by their letters,
//! wireless devices come from Windows' own Bluetooth, and keyboards and mice
//! from the list of what is plugged in.

use super::around::Com;
use super::portable::Portable;
use companion_core::log;
use crate::{Device, DeviceKind, DiscMusic, DiscSong, JoinStep, Result, UNREADABLE_DISC, portable, wireless_kind};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    Devices::{
        Enumeration::{DeviceClass, DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DevicePairingKinds, DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceWatcher},
        Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    },
    Foundation::{Collections::IIterable, IPropertyValue, TypedEventHandler},
    Win32::{
        Devices::{
            Bluetooth::{BLUETOOTH_FIND_RADIO_PARAMS, BluetoothFindFirstRadio, BluetoothFindRadioClose},
            DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_IDW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
                CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_Request_Device_EjectW, CR_REMOVE_VETOED, CR_SUCCESS, PNP_VETO_TYPE,
            },
            Properties::{DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_InstanceId, DEVPROPTYPE},
        },
        Foundation::{CloseHandle, DEVPROPKEY, GENERIC_READ, GENERIC_WRITE, HANDLE},
        Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FlushFileBuffers, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING},
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_EJECT_MEDIA, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_MEDIA_REMOVAL, IOCTL_STORAGE_QUERY_PROPERTY, PREVENT_MEDIA_REMOVAL, PropertyStandardQuery,
                STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
            },
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR},
};

const REMOVABLE: u32 = 2;
const FIXED: u32 = 3;
const DISC: u32 = 5;
/// How Windows numbers the ways a drive can be joined on.
const BY_USB: i32 = 7;
const BY_SD: i32 = 12;
const BY_MMC: i32 = 13;

/// Everything connected now. This can take a moment, so never call it from the screen.
pub fn devices() -> Vec<Device> {
    let _com = Com::new();
    // SAFETY: takes no arguments.
    let letters = unsafe { GetLogicalDrives() };
    let mut all: Vec<Device> = (0..26u8).filter(|n| letters & (1 << n) != 0).filter_map(|n| drive(char::from(b'A' + n))).collect();
    all.extend(phones_and_cameras());
    all.extend(wireless());
    all.extend(wired_controls());
    all
}

// ---- Drives and discs -------------------------------------------------------

/// A drive or a volume held open. Closed when dropped.
struct Open(HANDLE);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by `open` and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// With no access asked for, anybody may ask a drive about itself.
fn open(path: &str, access: u32) -> Option<Open> {
    // SAFETY: the string outlives the call.
    unsafe { CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Open)
}

impl Open {
    /// Sends one order, with what goes in and room for what comes back.
    fn order<In, Out>(&self, code: u32, with: Option<&In>, back: Option<&mut Out>) -> bool {
        let mut length = 0;
        // SAFETY: Windows is told the true size of both, and they outlive the call.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                with.map(|with| std::ptr::from_ref(with).cast()),
                with.map_or(0, |_| size_of::<In>() as u32),
                back.map(|back| std::ptr::from_mut(back).cast()),
                size_of::<Out>() as u32,
                Some(&mut length),
                None,
            )
        }
        .is_ok()
    }

    fn tell(&self, code: u32) -> bool {
        self.order::<(), ()>(code, None, None)
    }

    fn number(&self) -> Option<u32> {
        let mut number = STORAGE_DEVICE_NUMBER::default();
        self.order::<(), _>(IOCTL_STORAGE_GET_DEVICE_NUMBER, None, Some(&mut number)).then_some(number.DeviceNumber)
    }
}

/// Whether it is on a USB lead, a memory card, or something else.
/// The drives inside the computer, such as "D:\\". One that can be unplugged has
/// its own page, and must be free to be taken out.
pub(super) fn inside_drives() -> Vec<std::path::PathBuf> {
    // SAFETY: takes no arguments.
    let letters = unsafe { GetLogicalDrives() };
    let is_fixed = |letter: &char| {
        // SAFETY: the string outlives the call.
        let kind = unsafe { GetDriveTypeW(&HSTRING::from(format!("{letter}:\\"))) };
        kind == FIXED && joined_by(*letter) != Some(BY_USB)
    };
    (0..26u8).filter(|n| letters & (1 << n) != 0).map(|n| char::from(b'A' + n)).filter(is_fixed).map(|letter| format!("{letter}:\\").into()).collect()
}

fn joined_by(letter: char) -> Option<i32> {
    let drive = open(&format!("\\\\.\\{letter}:"), 0)?;
    let ask = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let mut about = STORAGE_DEVICE_DESCRIPTOR::default();
    drive.order(IOCTL_STORAGE_QUERY_PROPERTY, Some(&ask), Some(&mut about)).then_some(about.BusType.0)
}

fn drive(letter: char) -> Option<Device> {
    let root = format!("{letter}:\\");
    let wide = HSTRING::from(root.as_str());
    // The one Windows lives on is not something to take out.
    if std::env::var("SystemDrive").is_ok_and(|system| system.starts_with(letter)) {
        return None;
    }
    // SAFETY: the string outlives the call.
    let kind = match unsafe { GetDriveTypeW(&wide) } {
        REMOVABLE => match joined_by(letter) {
            Some(BY_SD | BY_MMC) => DeviceKind::Card,
            _ => DeviceKind::Stick,
        },
        // Hard drives in a box say that they are fixed, like the ones inside.
        FIXED if joined_by(letter) == Some(BY_USB) => DeviceKind::Drive,
        DISC => DeviceKind::Disc,
        _ => return None,
    };
    let (mut name, mut serial, mut flags) = ([0u16; 261], 0u32, 0u32);
    // SAFETY: Windows is told the length of the buffer by its slice.
    let read = unsafe { GetVolumeInformationW(&wide, Some(&mut name), Some(&mut serial), None, Some(&mut flags), None) };
    let trouble = match read.map_err(|error| error.code().0 as u32) {
        Ok(()) => None,
        // Locked by BitLocker.
        Err(0x8031_0000) => Some("This drive is locked with a password. Please open it from File Explorer first.".to_owned()),
        // Windows' numbers for "no files I understand" and "damaged".
        Err(0x8007_03ED | 0x8007_0570) => Some("I can't read this. It may be damaged, or made for a different kind of computer. Nothing on it has been changed.".to_owned()),
        // A card reader or a disc drive with nothing in it.
        Err(_) => return None,
    };
    let name = String::from_utf16_lossy(&name).trim_end_matches('\0').to_owned();
    let kind = if kind == DeviceKind::Disc && has_music(letter, &root, serial) { DeviceKind::MusicDisc } else { kind };
    let mut device = Device::new(format!("drive:{letter}"), kind, if name.is_empty() { kind.name().into() } else { name });
    if trouble.is_none() {
        let (mut free, mut size) = (0u64, 0u64);
        // SAFETY: both numbers outlive the call.
        if unsafe { GetDiskFreeSpaceExW(&wide, Some(&mut free), Some(&mut size), None) }.is_ok() {
            (device.free, device.size) = (Some(free), Some(size));
        }
        device.place = Some(PathBuf::from(root));
        device.drive = Some(format!("{serial:08X}"));
    }
    // The second is Windows' mark for a volume that cannot be written to.
    device.read_only = matches!(kind, DeviceKind::Disc | DeviceKind::MusicDisc) || flags & 0x0008_0000 != 0;
    device.trouble = trouble;
    Some(device)
}

/// Each disc is only asked once, so that a song is not disturbed every few seconds.
fn has_music(letter: char, root: &str, serial: u32) -> bool {
    static LAST: Mutex<Option<(char, u32, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|broken| broken.into_inner());
    match *last {
        Some((drive, disc, music)) if (drive, disc) == (letter, serial) => music,
        _ => {
            // One that is not ready to answer is asked again next time.
            let Ok(music) = companion_disc::is_music(Path::new(root)) else { return false };
            *last = Some((letter, serial, music));
            music
        }
    }
}

/// The songs on a music disc that is open here.
pub fn disc_music(place: &Path) -> Result<DiscMusic> {
    let disc = companion_disc::songs(place).map_err(|_| UNREADABLE_DISC.to_owned())?;
    let songs = disc.songs.into_iter().map(|song| DiscSong {
        path: companion_disc::path_of(place, song.number),
        seconds: song.seconds(),
        title: if song.title.is_empty() { format!("Song {}", song.number) } else { song.title },
        by: song.by,
    });
    Ok(DiscMusic { songs: songs.collect(), title: disc.title, by: disc.by })
}

pub fn free_space(place: &Path) -> Option<u64> {
    let mut free = 0u64;
    // SAFETY: the number outlives the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(place), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Opens a device's files, and returns where they are.
pub fn open_device(device: &Device) -> Result<PathBuf> {
    if let Some(why) = &device.trouble {
        return Err(why.clone());
    }
    if let Some(id) = device.id.strip_prefix("phone:") {
        return open_portable(device, id);
    }
    device.place.clone().ok_or_else(|| "There are no files on this device.".into())
}

/// Makes a device safe to pull out.
pub fn remove_device(device: &Device) -> Result<()> {
    // They are only ever read, so letting go of them is enough.
    if device.id.starts_with("phone:") {
        portable::close(|open| open != device.id);
        return Ok(());
    }
    let Some(letter) = device.id.strip_prefix("drive:").and_then(|letter| letter.chars().next()) else { return Err("This can simply be unplugged.".into()) };
    let busy = || format!("“{}” is still being used. Close anything you opened from it, then try again.", device.name);
    let volume = |letter: char| format!("\\\\.\\{letter}:");
    let number = open(&volume(letter), 0).and_then(|drive| drive.number());
    // The same as "Safely Remove" near the clock, for the whole drive.
    if matches!(device.kind, DeviceKind::Stick | DeviceKind::Drive) && joined_by(letter) == Some(BY_USB) {
        match number.and_then(eject_disk) {
            Some(true) => return Ok(()),
            Some(false) => return Err(busy()),
            None => {}
        }
    }
    // One drive can hold several parts, and all of them must be closed.
    let disc = matches!(device.kind, DeviceKind::Disc | DeviceKind::MusicDisc);
    let same = |other: char| other == letter || !disc && number.is_some() && open(&volume(other), 0).and_then(|drive| drive.number()) == number;
    // SAFETY: takes no arguments.
    let letters = unsafe { GetLogicalDrives() };
    let mut held = Vec::new();
    for other in (0..26u8).filter(|n| letters & (1 << n) != 0).map(|n| char::from(b'A' + n)).filter(|other| same(*other)) {
        let access = if disc { GENERIC_READ.0 } else { GENERIC_READ.0 | GENERIC_WRITE.0 };
        let drive = open(&volume(other), access).ok_or_else(|| "I can't make this safe to take out. Please use the Safely Remove picture near the Windows clock.".to_owned())?;
        if !disc {
            // SAFETY: the handle is open for writing.
            let _ = unsafe { FlushFileBuffers(drive.0) };
        }
        // Windows' own programs let go of a drive after a moment.
        let locked = (0..10).any(|_| {
            let locked = drive.tell(FSCTL_LOCK_VOLUME);
            if !locked {
                std::thread::sleep(Duration::from_millis(200));
            }
            locked
        });
        if !locked {
            return Err(busy());
        }
        held.push(drive);
    }
    for drive in &held {
        if !drive.tell(FSCTL_DISMOUNT_VOLUME) {
            return Err(busy());
        }
        // The files are safe by now. Pushing the disc or card out is only polite.
        let allow = PREVENT_MEDIA_REMOVAL { PreventMediaRemoval: 0 };
        drive.order::<_, ()>(IOCTL_STORAGE_MEDIA_REMOVAL, Some(&allow), None);
        let ejected = drive.tell(IOCTL_STORAGE_EJECT_MEDIA);
        if disc && !ejected {
            return Err("I could not push the disc out. Please press the button on the drive.".into());
        }
    }
    Ok(())
}

/// Asks Windows to let go of the whole drive with this number. `None` if it
/// could not be asked, and `false` if something is still using it.
fn eject_disk(number: u32) -> Option<bool> {
    let mut length = 0;
    // SAFETY: the list is read into a buffer of the length Windows asked for.
    let list = unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut length, &GUID_DEVINTERFACE_DISK, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return None;
        }
        let mut list = vec![0u16; length as usize];
        if CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_DISK, PCWSTR::null(), &mut list, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return None;
        }
        list
    };
    let path = strings(&list).find(|path| open(path, 0).and_then(|disk| disk.number()) == Some(number))?;
    let mut id = [0u16; 512];
    let (mut size, mut kind) = (size_of_val(&id) as u32, DEVPROPTYPE::default());
    // SAFETY: Windows writes at most `size` bytes.
    let found = unsafe { CM_Get_Device_Interface_PropertyW(&HSTRING::from(path), &DEVPKEY_Device_InstanceId, &mut kind, Some(id.as_mut_ptr().cast()), &mut size, 0) };
    if found != CR_SUCCESS {
        return None;
    }
    // The drive hangs from the USB device, which is what can be let go.
    let parent = parent(node(&strings(&id).next()?)?)?;
    let (mut veto, mut by) = (PNP_VETO_TYPE::default(), [0u16; 260]);
    // SAFETY: with somewhere to say why not, Windows shows no window of its own.
    match unsafe { CM_Request_Device_EjectW(parent, Some(&mut veto), Some(&mut by), 0) } {
        CR_SUCCESS => Some(true),
        CR_REMOVE_VETOED => Some(false),
        _ => None,
    }
}

// ---- What is plugged in ----------------------------------------------------

/// Splits a list of texts that each end in a zero.
fn strings(list: &[u16]) -> impl Iterator<Item = String> {
    list.split(|c| *c == 0).filter(|one| !one.is_empty()).map(String::from_utf16_lossy)
}

/// The names Windows gives to the things of one sort that are here.
fn present(filter: &str, by: u32) -> Vec<String> {
    let (filter, by) = (HSTRING::from(filter), by | CM_GETIDLIST_FILTER_PRESENT);
    let mut length = 0;
    // SAFETY: the list is read into a buffer of the length Windows asked for.
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut length, &filter, by) != CR_SUCCESS {
            return Vec::new();
        }
        let mut list = vec![0u16; length as usize];
        if CM_Get_Device_ID_ListW(&filter, &mut list, by) != CR_SUCCESS {
            return Vec::new();
        }
        strings(&list).collect()
    }
}

fn node(id: &str) -> Option<u32> {
    let mut node = 0;
    // SAFETY: the string outlives the call.
    (unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(node)
}

fn parent(node: u32) -> Option<u32> {
    let mut parent = 0;
    // SAFETY: the number outlives the call.
    (unsafe { CM_Get_Parent(&mut parent, node, 0) } == CR_SUCCESS).then_some(parent)
}

fn id_of(node: u32) -> String {
    let mut id = [0u16; 512];
    // SAFETY: Windows is told the length of the buffer by its slice.
    let found = unsafe { CM_Get_Device_IDW(node, &mut id, 0) };
    (found == CR_SUCCESS).then(|| strings(&id).next()).flatten().unwrap_or_default()
}

fn property(node: u32, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut bytes = vec![0u8; 512];
    let (mut size, mut kind) = (bytes.len() as u32, DEVPROPTYPE::default());
    // SAFETY: Windows writes at most `size` bytes.
    let found = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(bytes.as_mut_ptr()), &mut size, 0) };
    bytes.truncate(size as usize);
    (found == CR_SUCCESS).then_some(bytes)
}

/// Keyboards and mice on a USB lead, so the ones built in are not listed.
fn wired_controls() -> Vec<Device> {
    const CLASSES: [(&str, DeviceKind); 2] = [("{4d36e96b-e325-11ce-bfc1-08002be10318}", DeviceKind::Keyboard), ("{4d36e96f-e325-11ce-bfc1-08002be10318}", DeviceKind::Mouse)];
    let mut found: Vec<Device> = Vec::new();
    for (class, kind) in CLASSES {
        for one in present(class, CM_GETIDLIST_FILTER_CLASS) {
            let mut at = node(&one);
            while let Some(here) = at {
                let id = id_of(here).to_ascii_uppercase();
                // A wireless one also hangs from USB, by way of the Bluetooth part.
                if id.starts_with("BTH") {
                    break;
                }
                if id.starts_with("USB\\VID_") && !id.contains("&MI_") {
                    let words = property(here, &DEVPKEY_Device_BusReportedDeviceDesc).map(|bytes| bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>());
                    let name = words.and_then(|words| strings(&words).next()).unwrap_or_else(|| kind.name().into());
                    let id = format!("usb:{id}:{}", kind.name());
                    if !found.iter().any(|device| device.id == id) {
                        found.push(Device::new(id, kind, name.trim()));
                    }
                    break;
                }
                at = parent(here);
            }
        }
    }
    found
}

// ---- Phones and cameras ----------------------------------------------------

/// They have no drive letter, and are read by `portable` once they are opened.
fn phones_and_cameras() -> Vec<Device> {
    let all = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::PortableStorageDevice).and_then(|finding| finding.join());
    let Ok(all) = all else { return Vec::new() };
    let one = |about: DeviceInformation| {
        let id = about.Id().ok()?.to_string_lossy();
        // Sticks and drives are in this list too, and are already listed by letter.
        if !id.to_ascii_uppercase().starts_with("\\\\?\\USB#VID_") {
            return None;
        }
        let name = about.Name().ok()?.to_string_lossy();
        let kind = if portable::is_camera(&id, &name) { DeviceKind::Camera } else { DeviceKind::Phone };
        let mut device = Device::new(format!("phone:{id}"), kind, name);
        device.read_only = true;
        Some(device)
    };
    let found: Vec<Device> = all.into_iter().filter_map(one).collect();
    // One that was unplugged is let go of.
    portable::close(|open| found.iter().any(|device| device.id == open));
    found
}

fn open_portable(device: &Device, id: &str) -> Result<PathBuf> {
    let camera = device.kind == DeviceKind::Camera;
    let silent = || {
        if camera {
            format!("“{}” is not answering. Check that it is switched on and set to look at pictures. If another camera program is open, close it. Then press Open again.", device.name)
        } else {
            format!("“{}” is not answering. Unlock the phone, then press Open again.", device.name)
        }
    };
    let store = Portable::open(id).inspect_err(log::because("opening a camera or phone")).map_err(|_| silent())?;
    let top = portable::add(&device.id, Arc::new(store));
    // A locked phone opens, but shows nothing inside.
    match portable::list(&top).inspect_err(log::because("looking inside a camera or phone")) {
        Ok(inside) if !inside.is_empty() => Ok(top),
        Ok(_) if camera => Err(format!("“{}” has no memory card that I can see. Check that the card is in and the camera is switched on, then press Open again.", device.name)),
        Ok(_) => Err(format!("“{}” has not agreed yet. Unlock the phone, look at its screen, and press Allow or Trust. On an Android phone, choose File transfer. Then press Open again.", device.name)),
        Err(_) => Err(silent()),
    }
}

// ---- Wireless ---------------------------------------------------------------

/// The two kinds of Bluetooth: the older one, and low energy.
const EITHER: &str = "(System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\")";
const JOINED: &str = "System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True";
const NOT_JOINED: &str = "System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#False";

fn wanted() -> IIterable<HSTRING> {
    let names = [
        "System.Devices.Aep.IsConnected",
        "System.Devices.Aep.DeviceAddress",
        "System.Devices.Aep.Bluetooth.Cod.Major",
        "System.Devices.Aep.Bluetooth.Cod.Minor",
        "System.Devices.Aep.Bluetooth.Le.Appearance.Category",
        "System.Devices.Aep.Bluetooth.Le.Appearance.Subcategory",
    ];
    names.map(HSTRING::from).to_vec().into()
}

/// What was found while looking, until a while after looking stops.
static SEEN: Mutex<BTreeMap<String, DeviceInformation>> = Mutex::new(BTreeMap::new());
static LOOKING: Mutex<(Option<DeviceWatcher>, Option<Instant>)> = Mutex::new((None, None));

fn fact(about: &DeviceInformation, name: &str) -> Option<IPropertyValue> {
    about.Properties().ok()?.Lookup(&HSTRING::from(name)).ok()?.cast().ok()
}

fn count(about: &DeviceInformation, name: &str) -> u16 {
    fact(about, name).and_then(|fact| fact.GetUInt16().ok()).unwrap_or(0)
}

fn connected(about: &DeviceInformation) -> bool {
    fact(about, "System.Devices.Aep.IsConnected").and_then(|fact| fact.GetBoolean().ok()).unwrap_or(false)
}

/// Its number, as twelve letters and figures.
fn address(about: &DeviceInformation) -> String {
    let words = fact(about, "System.Devices.Aep.DeviceAddress").and_then(|fact| fact.GetString().ok()).map(|words| words.to_string_lossy()).unwrap_or_default();
    words.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_ascii_uppercase()
}

/// How full each one's battery is, for those that tell Windows.
fn batteries() -> HashMap<String, u8> {
    const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
    let all = ["BTHENUM", "BTHLE"].into_iter().flat_map(|sort| present(sort, CM_GETIDLIST_FILTER_ENUMERATOR));
    all.filter_map(|id| {
        let percent = *property(node(&id)?, &BATTERY)?.first()?;
        Some((id.to_ascii_uppercase(), percent.min(100)))
    })
    .collect()
}

fn wireless() -> Vec<Device> {
    let query = HSTRING::from(format!("{EITHER} AND {JOINED}"));
    let joined = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&query, &wanted(), DeviceInformationKind::AssociationEndpoint).and_then(|finding| finding.join());
    let mut all: Vec<(DeviceInformation, bool)> = joined.map(|joined| joined.into_iter().map(|about| (about, true)).collect()).unwrap_or_default();
    let fresh = LOOKING.lock().is_ok_and(|looking| looking.0.is_some() || looking.1.is_some_and(|stopped| stopped.elapsed() < Duration::from_secs(60)));
    if let Ok(seen) = SEEN.lock() {
        all.extend(seen.values().filter(|_| fresh).map(|about| (about.clone(), false)));
    }
    let batteries = batteries();
    let mut numbers = Vec::new();
    let mut found = Vec::new();
    for (about, known) in all {
        let name = about.Name().map(|name| name.to_string_lossy()).unwrap_or_default();
        let (Ok(id), number) = (about.Id(), address(&about)) else { continue };
        // Without a name of its own it helps nobody, and some are heard both ways.
        if name.is_empty() || !number.is_empty() && numbers.contains(&number) {
            continue;
        }
        let kind = wireless_kind(
            count(&about, "System.Devices.Aep.Bluetooth.Cod.Major"),
            count(&about, "System.Devices.Aep.Bluetooth.Cod.Minor"),
            count(&about, "System.Devices.Aep.Bluetooth.Le.Appearance.Category"),
            count(&about, "System.Devices.Aep.Bluetooth.Le.Appearance.Subcategory"),
        );
        let mut device = Device::new(format!("bt:{}", id.to_string_lossy()), kind, name);
        device.wireless = true;
        device.known = known;
        device.connected = connected(&about);
        device.battery = batteries.iter().find(|(id, _)| !number.is_empty() && id.contains(&number)).map(|(_, percent)| *percent);
        numbers.push(number);
        found.push(device);
    }
    found
}

/// Switches Bluetooth on if it is off.
fn switch_on_bluetooth() -> Result<()> {
    let off = || "Bluetooth is switched off, and I could not switch it on. Look for a switch or button on the computer.".to_owned();
    let radios = Radio::GetRadiosAsync().and_then(|finding| finding.join()).map_err(|_| off())?;
    let radio = radios.into_iter().find(|radio| radio.Kind() == Ok(RadioKind::Bluetooth)).ok_or("This computer has no Bluetooth, so only devices with a lead can be used.")?;
    if radio.State() == Ok(RadioState::On) {
        return Ok(());
    }
    let allowed = radio.SetStateAsync(RadioState::On).and_then(|setting| setting.join());
    if allowed == Ok(RadioAccessStatus::Allowed) { Ok(()) } else { Err(off()) }
}

fn watch() -> windows::core::Result<DeviceWatcher> {
    let query = HSTRING::from(format!("{EITHER} AND {NOT_JOINED}"));
    let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(&query, &wanted(), DeviceInformationKind::AssociationEndpoint)?;
    watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(|_, about| {
        if let (Some(about), Ok(mut seen)) = (about.as_ref(), SEEN.lock()) {
            seen.insert(about.Id()?.to_string_lossy(), about.clone());
        }
        Ok(())
    }))?;
    watcher.Updated(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, news| {
        if let (Some(news), Ok(seen)) = (news.as_ref(), SEEN.lock())
            && let Some(about) = seen.get(&news.Id()?.to_string_lossy())
        {
            about.Update(news)?;
        }
        Ok(())
    }))?;
    watcher.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, news| {
        if let (Some(news), Ok(mut seen)) = (news.as_ref(), SEEN.lock()) {
            seen.remove(&news.Id()?.to_string_lossy());
        }
        Ok(())
    }))?;
    watcher.Start()?;
    Ok(watcher)
}

/// Starts or stops looking for new wireless devices. They then appear in `devices`.
pub fn look_for_wireless(on: bool) -> Result<()> {
    let _com = Com::new();
    let failed = || "I could not start looking. Please try again.".to_owned();
    if !on {
        if let Ok(mut looking) = LOOKING.lock()
            && let Some(watcher) = looking.0.take()
        {
            let _ = watcher.Stop();
            looking.1 = Some(Instant::now());
        }
        return Ok(());
    }
    switch_on_bluetooth()?;
    let mut looking = LOOKING.lock().map_err(|_| failed())?;
    if looking.0.is_none() {
        if let Ok(mut seen) = SEEN.lock() {
            seen.clear();
        }
        looking.0 = Some(watch().map_err(|_| failed())?);
    }
    Ok(())
}

fn about_wireless(device: &Device) -> Option<DeviceInformation> {
    let id = HSTRING::from(device.id.strip_prefix("bt:")?);
    DeviceInformation::CreateFromIdAsyncWithKindAndAdditionalProperties(&id, &wanted(), DeviceInformationKind::AssociationEndpoint).and_then(|finding| finding.join()).ok()
}

/// Joins a wireless device to the computer. Waits for the user, so call it from
/// another thread. `ask` shows a step, and says whether to carry on.
pub fn join_wireless(device: &Device, ask: impl Fn(JoinStep) -> bool + Send + Sync + 'static) -> Result<()> {
    let _com = Com::new();
    if !device.id.starts_with("bt:") {
        return Err("This device does not need connecting.".into());
    }
    let failed = || format!("I could not connect “{}”. Check that it is switched on, close by, and showing that it is ready to pair.", device.name);
    let about = about_wireless(device).ok_or_else(failed)?;
    let pairing = about.Pairing().map_err(|_| failed())?;
    if pairing.IsPaired() != Ok(true) {
        let pair = || -> windows::core::Result<DevicePairingResultStatus> {
            let custom = pairing.Custom()?;
            let token = custom.PairingRequested(&TypedEventHandler::new(move |_, request: windows::core::Ref<DevicePairingRequestedEventArgs>| {
                let Some(request) = request.as_ref() else { return Ok(()) };
                let code = request.Pin().map(|code| code.to_string_lossy()).unwrap_or_default();
                let agreed = match request.PairingKind()? {
                    DevicePairingKinds::ConfirmOnly => true,
                    DevicePairingKinds::DisplayPin => ask(JoinStep::TypeCode(code)),
                    DevicePairingKinds::ConfirmPinMatch => ask(JoinStep::SameCode(code)),
                    _ => false,
                };
                // Leaving it unanswered is how Windows is told no.
                if agreed { request.Accept() } else { Ok(()) }
            }))?;
            let result = custom.PairAsync(DevicePairingKinds::ConfirmOnly | DevicePairingKinds::DisplayPin | DevicePairingKinds::ConfirmPinMatch).and_then(|pairing| pairing.join());
            let _ = custom.RemovePairingRequested(token);
            result?.Status()
        };
        return match pair() {
            Ok(DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired) => Ok(()),
            _ => Err(failed()),
        };
    }
    // Windows has no way to call a device it knows: it is the device that calls.
    for _ in 0..10 {
        if about_wireless(device).is_some_and(|about| connected(&about)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(format!("“{}” is already known to this computer. Switch it off and on again, close by, and it should connect by itself.", device.name))
}

pub fn leave_wireless(device: &Device) -> Result<()> {
    /// Windows' order to drop the line to one device, which its headers name
    /// `IOCTL_BTH_DISCONNECT_DEVICE`.
    const HANG_UP: u32 = 0x0041_000C;
    let _com = Com::new();
    if !device.id.starts_with("bt:") {
        return Err("This can simply be unplugged.".into());
    }
    let failed = || format!("I could not disconnect “{}”. Switching it off does the same.", device.name);
    // Low energy devices cannot be hung up on.
    if device.id.starts_with("bt:BluetoothLE#") {
        return Err(failed());
    }
    let number = about_wireless(device).and_then(|about| u64::from_str_radix(&address(&about), 16).ok()).ok_or_else(failed)?;
    let ask = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
    let mut radio = HANDLE::default();
    // SAFETY: the structure says its own size, and the search is closed once.
    let radio = unsafe {
        let search = BluetoothFindFirstRadio(&ask, &mut radio).map_err(|_| failed())?;
        let _ = BluetoothFindRadioClose(search);
        Open(radio)
    };
    if radio.order::<_, ()>(HANG_UP, Some(&number), None) { Ok(()) } else { Err(failed()) }
}

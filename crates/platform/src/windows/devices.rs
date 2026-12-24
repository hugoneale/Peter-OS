//! Drives and discs on Windows. Phones, cameras and wireless devices are still
//! managed by Windows itself.

use crate::{Device, DeviceKind, JoinStep, Result};
use std::path::{Path, PathBuf};
use windows::{
    Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW},
    core::HSTRING,
};

const REMOVABLE: u32 = 2;
const DISC: u32 = 5;
const ELSEWHERE: &str = "Please use Windows Settings, under Bluetooth and devices, for this.";

pub fn devices() -> Vec<Device> {
    // SAFETY: takes no arguments.
    let letters = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|n| letters & (1 << n) != 0).filter_map(|n| drive(char::from(b'A' + n))).collect()
}

fn drive(letter: char) -> Option<Device> {
    let root = format!("{letter}:\\");
    let wide = HSTRING::from(root.as_str());
    // SAFETY: the string outlives the call.
    let kind = match unsafe { GetDriveTypeW(&wide) } {
        REMOVABLE => DeviceKind::Stick,
        DISC => DeviceKind::Disc,
        _ => return None,
    };
    let (mut name, mut serial) = ([0u16; 261], 0u32);
    // SAFETY: Windows is told the length of the buffer by its slice.
    unsafe { GetVolumeInformationW(&wide, Some(&mut name), Some(&mut serial), None, None, None) }.ok()?;
    let name = String::from_utf16_lossy(&name).trim_end_matches('\0').to_owned();
    let mut device = Device::new(format!("drive:{letter}"), kind, if name.is_empty() { kind.name().into() } else { name });
    let (mut free, mut size) = (0u64, 0u64);
    // SAFETY: both numbers outlive the call.
    if unsafe { GetDiskFreeSpaceExW(&wide, Some(&mut free), Some(&mut size), None) }.is_ok() {
        (device.free, device.size) = (Some(free), Some(size));
    }
    device.place = Some(PathBuf::from(root));
    device.drive = Some(format!("{serial:08X}"));
    device.read_only = kind == DeviceKind::Disc;
    Some(device)
}

pub fn free_space(place: &Path) -> Option<u64> {
    let mut free = 0u64;
    // SAFETY: the number outlives the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(place), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

pub fn open_device(device: &Device) -> Result<PathBuf> {
    device.place.clone().ok_or_else(|| "There are no files on this device.".into())
}

pub fn remove_device(_: &Device) -> Result<()> {
    Err("Please use the Safely Remove picture near the Windows clock. I can't do that part yet.".into())
}

pub fn look_for_wireless(_: bool) -> Result<()> {
    Err(ELSEWHERE.into())
}

pub fn join_wireless(_: &Device, _: impl Fn(JoinStep) -> bool + Send + Sync + 'static) -> Result<()> {
    Err(ELSEWHERE.into())
}

pub fn leave_wireless(_: &Device) -> Result<()> {
    Err(ELSEWHERE.into())
}

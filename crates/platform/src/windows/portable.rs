//! Reads cameras and phones through Windows Portable Devices, which is also what
//! File Explorer uses. They are opened for reading only.

use super::around::Com;
use crate::portable::{Store, Told};
use std::{
    io::{self, Read},
    time::{Duration, SystemTime},
};
use windows::{
    Win32::{
        Devices::PortableDevices::{
            IPortableDevice, IPortableDeviceContent, IPortableDeviceKeyCollection, IPortableDeviceProperties, IPortableDeviceValues, PortableDeviceFTM, PortableDeviceKeyCollection, PortableDeviceValues, WPD_CLIENT_DESIRED_ACCESS,
            WPD_CLIENT_MAJOR_VERSION, WPD_CLIENT_MINOR_VERSION, WPD_CLIENT_NAME, WPD_CLIENT_REVISION, WPD_CLIENT_SECURITY_QUALITY_OF_SERVICE, WPD_CONTENT_TYPE_FOLDER, WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT, WPD_OBJECT_CONTENT_TYPE,
            WPD_OBJECT_DATE_CREATED, WPD_OBJECT_DATE_MODIFIED, WPD_OBJECT_ISHIDDEN, WPD_OBJECT_ISSYSTEM, WPD_OBJECT_NAME, WPD_OBJECT_ORIGINAL_FILE_NAME, WPD_OBJECT_SIZE, WPD_RESOURCE_DEFAULT, WPD_RESOURCE_THUMBNAIL,
        },
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NOT_FOUND, FILETIME, GENERIC_READ, PROPERTYKEY, SYSTEMTIME},
        Storage::FileSystem::SECURITY_IMPERSONATION,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IStream, STGM_READ},
            Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime},
            Variant::{VT_DATE, VariantTimeToSystemTime},
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

/// Windows' own name for the top of every device.
const TOP: &str = "DEVICE";
const SMALL_ENOUGH: usize = 4 << 20;

fn failed(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0)
}

/// Words that Windows made for us, which are ours to give back.
fn taken(words: PWSTR) -> String {
    if words.is_null() {
        return String::new();
    }
    // SAFETY: Windows gave a text that ends in a zero, and it is given back once.
    unsafe {
        let said = String::from_utf16_lossy(words.as_wide());
        CoTaskMemFree(Some(words.as_ptr().cast()));
        said
    }
}

/// Kept open while its files are looked at. This sort of `IPortableDevice` may be
/// used from any thread.
pub(super) struct Portable {
    device: IPortableDevice,
    content: IPortableDeviceContent,
    properties: IPortableDeviceProperties,
    keys: IPortableDeviceKeyCollection,
}

// SAFETY: `PortableDeviceFTM` and what it hands out carry the free-threaded
// marshaler, and every method below joins its thread to COM first.
unsafe impl Send for Portable {}
// SAFETY: as above.
unsafe impl Sync for Portable {}

impl Portable {
    pub(super) fn open(id: &str) -> io::Result<Self> {
        let _com = Com::new();
        // SAFETY: each object is used as Windows describes, and the texts outlive the calls.
        let open = || unsafe {
            let about: IPortableDeviceValues = CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)?;
            about.SetStringValue(&WPD_CLIENT_NAME, &HSTRING::from("Companion Desktop"))?;
            about.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 1)?;
            about.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 0)?;
            about.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0)?;
            about.SetUnsignedIntegerValue(&WPD_CLIENT_SECURITY_QUALITY_OF_SERVICE, SECURITY_IMPERSONATION.0)?;
            // Windows itself then refuses anything that would change the device.
            about.SetUnsignedIntegerValue(&WPD_CLIENT_DESIRED_ACCESS, GENERIC_READ.0)?;
            let device: IPortableDevice = CoCreateInstance(&PortableDeviceFTM, None, CLSCTX_INPROC_SERVER)?;
            device.Open(&HSTRING::from(id), &about)?;
            let content = device.Content()?;
            let properties = content.Properties()?;
            let keys: IPortableDeviceKeyCollection = CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)?;
            for key in [WPD_OBJECT_NAME, WPD_OBJECT_ORIGINAL_FILE_NAME, WPD_OBJECT_CONTENT_TYPE, WPD_OBJECT_SIZE, WPD_OBJECT_DATE_MODIFIED, WPD_OBJECT_DATE_CREATED, WPD_OBJECT_ISHIDDEN, WPD_OBJECT_ISSYSTEM] {
                keys.Add(&key)?;
            }
            Ok(Self { device, content, properties, keys })
        };
        open().map_err(failed)
    }

    fn about(&self, id: PCWSTR) -> windows::core::Result<Told> {
        // SAFETY: the texts outlive the calls, and the ones made for us are given back.
        unsafe {
            let values = self.properties.GetValues(id, &self.keys)?;
            let words = |key: &PROPERTYKEY| values.GetStringValue(key).map(taken).ok().filter(|words| !words.is_empty());
            let yes = |key: &PROPERTYKEY| values.GetBoolValue(key).is_ok_and(|yes| yes.as_bool());
            let sort = values.GetGuidValue(&WPD_OBJECT_CONTENT_TYPE).unwrap_or_default();
            let store = sort == WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT;
            // A memory card has a name to show, and a file its real one with the ending.
            let name = if store { words(&WPD_OBJECT_NAME) } else { words(&WPD_OBJECT_ORIGINAL_FILE_NAME).or_else(|| words(&WPD_OBJECT_NAME)) };
            Ok(Told {
                id: String::from_utf16_lossy(id.as_wide()),
                name: name.unwrap_or_default(),
                folder: store || sort == WPD_CONTENT_TYPE_FOLDER,
                hidden: yes(&WPD_OBJECT_ISHIDDEN) || yes(&WPD_OBJECT_ISSYSTEM),
                size: values.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE).ok(),
                changed: when(&values, &WPD_OBJECT_DATE_MODIFIED).or_else(|| when(&values, &WPD_OBJECT_DATE_CREATED)),
            })
        }
    }

    fn stream(&self, id: &str, what: &PROPERTYKEY) -> windows::core::Result<Stream> {
        let (mut size, mut stream) = (0u32, None);
        // SAFETY: the text and both places outlive the call.
        unsafe { self.content.Transfer()?.GetStream(&HSTRING::from(id), what, STGM_READ.0, &mut size, &mut stream)? };
        let stream = stream.ok_or_else(windows::core::Error::empty)?;
        Ok(Stream { stream, best: (size as usize).clamp(1 << 12, 1 << 20), _com: Com::new() })
    }
}

impl Drop for Portable {
    fn drop(&mut self) {
        let _com = Com::new();
        // SAFETY: closed once, when nothing uses it any more.
        let _ = unsafe { self.device.Close() };
    }
}

/// The device's own clock, which says the time where it is and not the zone.
fn when(values: &IPortableDeviceValues, key: &PROPERTYKEY) -> Option<SystemTime> {
    /// From the first day Windows counts, in 1601, to 1970.
    const TO_1970: u64 = 11_644_473_600;
    // SAFETY: the kind is checked before the date is read, and every place outlives its call.
    unsafe {
        let value = values.GetValue(key).ok()?;
        let inner = &value.Anonymous.Anonymous;
        if inner.vt != VT_DATE {
            return None;
        }
        let (mut local, mut world, mut file) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        if VariantTimeToSystemTime(inner.Anonymous.date, &mut local) == 0 {
            return None;
        }
        TzSpecificLocalTimeToSystemTime(None, &local, &mut world).ok()?;
        SystemTimeToFileTime(&world, &mut file).ok()?;
        let ticks = u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime);
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs((ticks / 10_000_000).checked_sub(TO_1970)?))
    }
}

struct Stream {
    stream: IStream,
    /// How much the device likes to give at once.
    best: usize,
    _com: Com,
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut count = 0;
        let length = buffer.len().min(self.best);
        // SAFETY: Windows writes at most `length` bytes.
        unsafe { self.stream.Read(buffer.as_mut_ptr().cast(), length as u32, Some(&mut count)) }.ok().map_err(failed)?;
        Ok(count as usize)
    }
}

impl Store for Portable {
    fn inside(&self, folder: Option<&str>) -> io::Result<Vec<Told>> {
        let _com = Com::new();
        let mut found = Vec::new();
        // SAFETY: each number that Windows hands out is given back once, by `taken`.
        unsafe {
            let all = self.content.EnumObjects(0, &HSTRING::from(folder.unwrap_or(TOP)), None).map_err(failed)?;
            loop {
                let (mut ids, mut count) = ([PWSTR::null(); 64], 0);
                let answer = all.Next(&mut ids, &mut count);
                let here = ids.iter().take(count as usize).map(|id| {
                    let told = self.about(PCWSTR(id.0));
                    taken(*id);
                    told
                });
                // Every one is asked before any trouble is looked at, so none is lost.
                let here: Vec<_> = here.collect();
                answer.ok().map_err(failed)?;
                for told in here {
                    match told {
                        Ok(told) => found.push(told),
                        // Deleted on the device a moment ago.
                        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() || error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {}
                        Err(error) => return Err(failed(error)),
                    }
                }
                if count == 0 || answer.0 != 0 {
                    break;
                }
            }
        }
        // At the top there are also things that hold no files, such as the camera's settings.
        if folder.is_none() {
            found.retain(|told| told.folder);
        }
        Ok(found)
    }

    fn read(&self, id: &str) -> io::Result<Box<dyn Read + '_>> {
        let _com = Com::new();
        self.stream(id, &WPD_RESOURCE_DEFAULT).map(|stream| Box::new(stream) as _).map_err(failed)
    }

    fn small_picture(&self, id: &str) -> io::Result<Vec<u8>> {
        let _com = Com::new();
        let mut bytes = Vec::new();
        self.stream(id, &WPD_RESOURCE_THUMBNAIL).map_err(failed)?.take(SMALL_ENOUGH as u64).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portable;
    use std::sync::Arc;
    use windows::{Devices::Enumeration::{DeviceClass, DeviceInformation}, core::Result};

    /// Reads a few things from whatever is plugged in, and changes nothing on it. A
    /// USB stick is reached the same way as a camera, so one is enough. Run with
    /// `cargo test -p companion_platform -- --ignored --nocapture plugged_in`
    #[test]
    #[ignore = "needs a camera, a phone or a USB stick"]
    fn reads_what_is_plugged_in() -> Result<()> {
        let _com = Com::new();
        let all = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::PortableStorageDevice)?.join()?;
        let mut files = 0;
        for (at, one) in all.into_iter().enumerate() {
            let (id, name) = (one.Id()?.to_string_lossy(), one.Name()?.to_string_lossy());
            println!("{at}: {name}, a camera: {}", portable::is_camera(&id, &name));
            let store = match Portable::open(&id) {
                Ok(store) => store,
                Err(why) => {
                    println!("   could not be opened: {why}");
                    continue;
                }
            };
            let top = portable::add(&id, Arc::new(store));
            let first = portable::first_folder(&top).unwrap();
            let inside = portable::list(&first).unwrap();
            println!("   {} things in the first folder", inside.len());
            let to = std::env::temp_dir().join(format!("companion-portable-{}-{at}", std::process::id()));
            for file in inside.iter().filter(|one| !one.folder && one.size.is_some_and(|size| size < 20_000_000)).take(5) {
                // This fails if the length is not what the device said.
                portable::fetch(&file.path, &to, |_| true).unwrap();
                let about = std::fs::metadata(&to).unwrap();
                println!("   read {} bytes, dated {:?}, small picture: {:?}", about.len(), file.changed, portable::small_picture(&file.path).map(|picture| picture.len()));
                assert_eq!(Some(about.len()), file.size);
                files += 1;
            }
            let _ = std::fs::remove_file(to);
        }
        assert!(files > 0, "nothing was plugged in, or it had no files in its first folder");
        Ok(())
    }
}

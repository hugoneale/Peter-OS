//! The internet, sound and brightness. Wi-Fi comes from Windows' own Wi-Fi
//! service, sound from the sound device in use, and brightness from the screen.

use super::registry;
use crate::{Lock, Network, Online, Result, Sighting, from_percent, lock_for, merged_networks, to_percent, wifi_profile, windows_name};
use std::{
    path::Path,
    process::{Child, Command},
    sync::{Mutex, Once},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::Display::{DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness},
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_BUFFER_OVERFLOW, HANDLE, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender},
        NetworkManagement::{
            IpHelper::{GAA_FLAG_INCLUDE_GATEWAYS, GetAdaptersAddresses, IF_TYPE_ETHERNET_CSMACD, IP_ADAPTER_ADDRESSES_LH},
            Ndis::IfOperStatusUp,
            WiFi::*,
        },
        Networking::{
            NetworkListManager::{INetworkListManager, NLM_ENUM_NETWORK_CONNECTED, NetworkListManager},
            WinSock::AF_UNSPEC,
        },
        System::{
            Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
            Power::{PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest},
            Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
            Variant::{VARIANT, VT_BSTR, VT_I4, VT_UI1, VariantClear},
            Wmi::{IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WbemLocator},
        },
        UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE},
    },
    core::{BOOL, BSTR, GUID, HSTRING, PCWSTR, PWSTR, w},
};

const NO_WIFI: &str = "This computer has no Wi-Fi of its own. It can use a cable instead.";
const HIDDEN: &str = "Windows will not let me see the Wi-Fi networks. In Windows Settings, open Privacy and security, then Location, and switch it on. Then try again.";

/// Windows' own services need this on each thread that asks them anything.
pub(super) struct Com(bool);

impl Com {
    pub(super) fn new() -> Self {
        static KEPT: Once = Once::new();
        // Kept for as long as Companion runs, because the search for wireless
        // devices goes on after the thread that started it has finished.
        // SAFETY: never given back, on purpose.
        KEPT.call_once(|| drop(unsafe { CoIncrementMTAUsage() }));
        // SAFETY: balanced by the call in `drop`, and only when this one succeeded.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: matches the successful start on this thread.
            unsafe { CoUninitialize() }
        }
    }
}

// ---- Wi-Fi ------------------------------------------------------------------

/// The first Wi-Fi part of the computer, and the line to Windows about it.
struct Wifi {
    handle: HANDLE,
    id: GUID,
}

impl Drop for Wifi {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once.
        unsafe { WlanCloseHandle(self.handle, None) };
    }
}

/// A network as it was heard, with what is needed to join it.
struct Heard {
    ssid: Vec<u8>,
    profile: String,
    sighting: Sighting,
}

fn words(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide.split(|c| *c == 0).next().unwrap_or_default())
}

fn network_name(ssid: &[u8]) -> String {
    String::from_utf8_lossy(ssid).trim_matches(['\0', ' ']).to_owned()
}

impl Wifi {
    fn open() -> Option<Self> {
        let (mut version, mut handle) = (0, HANDLE::default());
        // SAFETY: both answers are written to values that outlive the call.
        if unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) } != 0 {
            return None;
        }
        let mut wifi = Self { handle, id: GUID::default() };
        let mut list = std::ptr::null_mut();
        // SAFETY: Windows makes the list, we read as many entries as it counts, and free it once.
        unsafe {
            if WlanEnumInterfaces(handle, None, &mut list) != 0 {
                return None;
            }
            let found = (*list).dwNumberOfItems > 0;
            if found {
                wifi.id = (*list).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(list.cast());
            found.then_some(wifi)
        }
    }

    /// One fact about it. `T` must be what Windows documents for that question.
    fn ask<T: Copy>(&self, what: WLAN_INTF_OPCODE) -> std::result::Result<T, u32> {
        let (mut size, mut data) = (0, std::ptr::null_mut());
        // SAFETY: Windows makes the answer, which is copied only if long enough, then freed.
        unsafe {
            let error = WlanQueryInterface(self.handle, &self.id, what, None, &mut size, &mut data, None);
            if error != 0 {
                return Err(error);
            }
            let answer = (size as usize >= size_of::<T>()).then(|| std::ptr::read_unaligned(data.cast::<T>()));
            WlanFreeMemory(data);
            answer.ok_or(u32::MAX)
        }
    }

    fn state(&self) -> WLAN_INTERFACE_STATE {
        self.ask(wlan_intf_opcode_interface_state).unwrap_or(wlan_interface_state_not_ready)
    }

    /// The name of the one it is joined to.
    fn here(&self) -> Option<Vec<u8>> {
        if self.state() != wlan_interface_state_connected {
            return None;
        }
        let about: WLAN_CONNECTION_ATTRIBUTES = self.ask(wlan_intf_opcode_current_connection).ok()?;
        let ssid = about.wlanAssociationAttributes.dot11Ssid;
        Some(ssid.ucSSID[..(ssid.uSSIDLength as usize).min(32)].to_vec())
    }

    fn radio(&self) -> Vec<WLAN_PHY_RADIO_STATE> {
        let about: Option<WLAN_RADIO_STATE> = self.ask(wlan_intf_opcode_radio_state).ok();
        about.map_or_else(Vec::new, |about| about.PhyRadioState.into_iter().take(about.dwNumberOfPhys as usize).collect())
    }

    fn heard(&self) -> std::result::Result<Vec<Heard>, u32> {
        let mut list = std::ptr::null_mut();
        // SAFETY: Windows makes the list, we read as many entries as it counts, and free it once.
        unsafe {
            let error = WlanGetAvailableNetworkList(self.handle, &self.id, 0, None, &mut list);
            if error != 0 {
                return Err(error);
            }
            let all = std::slice::from_raw_parts((&raw const (*list).Network).cast::<WLAN_AVAILABLE_NETWORK>(), (*list).dwNumberOfItems as usize);
            let found = all.iter().map(|one| {
                let ssid = one.dot11Ssid.ucSSID[..(one.dot11Ssid.uSSIDLength as usize).min(32)].to_vec();
                let sighting = Sighting {
                    name: network_name(&ssid),
                    strength: one.wlanSignalQuality.min(100) as u8,
                    lock: one.dot11DefaultAuthAlgorithm.0,
                    secured: one.bSecurityEnabled.as_bool(),
                    known: one.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
                    here: one.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                };
                Heard { ssid, profile: words(&one.strProfileName), sighting }
            });
            let found = found.collect();
            WlanFreeMemory(list.cast());
            Ok(found)
        }
    }

    /// What was written down about a network before, and whether it was for this person only.
    fn profile(&self, name: &str) -> Option<(String, u32)> {
        let (mut xml, mut flags) = (PWSTR::null(), 0);
        // SAFETY: Windows makes the text, which is copied and then freed.
        unsafe {
            if WlanGetProfile(self.handle, &self.id, &HSTRING::from(name), None, &mut xml, Some(&mut flags), None) != 0 {
                return None;
            }
            let text = xml.to_string().ok();
            WlanFreeMemory(xml.0.cast());
            text.map(|text| (text, flags & WLAN_PROFILE_USER))
        }
    }

    fn set_profile(&self, xml: &str, flags: u32) -> bool {
        let set = |flags: u32| {
            let mut reason = 0;
            // SAFETY: the text outlives the call.
            unsafe { WlanSetProfile(self.handle, &self.id, flags, &HSTRING::from(xml), PCWSTR::null(), true, None, &mut reason) }
        };
        match set(flags) {
            // Not allowed to keep it for everybody, so it is kept for this person.
            error if error == ERROR_ACCESS_DENIED.0 && flags == 0 => set(WLAN_PROFILE_USER) == 0,
            error => error == 0,
        }
    }

    fn delete_profile(&self, name: &str) -> bool {
        // SAFETY: the name outlives the call.
        unsafe { WlanDeleteProfile(self.handle, &self.id, &HSTRING::from(name), None) == 0 }
    }

    fn connect(&self, profile: &str) -> bool {
        let profile = HSTRING::from(profile);
        let how = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(profile.as_ptr()), dot11BssType: dot11_BSS_type_infrastructure, ..Default::default() };
        // SAFETY: the structure and the name it points to outlive the call.
        unsafe { WlanConnect(self.handle, &self.id, &how, None) == 0 }
    }
}

// ---- Cable and internet -----------------------------------------------------

/// A wired connection that leads somewhere. The pretend adapters that some
/// programs add have no way out, so they are not counted.
fn cable() -> bool {
    let mut size = 16_384u32;
    for _ in 0..3 {
        // Whole numbers of eight bytes, so that the structures are lined up.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: Windows writes at most `size` bytes, and the links it writes stay inside them.
        unsafe {
            match GetAdaptersAddresses(AF_UNSPEC.0.into(), GAA_FLAG_INCLUDE_GATEWAYS, None, Some(first), &mut size) {
                0 => {
                    let mut next = first.as_ref();
                    while let Some(adapter) = next {
                        if adapter.IfType == IF_TYPE_ETHERNET_CSMACD && adapter.OperStatus == IfOperStatusUp && !adapter.FirstGatewayAddress.is_null() {
                            return true;
                        }
                        next = adapter.Next.as_ref();
                    }
                    return false;
                }
                error if error == ERROR_BUFFER_OVERFLOW.0 => {}
                _ => return false,
            }
        }
    }
    false
}

/// Windows' own list of networks, which also knows whether the internet answers.
fn network_list() -> Option<INetworkListManager> {
    // SAFETY: an ordinary system service, used on this thread only.
    unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok() }
}

/// The name Windows gives the network on the Wi-Fi, which it tells even when
/// Location is off.
fn listed_name(list: &INetworkListManager, id: GUID) -> Option<String> {
    // SAFETY: each object is used on this thread and released by dropping it.
    unsafe {
        let all = list.GetNetworks(NLM_ENUM_NETWORK_CONNECTED).ok()?;
        loop {
            let mut one = [None];
            all.Next(&mut one, None).ok()?;
            let network = one[0].take()?;
            let joined = network.GetNetworkConnections().ok()?;
            loop {
                let mut connection = [None];
                if joined.Next(&mut connection, None).is_err() {
                    break;
                }
                let Some(connection) = connection[0].take() else { break };
                if connection.GetAdapterId() == Ok(id) {
                    return network.GetName().ok().map(|name| String::from_utf16_lossy(&name));
                }
            }
        }
    }
}

pub fn online() -> Online {
    let _com = Com::new();
    let list = network_list();
    let wifi = Wifi::open();
    let here = wifi.as_ref().filter(|wifi| wifi.state() == wlan_interface_state_connected).map(|wifi| {
        let name = wifi.here().map(|ssid| network_name(&ssid)).or_else(|| listed_name(list.as_ref()?, wifi.id));
        name.filter(|name| !name.is_empty()).unwrap_or_else(|| "Wi-Fi".into())
    });
    let cable = cable();
    // SAFETY: asks one question of the object made above.
    let answers = list.and_then(|list| unsafe { list.IsConnectedToInternet() }.ok());
    let works = answers.map_or(cable || here.is_some(), |answers| answers.as_bool());
    let wifi_on = wifi.as_ref().is_some_and(|wifi| wifi.radio().iter().any(|phy| phy.dot11SoftwareRadioState == dot11_radio_state_on && phy.dot11HardwareRadioState != dot11_radio_state_off));
    Online { cable, wifi: here, works, has_wifi: wifi.is_some(), wifi_on }
}

pub fn switch_wifi(on: bool) -> Result<()> {
    let failed = || "I could not switch the Wi-Fi. Look for a switch or an aeroplane button on the computer.".to_owned();
    let wifi = Wifi::open().ok_or(NO_WIFI)?;
    let radio = wifi.radio();
    // A switch on the computer itself cannot be changed from here.
    if radio.is_empty() || on && radio.iter().all(|phy| phy.dot11HardwareRadioState == dot11_radio_state_off) {
        return Err(failed());
    }
    for phy in radio {
        let wanted = WLAN_PHY_RADIO_STATE { dot11SoftwareRadioState: if on { dot11_radio_state_on } else { dot11_radio_state_off }, ..phy };
        // SAFETY: the structure is the size given, and outlives the call.
        let error = unsafe { WlanSetInterface(wifi.handle, &wifi.id, wlan_intf_opcode_radio_state, size_of_val(&wanted) as u32, (&raw const wanted).cast(), None) };
        if error != 0 {
            return Err(failed());
        }
    }
    Ok(())
}

fn not_seen(error: u32) -> String {
    if error == ERROR_ACCESS_DENIED.0 { HIDDEN.into() } else { "I could not look for Wi-Fi networks. Check that the Wi-Fi is switched on.".into() }
}

/// What is close by, strongest first. Looking again takes a few seconds, so call
/// it from another thread.
pub fn networks(look: bool) -> Result<Vec<Network>> {
    let wifi = Wifi::open().ok_or(NO_WIFI)?;
    if look {
        // SAFETY: asks for a fresh look, with nothing else passed.
        let error = unsafe { WlanScan(wifi.handle, &wifi.id, None, None, None) };
        if error == ERROR_ACCESS_DENIED.0 {
            return Err(HIDDEN.into());
        }
        // It refuses when it is busy or switched off, and then there is nothing to wait for.
        if error == 0 {
            std::thread::sleep(Duration::from_secs(4));
        }
    }
    let heard = wifi.heard().map_err(not_seen)?;
    Ok(merged_networks(heard.into_iter().map(|one| one.sighting).collect()))
}

/// Joins a network and waits until it works. Call it from another thread.
pub fn join_network(network: &Network, password: &str) -> Result<()> {
    let wifi = Wifi::open().ok_or(NO_WIFI)?;
    let failed = || format!("I could not join “{}”. Please try again, a little closer to the box if you can.", network.name);
    let wrong = || "That password did not work. It is usually on a sticker on the box, and capital letters matter.".to_owned();
    let refused = || if network.needs_password { wrong() } else { failed() };
    let heard: Vec<Heard> = wifi.heard().map_err(not_seen)?.into_iter().filter(|one| one.sighting.name == network.name).collect();
    let ssid = heard.iter().max_by_key(|one| one.sighting.strength).ok_or_else(failed)?.ssid.clone();
    let known = heard.iter().find(|one| !one.profile.is_empty()).map(|one| one.profile.clone());
    let profile = known.clone().unwrap_or_else(|| network.name.clone());
    // What to put back, or take away, if the new password does not work.
    let mut undo: Option<Option<(String, u32)>> = None;
    if known.is_none() || !password.is_empty() {
        if network.needs_password && password.is_empty() {
            return Err("This one needs its password.".into());
        }
        let lock: Lock = lock_for(&heard.iter().map(|one| (one.sighting.lock, one.sighting.secured)).collect::<Vec<_>>());
        let old = wifi.profile(&profile);
        if !wifi.set_profile(&wifi_profile(&profile, &ssid, lock, password), old.as_ref().map_or(0, |old| old.1)) {
            return Err(refused());
        }
        undo = Some(old);
    }
    // Already on it, with a new password: let go first, or it looks joined at once.
    if wifi.here().as_ref() == Some(&ssid) {
        if password.is_empty() {
            return Ok(());
        }
        // SAFETY: only the handle and the adapter's number are passed.
        unsafe { WlanDisconnect(wifi.handle, &wifi.id, None) };
    }
    if wifi.connect(&profile) {
        let start = Instant::now();
        let mut idle = Instant::now();
        while start.elapsed() < Duration::from_secs(40) {
            std::thread::sleep(Duration::from_millis(300));
            if wifi.here().as_ref() == Some(&ssid) {
                return Ok(());
            }
            // It tries more than once, so only a long rest means it has given up.
            if wifi.state() != wlan_interface_state_disconnected {
                idle = Instant::now();
            } else if idle.elapsed() > Duration::from_secs(8) {
                break;
            }
        }
    }
    // A new password that did not work must not be tried again every day.
    match undo {
        Some(Some((old, flags))) => {
            wifi.set_profile(&old, flags);
        }
        Some(None) => {
            wifi.delete_profile(&profile);
        }
        None => {}
    }
    Err(refused())
}

pub fn forget_network(name: &str) -> Result<()> {
    let wifi = Wifi::open().ok_or(NO_WIFI)?;
    // What was written down usually has the same name, but not always.
    let profile = wifi.heard().ok().and_then(|heard| heard.into_iter().find(|one| one.sighting.name == name && !one.profile.is_empty()));
    let profile = profile.map_or_else(|| name.to_owned(), |one| one.profile);
    if wifi.profile(&profile).is_none() {
        return Err("I did not know that network.".into());
    }
    if wifi.delete_profile(&profile) { Ok(()) } else { Err("I could not forget that network.".into()) }
}

// ---- Sound ------------------------------------------------------------------

/// The speakers or headphones that Windows is using now.
fn speakers() -> Option<IAudioEndpointVolume> {
    // SAFETY: ordinary system objects, used on this thread only.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}

/// How loud it is, from 0 to 100, and whether the sound is off.
pub fn volume() -> Option<(u8, bool)> {
    let _com = Com::new();
    let speakers = speakers()?;
    // SAFETY: both only read from the object made above.
    let (level, off) = unsafe { (speakers.GetMasterVolumeLevelScalar().ok()?, speakers.GetMute().ok()?) };
    Some(((level * 100.0).round().clamp(0.0, 100.0) as u8, off.as_bool()))
}

pub fn set_volume(percent: u8, off: bool) -> Result<()> {
    let _com = Com::new();
    // SAFETY: changes the object made just before, with no event context.
    let set = speakers().and_then(|speakers| unsafe {
        speakers.SetMasterVolumeLevelScalar(f32::from(percent.min(100)) / 100.0, std::ptr::null()).ok()?;
        speakers.SetMute(off, std::ptr::null()).ok()
    });
    set.ok_or_else(|| "I could not change the sound. Check that speakers or headphones are connected.".into())
}

// ---- Brightness -------------------------------------------------------------

/// How the screen's brightness is reached.
#[derive(Clone, Copy, PartialEq)]
enum Screen {
    /// The screen that is part of a laptop.
    BuiltIn,
    /// A screen on a lead that listens to the computer.
    Monitor,
    Neither,
}

/// Finding out is slow, so it is remembered.
static SCREEN: Mutex<Option<(Screen, Instant)>> = Mutex::new(None);

/// The part of Windows that knows about built-in screens.
fn wmi() -> Option<IWbemServices> {
    // SAFETY: ordinary system objects, used on this thread only.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let none = BSTR::new();
        let services = locator.ConnectServer(&BSTR::from("root\\WMI"), &none, &none, &none, 0, &none, None).ok()?;
        // 10 and 0 are "the usual Windows sign-in".
        CoSetProxyBlanket(&services, 10, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        Some(services)
    }
}

fn first_of(services: &IWbemServices, class: &str) -> Option<IWbemClassObject> {
    let query = BSTR::from(format!("SELECT * FROM {class} WHERE Active=TRUE"));
    // SAFETY: the strings outlive the call, and at most one object is asked for.
    unsafe {
        let all = services.ExecQuery(&BSTR::from("WQL"), &query, WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).ok()?;
        let (mut one, mut count) = ([None], 0);
        // 5 seconds is far longer than it needs.
        all.Next(5000, &mut one, &mut count).ok().ok()?;
        one[0].take()
    }
}

fn number(kind: windows::Win32::System::Variant::VARENUM, value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: a new, empty value is given its kind and then the matching field.
    unsafe {
        let inside = &mut *variant.Anonymous.Anonymous;
        inside.vt = kind;
        if kind == VT_UI1 {
            inside.Anonymous.bVal = value as u8;
        } else {
            inside.Anonymous.lVal = value;
        }
    }
    variant
}

fn built_in() -> Option<u8> {
    let object = first_of(&wmi()?, "WmiMonitorBrightness")?;
    let mut value = VARIANT::default();
    // SAFETY: the value is only read as a byte when Windows says it is one.
    unsafe {
        object.Get(w!("CurrentBrightness"), 0, &mut value, None, None).ok()?;
        (value.Anonymous.Anonymous.vt == VT_UI1).then(|| value.Anonymous.Anonymous.Anonymous.bVal.min(100))
    }
}

fn set_built_in(percent: u8) -> Option<()> {
    let services = wmi()?;
    let object = first_of(&services, "WmiMonitorBrightnessMethods")?;
    let class = BSTR::from("WmiMonitorBrightnessMethods");
    let method = w!("WmiSetBrightness");
    let mut path = VARIANT::default();
    // SAFETY: every value matches the kind the method declares, and the text is cleared once.
    unsafe {
        object.Get(w!("__PATH"), 0, &mut path, None, None).ok()?;
        if path.Anonymous.Anonymous.vt != VT_BSTR {
            return None;
        }
        let done = (|| {
            let (mut about, mut wanted) = (None, None);
            services.GetObject(&class, WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut about), None).ok()?;
            about?.GetMethod(method, 0, &mut wanted, std::ptr::null_mut()).ok()?;
            let with = wanted?.SpawnInstance(0).ok()?;
            with.Put(w!("Timeout"), 0, &number(VT_I4, 0), 0).ok()?;
            with.Put(w!("Brightness"), 0, &number(VT_UI1, percent.into()), 0).ok()?;
            let at: &BSTR = &path.Anonymous.Anonymous.Anonymous.bstrVal;
            services.ExecMethod(at, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &with, None, None).ok()
        })();
        let _ = VariantClear(&mut path);
        done
    }
}

/// Every screen on a lead, for as long as `work` runs.
fn monitors<T>(work: impl FnOnce(&[PHYSICAL_MONITOR]) -> T) -> T {
    unsafe extern "system" fn note(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which outlives the whole listing.
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
        true.into()
    }
    let mut screens: Vec<HMONITOR> = Vec::new();
    let mut all: Vec<PHYSICAL_MONITOR> = Vec::new();
    // SAFETY: Windows fills as many entries as it first counted.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(note), LPARAM((&raw mut screens) as isize));
        for screen in screens {
            let mut count = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(screen, &mut count).is_ok() {
                let mut these = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(screen, &mut these).is_ok() {
                    all.extend(these);
                }
            }
        }
    }
    let done = work(&all);
    // SAFETY: each was opened above and is closed once.
    let _ = unsafe { DestroyPhysicalMonitors(&all) };
    done
}

/// The screen's lowest, present and highest brightness, by its own counting.
fn levels(monitor: &PHYSICAL_MONITOR) -> Option<(u32, u32, u32)> {
    let (mut least, mut now, mut most) = (0, 0, 0);
    let handle = monitor.hPhysicalMonitor;
    // SAFETY: the handle is open, and the numbers outlive the call.
    let said = unsafe { GetMonitorBrightness(handle, &mut least, &mut now, &mut most) };
    (said != 0 && most > least).then_some((least, now, most))
}

fn monitor() -> Option<u8> {
    monitors(|all| all.iter().find_map(levels).map(|(least, now, most)| to_percent(least, now, most)))
}

fn set_monitors(percent: u8) -> Option<()> {
    monitors(|all| {
        let mut done = None;
        for monitor in all {
            let Some((least, _, most)) = levels(monitor) else { continue };
            // SAFETY: the handle is open.
            if unsafe { SetMonitorBrightness(monitor.hPhysicalMonitor, from_percent(least, percent, most)) } != 0 {
                done = Some(());
            }
        }
        done
    })
}

/// How bright the screen is, and which way it was found.
fn screen() -> (Screen, Option<u8>) {
    let _com = Com::new();
    let Ok(mut kept) = SCREEN.lock() else { return (Screen::Neither, None) };
    let had = matches!(*kept, Some((Screen::BuiltIn | Screen::Monitor, _)));
    let remembered = match *kept {
        Some((Screen::BuiltIn, _)) => built_in().map(|now| (Screen::BuiltIn, now)),
        Some((Screen::Monitor, _)) => monitor().map(|now| (Screen::Monitor, now)),
        // Another screen may have been plugged in since.
        Some((Screen::Neither, when)) if when.elapsed() < Duration::from_secs(600) => return (Screen::Neither, None),
        _ => None,
    };
    let found = remembered.or_else(|| built_in().map(|now| (Screen::BuiltIn, now))).or_else(|| monitor().map(|now| (Screen::Monitor, now)));
    let kind = found.map_or(Screen::Neither, |(kind, _)| kind);
    // A screen that answered before may only be busy, so it is asked again next time.
    *kept = (found.is_some() || !had).then(|| (kind, Instant::now()));
    (kind, found.map(|(_, now)| now))
}

/// How bright the screen is, from 0 to 100. Only for screens that can say.
pub fn brightness() -> Option<u8> {
    screen().1
}

pub fn set_brightness(percent: u8) -> Result<()> {
    let _com = Com::new();
    // Never so dark that nobody could find the way back.
    let percent = percent.clamp(10, 100);
    let kind = SCREEN.lock().ok().and_then(|kept| *kept).map_or_else(|| screen().0, |kept| kept.0);
    let done = match kind {
        Screen::BuiltIn => set_built_in(percent),
        Screen::Monitor => set_monitors(percent),
        Screen::Neither => None,
    };
    done.ok_or_else(|| "I could not change how bright the screen is. There may be buttons for it on the screen itself.".into())
}

/// Edge is part of Windows, so it is always there for a website that does not
/// work inside Companion.
pub fn other_browser() -> Option<&'static str> {
    Some("Edge")
}

pub fn open_in_other_browser(address: &str) -> Result<()> {
    super::open_web(address)
}

pub fn can_call() -> bool {
    true
}

/// A video call or a show that is open. It ends when this is dropped.
pub struct Call(Child);

impl Call {
    pub fn is_open(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }

    /// For asking what is playing in it, from another thread.
    pub fn id(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // Asked first, so that the others see that it has ended.
        let (id, mut last) = (self.0.id(), None);
        // SAFETY: the windows are only looked at and sent a message.
        unsafe {
            while let Ok(window) = FindWindowExW(None, last, w!("CompanionWhole"), PCWSTR::null()) {
                let mut owner = 0;
                GetWindowThreadProcessId(window, Some(&mut owner));
                if owner == id {
                    let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                last = Some(window);
            }
        }
        for _ in 0..30 {
            if !self.is_open() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Opens a call on the whole screen, with the camera and microphone allowed. The
/// settings folder is only ever used for calls, so nothing else gets that.
pub fn open_call(address: &str, folder: &Path) -> Result<Call> {
    whole_screen(address, folder, true)
}

/// Opens television, films or music on the whole screen, without the camera or
/// microphone. It has its own settings folder, so that people stay signed in.
pub fn open_show(address: &str, folder: &Path) -> Result<Call> {
    whole_screen(address, folder, false)
}

/// Companion starts itself again for this, as a program that only shows one page.
fn whole_screen(address: &str, folder: &Path, camera: bool) -> Result<Call> {
    let failed = || "I could not open that.".to_owned();
    if !super::is_safe_address(address) {
        return Err(failed());
    }
    std::fs::create_dir_all(folder).map_err(|_| failed())?;
    let program = std::env::current_exe().map_err(|_| failed())?;
    Command::new(program).args(["--part", "whole", address]).arg(folder).args(camera.then_some("camera")).spawn().map(Call).map_err(|_| failed())
}

/// Such as "Windows 11 Home 26H2".
pub fn about_computer() -> String {
    let about = |name: &str| registry::machine_text("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", name).unwrap_or_default();
    windows_name(&about("ProductName"), &about("CurrentBuildNumber"), &about("DisplayVersion"))
}

/// The screen stays on until this is called again with `false`. Windows forgets
/// the wish by itself if Companion is no longer there.
pub fn keep_awake(on: bool) {
    static ASKED: Mutex<Option<isize>> = Mutex::new(None);
    let Ok(mut asked) = ASKED.lock() else { return };
    match (on, asked.take()) {
        (true, None) => {
            let mut why: Vec<u16> = "A film is playing".encode_utf16().chain([0]).collect();
            let context = REASON_CONTEXT { Version: 0, Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING, Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_mut_ptr()) } };
            // SAFETY: Windows copies the reason before returning, and the handle is kept until closed.
            unsafe {
                if let Ok(request) = PowerCreateRequest(&context) {
                    let _ = PowerSetRequest(request, PowerRequestDisplayRequired);
                    let _ = PowerSetRequest(request, PowerRequestSystemRequired);
                    *asked = Some(request.0 as isize);
                }
            }
        }
        (false, Some(request)) => {
            // SAFETY: the handle made above, closed once, which ends the wish.
            let _ = unsafe { CloseHandle(HANDLE(request as *mut _)) };
        }
        (_, same) => *asked = same,
    }
}

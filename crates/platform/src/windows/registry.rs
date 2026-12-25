//! The few registry values we own, all under the current user, so no
//! administrator rights are needed and other accounts are never affected.

use crate::Result;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD,
            RRF_RT_REG_SZ, RegCloseKey, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegOpenKeyExW,
            RegSetKeyValueW,
        },
    },
    core::HSTRING,
};

pub fn text(key: &str, name: &str) -> Option<String> {
    read_text(HKEY_CURRENT_USER, key, name)
}

/// Something about the whole computer, which is only ever read.
pub fn machine_text(key: &str, name: &str) -> Option<String> {
    read_text(HKEY_LOCAL_MACHINE, key, name)
}

fn read_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: Windows writes at most `size` bytes and always terminates the text.
    let result = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let end = buffer.iter().position(|c| *c == 0)?;
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..end]))
}

pub fn number(key: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: Windows writes at most the four bytes of `value`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    (result == ERROR_SUCCESS).then_some(value)
}

pub fn set_text(key: &str, name: &str, value: &str) -> Result<()> {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    set(key, name, REG_SZ.0, wide.as_ptr().cast(), size_of_val(&wide[..]) as u32)
}

pub fn set_number(key: &str, name: &str, value: u32) -> Result<()> {
    set(key, name, REG_DWORD.0, (&raw const value).cast(), 4)
}

fn set(key: &str, name: &str, kind: u32, data: *const core::ffi::c_void, size: u32) -> Result<()> {
    // SAFETY: `data` points at `size` readable bytes owned by the caller.
    let result = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), kind, Some(data), size)
    };
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err("Windows would not let me save that setting.".into())
    }
}

pub fn remove(key: &str, name: &str) -> Result<()> {
    // SAFETY: both strings outlive the call.
    let result =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    if result == ERROR_SUCCESS || result == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err("Windows would not let me change that setting.".into())
    }
}

pub fn remove_key(key: &str) {
    // SAFETY: only ever called with our own uninstall key.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
    }
}

pub fn exists_anywhere(key: &str) -> bool {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| {
        let mut opened = HKEY::default();
        // SAFETY: the key is closed again as soon as it has opened.
        unsafe {
            let ok = RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &mut opened) == ERROR_SUCCESS;
            if ok {
                let _ = RegCloseKey(opened);
            }
            ok
        }
    })
}

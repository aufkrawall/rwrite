//! Values in the registry.

#![expect(unsafe_code, reason = "the registry has no safe interface")]

use std::io;

use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY, REG_DWORD, REG_SZ,
            REG_VALUE_TYPE, RRF_RT_ANY, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
            RegSetKeyValueW,
        },
    },
    core::{HSTRING, PCWSTR},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    User,
    Machine,
}

impl Root {
    fn key(self) -> HKEY {
        match self {
            Self::User => HKEY_CURRENT_USER,
            Self::Machine => HKEY_LOCAL_MACHINE,
        }
    }
}

fn check(error: WIN32_ERROR) -> io::Result<()> {
    if error.is_ok() {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error.0 as i32))
    }
}

pub fn bytes(root: Root, key: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 0;
    let read = |data: Option<*mut u8>, size: &mut u32| {
        // SAFETY: the strings live until the call returns. `size` tells how large the buffer is;
        // without a buffer, it receives the size.
        unsafe {
            RegGetValueW(
                root.key(),
                &key,
                &name,
                RRF_RT_ANY,
                None,
                data.map(|data| data.cast()),
                Some(size),
            )
        }
    };
    if read(None, &mut size).is_err() {
        return None;
    }
    let mut data = vec![0; size as usize];
    if read(Some(data.as_mut_ptr()), &mut size).is_err() {
        return None;
    }
    data.truncate(size as usize);
    Some(data)
}

pub fn number(root: Root, key: &str, name: &str) -> Option<u32> {
    let data = bytes(root, key, name)?;
    Some(u32::from_le_bytes(data.try_into().ok()?))
}

pub fn string(root: Root, key: &str, name: &str) -> Option<String> {
    let data = bytes(root, key, name)?;
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16(&units).ok()
}

fn set(root: Root, key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> io::Result<()> {
    let name = HSTRING::from(name);
    // An empty name stands for the standard value of the key.
    let name = if name.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(name.as_ptr())
    };
    // SAFETY: the strings and the data live until the call returns, and the length is right.
    check(unsafe {
        RegSetKeyValueW(
            root.key(),
            &HSTRING::from(key),
            name,
            kind.0,
            Some(data.as_ptr().cast()),
            data.len() as u32,
        )
    })
}

pub fn set_string(root: Root, key: &str, name: &str, value: &str) -> io::Result<()> {
    let data: Vec<u8> = value
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    set(root, key, name, REG_SZ, &data)
}

pub fn set_number(root: Root, key: &str, name: &str, value: u32) -> io::Result<()> {
    set(root, key, name, REG_DWORD, &value.to_le_bytes())
}

pub fn set_empty(root: Root, key: &str, name: &str) -> io::Result<()> {
    set(root, key, name, REG_BINARY, &[])
}

fn unless_missing(error: WIN32_ERROR) -> io::Result<()> {
    if error == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        check(error)
    }
}

pub fn remove_value(root: Root, key: &str, name: &str) -> io::Result<()> {
    // SAFETY: the strings live until the call returns.
    unless_missing(unsafe {
        RegDeleteKeyValueW(root.key(), &HSTRING::from(key), &HSTRING::from(name))
    })
}

/// Removes a key with everything in it.
pub fn remove_key(root: Root, key: &str) -> io::Result<()> {
    // SAFETY: the string lives until the call returns.
    unless_missing(unsafe { RegDeleteTreeW(root.key(), &HSTRING::from(key)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back() {
        let key = format!("Software\\rWrite-test-{}", std::process::id());
        set_string(Root::User, &key, "text", "äöü €").expect("own key");
        set_number(Root::User, &key, "number", 0x0102_0304).expect("own key");
        set_string(Root::User, &key, "", "standard").expect("own key");
        assert_eq!(string(Root::User, &key, "text").as_deref(), Some("äöü €"));
        assert_eq!(string(Root::User, &key, "").as_deref(), Some("standard"));
        assert_eq!(number(Root::User, &key, "number"), Some(0x0102_0304));
        remove_value(Root::User, &key, "text").expect("own key");
        remove_value(Root::User, &key, "text").expect("a missing value is fine");
        assert_eq!(string(Root::User, &key, "text"), None);
        remove_key(Root::User, &key).expect("own key");
        remove_key(Root::User, &key).expect("a missing key is fine");
        assert_eq!(number(Root::User, &key, "number"), None);
    }
}

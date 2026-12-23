#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager and Settings keep the startup apps that the user turned off.
const APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

#[derive(Debug, Clone)]
pub struct WindowsLoginItem {
    exec: PathBuf,
}

fn command(exec: &Path) -> std::io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = exec.as_os_str().encode_wide().collect();
    if path.iter().any(|&c| c == 0 || c == u16::from(b'"')) {
        return Err(std::io::Error::other(
            "the login path has an invalid character",
        ));
    }
    Ok([
        vec![u16::from(b'"')],
        path,
        "\" --hidden\0".encode_utf16().collect(),
    ]
    .concat())
}

/// Hushpen's value in one of the current user's keys.
fn value(key: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut size = 0;
    let mut bytes = Vec::new();
    // The first pass asks for the size.
    for pass in 0..2 {
        let data = (pass == 1).then_some(bytes.as_mut_ptr() as *mut _);
        // SAFETY: the names are terminated, and `size` is the length of the buffer behind `data`.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                w!("Hushpen"),
                kind,
                None,
                data,
                Some(&mut size),
            )
        };
        read.ok().ok()?;
        bytes.resize(size as usize, 0u8);
    }
    Some(bytes)
}

/// Whether Windows starts `exec` at login. The entry may name another copy, such as a portable
/// folder that moved. An odd first byte in `approved` is an "off" from Task Manager or Settings.
fn starts(exec: &Path, run: &[u8], approved: Option<&[u8]>) -> bool {
    let units = run.as_chunks().0.iter();
    let run: Vec<u16> = units.map(|unit| u16::from_le_bytes(*unit)).collect();
    let same = command(exec).is_ok_and(|ours| {
        String::from_utf16_lossy(&ours).to_lowercase()
            == String::from_utf16_lossy(&run).to_lowercase()
    });
    let off = approved.is_some_and(|state| state.first().is_some_and(|byte| byte & 1 == 1));
    same && !off
}

impl WindowsLoginItem {
    pub fn current() -> std::io::Result<Self> {
        Ok(Self {
            exec: std::env::current_exe()?,
        })
    }

    pub fn is_enabled(&self) -> bool {
        value(RUN, RRF_RT_REG_SZ).is_some_and(|run| {
            starts(
                &self.exec,
                &run,
                value(APPROVED, RRF_RT_REG_BINARY).as_deref(),
            )
        })
    }

    pub fn set(&self, enabled: bool) -> std::io::Result<()> {
        let result = if enabled {
            // An "off" from Task Manager would keep winning over the new entry.
            // SAFETY: the operation deletes only Hushpen's named value in the current user's key.
            let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, w!("Hushpen")) };
            let value = command(&self.exec)?;
            // SAFETY: value is a terminated UTF-16 string and its byte length matches the buffer.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    w!("Hushpen"),
                    REG_SZ.0,
                    Some(value.as_ptr().cast()),
                    (value.len() * 2) as u32,
                )
            }
        } else {
            // SAFETY: the operation deletes only Hushpen's named value in the current user's key.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Hushpen")) }
        };
        if !enabled && result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        result.ok().map_err(std::io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_quotes_the_exe_and_starts_hidden() {
        let value = command(Path::new(r"C:\Program Files\Hushpen\hushpen.exe")).unwrap();
        assert_eq!(
            String::from_utf16(&value[..value.len() - 1]).unwrap(),
            "\"C:\\Program Files\\Hushpen\\hushpen.exe\" --hidden"
        );
        assert!(command(Path::new("bad\"path")).is_err());
    }

    #[test]
    fn login_is_on_only_for_this_copy_and_when_windows_allows_it() {
        let here = Path::new(r"C:\Tools\Hushpen\hushpen.exe");
        let entry = |path: &str| -> Vec<u8> {
            let units = command(Path::new(path)).unwrap();
            units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
        };
        let ours = entry(r"c:\tools\hushpen\Hushpen.exe");
        assert!(starts(here, &ours, None));
        assert!(starts(here, &ours, Some(&[2, 0, 0, 0])));
        assert!(!starts(here, &ours, Some(&[3, 0, 0, 0])));
        assert!(!starts(here, &entry(r"C:\Old\hushpen.exe"), None));
    }
}

//! Windows startup registration via HKCU\Software\Microsoft\Windows\CurrentVersion\Run.

use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ,
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "MacLink";

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Formats an executable path as a quoted Windows Run command line.
pub fn format_command_line(exe_path: &Path) -> Result<String, String> {
    let raw = exe_path
        .to_str()
        .ok_or_else(|| "Executable path contains invalid UTF-8".to_string())?;
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err("Executable path is empty".to_string());
    }
    Ok(format!("\"{trimmed}\""))
}

fn format_win32_error(op: &str, code: u32) -> String {
    format!("{op} failed with Win32 error code {code}")
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

pub fn is_enabled_for(value_name: &str) -> Result<bool, String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let name = to_wide_null(value_name);
    let mut hkey: HKEY = null_mut();

    let open_res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if open_res == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if open_res != ERROR_SUCCESS {
        return Err(format_win32_error("RegOpenKeyExW", open_res));
    }
    let _guard = RegKeyGuard(hkey);

    let mut value_type: u32 = 0;
    let mut data_len: u32 = 0;
    let query_res = unsafe {
        RegQueryValueExW(
            hkey,
            name.as_ptr(),
            null_mut(),
            &mut value_type,
            null_mut(),
            &mut data_len,
        )
    };
    if query_res == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if query_res != ERROR_SUCCESS {
        return Err(format_win32_error("RegQueryValueExW", query_res));
    }

    let is_string_type = value_type == REG_SZ || value_type == REG_EXPAND_SZ;
    // A non-empty UTF-16 string has at least 1 character + null terminator (4 bytes).
    Ok(is_string_type && data_len > 2)
}

pub fn set_enabled_for(value_name: &str, enabled: bool, exe_path: &Path) -> Result<bool, String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let name = to_wide_null(value_name);

    if enabled {
        let cmd = format_command_line(exe_path)?;
        let wide_cmd = to_wide_null(&cmd);
        let byte_len = u32::try_from(wide_cmd.len() * std::mem::size_of::<u16>())
            .map_err(|_| "Command line is too long for Windows registry".to_string())?;

        let mut hkey: HKEY = null_mut();
        let create_res = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey) };
        if create_res != ERROR_SUCCESS {
            return Err(format_win32_error("RegCreateKeyW", create_res));
        }
        let _guard = RegKeyGuard(hkey);

        let set_res = unsafe {
            RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                wide_cmd.as_ptr() as *const u8,
                byte_len,
            )
        };
        if set_res != ERROR_SUCCESS {
            return Err(format_win32_error("RegSetValueExW", set_res));
        }
        Ok(true)
    } else {
        let mut hkey: HKEY = null_mut();
        let open_res = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if open_res == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if open_res != ERROR_SUCCESS {
            return Err(format_win32_error("RegOpenKeyExW", open_res));
        }
        let _guard = RegKeyGuard(hkey);

        let del_res = unsafe { RegDeleteValueW(hkey, name.as_ptr()) };
        if del_res == ERROR_SUCCESS || del_res == ERROR_FILE_NOT_FOUND {
            Ok(false)
        } else {
            Err(format_win32_error("RegDeleteValueW", del_res))
        }
    }
}

pub fn is_enabled() -> Result<bool, String> {
    is_enabled_for(VALUE_NAME)
}

pub fn set_enabled(enabled: bool) -> Result<bool, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate current executable: {e}"))?;
    set_enabled_for(VALUE_NAME, enabled, &exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct CleanupGuard(String);
    impl Drop for CleanupGuard {
        fn drop(&mut self) {
            let _ = set_enabled_for(&self.0, false, Path::new("C:\\MacLink.exe"));
        }
    }

    #[test]
    fn format_command_line_quotes_paths_with_spaces() {
        let p = PathBuf::from(r"C:\Program Files\MacLink\MacLink.exe");
        let cmd = format_command_line(&p).expect("should format");
        assert_eq!(cmd, r#""C:\Program Files\MacLink\MacLink.exe""#);
    }

    #[test]
    fn format_command_line_normalizes_already_quoted_path() {
        let p = PathBuf::from(r#""D:\Apps\MacLink.exe""#);
        let cmd = format_command_line(&p).expect("should format");
        assert_eq!(cmd, r#""D:\Apps\MacLink.exe""#);
    }

    #[test]
    fn format_command_line_rejects_empty_path() {
        let p = PathBuf::from("   ");
        assert!(format_command_line(&p).is_err());
    }

    #[test]
    fn registry_toggle_on_and_off_isolated_value() {
        let test_name = format!("MacLink_UnitTest_{}", std::process::id());
        let _cleanup = CleanupGuard(test_name.clone());
        let fake_exe = PathBuf::from(r"C:\Program Files\MacLink\MacLink.exe");

        // Start clean
        assert_eq!(set_enabled_for(&test_name, false, &fake_exe).unwrap(), false);
        assert_eq!(is_enabled_for(&test_name).unwrap(), false);

        // Toggle on
        assert_eq!(set_enabled_for(&test_name, true, &fake_exe).unwrap(), true);
        assert_eq!(is_enabled_for(&test_name).unwrap(), true);

        // Toggle off
        assert_eq!(set_enabled_for(&test_name, false, &fake_exe).unwrap(), false);
        assert_eq!(is_enabled_for(&test_name).unwrap(), false);

        // Idempotent off
        assert_eq!(set_enabled_for(&test_name, false, &fake_exe).unwrap(), false);
    }
}

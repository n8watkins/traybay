//! Where the installer put the app: the `InstallLocation` of its
//! Installed-apps entry (per user, `HKCU\...\Uninstall\<product>`), which
//! both the Tauri bundle's setup and the native installer write, quoted.

use std::path::PathBuf;

/// The folder the installer recorded for `product`, if it is installed for
/// this user. Elsewhere than Windows there is none.
pub fn installed_location(product: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(
                format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{product}"),
                KEY_READ,
            )
            .ok()?;
        let value: String = key.get_value("InstallLocation").ok()?;
        unquote(&value).map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        let _ = product;
        None
    }
}

/// The value without the quotes the installers put around it; `None` when
/// nothing is left.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows has the entry"))]
fn unquote(value: &str) -> Option<&str> {
    let value = value.trim().trim_matches('"').trim();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_folder_loses_its_quotes() {
        assert_eq!(
            unquote("\"C:\\Users\\x\\AppData\\Local\\Traybay\""),
            Some("C:\\Users\\x\\AppData\\Local\\Traybay")
        );
        assert_eq!(unquote("C:\\Apps\\Traybay"), Some("C:\\Apps\\Traybay"));
        assert_eq!(unquote("\"\""), None);
        assert_eq!(unquote("  "), None);
    }
}

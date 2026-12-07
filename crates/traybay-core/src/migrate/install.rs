//! The parts of N8 Tray's install that the first start of `traybay.exe`
//! takes over (docs/NATIVE-SWITCH.md, "The install itself, on Windows"); the
//! installer has already written Traybay's folder, Installed-apps entry and
//! shortcut and removed N8 Tray's.

use tracing::{info, warn};
use traybay_platform::autostart::{self, Location, OtherEntry};

use super::{OLD_EXES, OLD_PRODUCT};

/// The sign-in entry: the value `N8 Tray` under `Run` is removed when it
/// starts our old exe (`n8tray.exe`, or the Tauri bundle's `n8 tray.exe`),
/// and logged; a value under that name that starts something else is not
/// ours, and is left alone and logged. The host then writes `Traybay` with
/// the new command, as the user's setting says.
pub fn sign_in() -> OtherEntry {
    sign_in_at(&Location::User)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The forms N8 Tray's copies wrote: the native shell's and the Tauri
    /// app's with `--autostart`, and an older Tauri app's (the one a real
    /// install still has) with the quoted path alone; all ours, all removed.
    /// Another program's value under the same name stays.
    #[test]
    fn every_form_n8_tray_wrote_is_ours() {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let path = format!("Software\\TraybayTests\\SignIn{}", std::process::id());
        let location = Location::RegistryKey(path.clone());
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        for value in [
            r#""C:\Users\someone\AppData\Local\N8 Tray\n8tray.exe""#,
            r#""C:\Users\someone\AppData\Local\N8 Tray\n8tray.exe" --autostart"#,
            r#"C:\Users\someone\AppData\Local\N8 Tray\n8tray.exe"#,
            r#""C:\Users\someone\AppData\Local\N8 Tray\N8 Tray.exe" --autostart"#,
        ] {
            key.set_value(OLD_PRODUCT, &value.to_string()).unwrap();
            assert_eq!(
                sign_in_at(&location),
                OtherEntry::Removed(value.to_string()),
                "{value}"
            );
            assert!(key.get_value::<String, _>(OLD_PRODUCT).is_err(), "{value}");
        }
        let foreign = r#""C:\Tools\other.exe""#.to_string();
        key.set_value(OLD_PRODUCT, &foreign).unwrap();
        assert_eq!(sign_in_at(&location), OtherEntry::Foreign(foreign));
        let _ = hkcu.delete_subkey_all(&path);
    }
}

pub fn sign_in_at(location: &Location) -> OtherEntry {
    match autostart::remove_other(location, OLD_PRODUCT, &OLD_EXES) {
        Ok(OtherEntry::None) => OtherEntry::None,
        Ok(OtherEntry::Removed(value)) => {
            info!("Removed N8 Tray's sign-in entry ({value}); Traybay's follows your setting");
            OtherEntry::Removed(value)
        }
        Ok(OtherEntry::Foreign(value)) => {
            info!(
                "A sign-in entry named \"{OLD_PRODUCT}\" starts something else ({value}); it is not N8 Tray's and is left alone"
            );
            OtherEntry::Foreign(value)
        }
        Err(e) => {
            warn!("N8 Tray's sign-in entry could not be checked: {e}");
            OtherEntry::None
        }
    }
}

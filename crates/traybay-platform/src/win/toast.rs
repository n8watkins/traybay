//! A Windows toast through the WinRT notification API (`ToastNotifier`), for
//! an unpackaged app: the sender is named by an AppUserModelID, which is the
//! one on the Start menu shortcut for the installed app.

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::HSTRING;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::toast::Shown;

const REGISTRATION: &str = r"Software\Classes\AppUserModelId";

/// Registers `aumid` under HKCU as an unpackaged app without a shortcut does
/// (a display name), so Windows knows the sender and shows its toasts. Only
/// for test senders: the installed app's sender comes from its shortcut.
pub fn register(aumid: &str, display_name: &str) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"{REGISTRATION}\{aumid}"))
        .map_err(|e| format!("registering {aumid}: {e}"))?;
    key.set_value("DisplayName", &display_name)
        .map_err(|e| format!("registering {aumid}: {e}"))
}

/// Removes what [`register`] wrote (the tests clean up after themselves; a
/// test home keeps its registration, which is harmless).
#[cfg(test)]
pub fn unregister(aumid: &str) {
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(format!(r"{REGISTRATION}\{aumid}"));
}

/// Hands `xml` to Windows as a toast from `aumid`. Runs WinRT on the calling
/// thread, so call it from a worker, never the UI thread.
pub fn show(aumid: &str, xml: &str) -> Result<Shown, String> {
    // A thread that already has a COM mode answers with an error code that is
    // fine to ignore: WinRT works in the mode it has.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let fail = |what: &str| {
        let what = what.to_string();
        move |e: windows::core::Error| format!("{what}: {e}")
    };
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(aumid))
        .map_err(fail("creating the notifier"))?;
    // A sender Windows has no record of (no shortcut, no registration) cannot
    // be asked for its setting, and Windows drops its toasts without an
    // error: the toast is still handed over, but the result says it is
    // unverified.
    let known = match notifier.Setting() {
        Ok(NotificationSetting::Enabled) => true,
        Ok(setting) => return Ok(Shown::Blocked(format!("{setting:?}"))),
        Err(_) => false,
    };
    let doc = XmlDocument::new().map_err(fail("creating the toast's XML"))?;
    doc.LoadXml(&HSTRING::from(xml))
        .map_err(fail("loading the toast's XML"))?;
    let toast =
        ToastNotification::CreateToastNotification(&doc).map_err(fail("creating the toast"))?;
    notifier.Show(&toast).map_err(fail("showing the toast"))?;
    Ok(if known {
        Shown::Shown
    } else {
        Shown::Unverified
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toast::toast_xml;

    const TEST_AUMID: &str = "dev.n8builds.traybay.test";

    /// Removes the registration, even when the test fails.
    struct Registered;
    impl Drop for Registered {
        fn drop(&mut self) {
            unregister(TEST_AUMID);
        }
    }

    /// The XML must load into WinRT's own parser. The registration and a
    /// real toast happen only on a GitHub Actions runner (a throwaway
    /// machine), never on a developer's PC or desktop.
    #[test]
    fn windows_takes_the_toast() {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let doc = XmlDocument::new().unwrap();
        doc.LoadXml(&HSTRING::from(toast_xml("T & t", "b <b>")))
            .unwrap();
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            eprintln!("not on GitHub Actions: the toast is not shown");
            return;
        }
        let _registered = Registered;
        register(TEST_AUMID, "Traybay test").unwrap();
        // `Show` must accept the toast: any result but an error passes. On
        // a runner the notifier's setting stays unreadable even with the
        // registration (CI showed `Unverified`), so whether the toast
        // appears is not something a test can see.
        let shown = show(TEST_AUMID, &toast_xml("Traybay test", "A test toast")).unwrap();
        eprintln!("{shown:?}");
    }
}

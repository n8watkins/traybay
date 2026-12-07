//! Whether the taskbar is light or dark, and a watch for when it changes, so
//! the tray icon can match it.
//!
//! On Windows the taskbar follows `SystemUsesLightTheme` under
//! HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize,
//! the "Windows mode" in Settings. The apps' mode (`AppsUseLightTheme`), which
//! a window's theme events follow, can differ from it, so it is not used.
//! Elsewhere there is no such signal yet: the answer is unknown and nothing
//! is watched.

/// The taskbar's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Taskbar {
    #[default]
    Dark,
    Light,
}

#[cfg(any(windows, test))]
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
#[cfg(any(windows, test))]
const SYSTEM_USES_LIGHT_THEME: &str = "SystemUsesLightTheme";

impl Taskbar {
    /// From `SystemUsesLightTheme`: 0 is dark and any other number light.
    /// Without the value (Windows 10 before 1903, whose taskbar was always
    /// dark) the taskbar is dark.
    pub fn from_system_uses_light_theme(value: Option<u32>) -> Taskbar {
        match value {
            Some(0) | None => Taskbar::Dark,
            Some(_) => Taskbar::Light,
        }
    }
}

/// The taskbar's colour now; `None` where the platform cannot say.
pub fn taskbar() -> Option<Taskbar> {
    #[cfg(windows)]
    {
        Some(Taskbar::from_system_uses_light_theme(
            crate::win::theme::dword(PERSONALIZE, SYSTEM_USES_LIGHT_THEME),
        ))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The side in pixels of the notification-area icon at a DPI (16 at 96, 20
/// at 120, 24 at 144, 32 at 192, 40 at 240, 48 at 288), so the tray can hand
/// Windows art made at that size instead of one it scales.
pub fn icon_size_for_dpi(dpi: u32) -> u32 {
    #[cfg(windows)]
    {
        match crate::win::theme::small_icon_size(dpi) {
            0 => scaled_size(dpi),
            size => size,
        }
    }
    #[cfg(not(windows))]
    {
        scaled_size(dpi)
    }
}

/// 16 px scaled by the DPI, rounded: what Windows gives at the standard
/// scales, and the answer where it cannot be asked.
fn scaled_size(dpi: u32) -> u32 {
    ((16 * dpi.max(96) + 48) / 96).max(16)
}

/// The notification-area icon's side in pixels now: the effective DPI of the
/// monitor at `near` (the tray icon's position; the primary monitor without
/// one), not the system's, which a per-monitor aware process keeps from
/// sign-in. 16 where the platform cannot say.
pub fn tray_icon_size(near: Option<(i32, i32)>) -> u32 {
    let (x, y) = near.unwrap_or((0, 0));
    let dpi = crate::window::monitor_at(x, y)
        .map(|m| (m.scale * 96.0).round() as u32)
        .unwrap_or(96);
    icon_size_for_dpi(dpi)
}

/// Calls `changed` (from a thread of its own) when the display layout or
/// scale may have changed: `WM_DISPLAYCHANGE`, `WM_DPICHANGED` and
/// `WM_SETTINGCHANGE` reach a hidden top-level window the watch owns.
/// Returns whether the watch runs (one per process; `false` elsewhere).
pub fn watch_display(changed: impl Fn() + Send + Sync + 'static) -> bool {
    #[cfg(windows)]
    {
        crate::win::display::watch(Box::new(changed))
    }
    #[cfg(not(windows))]
    {
        let _ = changed;
        false
    }
}

/// Watches the taskbar's colour from a thread of its own, until the process
/// ends. `report` gets the colour once the watch is armed (so a change since
/// [`taskbar`] was read is not lost), then each change, and a last `Err` if
/// the watch ever stops. Returns `Ok(false)` where the platform has nothing
/// to watch, and why a watch could not start.
pub fn watch_taskbar(
    report: impl Fn(Result<Taskbar, String>) + Send + 'static,
) -> Result<bool, String> {
    #[cfg(windows)]
    {
        crate::win::theme::watch_dword(
            PERSONALIZE,
            SYSTEM_USES_LIGHT_THEME,
            Box::new(move |value| report(value.map(Taskbar::from_system_uses_light_theme))),
        )
        .map(|()| true)
    }
    #[cfg(not(windows))]
    {
        let _ = report;
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_value_names_the_taskbar() {
        assert_eq!(
            Taskbar::from_system_uses_light_theme(Some(0)),
            Taskbar::Dark
        );
        assert_eq!(
            Taskbar::from_system_uses_light_theme(Some(1)),
            Taskbar::Light
        );
        assert_eq!(
            Taskbar::from_system_uses_light_theme(Some(2)),
            Taskbar::Light
        );
        assert_eq!(Taskbar::from_system_uses_light_theme(None), Taskbar::Dark);
        assert_eq!(Taskbar::default(), Taskbar::Dark);
        assert!(PERSONALIZE.ends_with(r"Themes\Personalize"));
        assert_eq!(SYSTEM_USES_LIGHT_THEME, "SystemUsesLightTheme");
    }

    #[test]
    fn the_icon_side_follows_the_scale() {
        for (dpi, side) in [
            (96, 16),
            (120, 20),
            (144, 24),
            (192, 32),
            (240, 40),
            (288, 48),
        ] {
            assert_eq!(icon_size_for_dpi(dpi), side, "{dpi} dpi");
        }
        assert_eq!(scaled_size(0), 16);
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_nothing_is_known_or_watched() {
        assert!(!watch_display(|| {}));
        assert_eq!(tray_icon_size(None), 16);
        assert_eq!(taskbar(), None);
        assert_eq!(watch_taskbar(|_| {}), Ok(false));
    }

    #[cfg(windows)]
    #[test]
    fn the_real_value_is_read() {
        // Whatever the runner's mode is, it is an answer.
        assert!(taskbar().is_some());
    }

    /// Deletes the test's key when the test ends, even by a panic, and then
    /// the shared parent, which stays while another test still uses it.
    #[cfg(windows)]
    struct TestKey(String);

    #[cfg(windows)]
    impl Drop for TestKey {
        fn drop(&mut self) {
            let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
            let _ = hkcu.delete_subkey_all(&self.0);
            // Fails harmlessly when not empty.
            let _ = hkcu.delete_subkey(r"Software\TraybayTests");
        }
    }

    /// The watch, on a key of its own (the real one belongs to the user).
    #[cfg(windows)]
    #[test]
    fn the_value_then_each_change_is_reported_once() {
        use std::sync::mpsc;
        use std::time::Duration;
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let path = TestKey(format!(
            r"Software\TraybayTests\Theme{}",
            std::process::id()
        ));
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(&path.0)
            .unwrap();
        key.set_value(SYSTEM_USES_LIGHT_THEME, &0u32).unwrap();
        assert_eq!(
            crate::win::theme::dword(&path.0, SYSTEM_USES_LIGHT_THEME),
            Some(0)
        );

        let (tx, rx) = mpsc::channel();
        crate::win::theme::watch_dword(
            &path.0,
            SYSTEM_USES_LIGHT_THEME,
            Box::new(move |value| {
                let _ = tx.send(value.map(Taskbar::from_system_uses_light_theme));
            }),
        )
        .unwrap();
        let wait = || rx.recv_timeout(Duration::from_secs(10));
        // Once armed, the value as it is.
        assert_eq!(wait(), Ok(Ok(Taskbar::Dark)));
        // Another value under the key changes: nothing to report.
        key.set_value("AppsUseLightTheme", &1u32).unwrap();
        key.set_value(SYSTEM_USES_LIGHT_THEME, &1u32).unwrap();
        assert_eq!(wait(), Ok(Ok(Taskbar::Light)));
        // Setting the same value again is not a change.
        key.set_value(SYSTEM_USES_LIGHT_THEME, &1u32).unwrap();
        let again = rx.recv_timeout(Duration::from_millis(500));
        assert!(again.is_err(), "reported twice: {again:?}");
    }
}

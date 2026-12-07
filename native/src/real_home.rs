//! Which exe may run in the user's real Traybay folders (D47). In the real
//! home this shell writes the sign-in entry, moves the files of before the
//! rename, asks an old copy to exit, deletes old leftovers and hosts the user's
//! apps, so only the installed exe does that: the one in the folder the
//! installer recorded, or in `%LOCALAPPDATA%\Programs\Traybay`, where every
//! Traybay installer puts it. Any other copy (a developer's build in
//! `target\release`, a copy on the desktop) refuses the real home and says to
//! use `TRAYBAY_HOME`, unless it is started with `--real-home` on purpose.
//! `--exit` and `--hide` only pass a request to the running copy and write
//! nothing, so they work from any exe (`main`, `forwarded`).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use traybay_core::PRODUCT_NAME;

/// The installed exe's name.
pub const EXE: &str = "traybay.exe";
/// The install folder under `%LOCALAPPDATA%` (the installer's default: the
/// per-user program folder Windows suggests, apart from the data folder
/// `%LOCALAPPDATA%\Traybay`).
pub const INSTALL_FOLDER: [&str; 2] = ["Programs", "Traybay"];

/// Whether `exe` is the installed one: `<recorded>\traybay.exe` or
/// `<local_app_data>\Programs\Traybay\traybay.exe`, whatever the case or the
/// spelling of the path.
pub fn exe_may_use_real_home(
    exe: &Path,
    recorded: Option<&Path>,
    local_app_data: Option<&Path>,
) -> bool {
    let candidates: Vec<PathBuf> = [
        recorded.map(|dir| dir.join(EXE)),
        local_app_data.map(|dir| {
            dir.join(INSTALL_FOLDER[0])
                .join(INSTALL_FOLDER[1])
                .join(EXE)
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    candidates.iter().any(|c| same_file(exe, c))
}

/// Whether two paths name one file: through links when both exist, else by
/// their text, without case and with either separator (Windows).
fn same_file(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) {
        return a == b;
    }
    // Either separator, any run of them (a recorded folder may end in one).
    let text = |p: &Path| {
        p.to_string_lossy()
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\\")
            .to_lowercase()
    };
    text(a) == text(b)
}

/// What a copy that is not the installed one says when it refuses the real
/// home.
pub fn refusal(exe: &Path) -> String {
    format!(
        "This copy of {PRODUCT_NAME} ({}) is not the installed one, so it does not use your {PRODUCT_NAME} folders, sign-in entry or apps.\n\nTo try it next to the installed {PRODUCT_NAME}, set TRAYBAY_HOME to a folder of its own. To use your real folders anyway, start it with --real-home.",
        exe.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &str = "C:\\Users\\x\\AppData\\Local";

    fn may(exe: &str, recorded: Option<&str>) -> bool {
        exe_may_use_real_home(
            Path::new(exe),
            recorded.map(Path::new),
            Some(Path::new(LOCAL)),
        )
    }

    #[test]
    fn the_installed_exe_may() {
        assert!(may(
            "C:\\Users\\x\\AppData\\Local\\Programs\\Traybay\\traybay.exe",
            None
        ));
        // However Windows or the user spells it.
        assert!(may(
            "c:/users/X/appdata/local/programs/TRAYBAY/TrayBay.EXE",
            None
        ));
        // Where the installer recorded another folder.
        assert!(may(
            "D:\\Apps\\Traybay\\traybay.exe",
            Some("D:\\Apps\\Traybay")
        ));
        assert!(may(
            "D:\\Apps\\Traybay\\traybay.exe",
            Some("d:\\apps\\traybay\\")
        ));
    }

    #[test]
    fn any_other_copy_may_not() {
        for exe in [
            "C:\\src\\traybay\\native\\target\\release\\traybay.exe",
            "C:\\Users\\x\\Desktop\\traybay.exe",
            // Another exe in the install folder, or the right name elsewhere:
            // the data folder, a test folder, the install folder of before the
            // rename.
            "C:\\Users\\x\\AppData\\Local\\Programs\\Traybay\\uninstall.exe",
            "C:\\Users\\x\\AppData\\Local\\Traybay\\traybay.exe",
            "C:\\Users\\x\\AppData\\Local\\Programs\\Traybay Test\\traybay.exe",
            format!(
                "C:\\Users\\x\\AppData\\Local\\{}\\traybay.exe",
                traybay_core::migrate::OLD_INSTALL_FOLDER
            )
            .as_str(),
        ] {
            assert!(!may(exe, None), "{exe}");
            assert!(!may(exe, Some("D:\\Apps\\Traybay")), "{exe}");
        }
        // With nothing to compare against, nothing may.
        assert!(!exe_may_use_real_home(
            Path::new("C:\\Users\\x\\AppData\\Local\\Programs\\Traybay\\traybay.exe"),
            None,
            None
        ));
    }

    #[test]
    fn the_refusal_points_at_a_home_of_its_own() {
        let text = refusal(Path::new("C:\\dev\\traybay.exe"));
        assert!(text.contains("TRAYBAY_HOME"), "{text}");
        assert!(text.contains("--real-home"), "{text}");
        assert!(text.contains("C:\\dev\\traybay.exe"), "{text}");
    }
}

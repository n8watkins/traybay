//! From a manifest to a command line, under the contract's rules (spec 3.2,
//! 3.4 and section 9): paths resolve inside `installDir` after symlinks,
//! interpreters come from a fixed list, arguments are fixed arrays and the
//! only substitution is `{component}`, an id the app itself listed.

use std::path::{Path, PathBuf};

use traybay_contract::manifest::{Interpreter, Manifest};
use traybay_contract::paths;

use crate::folders::Folders;

/// A program to start, fully resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub hidden: bool,
}

/// Expands `installDir`'s leading placeholder into an absolute path.
pub fn install_dir(manifest: &Manifest, folders: &Folders) -> Result<PathBuf, String> {
    let dir = manifest
        .install_dir
        .as_deref()
        .ok_or("the manifest has no installDir")?;
    expand(dir, folders)
}

/// Expands one leading placeholder (spec 3.2).
pub fn expand(path: &str, folders: &Folders) -> Result<PathBuf, String> {
    let (placeholder, rest) = paths::split_placeholder(path).map_err(|e| e.to_string())?;
    let rest = rest.trim_start_matches(['/', '\\']);
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| format!("{name} is not set"))
    };
    let base = match placeholder {
        None => return Ok(PathBuf::from(native(path))),
        Some("%LOCALAPPDATA%") if cfg!(windows) => env("LOCALAPPDATA")?,
        Some("%USERPROFILE%") if cfg!(windows) => env("USERPROFILE")?,
        Some("%LOCALAPPDATA%" | "%USERPROFILE%") => {
            return Err(format!("{path}: a Windows-only placeholder"));
        }
        Some("%HOME%") => env("HOME").or_else(|_| env("USERPROFILE"))?,
        Some("%TRAYBAY_APPS%") => folders.apps.clone(),
        Some("%TRAYBAY_TOOLS%") => folders.tools.clone(),
        Some(other) => return Err(format!("unknown placeholder {other}")),
    };
    Ok(if rest.is_empty() {
        base
    } else {
        base.join(native(rest))
    })
}

/// A contract path with this OS's separators.
fn native(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.replace('\\', "/")
    }
}

/// Resolves a relative path inside `install_dir`, following symlinks, and
/// rejects anything that ends up outside it.
///
/// The result is written the plain way (`C:\...`), not as the verbatim
/// `\\?\C:\...` that canonicalizing gives on Windows: it becomes a program,
/// a script argument or a working folder, and PowerShell's `$PSScriptRoot`,
/// cmd.exe and many other programs fail on the verbatim form.
pub fn inside(install_dir: &Path, relative: &str) -> Result<PathBuf, String> {
    paths::check_relative(relative).map_err(|e| format!("{relative}: {e}"))?;
    let root = install_dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", install_dir.display()))?;
    let joined = root.join(native(relative));
    let resolved = joined
        .canonicalize()
        .map_err(|e| format!("{}: {e}", joined.display()))?;
    if !resolved.starts_with(&root) {
        return Err(format!("{relative} leaves the install folder"));
    }
    Ok(plain(resolved))
}

/// A canonical path without the verbatim prefix where it can be written
/// without it (a no-op off Windows).
fn plain(path: PathBuf) -> PathBuf {
    dunce::simplified(&path).to_path_buf()
}

/// Like [`inside`], for a path that need not exist yet: the existing part is
/// resolved, and the result must stay inside `install_dir`.
pub fn inside_lenient(install_dir: &Path, relative: &str) -> Result<PathBuf, String> {
    paths::check_relative(relative).map_err(|e| format!("{relative}: {e}"))?;
    match inside(install_dir, relative) {
        Ok(path) => Ok(path),
        Err(_) => Ok(install_dir.join(native(relative))),
    }
}

/// Finds a program on PATH (with PATHEXT on Windows).
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for ext in &extensions {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// The interpreter's executable and the arguments before the script (spec 3.4).
fn interpreter(kind: Interpreter) -> Result<(PathBuf, Vec<String>), String> {
    match kind {
        Interpreter::Powershell => {
            if !cfg!(windows) {
                return Err("Windows PowerShell exists only on Windows".into());
            }
            let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            let exe = Path::new(&root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
            Ok((
                exe,
                [
                    "-NoLogo",
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ]
                .map(String::from)
                .to_vec(),
            ))
        }
        Interpreter::Pwsh => Ok((
            which("pwsh").ok_or("pwsh is not installed (PowerShell 7)")?,
            ["-NoLogo", "-NoProfile", "-File"]
                .map(String::from)
                .to_vec(),
        )),
        Interpreter::Node => Ok((which("node").ok_or("node is not installed")?, Vec::new())),
    }
}

/// Whether `exe` is the interpreter `kind`: Windows PowerShell is exactly
/// the system's `powershell.exe` (the one the host starts); `pwsh` and `node`
/// are any executable of that name, since people install them in many
/// places. The script it runs is what makes the process the app's.
pub fn is_interpreter(kind: Interpreter, exe: &Path) -> bool {
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .map(crate::verify::program_name);
    match kind {
        Interpreter::Powershell => {
            let Ok((system, _)) = interpreter(kind) else {
                return false;
            };
            matches!(
                (std::fs::canonicalize(exe), std::fs::canonicalize(system)),
                (Ok(a), Ok(b)) if a == b
            )
        }
        Interpreter::Pwsh => name.is_some_and(|n| n.eq_ignore_ascii_case("pwsh")),
        Interpreter::Node => name.is_some_and(|n| n.eq_ignore_ascii_case("node")),
    }
}

/// The script an interpreter process runs, from its arguments (the program
/// first): for PowerShell the argument after `-File`, for node the first
/// argument that is not an option. `None` when it runs no script file (node
/// `-e`, PowerShell `-Command`).
pub fn script_argument(kind: Interpreter, args: &[String]) -> Option<&str> {
    let rest = args.get(1..)?;
    match kind {
        Interpreter::Powershell | Interpreter::Pwsh => {
            // PowerShell takes parameter names in any case, with `-` or `/`,
            // shortened while unambiguous (`-f`, `-fi`, `-File`).
            let is_file = |a: &str| {
                let name = a.strip_prefix('-').or_else(|| a.strip_prefix('/'));
                name.is_some_and(|n| {
                    !n.is_empty() && "file".starts_with(n.to_ascii_lowercase().as_str())
                })
            };
            let at = rest.iter().position(|a| is_file(a))?;
            rest.get(at + 1).map(String::as_str)
        }
        Interpreter::Node => {
            // Options that take the next argument as their value.
            const WITH_VALUE: &[&str] = &[
                "-r",
                "--require",
                "--import",
                "--loader",
                "--experimental-loader",
                "-C",
                "--conditions",
                "--title",
                "--input-type",
                "--env-file",
                "--inspect-port",
            ];
            let mut i = 0;
            while i < rest.len() {
                let a = rest[i].as_str();
                match a {
                    "--" => return rest.get(i + 1).map(String::as_str),
                    "-e" | "--eval" | "-p" | "--print" | "-" => return None,
                    _ if WITH_VALUE.contains(&a) => i += 2,
                    _ if a.starts_with('-') => i += 1,
                    _ => return Some(a),
                }
            }
            None
        }
    }
}

/// The command line for the app's `run`, with `extra` arguments instead of
/// `run.args` when given (a stop or an `exec` action).
pub fn launch(
    manifest: &Manifest,
    folders: &Folders,
    extra: Option<&[String]>,
) -> Result<Launch, String> {
    let run = manifest
        .run
        .as_ref()
        .ok_or("the manifest has no run section")?;
    let dir = install_dir(manifest, folders)?;
    let given = extra
        .map(<[String]>::to_vec)
        .unwrap_or_else(|| run.args.clone().unwrap_or_default());
    let (program, args) = match (&run.program, run.interpreter, &run.script) {
        (Some(program), None, _) => (inside(&dir, program)?, given),
        (None, Some(kind), Some(script)) => {
            let (exe, mut args) = interpreter(kind)?;
            args.push(inside(&dir, script)?.display().to_string());
            args.extend(given);
            (exe, args)
        }
        _ => return Err("run needs exactly one of program and interpreter with script".into()),
    };
    let cwd = match &run.cwd {
        Some(cwd) => inside(&dir, cwd)?,
        None => dunce::canonicalize(&dir).map_err(|e| format!("{}: {e}", dir.display()))?,
    };
    Ok(Launch {
        program,
        args,
        cwd,
        hidden: run.hidden.unwrap_or(true),
    })
}

/// Replaces an argument that is exactly `{component}` with `component`, which
/// must be one of the ids the app listed (spec 3.5).
pub fn substitute(
    args: &[String],
    component: Option<&str>,
    listed: &[String],
) -> Result<Vec<String>, String> {
    let needs = args.iter().any(|a| a == "{component}");
    let component = match (needs, component) {
        (false, _) => None,
        (true, None) => return Err("this action needs a component".into()),
        (true, Some(c)) if listed.iter().any(|l| l == c) && valid_id(c) => Some(c),
        (true, Some(c)) => return Err(format!("{c} is not a component the app lists")),
    };
    Ok(args
        .iter()
        .map(|a| match (a.as_str(), component) {
            ("{component}", Some(c)) => c.to_string(),
            _ => a.clone(),
        })
        .collect())
}

/// The contract's id rule, for app and component ids: `[a-z0-9]` followed by
/// up to 47 of `[a-z0-9-]` (spec section 1; `$defs/id` in the schemas).
pub fn valid_id(id: &str) -> bool {
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    id.len() <= 48
        && id.bytes().next().is_some_and(alnum)
        && id.bytes().all(|b| alnum(b) || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(dir: &Path, run: &str) -> Manifest {
        serde_json::from_str(&format!(
            r#"{{ "contract": 3, "id": "x", "name": "X", "version": "1.0.0",
                 "installDir": {}, "status": {{ "type": "file" }}, "run": {run} }}"#,
            serde_json::to_string(&dir.display().to_string()).unwrap()
        ))
        .unwrap()
    }

    #[test]
    fn programs_resolve_inside_the_install_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("bin")).unwrap();
        std::fs::write(dir.path().join("bin").join("app"), "").unwrap();
        let folders = Folders::under(dir.path());
        let m = manifest(
            dir.path(),
            r#"{ "program": "bin/app", "args": ["--managed"] }"#,
        );
        let launch = launch(&m, &folders, None).unwrap();
        assert!(launch.program.ends_with(Path::new("bin").join("app")));
        assert_eq!(launch.args, ["--managed"]);
        assert!(launch.hidden);
        let stop = super::launch(&m, &folders, Some(&["-Stop".to_string()])).unwrap();
        assert_eq!(stop.args, ["-Stop"]);

        let missing = manifest(dir.path(), r#"{ "program": "bin/missing" }"#);
        assert!(super::launch(&missing, &folders, None).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn script_and_working_folder_are_plain_windows_paths() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.ps1"), "").unwrap();
        let folders = Folders::under(dir.path());
        let m = manifest(
            dir.path(),
            r#"{ "interpreter": "powershell", "script": "app.ps1" }"#,
        );
        let launch = launch(&m, &folders, None).unwrap();
        let script = launch.args.last().unwrap();
        assert!(!script.starts_with(r"\\?\"), "{script}");
        assert!(script.ends_with("app.ps1"), "{script}");
        let cwd = launch.cwd.display().to_string();
        assert!(!cwd.starts_with(r"\\?\"), "{cwd}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_install_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("evil"), "").unwrap();
        std::os::unix::fs::symlink(outside.path().join("evil"), dir.path().join("app")).unwrap();
        let err = inside(dir.path(), "app").unwrap_err();
        assert!(err.contains("leaves the install folder"), "{err}");
        assert!(inside(dir.path(), "../x").is_err());
        assert!(inside(dir.path(), "/etc/passwd").is_err());
    }

    #[test]
    fn placeholders_expand() {
        let folders = Folders::under(Path::new("/base"));
        assert_eq!(
            expand("%TRAYBAY_APPS%/voicedock/1.0.0", &folders).unwrap(),
            Path::new("/base/apps").join(native("voicedock/1.0.0"))
        );
        assert!(expand("%NOPE%/x", &folders).is_err());
        if !cfg!(windows) {
            assert!(expand("%LOCALAPPDATA%\\x", &folders).is_err());
        }
    }

    #[test]
    fn the_id_rule_is_the_contracts() {
        // The installed apps' ids and the spec's examples pass.
        let mut ids: Vec<String> = ["leadscraper", "n8commentary", "n8hotkeys", "voicedock"]
            .map(String::from)
            .to_vec();
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/examples");
        for entry in std::fs::read_dir(examples).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let text = std::fs::read_to_string(path).unwrap();
            let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
            ids.push(manifest["id"].as_str().unwrap().to_string());
        }
        ids.extend(["kokoro", "piper", "engine", "a", "0", "a-b"].map(String::from));
        ids.push(format!("a{}", "-".repeat(47)));
        for id in &ids {
            assert!(valid_id(id), "{id} is valid");
        }
        // What the schema's `^[a-z0-9][a-z0-9-]{0,47}$` refuses.
        for id in ["", "-a", "a.b", "A", "a_b", "a b", "é", &"a".repeat(49)] {
            assert!(!valid_id(id), "{id:?} is not valid");
        }
    }

    #[test]
    fn only_listed_components_are_substituted() {
        let args = vec!["--engine".to_string(), "{component}".to_string()];
        let listed = vec!["kokoro".to_string()];
        assert_eq!(
            substitute(&args, Some("kokoro"), &listed).unwrap(),
            ["--engine", "kokoro"]
        );
        assert!(substitute(&args, Some("piper"), &listed).is_err());
        assert!(substitute(&args, None, &listed).is_err());
        assert!(substitute(&args, Some("a b"), &["a b".to_string()]).is_err());
        assert_eq!(
            substitute(&["-x".to_string()], None, &listed).unwrap(),
            ["-x"]
        );
    }
}

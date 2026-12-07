fn main() {
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=assets");
    // What the window and the gallery draw besides `ui/`: the example apps'
    // icons and Traybay's own.
    println!("cargo:rerun-if-changed=../spec/examples/icons");
    println!("cargo:rerun-if-changed=../app/src-tauri/icons/128x128.png");
    // The tray's art, embedded by `src/badge.rs`.
    println!("cargo:rerun-if-changed=../app/src-tauri/icons/tray");
    // The widget gallery only in builds with debug assertions (debug and
    // test builds): `debug.slint` is `main.slint` plus the gallery, one
    // compilation, so both share the same Rust types. Release builds compile
    // `main.slint` alone and carry no gallery (the CI Native job checks it).
    let debug = std::env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some();
    let entry = if debug {
        "ui/debug.slint"
    } else {
        "ui/main.slint"
    };
    // Debug and test builds keep each element's name and type, which the
    // accessibility test reads (`view::a11y`); release builds do not.
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug);
    slint_build::compile_with_config(entry, config)
        .unwrap_or_else(|e| panic!("{entry} compiles: {e}"));
    compile_test_font();
    embed_windows_resources();
}

/// The golden image tests' font, a module of its own (`OUT_DIR/test_font.rs`)
/// that only test builds include: no other build carries the font.
fn compile_test_font() {
    use std::path::PathBuf;

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    let used = slint_build::compile_with_output_path(
        manifest_dir.join("tests/test-font.slint"),
        out_dir.join("test_font.rs"),
        config,
    )
    .expect("tests/test-font.slint compiles");
    for path in used {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-changed=tests/fonts");
}

/// The exe's icon, version details (product Traybay, company n8builds.dev)
/// and manifest (per-monitor DPI aware, Windows 10 and 11, as invoker).
///
/// Only when the build host is Windows: the resource compiler is `rc.exe`.
#[cfg(windows)]
fn embed_windows_resources() {
    use std::path::PathBuf;

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let version = root_version(&manifest_dir.join("../Cargo.toml"));
    let product = product_name(&manifest_dir.join("../crates/traybay-core/src/lib.rs"));
    let mut numbers = version
        .split(['.', '-', '+'])
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) = (
        numbers.next().unwrap_or(0),
        numbers.next().unwrap_or(0),
        numbers.next().unwrap_or(0),
    );
    let path = |p: PathBuf| p.to_string_lossy().replace('\\', "/");
    // The app icon is the Tauri app's (D30) until the native shell replaces it.
    let icon = path(manifest_dir.join("../app/src-tauri/icons/icon.ico"));
    let manifest = path(manifest_dir.join("assets/traybay-native.manifest"));
    println!("cargo:rerun-if-changed=../app/src-tauri/icons/icon.ico");
    // The exe is `traybay.exe`, the name the sign-in entry, the shortcut and
    // an update's restart use (D47). InternalName stays `traybay-native`:
    // it is how a test tells a release build of this shell from the Tauri
    // app's exe of the same name (native/tests/bridge/bridge.ps1).

    let rc = format!(
        r#"#include <winver.h>
1 ICON "{icon}"
1 24 "{manifest}"
VS_VERSION_INFO VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
FILESUBTYPE VFT2_UNKNOWN
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "n8builds.dev"
      VALUE "FileDescription", "{product}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "traybay-native"
      VALUE "LegalCopyright", "Copyright (c) 2026 n8builds.dev"
      VALUE "OriginalFilename", "traybay.exe"
      VALUE "ProductName", "{product}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let rc_path = out_dir.join("traybay-native.rc");
    std::fs::write(&rc_path, rc).expect("traybay-native.rc is written");
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("the resources compile");
}

#[cfg(not(windows))]
fn embed_windows_resources() {}

/// The product's name: `PRODUCT_NAME` in traybay-core's lib.rs, read as text so
/// the exe's version details and the host's words have one source (the build
/// script cannot link the crate it builds with).
#[cfg(windows)]
fn product_name(path: &std::path::Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(path).expect("traybay-core's lib.rs is readable");
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("pub const PRODUCT_NAME: &str =") {
            return rest
                .trim()
                .trim_end_matches(';')
                .trim_matches('"')
                .to_string();
        }
    }
    panic!("no PRODUCT_NAME in {}", path.display());
}

/// Traybay's version: `[workspace.package] version` in the root Cargo.toml,
/// which release-kit keeps (this crate is a workspace of its own, D33).
#[cfg(windows)]
fn root_version(path: &std::path::Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(path).expect("the root Cargo.toml is readable");
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
        } else if in_package && let Some(value) = line.strip_prefix("version") {
            let value = value.trim_start().trim_start_matches('=').trim();
            return value.trim_matches('"').to_string();
        }
    }
    panic!("no [workspace.package] version in {}", path.display());
}

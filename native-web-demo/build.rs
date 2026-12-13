//! Compiles the native app's own window (`native/ui/main.slint`, the same
//! file, not a copy) and the golden tests' font (`native/tests/test-font.slint`,
//! Inter: the browser has no Segoe UI). Only for wasm32: on other targets the
//! crate is empty.

fn main() {
    println!("cargo:rerun-if-changed=../native/ui");
    println!("cargo:rerun-if-changed=../native/tests/test-font.slint");
    println!("cargo:rerun-if-changed=../native/tests/fonts");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    // Traybay's version (`[workspace.package]` in the root Cargo.toml, which
    // release-kit keeps), for the sample snapshot's About and Settings.
    println!("cargo:rerun-if-changed=../Cargo.toml");
    let root = std::fs::read_to_string("../Cargo.toml").expect("the root Cargo.toml reads");
    let mut in_package = false;
    for line in root.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
        } else if in_package && let Some(v) = line.strip_prefix("version") {
            let v = v
                .trim_start()
                .trim_start_matches('=')
                .trim()
                .trim_matches('"');
            println!("cargo:rustc-env=TRAYBAY_VERSION={v}");
        }
    }
    slint_build::compile("../native/ui/main.slint").expect("compile ../native/ui/main.slint");
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_output_path(
        "../native/tests/test-font.slint",
        out_dir.join("test_font.rs"),
        config,
    )
    .expect("compile ../native/tests/test-font.slint");
}

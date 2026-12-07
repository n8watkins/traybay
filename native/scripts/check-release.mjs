// Since the switch (D47) what Windows users get is the native shell, and
// nothing of the Tauri app or a WebView. This checks what decides that:
//
// - .github/workflows/app-release.yml, its commands only (comments are
//   ignored): it builds the native shell's release exe (no cargo features:
//   the test-only `test-updates` would trust a throwaway key), checks that
//   exe for the updater's test input and for WebView code (D44), builds the
//   installer under the product's own name, signs it for the updater with
//   `--app-version` only in a job that waits for the owner's approval in the
//   environment `release` (docs/RELEASE-APPROVAL.md), and never runs
//   `tauri build` or anything that loosens the updater (a test config, plain
//   HTTP, a test key);
// - .github/workflows/rc.yml: it too names the updater key only in a job in
//   the environment `release`;
// - native/installer/traybay.nsi: the installer carries one file of ours, the
//   exe, installed as traybay.exe;
// - native/Cargo.toml and native/Cargo.lock: the exe is named traybay and
//   links nothing of Tauri's or a WebView's.
//
//   node native/scripts/check-release.mjs              check the repo
//   node native/scripts/check-release.mjs --self-test  check that bad inputs fail
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** The text a test build of the native shell carries (D44); a release exe must have neither. */
export const TEST_MARKERS = [
  "n8-update: loopback-http test feature compiled in",
  "TRAYBAY_TEST_FAIL_STARTS",
  "TRAYBAY_TEST_MIGRATION_CRASH",
];
/** What an exe that hosts a WebView2 window links; the native exe must not contain it. */
export const WEBVIEW_MARKER = "WebView2Loader";
/** Crates of Tauri's or a WebView's that must never be in the native shell's tree. */
const WEBVIEW_CRATES = /^(tauri(-.*)?|wry|webview2-com(-.*)?|webkit2gtk(-.*)?|tao)$/;

/**
 * A workflow's commands without comments (whole-line and trailing `# ...`),
 * with a line that ends in a backslash or a PowerShell backtick joined to the
 * next one, so a flag on a continuation line is read with its command.
 */
function commandLines(yaml) {
  const lines = [];
  let pending = "";
  for (const raw of yaml.split("\n")) {
    const line = raw.replace(/(^|\s)#.*$/, "").trimEnd();
    if (/[\\`]$/.test(line)) {
      pending += `${line.slice(0, -1).trimEnd()} `;
      continue;
    }
    const whole = `${pending}${line.trimStart()}`.trimEnd();
    pending = "";
    if (whole.trim() !== "") lines.push(whole);
  }
  if (pending.trim() !== "") lines.push(pending.trim());
  return lines;
}

/** A workflow's jobs, as [name, lines without comments]: the two-space keys under the top-level `jobs:`. */
function jobs(yaml) {
  const result = [];
  let inJobs = false;
  let current;
  for (const raw of yaml.split("\n")) {
    const line = raw.replace(/(^|\s)#.*$/, "").trimEnd();
    if (line === "") continue;
    if (/^\S/.test(line)) {
      inJobs = /^jobs:\s*$/.test(line);
      current = undefined;
      continue;
    }
    if (!inJobs) continue;
    const header = line.match(/^ {2}([A-Za-z0-9_-]+):\s*$/);
    if (header) {
      current = [header[1], []];
      result.push(current);
    } else if (current) {
      current[1].push(line);
    }
  }
  return result;
}

/**
 * Problems with where a workflow uses the updater key: every job that names
 * it (or its password) must name the environment `release`, which holds the
 * key and waits for the owner's approval, and at least one job must sign with
 * it.
 */
export function checkSigningJobs(file, yaml) {
  const problems = [];
  const key = /\bsecrets\.TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)?\b/;
  const environment = /^ {4}environment:\s*(["']?)release\1\s*$/;
  const signing = jobs(yaml).filter(([, lines]) => lines.some((line) => key.test(line)));
  if (signing.length === 0) problems.push(`${file} has no job that signs with the updater key in the environment release`);
  for (const [name, lines] of signing) {
    if (!lines.some((line) => environment.test(line))) {
      problems.push(`${file}: job ${name} names the updater key but not "environment: release", so it would sign without the owner's approval (docs/RELEASE-APPROVAL.md)`);
    }
  }
  return problems;
}

/** Problems in app-release.yml's text. */
export function checkReleaseWorkflow(yaml) {
  const problems = [];
  const lines = commandLines(yaml);
  const text = lines.join("\n");
  const bad = [
    [/\btauri\s+build\b/, "builds the Tauri app, which no longer ships (D47)"],
    [/\bcargo\s+(?:--config\s+\S+\s+)?(build|install|run|rustc)\b.*(--features|\s-F\s?|--all-features|--no-default-features)/,"builds with cargo features (the test-only test-updates trusts a throwaway key)"],
    [/--all-features/, "enables every cargo feature, the test-only test-updates included"],
    [/\btest-updates\b/, "names the test-only test-updates feature"],
    [/TRAYBAY_TEST_UPDATE_PUBKEY/, "sets the test builds' throwaway key"],
    [/--workspace\b/, "builds the whole root workspace"],
    [/-TestName\b/, "builds a test installer (another product name, test switches)"],
    [/(^|\s)--config\b(?!\s+["']?build\.rustc-wrapper)/, "overrides a config (the test builds' throwaway key)"],
    [/\bTAURI_CONFIG\b/, "overrides the Tauri config through TAURI_CONFIG"],
    [/dangerousInsecureTransportProtocol|--allow-http\b/, "allows plain-HTTP updates"],
  ];
  for (const line of lines) {
    for (const [pattern, why] of bad) {
      if (pattern.test(line)) problems.push(`app-release.yml ${why}: ${line.trim()}`);
    }
  }
  // A cargo build as a command (a `run:` line or a shell line), not words in a
  // step's name or a message.
  const builds = lines.filter((line) => /^(?:-\s*run:\s*)?cargo\s+(?:--config\s+\S+\s+)?build\b/.test(line.trim()));
  if (!builds.some((line) => /--manifest-path\s+native[\\/]Cargo\.toml\b/.test(line) && /--release\b/.test(line) && /--locked\b/.test(line))) {
    problems.push("app-release.yml does not build the native shell (cargo build --manifest-path native/Cargo.toml --release --locked)");
  }
  for (const line of builds) {
    if (!/--manifest-path\s+native[\\/]Cargo\.toml\b/.test(line)) problems.push(`app-release.yml builds something other than the native shell: ${line.trim()}`);
  }
  for (const marker of [...TEST_MARKERS, WEBVIEW_MARKER]) {
    if (!text.includes(marker)) problems.push(`app-release.yml does not check the exe it ships for "${marker}"`);
  }
  if (!/native[\\/]installer[\\/]build-installer\.ps1\b/.test(text)) {
    problems.push("app-release.yml does not build the installer with native/installer/build-installer.ps1");
  }
  const signs = lines.filter((line) => /\btauri\s+signer\s+sign\b/.test(line));
  if (signs.length === 0) problems.push("app-release.yml does not sign the installer for the updater (tauri signer sign)");
  for (const line of signs) {
    if (!/--app-version\b/.test(line)) problems.push(`app-release.yml signs without --app-version, which the native updater requires (D44): ${line.trim()}`);
  }
  // The owner's go word is his approval of the job that holds the key.
  problems.push(...checkSigningJobs("app-release.yml", yaml));
  if (!/verify-updater-signature\.mjs\b/.test(text)) {
    problems.push("app-release.yml does not verify the signature against the app's key (scripts/verify-updater-signature.mjs)");
  }
  return problems;
}

/** Problems in the installer script: it carries the exe and nothing else of ours. */
export function checkInstaller(nsi) {
  const problems = [];
  const code = nsi
    .split("\n")
    .map((line) => line.replace(/^\s*;.*$/, "").trim())
    .filter(Boolean);
  const files = code.filter((line) => /^File\b/i.test(line));
  if (files.length === 0) problems.push("traybay.nsi installs no file");
  for (const line of files) {
    if (!/"?\$\{EXE_SRC\}"?\s*$/.test(line)) problems.push(`traybay.nsi installs something other than the native exe: ${line}`);
    // Written next to the running exe as traybay.exe.new, then swapped in.
    if (!/\/oname=\$\{MAIN_BINARY\}\.exe(\.new)?"/.test(line)) problems.push(`traybay.nsi installs the exe under another name: ${line}`);
  }
  if (!code.some((line) => /^!define\s+MAIN_BINARY\s+"traybay"$/.test(line))) {
    problems.push('traybay.nsi does not install the exe as traybay.exe (!define MAIN_BINARY "traybay")');
  }
  return problems;
}

/** Problems in the native crate's manifest and lockfile. */
export function checkNativeCrate(cargoToml, cargoLock) {
  const problems = [];
  const bin = cargoToml.match(/^\[\[bin\]\]\s*\nname\s*=\s*"([^"]+)"/m);
  if (!bin || bin[1] !== "traybay") problems.push(`native/Cargo.toml's exe is ${bin ? `"${bin[1]}"` : "unnamed"}, not "traybay"`);
  for (const [, name] of cargoLock.matchAll(/^name = "([^"]+)"$/gm)) {
    if (WEBVIEW_CRATES.test(name)) problems.push(`native/Cargo.lock has ${name}: the native shell links no Tauri or WebView crate`);
  }
  return problems;
}

function selfTest() {
  const goodYaml = [
    "jobs:",
    "  build:",
    "    steps:",
    "      - run: cargo build --manifest-path native/Cargo.toml --release --locked",
    "      - run: |",
    `          foreach ($marker in ${TEST_MARKERS.map((m) => `"${m}"`).join(", ")}, "${WEBVIEW_MARKER}") { }`,
    "      - run: powershell -File native\\installer\\build-installer.ps1 -Exe native\\target\\release\\traybay.exe -Out out -Version $env:VERSION",
    "  sign-real:",
    "    environment: release",
    "    steps:",
    "      - env:",
    "          TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
    '        run: app/ui/node_modules/.bin/tauri signer sign --app-version "$VERSION" "release/Traybay_${VERSION}_x64-setup.exe"',
    "      - run: node scripts/verify-updater-signature.mjs --file a --sig a.sig --pubkey-conf app/src-tauri/tauri.conf.json --version 1.0.0",
    "",
  ].join("\n");
  const goodNsi = '!define MAIN_BINARY "traybay"\nSection\n  File "/oname=${MAIN_BINARY}.exe.new" "${EXE_SRC}"\nSectionEnd\n';
  const goodToml = '[package]\nname = "traybay-native"\n\n[[bin]]\nname = "traybay"\npath = "src/main.rs"\n';
  const goodLock = 'version = 4\n\n[[package]]\nname = "slint"\n\n[[package]]\nname = "tray-icon"\n';
  const cases = [
    ["a clean workflow", checkReleaseWorkflow(goodYaml), 0],
    ["a clean installer", checkInstaller(goodNsi), 0],
    ["a clean native crate", checkNativeCrate(goodToml, goodLock), 0],
    ["the Tauri app built again", checkReleaseWorkflow(goodYaml + "  - run: ../ui/node_modules/.bin/tauri build --ci --bundles nsis\n"), 1],
    ["the test-updates feature", checkReleaseWorkflow(goodYaml.replace("--release --locked", "--release --locked --features test-updates")), 2],
    ["a feature with -F", checkReleaseWorkflow(goodYaml.replace("--release --locked", "--release --locked -F skia-software")), 1],
    ["a feature on a continuation line", checkReleaseWorkflow(goodYaml.replace("--release --locked", "--release \\\n      --locked --features skia-software")), 1],
    ["every feature", checkReleaseWorkflow(goodYaml.replace("--release --locked", "--release --locked --all-features")), 2],
    ["the test key", checkReleaseWorkflow(goodYaml + "  - run: export TRAYBAY_TEST_UPDATE_PUBKEY=abc\n"), 1],
    ["no native build", checkReleaseWorkflow(goodYaml.replace("--manifest-path native/Cargo.toml ", "")), 2],
    ["a debug build", checkReleaseWorkflow(goodYaml.replace("--release --locked", "--locked")), 1],
    ["another crate built", checkReleaseWorkflow(goodYaml + "  - run: cargo build --release --locked -p traybay-conformance\n"), 1],
    ["no test-marker check", checkReleaseWorkflow(goodYaml.replace(`"${TEST_MARKERS[1]}", `, "")), 1],
    ["no WebView check", checkReleaseWorkflow(goodYaml.replace(`, "${WEBVIEW_MARKER}"`, "")), 1],
    ["a marker only in a comment", checkReleaseWorkflow(goodYaml.replace(`, "${WEBVIEW_MARKER}"`, "").replace("steps:", `steps:\n  # ${WEBVIEW_MARKER}`)), 1],
    ["a test installer", checkReleaseWorkflow(goodYaml.replace("-Version $env:VERSION", '-Version $env:VERSION -TestName "Traybay CI"')), 1],
    ["no installer", checkReleaseWorkflow(goodYaml.replace("native\\installer\\build-installer.ps1", "other.ps1")), 1],
    ["unsigned", checkReleaseWorkflow(goodYaml.replace("tauri signer sign", "echo")), 1],
    ["signed without the version", checkReleaseWorkflow(goodYaml.replace('--app-version "$VERSION" ', "")), 1],
    ["signing without the owner's approval", checkReleaseWorkflow(goodYaml.replace("    environment: release\n", "")), 1],
    ["the approval only in a comment", checkReleaseWorkflow(goodYaml.replace("    environment: release", "    # environment: release")), 1],
    ["another environment", checkReleaseWorkflow(goodYaml.replace("environment: release", "environment: beta")), 1],
    ["the approval on another job", checkReleaseWorkflow(goodYaml.replace("    environment: release\n", "").replace("  build:\n", "  build:\n    environment: release\n")), 1],
    ["the password in a job without the approval", checkReleaseWorkflow(goodYaml.replace("    steps:\n      - run: cargo build", "    env:\n      P: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}\n    steps:\n      - run: cargo build")), 1],
    ["no job holds the key", checkSigningJobs("rc.yml", "jobs:\n  build:\n    steps:\n      - run: make\n"), 1],
    ["no migration-crash check", checkReleaseWorkflow(goodYaml.replace(`"${TEST_MARKERS[2]}", `, "")), 1],
    ["no signature check", checkReleaseWorkflow(goodYaml.replace("scripts/verify-updater-signature.mjs", "scripts/other.mjs")), 1],
    ["a config override", checkReleaseWorkflow(goodYaml + "  - run: tauri signer sign --app-version 1 --config test.json x\n"), 1],
    ["plain-HTTP updates", checkReleaseWorkflow(goodYaml + "  - run: node scripts/updater-feed.mjs --allow-http\n"), 1],
    ["sccache turned off is no config override", checkReleaseWorkflow(goodYaml.replace("cargo build", "cargo --config build.rustc-wrapper='' build")), 0],
    ["a second file in the installer", checkInstaller(goodNsi.replace("SectionEnd", '  File "/oname=WebView2Loader.dll" "loader.dll"\nSectionEnd')), 2],
    ["the exe under another name", checkInstaller(goodNsi.replace("/oname=${MAIN_BINARY}.exe.new", "/oname=traybay-native.exe")), 1],
    ["another main binary", checkInstaller(goodNsi.replace('"traybay"', '"traybay-native"')), 1],
    ["an installer with no file", checkInstaller('!define MAIN_BINARY "traybay"\n; File "/oname=${MAIN_BINARY}.exe" "${EXE_SRC}"\n'), 1],
    ["the old exe name", checkNativeCrate(goodToml.replace('name = "traybay"', 'name = "traybay-native"'), goodLock), 1],
    ["Tauri in the native tree", checkNativeCrate(goodToml, goodLock + '\n[[package]]\nname = "tauri"\n'), 1],
    ["a WebView in the native tree", checkNativeCrate(goodToml, goodLock + '\n[[package]]\nname = "wry"\n\n[[package]]\nname = "webview2-com-sys"\n'), 2],
  ];
  let failed = 0;
  for (const [name, problems, expected] of cases) {
    const ok = problems.length === expected;
    if (!ok) failed++;
    console.log(`${ok ? "ok  " : "FAIL"} ${name}: ${problems.length} problem(s), expected ${expected}${ok ? "" : `\n     ${problems.join("\n     ")}`}`);
  }
  if (failed) {
    console.error(`The release check's self-test failed (${failed} case(s)).`);
    process.exit(1);
  }
  console.log("The release check catches every bad sample.");
}

if (process.argv.includes("--self-test")) {
  selfTest();
} else {
  const read = (path) => readFileSync(join(root, path), "utf8");
  const problems = [
    ...checkReleaseWorkflow(read(".github/workflows/app-release.yml")),
    ...checkSigningJobs("rc.yml", read(".github/workflows/rc.yml")),
    ...checkInstaller(read("native/installer/traybay.nsi")),
    ...checkNativeCrate(read("native/Cargo.toml"), read("native/Cargo.lock")),
  ];
  for (const problem of problems) console.error(`::error::${problem}`);
  if (problems.length) process.exit(1);
  console.log("App release builds, checks and signs the native shell's installer, which carries traybay.exe and no Tauri or WebView code (D47).");
}

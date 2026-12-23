// Since the switch (D47) what Windows users get is the native shell, and
// nothing of the 0.6.x Tauri app or a WebView; the Tauri app is deleted
// (D71), and these checks keep it from coming back. They check:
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
// - both: they sign with the root's Tauri CLI (`node_modules/.bin/tauri`),
//   which package.json pins to one exact version (installed copies verify
//   updates against the key in its format, D71), and verify against
//   native/updater-key.pub;
// - both: the feeds that installs from before the rename read stay frozen at
//   R2 (D70): App release re-publishes R2's own latest.json, downloaded from
//   the v0.9.0 release, and never writes it from the new feed; neither
//   workflow writes beta.json;
// - .github/workflows/release.yml: it makes the release as a draft before
//   release-kit's job, and App release is what makes it public (D76); a
//   release-kit update that rewrites the file would drop that;
// - native/installer/traybay.nsi: the installer carries one file of ours, the
//   exe, installed as traybay.exe;
// - native/Cargo.toml and native/Cargo.lock: the exe is named traybay and
//   links nothing of Tauri's or a WebView's.
//
//   node native/scripts/check-release.mjs              check the repo
//   node native/scripts/check-release.mjs --self-test  check that bad inputs fail
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** The text a test build of the native shell carries (D44); a release exe must have neither. */
export const TEST_MARKERS = [
  "n8-update: loopback-http test feature compiled in",
  "TRAYBAY_TEST_FAIL_STARTS",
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

/** A workflow's lines without comments, each with the job it belongs to (undefined outside `jobs:`). */
function jobLines(yaml) {
  const result = [];
  let inJobs = false;
  let job;
  for (const raw of yaml.split("\n")) {
    const line = raw.replace(/(^|\s)#.*$/, "").trimEnd();
    if (line === "") continue;
    if (/^\S/.test(line)) {
      inJobs = /^jobs:\s*$/.test(line);
      job = undefined;
      result.push([undefined, line]);
      continue;
    }
    const header = inJobs && line.match(/^ {2}([A-Za-z0-9_-]+):\s*$/);
    if (header) {
      job = header[1];
      continue;
    }
    result.push([inJobs ? job : undefined, line]);
  }
  return result;
}

/** The updater key or its password, named in any case (expression contexts are case-insensitive). */
const KEY = /\bsecrets\s*\.\s*tauri_signing_private_key(_password)?\b/i;
/** Ways to reach a secret that a by-name check cannot follow; refused anywhere in any workflow. */
const KEY_BYPASSES = [
  [/\bsecrets\s*\[/i, "indexes secrets (secrets[...]), which a by-name check cannot follow"],
  [/\btojson\s*\(\s*secrets\b/i, "serializes every secret (toJSON(secrets))"],
  [/^\s*secrets:\s*inherit\s*$/i, "passes every secret to a called workflow (secrets: inherit)"],
];

/**
 * Problems with where a workflow can reach the updater key: every job that
 * names it (or its password) must name the environment `release`, which holds
 * the key and waits for the owner's approval; nothing may name it outside a
 * job (a workflow-level env: reaches every job) or reach every secret at once.
 * With `mustSign`, at least one job must sign with it.
 */
export function checkSigningJobs(file, yaml, mustSign = true) {
  const problems = [];
  const environment = /^ {4}environment:\s*(["']?)release\1\s*$/;
  const byJob = new Map();
  for (const [job, line] of jobLines(yaml)) {
    for (const [pattern, why] of KEY_BYPASSES) {
      if (pattern.test(line)) problems.push(`${file}: ${job ? `job ${job} ` : ""}${why}: ${line.trim()}`);
    }
    if (job === undefined) {
      if (KEY.test(line)) problems.push(`${file} names the updater key outside a job (a workflow-level env: reaches every job): ${line.trim()}`);
      continue;
    }
    if (!byJob.has(job)) byJob.set(job, []);
    byJob.get(job).push(line);
  }
  const signing = [...byJob].filter(([, lines]) => lines.some((line) => KEY.test(line)));
  if (mustSign && signing.length === 0) problems.push(`${file} has no job that signs with the updater key in the environment release`);
  for (const [name, lines] of signing) {
    if (!lines.some((line) => environment.test(line))) {
      problems.push(`${file}: job ${name} names the updater key but not "environment: release", so it would sign without the owner's approval (docs/RELEASE-APPROVAL.md)`);
    }
  }
  return problems;
}

/** The key file every release signature is verified against: the key the app builds in. */
export const APP_KEY_FILE = "native/updater-key.pub";

/**
 * Problems with how a release workflow (App release, Release candidate) signs
 * and verifies: the signer is the root's pinned Tauri CLI
 * (`node_modules/.bin/tauri`), and the signature is verified against
 * native/updater-key.pub.
 */
export function checkSigner(file, yaml) {
  const problems = [];
  const lines = commandLines(yaml);
  for (const line of lines) {
    if (/--pubkey-conf\b/.test(line)) problems.push(`${file} verifies against a Tauri config instead of ${APP_KEY_FILE}: ${line.trim()}`);
    if (/\btauri\s+signer\b/.test(line) && !/(^|[\s"'=])node_modules\/\.bin\/tauri\s+signer\b/.test(line)) {
      problems.push(`${file} signs with a Tauri CLI other than the root's pinned one (node_modules/.bin/tauri): ${line.trim()}`);
    }
  }
  const verifies = lines.filter((line) => /verify-updater-signature\.mjs\b/.test(line) || /^pubkey=/.test(line.trim()));
  if (!verifies.some((line) => line.includes(APP_KEY_FILE))) {
    problems.push(`${file} never verifies a signature against the app's key (${APP_KEY_FILE})`);
  }
  return problems;
}

/** Problems with the signer's pin in the root package.json: one exact version, so the signature format cannot drift. */
export function checkSignerPin(packageJson) {
  const version = JSON.parse(packageJson).devDependencies?.["@tauri-apps/cli"];
  if (version === undefined) return ["package.json has no @tauri-apps/cli devDependency, the signer the release workflows use"];
  if (!/^\d+\.\d+\.\d+$/.test(version)) return [`package.json pins @tauri-apps/cli as "${version}", not one exact version`];
  return [];
}

/** R2, the stepping stone: the last release that carries the move from the old name (D70). */
export const STEPPING_STONE = "v0.9.0";

/**
 * Problems with the feeds that installs from before the rename read
 * (docs/NATIVE-SWITCH.md, "Update feeds per system"; D70): `latest.json` is
 * frozen at R2, so App release (`carriesLatest`) re-publishes R2's own copy,
 * downloaded from the stepping-stone release, and no workflow writes it from
 * anything else; `beta.json` is never written at all. Commands only.
 */
export function checkFrozenFeeds(file, yaml, carriesLatest) {
  const problems = [];
  const lines = commandLines(yaml);
  const latest = /(^|[^\w.-])latest\.json\b/;
  const beta = /(^|[^\w.-])beta\.json\b/;
  const download = new RegExp(`\\bgh\\s+release\\s+download\\s+["']?${STEPPING_STONE.replace(/\./g, "\\.")}["']?\\s.*--pattern\\s+["']?latest\\.json\\b`);
  for (const line of lines) {
    if (beta.test(line)) problems.push(`${file} names beta.json, which stays frozen (D70): ${line.trim()}`);
    if (!latest.test(line)) continue;
    if (!carriesLatest) {
      problems.push(`${file} names latest.json, which only App release re-publishes, as R2's copy (D70): ${line.trim()}`);
    } else if (/updater-feed\.mjs\b/.test(line) || (/\btraybay-windows\.json\b/.test(line) && !/^for\s+feed\s+in\b/.test(line.trim()))) {
      problems.push(`${file} writes latest.json from the new feed instead of R2's frozen copy (D70): ${line.trim()}`);
    }
  }
  if (carriesLatest && !lines.some((line) => download.test(line))) {
    problems.push(`${file} does not re-publish R2's latest.json (gh release download ${STEPPING_STONE} --pattern latest.json), so installs from before the rename lose the stepping stone (D70)`);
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

/**
 * Problems with who sees a release before the owner approves it (D76):
 * release.yml must make a draft before release-kit's job, which would
 * otherwise publish the release itself, and app-release.yml must be what
 * makes it public, after the approval.
 */
export function checkDraftFirst(release, appRelease) {
  const problems = [];
  const kit = jobLines(release).filter(([job]) => job === "release").map(([, line]) => line.trim());
  if (!commandLines(release).some((line) => /\bgh\s+release\s+create\b.*\s--draft\b/.test(line)) || !kit.includes("needs: draft")) {
    problems.push("release.yml does not make a draft release (job draft) before release-kit's job, so the release would be public before the owner approves it (D76)");
  }
  const publishes = jobLines(appRelease).filter(([, line]) => /\bpublish-release\.mjs\b/.test(line)).map(([job]) => job);
  if (publishes.length !== 1 || !jobLines(appRelease).some(([job, line]) => job === publishes[0] && /^ {4}needs:.*\bsign-real\b/.test(line))) {
    problems.push("app-release.yml does not make the release public (scripts/publish-release.mjs) in one job that needs sign-real, the owner's approval (D76)");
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
    '        run: node_modules/.bin/tauri signer sign --app-version "$VERSION" "release/Traybay_${VERSION}_x64-setup.exe"',
    "      - run: node scripts/verify-updater-signature.mjs --file a --sig a.sig --pubkey native/updater-key.pub --version 1.0.0",
    "",
  ].join("\n");
  const goodFeed = goodYaml
    + "      - run: |\n"
    + "          gh release download v0.9.0 --repo \"$GITHUB_REPOSITORY\" --dir stepping-stone --pattern latest.json\n"
    + "          cp stepping-stone/latest.json app-release/latest.json\n"
    + "          for feed in traybay-windows.json latest.json; do curl -fsSL x; done\n";
  const goodNsi = '!define MAIN_BINARY "traybay"\nSection\n  File "/oname=${MAIN_BINARY}.exe.new" "${EXE_SRC}"\nSectionEnd\n';
  const goodToml = '[package]\nname = "traybay-native"\n\n[[bin]]\nname = "traybay"\npath = "src/main.rs"\n';
  const goodLock = 'version = 4\n\n[[package]]\nname = "slint"\n\n[[package]]\nname = "tray-icon"\n';
  const goodDraft = "jobs:\n  draft:\n    steps:\n      - run: gh release create \"$TAG\" --draft --verify-tag\n  release:\n    needs: draft\n    uses: kit\n";
  const goodPublish = "jobs:\n  publish:\n    needs: [check, sign-real, feed]\n    steps:\n      - run: node scripts/publish-release.mjs --tag x --dir y\n";
  const cases = [
    ["a draft until the approval", checkDraftFirst(goodDraft, goodPublish), 0],
    ["release.yml as release-kit writes it", checkDraftFirst("jobs:\n  release:\n    uses: kit\n", goodPublish), 1],
    ["a release made public at once", checkDraftFirst(goodDraft.replace(" --draft", ""), goodPublish), 1],
    ["release-kit not waiting for the draft", checkDraftFirst(goodDraft.replace("    needs: draft\n", ""), goodPublish), 1],
    ["public without the approval", checkDraftFirst(goodDraft, goodPublish.replace("sign-real, ", "")), 1],
    ["never made public", checkDraftFirst(goodDraft, goodPublish.replace("publish-release", "other")), 1],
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
    ["another workflow need not sign", checkSigningJobs("ci.yml", "jobs:\n  build:\n    steps:\n      - run: make\n", false), 0],
    ["the key in lower case without the approval", checkReleaseWorkflow(goodYaml.replace("    environment: release\n", "").replace("secrets.TAURI_SIGNING_PRIVATE_KEY", "secrets.tauri_signing_private_key")), 1],
    ["the key in mixed case without the approval", checkSigningJobs("ci.yml", "jobs:\n  x:\n    env:\n      K: ${{ Secrets.Tauri_Signing_Private_Key }}\n", false), 1],
    ["secrets[...] indexing", checkSigningJobs("ci.yml", "jobs:\n  x:\n    steps:\n      - run: echo ${{ secrets['TAURI_SIGNING_PRIVATE_KEY'] }}\n", false), 1],
    ["a computed secrets[...] index", checkSigningJobs("ci.yml", "jobs:\n  x:\n    steps:\n      - run: echo ${{ secrets[format('TAURI_{0}', 'X')] }}\n", false), 1],
    ["toJSON(secrets)", checkSigningJobs("ci.yml", "jobs:\n  x:\n    env:\n      ALL: ${{ toJSON(secrets) }}\n", false), 1],
    ["tojson( Secrets ) in another case", checkSigningJobs("ci.yml", "jobs:\n  x:\n    env:\n      ALL: ${{ tojson( Secrets ) }}\n", false), 1],
    ["secrets: inherit", checkSigningJobs("ci.yml", "jobs:\n  x:\n    uses: ./.github/workflows/other.yml\n    secrets: inherit\n", false), 1],
    ["a workflow-level env naming the key", checkSigningJobs("ci.yml", "env:\n  K: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}\njobs:\n  x:\n    steps:\n      - run: make\n", false), 1],
    ["a bypass only in a comment", checkSigningJobs("ci.yml", "jobs:\n  x:\n    steps:\n      # secrets: inherit, toJSON(secrets), secrets['X']\n      - run: make\n", false), 0],
    ["the frozen stepping stone", checkFrozenFeeds("app-release.yml", goodFeed, true), 0],
    ["a release workflow that writes no old feed", checkFrozenFeeds("rc.yml", goodYaml, false), 0],
    ["the old feeds only in comments", checkFrozenFeeds("rc.yml", goodYaml.replace("steps:", "steps:\n      # no latest.json, beta.json is never touched"), false), 0],
    ["the new feed copied to latest.json", checkFrozenFeeds("app-release.yml", goodFeed + "          cp app-release/traybay-windows.json app-release/latest.json\n", true), 1],
    ["latest.json written by the feed script", checkFrozenFeeds("app-release.yml", goodFeed + "          node scripts/updater-feed.mjs --version 1.0.0 --out a --feed-name latest.json\n", true), 1],
    ["R2's copy not re-published", checkFrozenFeeds("app-release.yml", goodYaml, true), 1],
    ["latest.json from a later release", checkFrozenFeeds("app-release.yml", goodFeed.replace("download v0.9.0", "download v0.10.0"), true), 1],
    ["latest.json from the release itself", checkFrozenFeeds("app-release.yml", goodFeed.replace("download v0.9.0", 'download "$TAG"'), true), 1],
    ["beta.json written by App release", checkFrozenFeeds("app-release.yml", goodFeed + "          cp a.json beta.json\n", true), 1],
    ["beta.json replaced by Release candidate", checkFrozenFeeds("rc.yml", goodYaml + "      - run: gh release upload beta beta.json --clobber\n", false), 1],
    ["latest.json written by Release candidate", checkFrozenFeeds("rc.yml", goodYaml + "      - run: cp feed.json latest.json\n", false), 1],
    ["the new beta feed is not beta.json", checkFrozenFeeds("rc.yml", goodYaml + "      - run: gh release upload beta traybay-beta-windows.json beta-1.0.0.json\n", false), 0],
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
    ["a clean signer", checkSigner("app-release.yml", goodYaml), 0],
    ["a signer from another folder", checkSigner("rc.yml", goodYaml.replace("node_modules/.bin/tauri", "tools/x/node_modules/.bin/tauri")), 1],
    ["a signer from npx", checkSigner("rc.yml", goodYaml.replace("node_modules/.bin/tauri", "npx tauri")), 1],
    ["the key from a Tauri config", checkSigner("app-release.yml", goodYaml.replace("--pubkey native/updater-key.pub", "--pubkey-conf tauri.conf.json")), 2],
    ["verified against another key", checkSigner("app-release.yml", goodYaml.replace("native/updater-key.pub", "other.pub")), 1],
    ["the app's key through a variable", checkSigner("rc.yml", goodYaml.replace("--pubkey native/updater-key.pub", '--pubkey "$pubkey"') + "      - run: |\n          pubkey=native/updater-key.pub\n"), 0],
    ["an exact signer pin", checkSignerPin('{"devDependencies":{"@tauri-apps/cli":"2.12.4"}}'), 0],
    ["a caret signer pin", checkSignerPin('{"devDependencies":{"@tauri-apps/cli":"^2.12.4"}}'), 1],
    ["no signer", checkSignerPin('{"devDependencies":{}}'), 1],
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
  // Every workflow: only App release and Release candidate must sign, and no
  // other may reach the key at all except from a job in the environment.
  const workflows = readdirSync(join(root, ".github", "workflows")).filter((name) => /\.ya?ml$/.test(name) && name !== "app-release.yml");
  const problems = [
    ...checkReleaseWorkflow(read(".github/workflows/app-release.yml")),
    ...checkSigner("app-release.yml", read(".github/workflows/app-release.yml")),
    ...checkSigner("rc.yml", read(".github/workflows/rc.yml")),
    ...checkFrozenFeeds("app-release.yml", read(".github/workflows/app-release.yml"), true),
    ...checkFrozenFeeds("rc.yml", read(".github/workflows/rc.yml"), false),
    ...checkDraftFirst(read(".github/workflows/release.yml"), read(".github/workflows/app-release.yml")),
    ...checkSignerPin(read("package.json")),
    ...workflows.flatMap((name) => checkSigningJobs(name, read(`.github/workflows/${name}`), name === "rc.yml")),
    ...checkInstaller(read("native/installer/traybay.nsi")),
    ...checkNativeCrate(read("native/Cargo.toml"), read("native/Cargo.lock")),
  ];
  for (const problem of problems) console.error(`::error::${problem}`);
  if (problems.length) process.exit(1);
  console.log("App release builds, checks and signs the native shell's installer, which carries traybay.exe and no Tauri or WebView code (D47).");
}

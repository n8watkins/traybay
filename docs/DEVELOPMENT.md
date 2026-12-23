# Development

How to build, test and run Traybay from source.
What an app has to do to work with Traybay is in the [contract](../spec/contract-v3.md), and why things are the way they are is in [DECISIONS.md](DECISIONS.md).

## Layout

```text
spec/
  contract-v3.md     the contract: manifest, status protocol, vocabulary, resources, ownership, security, lease
  schema/            its JSON Schemas (normative for the shape of every document)
  examples/          manifests for VoiceDock, N8 Commentary, N8 Hotkeys and Lead Scraper
  fixtures/          valid and invalid documents every implementation is tested against
crates/
  traybay-contract/      the contract's Rust types and validation (contract 3)
  traybay-conformance/   the conformance kit: the traybay-contract CLI (check, probe, the test tray)
                         and traybay-fake-module (contract 3 only)
  traybay-platform/      the OS layer: process snapshots, Job Objects, memory, GPU counters,
                         start at sign-in, toasts, single instance
  traybay-core/          the host without a window: discovery, intent, supervision, status,
                         ownership, the lease, settings; tested against the fake module
native/              the app (traybay.exe): tray icon, menu and a Slint window around the host,
                     its updater, its NSIS installer and its end-to-end tests
native-web-demo/     the app's own window built for the browser, on sample data
scripts/             the text check and the release workflows' scripts
tools/icons/         the Traybay icon and the script that makes every icon from it
docs/                these documents
```

The libraries in `crates/`, the app in `native/` and the web demo in `native-web-demo/` are three Cargo workspaces with a lockfile each.

## Build and check

You need Rust (the version in `rust-toolchain.toml`, installed by rustup on first use) and Node 22 or later.

```bash
npm install            # release-kit, the signer and the git hooks
npm run lint           # cargo fmt --check, clippy with warnings as errors, the text and name check
npm test               # every test in the root workspace
npm run check:native   # the app's format, lint and tests, and the release workflow checks
```

`npm run lint` and `npm test` do not compile the app: run `npm run check:native` when you change `native/`.
On Linux the app needs the GTK, AppIndicator, fontconfig and xkbcommon development packages that the Native job in `.github/workflows/ci.yml` installs.
Parts of the code (Job Objects, process and GPU counters) compile only on Windows, which CI covers.

Commits follow Conventional Commits and land through pull requests: see [RELEASING.md](../RELEASING.md) and [AGENTS.md](../AGENTS.md).

## Run your own build

The app runs on Windows:

```bash
cargo build --manifest-path native/Cargo.toml --release
TRAYBAY_HOME=C:\tmp\tb native\target\release\traybay.exe   # in folders of its own
```

With `TRAYBAY_HOME` it never touches the installed Traybay: its folders, its sign-in entry or its apps, and it installs no update unless a test names its own feed (`TRAYBAY_UPDATE_FEED`).
Without `TRAYBAY_HOME`, a build that is not the installed `traybay.exe` refuses to start and says to set it.
`--real-home` makes it use your real folders anyway, own the sign-in entry and install updates, as the installed app does.

## Command-line switches

| Switch | What it does |
| --- | --- |
| (none) | Starts Traybay, or opens the window of the one already running. |
| `--show` | Opens the window. |
| `--hide` | Closes the running Traybay's window. |
| `--exit` (or `-Exit`) | Ends the running Traybay; apps keep running. |
| `--stop-app <id>` | Asks the running Traybay to stop an app, and returns once it has stopped. |
| `--start-app <id>` | Asks the running Traybay to start an app. |
| `--real-home` | Lets a copy that is not installed use your real folders. |
| `--autostart` | Marks a start at sign-in. |
| `--restart-after <pid>` | Waits for that process to end first (Restart Traybay). |
| `--install-update` | Test builds only: installs the update once started. |
| `--gallery`, `--gallery-png <folder>` | Debug builds only: the widget gallery instead of Traybay ([native/ui/README.md](../native/ui/README.md)). |

`--exit`, `--hide`, `--stop-app` and `--start-app` work from any copy of the exe.
Unknown switches are ignored.

An app's installer can run `traybay --stop-app <id>` before it replaces the app's files.
The app then stays stopped until `traybay --start-app <id>` or the user starts it (D68 in [DECISIONS.md](DECISIONS.md)).
`traybay.exe` is a windowed program, so a script waits for it with `Start-Process -Wait -PassThru` and reads `ExitCode`.

| Exit code | Meaning |
| --- | --- |
| 0 | Done (or it already was). |
| 1 | The app did not stop or start (the reason is on standard error), or Traybay could not start its window system. |
| 2 | No valid app id, or no home folder. |
| 3 | This copy is not the installed one and was started without `TRAYBAY_HOME` or `--real-home`. |
| 4 | Traybay is not running; nothing changed. |
| 5 | No app with that id. |
| 6 | Traybay did not take the request or did not answer in time. |
| 101 | Traybay crashed. |

## Test switches

| Variable | What it does |
| --- | --- |
| `TRAYBAY_HOME` | Puts everything under one folder. |
| `TRAYBAY_RUN_DIR`, `TRAYBAY_MODULES_DIR` | Override the two folders apps share (contract section 2). |
| `TRAYBAY_UPDATE_FEED` | Replaces the update feed. |
| `TRAYBAY_THEME` | `light`, `dark` or `contrast`. |
| `TRAYBAY_NO_ACTIVATE` | The window never takes the focus. |
| `TRAYBAY_RENDERER` | `software` or `skia-software`, for measuring (needs `--features skia-software`). |

## Fixtures, golden images and the fake app

- `spec/fixtures/` holds documents that must pass or fail validation; see [spec/README.md](../spec/README.md).
- `native/fixtures/*.json` are the window's sample snapshots, kept by hand; the window's tests, its gallery and the web demo read them.
- `native/tests/goldens/` holds the window's golden images; `TRAYBAY_UPDATE_GOLDENS=1 cargo test --manifest-path native/Cargo.toml` rewrites them.
- `traybay-fake-module` stands in for a real app; see the [conformance kit](../crates/traybay-conformance/README.md).
- `native/tests/e2e/` and `native/tests/update/` drive the window and the updater on a Windows runner; CI runs them.
- `native/scripts/shots.ps1` and `measure.ps1` take pictures and memory figures of a release build.

## The web demo

`native-web-demo/build-web-demo.sh` builds it, and `npm test` in that folder drives it in headless Chromium.
The script's header lists what it needs.
A pull request that adds a feature people see also shows it in the demo, or says why it cannot (D75).

## The installer

`native/installer/build-installer.ps1 -Exe <traybay.exe> -Out <folder>` makes the installer with NSIS 3.11 from `native/installer/traybay.nsi`.
It installs for one user into `%LOCALAPPDATA%\Programs\Traybay`, without administrator rights; the header of `traybay.nsi` lists its switches.
`-TestName` builds one under another name everywhere, so it never touches a real install, and `verify-installer.ps1` checks it in CI.
After each release, the App release workflow (`.github/workflows/app-release.yml`) builds, signs and publishes the installer with the update feed (see [MAINTAINING.md](MAINTAINING.md)).

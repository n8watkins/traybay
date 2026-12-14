# Traybay

One tray for Windows that hosts independent local apps through an open contract.

An app that implements the contract installs a small manifest, reports its status and what it costs in memory and CPU, and runs on its own with its own tray icon.
When Traybay runs, it picks the app up, shows it in one hub with every other app, and the app's own icon steps aside.
Nothing is installed without the user asking.

Traybay shows what its apps cost, not the whole PC's memory; for that, use a system monitor.
Earlier versions turned the tray dot amber or red when the PC ran low on memory, had a "Low memory notifications" setting and showed the PC's free memory in "Details"; all three are gone.
Apps that ask for it still get told when memory runs low, so they can free some.

## Where Traybay runs

Traybay is a Windows app, made with Slint, with no web view, so it uses little memory: its window measured about 5 MB, against 66 MB for the web view app of 0.6.x.

Traybay hosts apps on contract 3 only: an app still on contract 2 runs on its own, with its own tray icon, until it has its contract 3 release.
A copy from before 0.8.0 updates to 0.9.0 first, which moves its settings and its install over, and from there to the current release.

Traybay is a Windows app.
There are no macOS or Linux versions, and none are planned.

## Updates

Traybay looks for a newer version a minute after it starts and then once a day; "Check now" in Settings looks at once.
Every update is checked against Traybay's signing key before it runs, and an update that fails the check is never run.

Settings has one choice, **Updates**:

- **Install automatically** (the default): an update is downloaded and checked in the background and kept ready, then installed the next time Traybay starts, at sign-in or when you start it yourself.
  It installs silently, before Traybay opens anything, and never while Traybay runs, so nothing takes the focus from a full-screen game.
  The apps Traybay shows keep running.
- **Ask me**: Traybay shows the update in its window and tray menu, and nothing installs until you click Install.
- **Off**: Traybay never looks for updates.

Whenever an update is known, "Install now" installs it at once, whatever the choice.
If an update kept ready does not install, the version you had starts as usual, the window says so with "Try again", and that version is not tried again by itself.
"Beta versions" works with all three choices, and safe mode still installs a newer version after two failed starts, even with Updates off.

**Update notifications** (on by default, separate from the notifications about problems) says once when an update is ready and once when it has installed.

## Status

This repository is being built in phases.

| Phase | What | State |
|---|---|---|
| 1 | The contract: specification, JSON Schema, fixtures and a conformance kit | Done (contract 3 since 0.8.0) |
| 2 | The host core and tray on Windows: discovery, supervision in Job Objects, status, lease, menu, window | Done |
| 3 | Measurement: CPU, memory, GPU, history, alerts, memory pressure, demand rules | Done |
| 4 | The hub: every app with its own icon, panels, status details, settings, resource history; placed at the icon on every taskbar edge; keyboard, screen readers, High Contrast | Done |
| 5 | Checks and opt-in setup, self-update | Self-update done; checks and setup next |
| 11, 12 | macOS and Linux | Not planned |

## Layout

```text
spec/
  contract-v3.md     the contract: manifest, status protocol, vocabulary, resources, ownership, security, lease
  schema/            its JSON Schemas (normative for the shape of every document)
  examples/          manifests for VoiceDock, Commentary, Hotkeys and Lead Scraper
  fixtures/          valid and invalid documents every implementation is tested against
crates/
  traybay-contract/      the contract's Rust types and validation (contract 3)
  traybay-conformance/   the conformance kit: the traybay-contract CLI (check, probe, the test tray)
                         and traybay-fake-module (contract 3 only)
  traybay-platform/      the OS layer: process snapshots, Job Objects, memory, GPU counters,
                         start at sign-in, toasts, single instance
  traybay-core/          the host without a window: discovery, intent, supervision, status,
                         ownership, the lease, settings; tested against the fake module
native/                  the app (traybay.exe): tray icon, menu and a Slint window around the
                         host, its updater, and its NSIS installer
docs/
  DECISIONS.md       why things are the way they are
  NATIVE-SWITCH.md   the plan of the native switch and the rename
tools/
  icons/             the Traybay icon and the script that makes every icon from it
```

Start with [`spec/contract-v3.md`](spec/contract-v3.md).
To make an app follow the contract, use the [conformance kit](crates/traybay-conformance/README.md).

## Development

Needs Rust (the version in `rust-toolchain.toml`, installed by rustup on first use) and Node 22 or later.

```bash
npm install          # release-kit and the git hooks
npm run lint         # cargo fmt --check, clippy with warnings as errors, the text and name check
npm test             # every test in the workspace
npm run check:native # the native app's format, lint and tests (a Cargo workspace of its own)
```

The app, on Windows:

```bash
cargo build --manifest-path native/Cargo.toml --release
TRAYBAY_HOME=C:\tmp\tb native\target\release\traybay.exe   # in folders of its own
```

With `TRAYBAY_HOME` it never touches the installed Traybay: its folders, its sign-in entry, its apps, and it installs no update unless a test names its own feed (`TRAYBAY_UPDATE_FEED`).
Without `TRAYBAY_HOME`, a build that is not the installed `traybay.exe` refuses to start and says to set it; `--real-home` makes it use your real folders anyway, own the sign-in entry and install updates, as the installed app does.
`traybay --exit` ends a running Traybay (apps keep running) and `traybay --hide` closes its window, from any copy of the exe, and starting it again (or with `--show`) opens the window.
An app's installer can run `traybay --stop-app <id>` before it replaces the app's files: it returns once the app has stopped, and the app stays stopped until `traybay --start-app <id>` or the user starts it (exit codes in [D68](docs/DECISIONS.md); 4 means Traybay is not running and nothing changed).
`traybay.exe` is a windowed program, so a script waits for it with `Start-Process -Wait -PassThru` and reads `ExitCode`.
`native/installer/build-installer.ps1` makes the installer; after each release, the App release workflow (`.github/workflows/app-release.yml`) builds, signs and publishes it with the update feed.

The window's sample snapshots in `native/fixtures/*.json` are kept by hand; the window's tests, its gallery and the web demo read them.

The Tauri app of 0.6.x is gone from the repository (D71); it is in the git history.
One piece of Tauri stays on purpose: the release workflows sign every installer with the Tauri CLI (`@tauri-apps/cli`, pinned in `package.json`) and its updater key format.
Every installed Traybay checks an update's signature against that key (`native/updater-key.pub`), so changing the signer or the key would stop installed copies from updating.
Do not remove it.

Commits follow Conventional Commits and land through pull requests; see [RELEASING.md](RELEASING.md) and [AGENTS.md](AGENTS.md).

## Built with

Traybay's interface is built with [Slint](https://slint.dev), used under the Slint Royalty-free Desktop, Mobile, and Web Applications License v2.0.
See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<a href="https://slint.dev">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/slint/MadeWithSlint-logo-dark.svg">
    <img src="docs/media/slint/MadeWithSlint-logo-light.svg" alt="#MadeWithSlint" width="160">
  </picture>
</a>

## License

[MIT](LICENSE)

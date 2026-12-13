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

Traybay was called N8 Tray until 0.8.0.
An installed copy from before the rename updates to Traybay like any other update, once:

- Traybay installs into `%LOCALAPPDATA%\Programs\Traybay`, with its own Installed-apps entry and Start menu shortcut, and removes the old ones.
- Its first start moves your settings, history and logs to `%LOCALAPPDATA%\Traybay` and takes over the sign-in entry.
- Then the old data folder goes to the Recycle Bin, as long as it holds only the old install's own files.
  If anything else is left in it (an app not yet updated, a file of yours), the folder stays and Details names what is left; once that is moved out, the next start removes the folder.
- Hosted apps keep running.
  Traybay hosts apps on contract 3 only: an app still on contract 2 runs on its own, with its own tray icon, until it has its contract 3 release.
- Windows remembers tray icons by the program's path, so you may have to drag Traybay's icon out of the taskbar's overflow once.
- Windows treats Traybay as a new sender of notifications, with the default settings, once.

Traybay is a Windows app.
There are no macOS or Linux versions, and none are planned.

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
                         ownership, the lease, settings; tested against the fake module;
                         migrate/ the move from installs before the rename and the
                         removal of their old data folder (until R3)
native/                  the app (traybay.exe): tray icon, menu and a Slint window around the
                         host, its updater, and its NSIS installer
app/                     the Tauri app, the 0.6.x shell: kept as the rollback build until
                         the switch is confirmed, then deleted; no longer released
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
`TRAYBAY_OLD_HOME` points the move from before the rename at an old data folder of its own (tests); without it, a home of its own never reads or removes the real one.
Without `TRAYBAY_HOME`, a build that is not the installed `traybay.exe` refuses to start and says to set it; `--real-home` makes it use your real folders anyway, own the sign-in entry and install updates, as the installed app does.
`traybay --exit` ends a running Traybay (apps keep running) and `traybay --hide` closes its window, from any copy of the exe, and starting it again (or with `--show`) opens the window.
An app's installer can run `traybay --stop-app <id>` before it replaces the app's files: it returns once the app has stopped, and the app stays stopped until `traybay --start-app <id>` or the user starts it (exit codes in [D63](docs/DECISIONS.md); 4 means Traybay is not running and nothing changed).
`traybay.exe` is a windowed program, so a script waits for it with `Start-Process -Wait -PassThru` and reads `ExitCode`.
`native/installer/build-installer.ps1` makes the installer; after each release, the App release workflow (`.github/workflows/app-release.yml`) builds, signs and publishes it with the update feed.

The Tauri app (the rollback build until it is deleted) embeds its window, so build the window before Cargo builds the app:

```bash
npm ci --prefix app/ui && npm run build --prefix app/ui
cargo build --workspace
```

`npm run fixtures:json --prefix app/ui` rewrites `native/fixtures/*.json` from `app/ui/preview/fixtures.ts`.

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

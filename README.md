# Traybay

Traybay is one tray icon for Windows that shows your local apps in one window, with what each one costs in memory and CPU, and lets you start and stop them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/traybay-hub-dark.png">
  <img src="docs/media/traybay-hub-light.png" alt="Traybay's window: three apps, each with its state, memory, CPU and a Start or Stop button" width="380">
</picture>

## What it does

- Shows every app that works with Traybay in one window, each with its own icon and state.
- Starts, stops and restarts those apps, and can start them when Traybay starts.
- Measures what each app uses (memory, CPU and graphics), keeps a history, and warns you when an app goes over a limit.
- Tells apps that ask for it when the PC runs low on memory, so they can free some.
- Each app stays independent: it runs on its own with its own tray icon, and that icon steps aside while Traybay shows the app.
- Does not install apps or their dependencies for you.

Traybay shows what its apps cost, not the memory of the whole PC.
For that, use a system monitor.

It is a native Windows app with no web view, so it uses little memory: its window measured about 5 MB.

## Install

1. Download `Traybay_<version>_x64-setup.exe` from the [latest release](https://github.com/n8watkins/traybay/releases/latest).
2. Run it.
   It installs for your Windows account only and needs no administrator rights.
3. Open Traybay from the Start menu and look for its icon in the tray.

The installer is not code signed, so Windows SmartScreen may warn you.
If it does, choose "More info" and then "Run anyway".
Each release also lists the installer's SHA-256 checksum.

To remove Traybay, open Windows Settings, then Apps, then Installed apps, and uninstall "Traybay".
Your apps are not removed.
Traybay's settings and history, and the apps' manifests, stay in `%LOCALAPPDATA%\Traybay`.

## Requirements

Windows on a 64-bit (x64) PC.
There are no macOS or Linux versions, and none are planned.

## Which apps work with it

Traybay is empty until an app that works with it is installed.
An app works with Traybay when it follows version 3 of Traybay's contract ("contract 3").
An app still on contract 2 runs on its own, with its own tray icon, until it has a contract 3 release.

Contract 3 apps include [VoiceDock](https://github.com/n8watkins/voicedock), [N8 Commentary](https://github.com/n8watkins/n8commentary) and [N8 Hotkeys](https://github.com/n8watkins/n8hotkeys).
Each is installed separately from Traybay, with the steps in its own repository.

## Updates

Traybay looks for a newer version a minute after it starts and then once a day, and "Check now" in Settings looks at once.
Every update is checked against Traybay's signing key, and one that fails the check is never run.

Settings has one choice, **Updates**:

- **Install automatically** (the default): the update is downloaded in the background and installed the next time Traybay starts, never while it is running.
  Your apps keep running.
- **Ask me**: Traybay shows the update, and nothing installs until you click Install.
- **Off**: Traybay never looks for updates.

"Install now" installs a known update at once, whatever the choice.
If an update does not install, the version you had starts as usual and the window offers "Try again".
"Beta versions" gives you release candidates and works with all three choices.
After two failed starts, Traybay installs a newer version even with Updates off.
**Update notifications**, on by default, tell you once when an update is ready and once when it has installed.

A copy from before 0.8.0 updates to 0.9.0 first, which moves its settings and install over, and from there to the current release.

## Make your app work with Traybay

An app installs a small manifest, reports its status and what it uses, and needs no code from Traybay.
Read the [contract](spec/contract-v3.md) (the [spec folder](spec/README.md) has its schemas and examples), then check your app with the [conformance kit](crates/traybay-conformance/README.md).

## Build from source

You need Rust (rustup installs the version in `rust-toolchain.toml`) and Node 22 or later.

```bash
npm install                                               # release tooling and git hooks
cargo build --manifest-path native/Cargo.toml --release   # the app, on Windows
```

A copy you build yourself needs a folder of its own, so it cannot touch an installed Traybay: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Documentation

| Document | What is in it |
| --- | --- |
| [Contract](spec/contract-v3.md) | What an app does to work with Traybay. |
| [Development](docs/DEVELOPMENT.md) | Layout, building, testing, command-line switches, the installer. |
| [Maintaining](docs/MAINTAINING.md) | What runs by itself, what waits for a person, what must never be lost. |
| [Releasing](RELEASING.md) | How a release is cut. |
| [Release approval](docs/RELEASE-APPROVAL.md) | How the owner approves a release. |
| [Decisions](docs/DECISIONS.md) | Why things are the way they are. |
| [Changelog](CHANGELOG.md) | What changed in each release. |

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

# The native switch and the Traybay rename

**History:** this is the plan of work that is finished; for how things are today see [README.md](../README.md), [DEVELOPMENT.md](DEVELOPMENT.md) and [DECISIONS.md](DECISIONS.md).

> **2026-12-01: Traybay is Windows-only (D46).**
> The owner dropped the Tauri app for macOS and Linux: "can't we just drop the tauri element of traybay and just make this a windows only thing and speedline this".
> This supersedes the 2026-11-29 plan below to ship the Tauri app on macOS and Linux.
> Section 3's macOS and Linux shell work, section 4 "First macOS and Linux releases", lane M1 `tauri-catch-up` (not started), lane M2 `bundles` (already merged in #79; its jobs are deleted by lane 5), M3 `parity-list` upkeep, 5a `shell-common`, 5b `feeds-per-system`, 4c `first-mac-linux` and the macOS and Linux parts of `site-copy` are **cut**.
> The text of those parts stays below, marked "Cut", as a record only.
> Traybay is a Windows app.
> There are no macOS or Linux versions, and none are planned (D53, 2026-12-07).
> **2026-12-07: the old-install upgrade test is gone (D54).**
> The owner: "no one has used the old version so lets just focus on the end result i think we can get rid of this bridge ci as long as all of this works".
> CI no longer has the Bridge (Windows) jobs, and `native/tests/bridge/` is deleted.
> Every passage below that describes the Bridge job, the bridge test or a pull request waiting for it is the record of what was built, not what CI runs now.
> A beta candidate is gated on "CI result", "Native (windows-latest)", "Native window (Windows)" and "Native update (Windows)" instead.
> The runtime contract 2 bridge in `crates/traybay-core/src/legacy/`, which hosts the owner's four existing apps, is a different thing and stays.
> **2026-12-07: the contract 2 bridge is gone (R2, lane `end-bridge`, D56).**
> The owner: "remove the bridge", once all four of his apps were on contract 3 and installed on his PC.
> `crates/traybay-core/src/legacy/`, `traybay-fake-module-v2`, `spec/v2/` and every call of the bridge in the host are deleted; Traybay hosts contract 3 apps only.
> The move's step 4 (the old `apps` and `tools`) is now done by the first start itself, and the old data folder goes to the Recycle Bin once it holds only the old install's own files (section 5, "What R2 does").
> Where the text below describes the bridge as running, it is the record of R1.
>
> The `rc-channel`, `switch`, `contract-v3`, `rename` lanes and the app lanes A1 to A4 stay.
> Lane 5 `retire-tauri-windows` now deletes the whole Tauri app (`app/`) and its CI jobs.

This is the plan for three things: N8 Tray's native Slint window replacing the Tauri app on Windows, the rename to Traybay, and the release machinery that makes all of it safe.
It is a plan, not the build: nothing here is done yet unless it says so.
It follows the owner's approved plan (stages 2 to 5) and the defaults he has already taken; his choices on the points that were open, all taken on 2026-11-30, are in "Decisions for the owner" at the end.
Where this document still mentions macOS or Linux, it is describing the earlier plan and the part is marked "Cut".

The owner's decision of 2026-11-29 set the shape: Windows gets the native Slint app, and macOS and Linux keep the Tauri app, as Traybay.
Superseded on 2026-12-01: Traybay is Windows-only, and the Tauri app is deleted after the switch is confirmed (owner step 6).

His second decision of that day sets the rename: "Everything should be renamed. Nothing should be n8tray. n8 tray is dead."
So the rename covers the data folders, the contract (which becomes contract 3), its crates and tools, and the owner's four apps that use the contract, on all three systems, with the old name left only in migration code that is later removed, and in history.

File references are to main as of db738f5.
If main has moved when you start a lane, check the references you rely on first.

## Where things stand

- The native shell is `native/` (D33 to D37 in `docs/DECISIONS.md`), a Cargo workspace of its own that builds `n8tray.exe` (`n8tray-native.exe` until lane `switch`, D47).
  All six screens are merged (hub, app panel, all apps, status details, resource history, settings and about).
- Measured on the owner's PC, the native shell costs about 3 MB closed and 5 to 6.6 MB open, against about 66 MB more for today's Tauri window (D33).
- The Tauri app (`app/src-tauri`, `app/ui`) is what ships, on Windows only: version 0.6.0 is installed on the owner's PC.
  It is built and tested on Windows, macOS and Linux in CI (the Test and App jobs, `.github/workflows/ci.yml`), but App release builds only the Windows installer, and no macOS or Linux build has ever been released (D27).
- Until the switch the native shell runs only in a home of its own, never writes the sign-in entry and opens the release page instead of installing updates (D33).
- The native shell shows the host's notifications as Windows toasts (lane `notify`; amendment to D33).
- 2026-12-02: lane `switch` is built (D47): the native shell runs in the real home as `n8tray.exe`, App release builds its installer, and the Bridge job has its real-home run.
  The order from here: the lane merges after review and green CI (merging releases nothing); release candidate rc.1 is built from main with `rc.yml`; the owner tries it through the beta channel (owner step 2); his go word (owner step 3) sets the repository variable `NATIVE_STABLE_GO` to `true`; then the stable release, whose App release run refuses to publish while that variable is not `true`.
  The points above that say "until the switch" describe the state before it.
- 2026-12-02: lane `rename` (4b-2, R1) is built on top of lane `contract-v3` (D49): Traybay's names everywhere in the host, the native shell, the installer and the release workflows; the host on contract 3; the contract 2 bridge in `crates/traybay-core/src/legacy/`; the move from installs before the rename in `crates/traybay-core/src/migrate/` and the installer's migration section; the name check in `scripts/check-text.mjs`.
  The Bridge jobs now run the rename from R0 as released (D49): R0 to R1 with a contract 2 and a contract 3 fake module, a crash after each step of the move, an old copy started after the move, in a test home and in the real home; the runs from 0.6.0 of the switch are gone.
  They also run from the Tauri app 0.6.0 through the stepping stone `latest.json` straight to R1, in a test home and in the real home.
- 2026-12-07: lane `end-bridge` (R2) is built (D56): the contract 2 bridge is deleted, and the first start removes the old data folder once only the old install's own files are left in it.
  The Bridge jobs it would have run on are gone (D54); its checks are unit tests in `crates/traybay-core/src/migrate/`, one of them on a copy of the shape of the owner's old folder.

The stages, from the owner's plan (stage 4c, the macOS and Linux releases, is cut):

| Stage | What | Whose word ends it |
|---|---|---|
| 2 | Keyboard and screen reader pass, end-to-end tests of the native window on Windows | CI, then the owner's desktop check |
| 3 | Release machinery and the update bridge test: old app to new, new back to old | CI |
| 4 | The switch on Windows: the owner installs a release candidate over his own copy first | The owner's go word |
| 4b | The rename to Traybay, on every system, with contract 3 (R1, this plan recommends its own release right after the switch; decision 1), then the owner's apps on contract 3, then the end of the contract 2 bridge (R2) and of the migration code (R3) | The owner's go word for each release |
| 4c | Cut (D46): the first macOS and Linux releases of the Tauri app | - |
| 5 | Delete the Tauri app (`app/`) and its CI jobs once the switch is confirmed | The owner's word (owner step 6) |

## 1. What exists and what is missing

### Installer

- **Today:** Tauri's NSIS bundler makes a per-user installer (`app/src-tauri/tauri.conf.json`: `bundle.targets` `nsis`, `nsis.installMode` `currentUser`, `publisher` `n8builds.dev`, `productName` `N8 Tray`, `identifier` `com.n8watkins.n8tray`).
  It installs `%LOCALAPPDATA%\N8 Tray\n8tray.exe` (with a space; the end-to-end test reads that path, `app/ui/tests/e2e/update.mjs:88`), adds one entry to Installed apps and a Start menu shortcut, and skips the WebView2 install (`webviewInstallMode` `skip`).
- **Missing:** the native shell has no installer of its own.
  Tauri's bundler packages only a Tauri app, so the switch needs an NSIS script of our own that does what Tauri's template does for N8 Tray: the same install folder, the same Installed-apps registry key and display name, the same Start menu shortcut (with the same AppUserModelID, which Windows uses for notifications), the same exe name, per-user with no administrator rights, and the command-line flags the Tauri updater passes (see "The update bridge").
  The exact registry keys and shortcut properties must be read from the template Tauri 2's bundler uses (`installer.nsi` in tauri-bundler) and from a real 0.6.0 install, not guessed.
- **Missing:** `native/assets/n8tray-native.manifest` and `native/build.rs` give the exe its Windows manifest and version resource; the exe was named `n8tray-native.exe` (`native/Cargo.toml` `[[bin]]`) and is `n8tray.exe` since lane `switch` (D47), because the sign-in entry, the shortcut and the restart after an update all name that file.

### Self-updater in the native shell

- **Today (Tauri):** `app/src-tauri/src/updater.rs` uses `tauri-plugin-updater` 2.14: it reads the channel's feed, downloads the installer, checks its minisign signature against `plugins.updater.pubkey` in `tauri.conf.json`, stops the host (`on_before_exit`), then runs the installer with `/P /UPDATE /R /ARGS <the current arguments>` through `ShellExecuteW` and exits (`tauri-plugin-updater` 2.14.1, `updater.rs:1052` to `:1082`, `config.rs:41` to `:58`).
  `/P` is passive, `/UPDATE` marks an update, `/R` starts the app again afterwards.
- **Today (core):** `crates/n8tray-core/src/update.rs` decides when to look (a minute after start, then daily), reads the feed with `ureq` (`host.rs:1741` to `:1748`), compares versions with `semver`, and keeps the install's progress (`Install`, `Command::UpdateInstall`) for the snapshot.
  This part is shared, so the native shell already shows "Update available" correctly.
- **Missing:** the native shell installs nothing.
  `native/src/view/intent.rs:71` and the tray menu (`native/src/tray.rs:206` to `:214`) open the release page instead.
  It needs: the download (ureq, already a dependency of the core), a minisign check against the same public key (the `minisign-verify` crate, which is what Tauri's plugin uses), the same `/P /UPDATE /R /ARGS` call of the installer, and the host stopped first so `host.lock` and the lease are released.
- **Missing:** the safe mode the owner chose: after two failed starts, the next start checks for an update and installs it even if automatic installs are off.
  Nothing counts starts today.

### Update feed and channel

- The stable feed is `https://github.com/n8watkins/n8tray/releases/latest/download/latest.json` and the beta feed `https://github.com/n8watkins/n8tray/releases/download/beta/beta.json` (`crates/n8tray-core/src/update.rs:35` to `:41`), in Tauri's `latest.json` format, written by `scripts/updater-feed.mjs` and uploaded by `.github/workflows/app-release.yml`.
- `N8TRAY_UPDATE_FEED` replaces every channel's feed, for tests (`update.rs:23`); the test builds trust a throwaway key and accept plain HTTP through `--config` (D27, `.github/workflows/ci.yml:402` to `:483`).
- The beta channel has its address and a switch in today's window ("Beta versions", `app/ui/src/views/Settings.tsx:89`), but no feed: release-kit cuts only plain `vX.Y.Z` releases (D27).
  That unused channel is the cleanest way to hand the owner a release candidate (see "Owner steps").
- Every 0.6.x install will read the `n8watkins/n8tray` feed address forever, which matters for the rename.

### Sign-in entry

- `crates/n8tray-platform/src/autostart.rs` owns it: the value `N8 Tray` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, `"<exe>" --autostart`.
  The host's setting is the source of truth and the entry is repaired at start; an entry pointing at another `n8tray.exe` or `n8 tray.exe` is "stale" and repaired, anything else under that name is "foreign" and left alone (`autostart.rs:115` to `:131`).
- The Tauri app passes the command unless the folders are isolated (`app/src-tauri/src/main.rs:146` to `:152`); the native shell passes `None` (`native/src/main.rs`, "The native shell never touches the sign-in entry"), and its "Start at sign-in" switch is disabled (`native/src/view/intent.rs:120`, `native/src/tray.rs:152`).
- **At the switch** the native shell passes the command as the Tauri app does.
  Because the exe keeps its path (`%LOCALAPPDATA%\N8 Tray\n8tray.exe`), the existing entry is already "ours" and nothing is rewritten.

### Settings and data paths

- The host's own files (`settings.json`, `status.json`, `logs\`, `history\`) and the contract's folders (`modules\`, `run\`, `apps\`, `tools\`) all live under `%LOCALAPPDATA%\N8Tray` (no space) on Windows (D16, `crates/n8tray-core/src/folders.rs`, `crates/n8tray-contract/src/paths.rs:118` to `:146`).
- Both shells use the same core, so the settings file, the history CSVs and the status file have the same format; an older build keeps keys it does not know through a load and a save (D32, D35), so going back a version loses nothing.
- Until lane `switch` the native shell refused the real home (`native/src/home.rs`, exit code 3 before anything was written); the switch removed that guard and uses `Folders::from_env()` as the Tauri app does (D47).
  The real home is now the installed exe's alone (`native/src/real_home.rs`): a copy from anywhere else refuses it, says to use `N8TRAY_HOME`, and exits with code 3, unless it is started with `--real-home`.
- The Tauri app's WebView2 keeps its own data in Tauri's per-identifier folder, by default `%LOCALAPPDATA%\com.n8watkins.n8tray\EBWebView` (confirm on the owner's PC).
  The owner's default: the native shell deletes it on its first start and logs it.

### Single instance

- **Tauri:** `tauri-plugin-single-instance` 2.4 names a mutex, a window class and a window after the identifier: `com.n8watkins.n8tray-sim`, `-sic`, `-siw` (plugin source `platform_impl/windows.rs:59` to `:71`; pinned by `native/src/main.rs`, test `the_names_never_meet_the_installed_apps`).
- **Native:** a named mutex plus one event per request in `n8tray_platform::single` (`crates/n8tray-platform/src/single.rs`), named `N8TrayNative-<hash of the home>` (`native/src/main.rs`, `instance_name`), so it never meets the installed app.
- **The host lock** `host.lock` in the runtime folder is what really keeps two hosts apart, whichever shell runs (spec 8.1, `crates/n8tray-core/src/lease.rs`).
- **The PowerShell tray** is still detected through `Local\N8Tray_SingleInstance` (`crates/n8tray-platform/src/legacy.rs:5`, D13).
  It no longer runs on the owner's PC (checked 2026-11-29: the Tauri 0.6.0 app hosts the apps), so that detection and the contract 1 (`modular.json`) adapter go with the rename.
- **At the switch** the native name for the real home can stay as it is: an update runs only after the old copy has exited, and `host.lock` covers any overlap.
  It also checks the Tauri mutex once at start, so a 0.6.x copy still running (a second user session, a failed exit) is asked to exit instead of fighting over the tray icon.

### Notifications

- **Tauri:** `tauri-plugin-notification` shows the host's `Event::Notify` (an app that stopped, a memory problem the user set; `app/src-tauri/src/main.rs:159` to `:172`).
- **Native:** shows them as Windows toasts (`native/src/notify.rs`, `crates/n8tray-platform/src/win/toast.rs`).
  An unpackaged Win32 app's toasts need an AppUserModelID on its Start menu shortcut, which the installer writes; the real home uses the same ID as today's shortcut (`com.n8watkins.n8tray`) so the user's notification settings for N8 Tray carry over, and warns once in the log if that shortcut is missing.
  A home of its own uses `com.n8watkins.n8tray.test`, registered under the current user at its first toast; toasts from a test home are best effort and logged as unverified.
  Windows drops toasts from an unknown sender silently, so such a toast is logged as unverified, not as shown.

### Hosted apps: the lease and the contract

- Nothing in the contract changes at the switch.
  Both shells run the same `n8tray-core` host: the lease `host.json` (`"host": "n8tray"`, `crates/n8tray-core/src/lease.rs:43`), the tokens and status files in `run\`, the manifests in `modules\`, and a Job Object per app the host started, `Local\N8Tray.App.<id>`, which the host opens again by name after a restart (D12, `crates/n8tray-platform/src/win/job.rs:25`).
- Apps keep running while the tray restarts, so an update never stops VoiceDock or N8 Hotkeys.
  What users can see is the lease going stale during the install: an app with `hide-when-hosted` shows its own icon if the gap passes 15 s (spec 8.2).
  The bridge test measures that gap.

### The owner's apps that use the contract

Found by searching `~/projects`, the owner's Windows `Scripts` and `Projects\Tools` folders, the installed manifests in `%LOCALAPPDATA%\N8Tray\modules` and his GitHub repos, on 2026-11-29.
Four apps are installed and hosted today, and each one has the old names compiled in.

| App | Source repo | Installed at (manifest `installDir`) | Where it uses the contract |
|---|---|---|---|
| VoiceDock | `n8watkins/voicedock` (public), `~/projects/extensions/voicedock` | `C:\Users\natha\Projects\Tools\voicedock\servers` | `servers/piper/hub/n8tray.js` (run and modules folders, `N8TRAY_RUN_DIR`, `N8TRAY_MODULES_DIR`, the manifest), `servers/piper/n8tray-manifest.js` (writes `voicedock.json`), `servers/piper/tray/tray-core.js:176` to `:178` (the lease path), `servers/piper/hub-main.js`, `servers/piper/tray/voicedock-tray.js`, the `/engines` API's `memory: "n8tray"` value (`docs/API.md:170`), tests (`test/hub.test.mjs`, `tray-core.test.mjs`, `tray-lease.test.mjs`, `memory-caps.test.mjs`), CI (`.github/workflows/ci.yml:91` to `:141`: the kit from `n8watkins/n8tray` at `v0.1.0`, `n8tray-contract check`, `host`, `probe`), docs (`API.md`, `NAMING.md`, `TRAY_PLAN.md`) |
| N8 Hotkeys | the archived private repo `n8watkins/n8tray-v1` (was `n8tray-modules`), folder `n8hotkeys/`; checked out at `C:\Users\natha\Scripts\n8tray`; an older archived `n8watkins/n8hotkeys` | `C:\Users\natha\Scripts\n8tray\n8hotkeys` (runs `bin\n8hotkeys.exe`) | `helper/src/contract.rs:49` to `:57` (the run folder) and `:348` to `:363` (the lease), `install-helper.ps1:20` (the modules folder) and `:43` (its build output in `%LOCALAPPDATA%\N8Tray\build\n8hotkeys`), `n8hotkeys.ps1`, `README.md`, `SETUP.md` |
| N8 Commentary | the same archived repo, folder `n8commentary/` | `C:\Users\natha\Scripts\n8tray\n8commentary` | `contract.cs:25` to `:27` (the run folder) and `:267` (the lease), `install.ps1`, `uninstall.ps1`, `packaging.ps1`, its Chrome native messaging host `com.n8tray.commentary` (`native/native-host.json`, `chrome-extension/background.js:11`, and the registry entry the installer writes), paths in `native/launcher.txt`, words in `background.js:21` |
| Lead Scraper | `Appturnity/n8leadscraper` (private), checked out at `C:\Users\natha\Scripts\n8leadscraper` | the same folder | `contract.cs:26` to `:28` and `:268` (a copy of N8 Commentary's), `install.ps1`, `tools/probe-leadscraper.ps1`, CI (`.github/workflows/ci.yml`, the conformance kit), `README.md`; the scraper it starts lives in the TechForPros monorepo (`~/projects/techforpros/sourcing-engine`), which mentions N8 Tray only in words (`docs/LEAD_SCRAPER.md`, `src/lib/n8status.js`) |

Other places that carry the name, none of them a contract user:

- the PowerShell tray's checkout `C:\Users\natha\Scripts\n8tray` itself (the archived repo, with `n8tray.ps1`, `n8voice` and the WSL Memory module), which also holds the Hotkeys and Commentary installs;
- PowerShell-era leftovers in the data folder: `%LOCALAPPDATA%\N8Tray\build` and `cache\N8Tray.Types.*.dll`, and `settings.pre-import-*.json`;
- `%LOCALAPPDATA%\com.n8watkins.n8tray` (the WebView data) and `%LOCALAPPDATA%\com.n8watkins.n8tray.measure` (left by a measuring run);
- the website (`~/n8builds/n8builds-web`: `data/loadout.tsx`, its tests and `docs/DECISIONS.md`);
- the owner's ops notes (`~/ops/STATUS.md`, `HANDOFF.md`; older handoffs are history), a test string in `~/dotfiles/home/.claude/hooks/confirm-destructive-git.test.sh`, a vocabulary sample in Scribe (`app/src/lib/promptBudget.test.ts:19`), a reference page in Pulse (`docs/reference/panel-preview.html`), and the agents' memory files;
- the password store entries under `n8tray/` (names only; the owner's to move).

### macOS and Linux (cut, D46: not needed any more)

- The Tauri app compiles and passes its tests on macOS and Linux, and its real window is driven by WebDriver on Linux (`tauri-driver`, `ci.yml:252`); WKWebView has no WebDriver, so on macOS only the build and the unit tests run.
- `tauri.conf.json` bundles only `nsis`: there is no dmg, AppImage or deb, and no macOS signing setting.
- The core and the platform crate already cover both systems, with gaps their own docs name:
  - no container for apps on either (`crates/n8tray-platform/src/container.rs`: systemd scopes "come with the Linux phase"), so ownership rests on the process tree;
  - no per-process GPU figures (`gpu.rs`);
  - no taskbar light or dark signal (`theme.rs`), so the tray keeps the dark-taskbar art (D30);
  - single instance only through the host lock (`single.rs`);
  - start at sign-in through a LaunchAgent plist on macOS and an autostart `.desktop` file on Linux (`autostart.rs`).
- Gaps in the Tauri app itself for those systems, found in the audit:
  - **Linux:** a tray icon through AppIndicator delivers no clicks, only its menu, and the only menu item that opens the window is the status line, which opens it at Details (`app/src-tauri/src/tray.rs:411`), so a clear "Open Traybay" item at the top of the menu is needed there;
  - **Linux on Wayland:** a window cannot be placed at a screen position and the icon's position is unknown, so the placement next to the icon (`app/src-tauri/src/hub.rs:352` onward) needs a fallback (top right of the work area);
  - **macOS:** nothing sets the app as an accessory (`ActivationPolicy::Accessory`), so it gets a Dock icon and an app menu like a normal app, and its tray icon is not a template image, so it does not follow the menu bar's light or dark look;
  - **Both:** the features added for the native window since 0.6.0 reach the Tauri window's data but not its views: pins (D32), compact rows and the height limit (D35) and the per-app memory warning (D38, which also made warnings off by default, so a Mac or Linux user could only turn one on by editing the settings file).
- `scripts/tray-budget.mjs` reports the window's memory on macOS and Linux and enforces nothing there (D24).

### CI's release builds

- `.github/workflows/release.yml` is release-kit's: it verifies the tag, runs `npm run release:check` (which leaves the app crate out, D28) and publishes the GitHub Release.
- `.github/workflows/app-release.yml` runs after it, only in `n8watkins/n8tray` (`if: github.repository == 'n8watkins/n8tray'`, line 40): a Windows job builds `tauri build --bundles nsis` with the signing key and read access only, and a separate job uploads `N8Tray_<version>_x64-setup.exe`, its `.sig`, the checksums and `latest.json`, never replacing a file.
- CI's Update (Windows) job, which built two Tauri installers with a throwaway key and updated one to the other end to end through the real window (`app/ui/tests/e2e/update.mjs`), no longer runs on pull requests (removed 2026-12-07 with every macOS job, the Bundles and App jobs and the Window job's Playwright screens); the Native update job covers the shipped updater.
- CI's Native job formats, lints and tests the native shell on Windows and Linux, builds it for release on Windows only and uploads the Windows exe; `native/scripts/check-release.mjs` checks that the installer and App release contain no native file (D33).
- **Missing:** any CI job that builds a native installer, signs it, or updates across shells.
  At the switch `check-release.mjs` turns around: it must check that the installer carries the native exe and no WebView code.

### Smaller open items folded in

- A window focus fix is in progress in another lane; it lands before the Windows end-to-end tests (lane `e2e-windows` waits for it).
- The owner has not yet tried the native window on the real desktop with the mouse, Narrator and High Contrast (owner step 1).
- `Budget::DEFAULT_WARN_MB` in `crates/n8tray-contract/src/manifest.rs:294` says "The defaults for an app without a budget (spec 3.8)", which D38 made untrue: the host no longer uses them, and spec 3.8 no longer describes them.
- The product name in the window is one constant (`view::PRODUCT`, `native/src/view/mod.rs:20`, D37), but `native/src/report.rs:17` and `native/src/tray.rs` (the status line, Downloading, Installing, Restart, the tooltip) still hold "N8 Tray" literals, and so does the core (`crates/n8tray-core/src/host.rs`: "N8 Tray: Problem", the tooltip headline and refusal texts).
- D33 left one choice for "the real hub screen": whether the switch builds with `software` only (no Skia).
  The screens are merged, so that comparison can be made now (lane `tidy`).

## 2. The update bridge

### Old to new: a 0.6.x install takes the native build with no manual step

The 0.6.x Tauri app needs nothing new: it already does every step, and the native release only has to look like a Tauri update to it.

1. 0.6.x reads `latest.json` from the stable feed, sees a newer version and shows Install, as today.
2. On Install, Tauri's updater downloads the file `latest.json` names and checks its minisign signature against the public key built into 0.6.x.
   So the native installer is signed with the same key (`TAURI_SIGNING_PRIVATE_KEY`), with the same signature format.
   The signing does not need the Tauri app: `tauri signer sign` from `@tauri-apps/cli` signs any file, and the CLI stays in `app/ui` because the Tauri app stays.
3. The updater stops the host (lock and lease released, apps keep running), runs the installer with `/P /UPDATE /R /ARGS <arguments>` and exits.
   So our NSIS script accepts exactly those flags: passive progress, update mode (no questions, keep the user's choices), start the app afterwards with the arguments after `/ARGS`.
   It also waits for or closes a `n8tray.exe` still running from the install folder, and never touches any other process: hosted apps run from `%LOCALAPPDATA%\N8Tray\apps` and keep running.
4. The installer replaces the files in `%LOCALAPPDATA%\N8 Tray`, keeps the Installed-apps entry under the same key with the new version, and keeps the Start menu shortcut.
5. The native `n8tray.exe` starts with the old arguments, on the real home:
   - settings, history and status are the same files (same core);
   - the sign-in entry already names this exe, so it is "ours";
   - the Job Objects of running apps are opened again by name, the lease is fresh again within one 5 s tick;
   - it deletes the WebView data folder, once, and logs what it deleted (only when no `msedgewebview2.exe` uses it; otherwise it tries again on the next start).
6. From then on the native shell installs its own updates the same way: same feed, same format, same key, same installer flags.

### New back to old: a rollback

The native shell only installs a version newer than its own (`update::compare`), so a rollback is a roll-forward to the old code:

- **Planned way:** keep the Tauri app's Windows build working until stage 5, and if the native release must be withdrawn, publish a patch release (for example 0.7.1) built from the Tauri app at that version.
  The native updater installs it like any update; Tauri's installer finds an install made with the same keys and folder and upgrades it in place, and the Tauri app reads the same settings (unknown keys kept, D32, D35).
  This only works while the native installer writes exactly what Tauri's does, which is one reason to keep the rename out of the switch release (decision 1).
- **By hand:** the user runs the 0.6.0 installer over the native install.
  Tauri's NSIS installer may ask before installing an older version over a newer one; the bridge test records what it does, and the release notes say it.
- **Safe mode** covers a native release that cannot start at all: after two failed starts the next start checks the feed and installs what it finds, even with automatic installs off.
  A start counts as failed when the process ends before its event loop has run for 30 s (a panic, exit code 101, or a crash); the counter lives in a small file in the host's folder and is cleared after 30 s of running.
  It installs only a signed version newer than its own, at most once per version, and otherwise starts normally, so it can never loop.

### Testing both ways on GitHub's Windows runners

A new CI job, Bridge (Windows), next to today's Update job and built the same way (throwaway key, local plain-HTTP feed, `N8TRAY_UPDATE_FEED`, `--config` for the test builds only, so the real key never reaches a pull request):

1. **Builds:** the last Tauri release from its tag (`v0.6.0`, or whichever is last when the job lands) with the throwaway key; the native installer from the pull request at the next minor version; and, for the rollback, the Tauri app from the pull request at the version after that (`--config` with a raised version).
2. **Old to new:** install the old Tauri build, host the conformance kit's fake module (`n8tray-fake-module`) and let it start, then Install through the old window by WebDriver (as `update.mjs` does today).
   Pass when: the native `n8tray.exe` runs from the same folder at the new version; the fake module's process kept its pid; the lease is fresh again and the gap was under 15 s; the Run value is byte-identical; Installed apps has exactly one N8 Tray entry with the new version; `settings.json` is unchanged in meaning (every key kept); the WebView data folder is gone and the log says so; the Start menu shortcut still has the same AppUserModelID.
3. **New to old:** from that state, Install the higher Tauri build through the native shell (driven through UI Automation, lane `e2e-windows`, or `--install-update` on a test build).
   Pass when the Tauri app runs at its version with the same checks, settings written by the native shell included.
4. **Safe mode:** a native test build that fails its first two starts (a test-only switch, compiled into test builds only) and a newer build in the feed with automatic installs off; the third start installs the newer one.
5. **By hand:** the 0.6.0 installer run over the native install, recording what it shows, and the same checks.

The job runs on pull requests that touch `native/`, the installer, `app-release.yml` or the update code, and on the release candidate's commit.
Its old-to-new run stays after stage 5 too, building from the `v0.6.0` tag, for as long as any 0.6.x install may still be out there: it is the only proof that those installs can still reach the current release.

## 3. One shell: native on Windows (the two-shell plan is cut)

Cut (D46, 2026-12-01): the macOS and Linux shell work in this section.
From the switch on, Traybay has one shell, `native/` (Slint, no WebView, window in `native/ui`), on Windows only.
The Tauri app is deleted by lane `retire-tauri-windows` after the switch is confirmed.
The rest of this section is the earlier two-shell plan, kept for history only.

| System | Shell | Window | Ships from |
|---|---|---|---|
| Windows | `native/` (Slint, no WebView) | `native/ui` | the switch (stage 4) |
| macOS | Cut | Cut | Cut |
| Linux | Cut | Cut | Cut |

### What is shared, and what keeps them in step (cut)

- **One host.** Both shells run `n8tray-core`'s host with the same settings file, snapshot, commands, history, lease and contract; neither shell decides anything the host decides (D25).
  A fix in the core reaches every system in the next release that builds it.
- **One snapshot type.** The window data is `HostSnapshot`, with TypeScript bindings generated for the Tauri window (D15); CI already fails when the bindings drift.
- **One shell crate for what both shells copy today.** `logs.rs`, `recent.rs`, `open.rs`, `report.rs`, the menu model, the badge drawing and the command checks exist twice (D33, D36 keep them equal by tests); lane `shell-common` moves them into one crate both shells use (`crates/n8tray-shell`, `traybay-shell` after the rename).
  The tray menu, Copy status and the command validation are then one code path on every system.
- **One list of settings and commands.** Each shell has a test of the setting keys it accepts (D35, D38 started this for `compact` and `pinned`); after `shell-common` it is one list with each shell's declared exceptions, so a setting the Windows window has and the Tauri window lacks is a visible, deliberate line.
- **Two workspaces, for good.** The native crate keeps its own `Cargo.lock` (D33): Slint's and Tauri's dependency trees conflict, and with the Tauri app staying there is no point where one lock could hold both.

### Which features land where first (cut)

- **New features land on Windows first**, in the native window, as the owner said.
- **macOS and Linux get fixes and a slower pace:** a core fix reaches them at once, and a window feature reaches the Tauri window in a port lane later, in batches.
- `docs/PARITY.md` (added by lane `parity-list`) lists every window feature with the shell that has it and the release it came in, so the repo and the website can say exactly what each system has.
- What the Tauri window lacks today and needs before its first macOS and Linux release is in "First macOS and Linux releases", lane `tauri-catch-up`.

### What retiring the Tauri app means (stage 5, changed by D46)

Stage 5 deletes the Tauri app (`app/`), after the switch is confirmed (owner step 6).

- **App release** builds only the native Windows installer.
- **CI:** the Tauri parts still in CI (the Window job, whose Vitest also guards the native fixtures, so move that check first, and the Tauri crate's compile in Lint and Test) are deleted, with `app/` itself (the App, Update (Windows), Bundles and macOS jobs were already removed on 2026-12-07); the Bridge job drops its new-to-old (rollback to Tauri) run and keeps old-to-new from `v0.6.0`.
  `Lint (Windows)` stays, with the Tauri crate gone from the workspace, for the shared crates' Windows code, which the native shell uses.
- **Code:** `app/src-tauri`, `app/ui` and everything that only they use go (the WebView2 arguments of D19, the DWM frame correction of D25, the Tauri-only parts of `scripts/tray-budget.mjs`); the shared crates keep their Windows code for the native shell.
  The macOS and Linux branches of the shared crates (`autostart.rs`, process snapshots, containers) can go in the same lane or a later one.
- **Rollback:** from then on a Windows rollback is a native fix release, never the Tauri app.
- `native/scripts/check-release.mjs` checks that the Windows installer carries no Tauri or WebView code.
- `docs/PARITY.md` is frozen from D46 on and can be deleted with the Tauri app.

## 4. First macOS and Linux releases (cut, D46)

Cut on 2026-12-01: Traybay is Windows-only, so none of this section is built.
It is kept for history only: no macOS or Linux version is planned (D53).

### Formats

- **macOS:** a `.dmg` with `Traybay.app`, one universal build (Apple Silicon and Intel, `--target universal-apple-darwin`), plus the updater's `Traybay.app.tar.gz` and its `.sig` (`createUpdaterArtifacts`).
  The bundle declares `minimumSystemVersion` 11.0 (macOS Big Sur).
- **Linux:** an AppImage (runs on most distributions, updates itself) and a `.deb` (Debian, Ubuntu and their family), both x86_64.
  An `.rpm` and arm64 are left out until someone asks (decision 6).
- `tauri.conf.json` gets the per-system targets (`dmg`, `app`, `appimage`, `deb`), with `nsis` kept until stage 5, and `bundle.macOS` with ad-hoc signing (see "Signing").

### CI on macOS and Linux runners

- **On pull requests** (lane `bundles`): build the bundles on `macos-latest` and `ubuntu-22.04` (the older glibc, so the AppImage and the deb run on older distributions too), unsigned for the updater, and run an install-and-start test:
  - Linux: install the deb, start Traybay under Xvfb with a test home and the fake module, check the status file shows it hosted, then the same from the AppImage (`APPIMAGE_EXTRACT_AND_RUN=1`, since runners have no FUSE);
  - macOS: mount the dmg, copy the app to a temporary folder, start it with a test home and the fake module, check the status file.
- **Update tests** (lane `bundles`): as Windows' Update job does today, two versions signed with a throwaway key and a local plain-HTTP feed; the old one installs the new one.
  On Linux through the AppImage's updater; on macOS by replacing the `.app` from the `.tar.gz`.
  WKWebView has no WebDriver, so on macOS the test starts the install through a test-only command (`--install-update`, compiled into test builds only), not the window.
- **App release** gets a macOS job and a Linux job next to the Windows one, each building with the signing key and read access only, and the publish job uploads every system's files.

### Update feeds per system

- **Each system has its own feed, named for Traybay:** `traybay-windows.json` (`windows-x86_64`), `traybay-macos.json` (`darwin-aarch64` and `darwin-x86_64`, both naming the universal `.tar.gz`) and `traybay-linux.json` (`linux-x86_64-appimage` and `linux-x86_64-deb`, Tauri's names for the two kinds, so each install takes its own format).
- Beta: `traybay-beta-windows.json`, `traybay-beta-macos.json` and `traybay-beta-linux.json` in a release tagged `beta`.
- **The old feeds become a stepping stone.** Every install from before the rename (0.6.x, 0.7.x) reads `latest.json` and `beta.json` at the old repo address, which GitHub redirects.
  Those two files are frozen: every release re-publishes them naming the last release that still carries the install migration (the "stepping-stone release", see "The data folder"), never a later one.
  An old install updates to the stepping stone, which migrates it and then reads the Traybay feed, so later releases can drop the migration code without stranding anyone.
  The stepping-stone release is never deleted from GitHub.
- `crates/n8tray-core/src/update.rs` picks the feed name by system, and `scripts/updater-feed.mjs` writes one feed per system.
- **One version line, separate feeds.** Every release has one version (release-kit's), but a system gets a new build only when something it ships changed since its last build (anything under `crates/`, `spec/`, or its own shell: `native/` for Windows, `app/` for macOS and Linux).
  When nothing changed, the release re-publishes that system's last feed as it was, still naming the older build, so `releases/latest/download/traybay-macos.json` always exists and a Mac is never offered a rebuild that changes nothing.
  So a Mac can run 0.9.0 while Windows runs 0.11.0, and both are up to date.
- A deb install updates through `pkexec` (the system asks for the user's password), as Tauri's updater does; the release notes say so.
- The same minisign key signs every system's updates.

### Signing, and what unsigned means for Mac users

The owner has no Apple Developer membership, so the Mac app cannot carry a Developer ID signature or be notarized by Apple.

- The app is ad-hoc signed (`signingIdentity: "-"`), which Apple Silicon needs to run it at all; that signature proves nothing about who made it.
- **The first open:** a dmg downloaded in a browser is marked as from the internet, and macOS refuses to open an app it cannot verify.
  On macOS 15 and later the user opens System Settings, Privacy & Security, and clicks "Open Anyway" under the message about Traybay, then confirms; on older versions, Control-click the app and choose Open.
  The download page and the README say this, with the steps, before the download button.
- **Updates after that** install without the prompt: the app downloads them itself, they carry no internet mark, and the minisign signature is what checks them.
- **What else it means:**
  - Macs managed by a company may forbid apps that are not notarized, and then Traybay cannot run there;
  - an ad-hoc signature changes with every build, so any permission macOS keys to the signature is asked for again after an update (Traybay needs none today: notifications are keyed to the bundle id);
  - antivirus and macOS's own malware check treat an unknown, unsigned app with more suspicion, so a false alarm is possible.
- If the owner ever pays for the Apple program, lane `bundles` adds the Developer ID signature and notarization in the macOS release job with no other change (decision 7).
- **Linux** needs no platform signature: the minisign signature covers updates, and the release's checksum file covers downloads.

### Where these fit

- The preparation runs in parallel with stages 2 and 3, because it touches only `app/`, the core's feed choice and new CI jobs: lanes `tauri-catch-up`, `bundles`, `parity-list`.
- The feed split (`feeds-per-system`) lands after the switch, because the switch rewrites `app-release.yml` first.
- Cut (D46): the first macOS and Linux release comes after the rename (decision 5), so those systems start as Traybay with nothing to migrate: no `N8 Tray.app` to rename in place, no LaunchAgent or `.desktop` file to move, no bundle id to change.
- They go to the beta channel first (`traybay-beta-macos.json`, `traybay-beta-linux.json`), then stable on the owner's word.
- They speak contract 3 from the start and have no migration code: nothing named N8 Tray ever existed on those systems.

## 5. The rename to Traybay

The owner chose **Traybay**, one word, in the interface too, and the repo `n8watkins/traybay`.
His rule (2026-11-29): "Everything should be renamed. Nothing should be n8tray. n8 tray is dead."
So the rename covers every name on every system: both shells, the installers and packages, the data folders, the contract itself (its folders, environment variables, placeholders, lease and crates), the owner's apps that use it, and the docs.
The old name may remain in exactly two places: the migration code that finds old installs, and history ("Where the old name may remain").

Renaming the contract's folders, environment variables and placeholders changes what every app must do, so it is a new contract major (spec 10): **contract 3**, which is contract 2 with the names changed and nothing else.
Only Windows has installs to migrate, and from D46 only Windows exists.
Every macOS and Linux row in the tables below is not needed (cut).

### What changes

| Thing | Today | After |
|---|---|---|
| Product name (window, tray menu, tooltip, Copy status, notifications, logs) | N8 Tray | Traybay (`view::PRODUCT` and one constant in the core for its texts) |
| Repo | `n8watkins/n8tray` | `n8watkins/traybay` (GitHub rename, which redirects) |
| Host crates | `n8tray-core`, `n8tray-platform`, `n8tray` (Tauri), and `n8tray-native` (`n8tray-shell` is not added: lane `shell-common` is cut) | `traybay-core`, `traybay-platform`, `traybay-native`; `n8tray` (Tauri) goes with the Tauri app |
| Binary | `n8tray.exe` (Windows); `n8tray` in the Tauri builds | `traybay.exe` (native); the Tauri app is deleted (D46) |
| Tauri `productName` and `identifier` | `N8 Tray`, `com.n8watkins.n8tray` | Not needed after the Tauri app is deleted; `dev.n8builds.traybay` stays the notification id |
| macOS app and its files | Not needed (cut, D46) | Not needed (cut, D46) |
| macOS sign-in entry | Not needed (cut, D46) | Not needed (cut, D46) |
| Linux packages | Not needed (cut, D46) | Not needed (cut, D46) |
| Linux sign-in entry and menu entry | Not needed (cut, D46) | Not needed (cut, D46) |
| Install folder | `%LOCALAPPDATA%\N8 Tray` | `%LOCALAPPDATA%\Programs\Traybay` (the data folder is `%LOCALAPPDATA%\Traybay`, below) |
| Installer and update files | `N8Tray_<v>_x64-setup.exe`, `.sig`, `N8Tray_<v>_SHA256SUMS.txt` | `Traybay_<v>_x64-setup.exe` and so on |
| Installed-apps entry | N8 Tray, publisher n8builds.dev | Traybay, publisher n8builds.dev |
| Start menu shortcut and its AppUserModelID (the notification id) | N8 Tray, `com.n8watkins.n8tray` | Traybay, `dev.n8builds.traybay` |
| Sign-in entry | value `N8 Tray` under `Run` | value `Traybay` |
| Single-instance names | `N8TrayNative-<hash>`; Tauri's `com.n8watkins.n8tray-sim` | `Traybay-<hash>`; `dev.n8builds.traybay-sim` |
| Thread names, log file names | `n8tray-*` | `traybay-*` |
| Feeds | `latest.json`, `beta.json` at `github.com/n8watkins/n8tray/...` | `traybay-windows.json` and its beta feed (the macOS and Linux feeds are not needed) at `github.com/n8watkins/traybay/...`; the old two frozen as the stepping stone |
| `RELEASES_PAGE`, `repository` in Cargo, `package.json`, `.release.json`, `releases.json` | `n8watkins/n8tray` | `n8watkins/traybay` |
| `app-release.yml`'s guard | `github.repository == 'n8watkins/n8tray'` | `'n8watkins/traybay'` (otherwise the first release after the rename publishes no installer, silently) |
| Host-only environment variables (`N8TRAY_HOME`, `N8TRAY_UPDATE_FEED`, `N8TRAY_RENDERER`, `N8TRAY_THEME`, `N8TRAY_WINDOW`, `N8TRAY_ANCHOR` and the other test switches) | `N8TRAY_*` | `TRAYBAY_*`, no fallback |
| The Tauri window's WebView data | `%LOCALAPPDATA%\com.n8watkins.n8tray` | gone on Windows (deleted at the switch); not needed on macOS and Linux |
| PowerShell tray support | `Local\N8Tray_SingleInstance` detection (D13), the contract 1 `modular.json` adapter, `--import-settings` | deleted |

The contract, contract 3:

| Thing | Contract 2 | Contract 3 |
|---|---|---|
| Name and spec | "N8 Tray contract, version 2", `spec/contract-v2.md` | "Traybay contract, version 3", `spec/contract-v3.md` |
| `contract` in manifests, status documents and the lease | `2` | `3` |
| Windows folders | `%LOCALAPPDATA%\N8Tray\modules`, `run`, `apps`, `tools` | `%LOCALAPPDATA%\Traybay\modules`, `run`, `apps`, `tools` |
| macOS folders | Not needed (cut, D46) | Not needed (cut, D46) |
| Linux folders | Not needed (cut, D46) | Not needed (cut, D46) |
| The host's own folders | inside the Windows folder above | the same places under `Traybay` |
| Environment variables | `N8TRAY_RUN_DIR`, `N8TRAY_MODULES_DIR` | `TRAYBAY_RUN_DIR`, `TRAYBAY_MODULES_DIR` |
| Placeholders | `%N8TRAY_APPS%`, `%N8TRAY_TOOLS%` | `%TRAYBAY_APPS%`, `%TRAYBAY_TOOLS%` |
| The lease | `run/host.json`, `"host": "n8tray"` | `run/host.json`, `"host": "traybay"` |
| The control plane | `/n8/v2/status`, `/n8/v2/actions/...`, `/n8/v2/pressure` | `/traybay/v3/...` (decision 10) |
| Schema ids and `$schema` | `https://raw.githubusercontent.com/n8watkins/n8tray/main/spec/schema/*.json` | `.../n8watkins/traybay/main/spec/schema/*.json` |
| Job Objects | `Local\N8Tray.App.<id>` | `Local\Traybay.App.<id>` |
| Crates and commands | `n8tray-contract` (library and command), `n8tray-conformance`, `n8tray-fake-module` | `traybay-contract`, `traybay-conformance`, `traybay-fake-module` |
| What the host shows for a newer major | "Needs a newer N8 Tray" | "Needs a newer Traybay" |

- Everything else in the contract stays exactly as it is: the fields, the rules, the vocabulary, the status protocol, the security rules and the rule codes.
  An app's change is then mechanical: new names, `contract: 3`, nothing to redesign.
- Spec 10's "a host supports its own major and the one before it" becomes: a host supports contract 3; the rename release also hosts contract 2 apps for a time-boxed window ("The contract 2 bridge"), which then ends.
- `spec/v2/contract-v2.md`, the contract 2 schemas and fixtures, and the contract 1 schema leave the tree when the bridge ends; contract 3 names its predecessor in one line, by tag, so history stays findable.

### The releases that carry the rename

| Release | What it is | Old names it still knows |
|---|---|---|
| R0, 0.7.0 | The switch: native on Windows, still named N8 Tray, still contract 2 | All; it also already reads `traybay-windows.json` at `n8watkins/traybay` first and falls back to `latest.json` |
| (repo rename) | `n8watkins/n8tray` becomes `n8watkins/traybay` on the owner's word | |
| R1, 0.8.0 | The rename: Traybay names everywhere, contract 3, the data folder migration, the contract 2 bridge | The migration code and the bridge |
| App releases | VoiceDock, N8 Hotkeys, N8 Commentary and Lead Scraper on contract 3, each installed on the owner's PC | One line each that removes the app's own old manifest |
| R2 | The bridge ends; the old data folder is removed | The install migration only; R2 is the **stepping stone** the frozen `latest.json` and `beta.json` name from then on |
| R3 | The install migration code is removed | None |

Cut (D46): the first macOS and Linux releases, which would have come after R1 and spoken contract 3 only.

### The data folder, on Windows

The owner's PC has `%LOCALAPPDATA%\N8Tray` with `settings.json`, `status.json`, `history`, `logs`, `modules` (four manifests), `run` (the lease, the apps' tokens and status files) and PowerShell-era leftovers (`build`, `cache`, `settings.pre-import-*.json`); `apps` and `tools` do not exist there.
None of his apps runs from inside the folder (their `installDir`s are under `C:\Users\natha\Scripts` and `C:\Users\natha\Projects\Tools`), but N8 Hotkeys keeps its build output in `N8Tray\build`, and all four keep open files in `run`.

**Why not move the whole folder at once.** The apps that are still on contract 2 compute `N8Tray\run` and `N8Tray\modules` themselves; if the folder moved under them, they would recreate it at the next start and stop being hosted.
So R1 moves what Traybay owns, and leaves `modules` and `run` to the contract 2 apps until each has its contract 3 release.

**What R1's first start does, in order, journaled in `%LOCALAPPDATA%\Traybay\migration.json`:**

1. **Check.** If another host holds `N8Tray\run\host.lock` (an old copy is running), ask it to exit (`--exit` through its single-instance names), wait, and migrate only once the lock is free; otherwise start without migrating, say so in Details, and try again at the next start.
2. **Journal.** Write `{ "from": "<old folder>", "step": "copy", "started": "<time>" }`.
3. **Copy Traybay's own files** (`settings.json`, `status.json`, `history`, `logs`) into `%LOCALAPPDATA%\Traybay`, then flush them; the originals stay untouched.
   Settings keep every key; app ids do not change.
4. **Move the host-installed apps** (`apps`, `tools`), if there are any: stop the apps the host started from them (their manifest's normal stop, waiting for their processes), rename each folder into `Traybay` (same volume, so a rename, not a copy), record which apps were running, and start those again from the new place.
   `%N8TRAY_APPS%` and `%N8TRAY_TOOLS%` in a contract 2 manifest resolve to the new folders from then on.
   Until then they resolve per app: to the old folder while the app's folder is still there, else to the new one, so an app whose folder was renamed before the step stopped (the other folder still in use, a crash) starts from where it now is.
   Each rename is atomic, so the folders themselves are that record; the journal holds only the step and the apps to start again.
   If a process the host will not stop (one it does not recognize as an app's, D12) still runs from `apps` or `tools` after a 30 s wait, the step stops nothing, says so in Details, and is tried again at the next start.
5. **Done.** Write `"step": "done"`; from here only the new folder is Traybay's.

**A crash halfway.** The journal says where it stopped, and every step can be done again:

- before "done", the old folder is the one in charge: the copy starts again from the originals and overwrites the half-written targets;
- if it stopped inside step 4, the journal lists the apps that were running; each folder (or entry) is either already renamed or not, so the step renames what is left and starts the listed apps from wherever their folder now is, and until it succeeds each app resolves to wherever its folder now is;
- there is never a moment where both folders are in charge.

**Rollback to a pre-rename N8 Tray** (someone runs the 0.7.0 installer by hand):

- until R2, it finds its old files as they were at the moment of migration (later changes are lost), and it hosts the apps still on contract 2; apps already on contract 3 are invisible to it and show their own icons;
- after R2 the old folder is gone, so it starts empty;
- the release notes for R1 and R2 say this; a supported rollback after R1 is a Traybay fix release.

**An old copy that starts after the move:**

- while Traybay runs, it holds both host locks (`Traybay\run\host.lock` and, for the bridge, `N8Tray\run\host.lock`), so an old copy finds "another N8 Tray is running" and exits, as it always has;
- if an old copy starts while Traybay is not running (only possible after a by-hand reinstall, since the installer removes the old one), it hosts the contract 2 apps from the old folder and may rewrite the old `Run` value; the next Traybay start finds the old lock held, asks that copy to exit, removes its `Run` value again, and logs it.

**What R2 does.** At its first start (and at every later start of a release that still has the install migration):

- if `migration.json` says "done" from this folder and `N8Tray` holds only what R1 copied, an empty `modules`, in `run` only the old lease and lock and the apps' token and status files, N8 Tray's own `start-count`, and the known PowerShell leftovers (`build`, `cache`, `settings.pre-import-*.json`), it moves the folder to the Recycle Bin, whole, and logs each entry it held with its files and size;
- if anything else is left (a manifest of an app still on contract 2, a file it does not know), it leaves the folder, logs what is there, and shows one line in Details naming the app or file to deal with;
- an install that skipped R1 and arrives straight at R2 through the stepping stone runs steps 1 to 5 first, without the bridge: its contract 2 apps run standalone with their own icons until they are updated.

As built (D56), three points differ from the text above as it was planned:

- `run` is not required to be empty: after the apps' contract 3 releases it still holds the files contract 2 wrote there (the owner's held the old lease, the lock, two tokens and a status file), which nothing reads any more.
- The folder goes to the Recycle Bin rather than being deleted, so the user can get the old settings or history back; it is renamed aside and back first, and a folder in use is left whole for the next start.
- Step 4 (`apps` and `tools`) is the first start's, not the host's: with no bridge, no host runs anything from those folders, so there is nothing to stop first.

**macOS and Linux** (cut, D46): not needed; there is no such release.

### The install itself, on Windows

R1 is installed by R0's updater, like any update, and the migration is split between the installer (files and the Installed-apps entry) and the first start (what the host owns).

- **Installer, in update mode:** installs into `%LOCALAPPDATA%\Programs\Traybay` (the per-user program folder Windows itself suggests, so the program and the data folder `%LOCALAPPDATA%\Traybay` never share a name or an uninstall), writes the Traybay Installed-apps entry and shortcut with the AppUserModelID `dev.n8builds.traybay`, then removes the N8 Tray entry, shortcut and the old install folder's files (the old exe has exited; a still-locked file is left for the first start to remove), and starts `traybay.exe` with `/ARGS`.
- **First start of `traybay.exe`**, besides the data folder:
  - the sign-in entry: if the value `N8 Tray` under `Run` names an `n8tray.exe` (ours, by `autostart.rs`'s rule), it is removed and `Traybay` written with the new command, following the user's setting; a foreign value is left alone and logged;
  - a leftover `%LOCALAPPDATA%\N8 Tray` folder with only our files in it is deleted, and logged;
  - the old single-instance names (`N8TrayNative-<hash>`, `com.n8watkins.n8tray-sim`) are checked once, so a leftover old copy is asked to exit;
  - `%LOCALAPPDATA%\com.n8watkins.n8tray` and `com.n8watkins.n8tray.measure`, if still there, are deleted and logged.
- **Windows' tray icon settings:** Windows remembers "show this icon on the taskbar" per executable path, so the user may have to drag the icon out of the overflow once; the release notes say so.
- **Notifications:** the new AppUserModelID makes Windows treat Traybay as a new sender, with default notification settings, once.

### The contract 2 bridge (R1 only, time-boxed)

Ended by R2 (D56): this section is the record of what R1 had.

So that no app breaks between R1 and its own contract 3 release, R1 also hosts contract 2 apps exactly as N8 Tray did:

- it reads manifests from `N8Tray\modules` as well as `Traybay\modules`; when one id has both, the contract 3 manifest wins and the old one is ignored, with a log line;
- for a contract 2 app it reads the token and status file from `N8Tray\run`, sends control requests to `/n8/v2/...`, and keeps writing the old lease `N8Tray\run\host.json` (`"contract": 2`, `"host": "n8tray"`) listing only contract 2 apps, next to the new lease listing contract 3 apps;
- it opens Job Objects by their old names (`Local\N8Tray.App.<id>`) for apps that kept running across the update; an app started again gets a job under the new name;
- it holds the old `host.lock` as well as the new one;
- an app's panel says "Uses the old contract: update this app" while it is on contract 2.

All of it lives in one module, `crates/traybay-core/src/legacy/`, with one call site per concern, so ending it is deleting that folder and those calls.

**The time box.** R2 ends the bridge.
R2 is cut as soon as every app in "The owner's apps" has shipped its contract 3 release and the owner's PC shows no contract 2 app, and at the latest as the second Traybay release after R1.
An app not updated by then runs standalone, with its own icon, until it is: nothing crashes, it is only not hosted.

### The update feed after the repo rename

- Every install before the rename reads `https://github.com/n8watkins/n8tray/releases/latest/download/latest.json`.
- GitHub redirects a renamed repo's web, git and release download addresses to the new name, and both updaters follow redirects (ureq and Tauri's reqwest client already follow the `latest/download` redirect today).
- **Limits of the redirects:**
  - they stop for good if a new repository named `n8tray` is ever created under `n8watkins`, so that name must never be reused (and a fork or a transfer can break it too);
  - GitHub documents them as a convenience, not a promise, so the plan does not depend on them alone;
  - links in other repos, the conformance kit's `cargo install --git` lines and `$schema` addresses also live on the redirect.
- **So the rename is ordered to need no redirect for updates:**
  1. R0, the last release under the old repo name, already reads `traybay-windows.json` at the new address and falls back to `latest.json` when the new one cannot be reached;
  2. then the repo is renamed;
  3. then R1 is cut in `n8watkins/traybay`.
  An install older than R0 still reaches the stepping stone through the redirect, and one update later it reads the new address directly.
- The bridge test covers the rename too: an R0 install updates to R1 from a feed served under the old path, with the fake module on contract 2 kept hosted through the bridge, and every row of "What changes" asserted; a second run goes from 0.6.0 through the stepping stone to the current release.

### The owner's apps: what each must change

Each app gets one lane in its own repo, and each lane makes the same contract 3 changes plus its own:

- the runtime and modules folders' defaults and their variables: `%LOCALAPPDATA%\Traybay\run` and `modules`, `~/Library/Application Support/Traybay/...`, `$XDG_RUNTIME_DIR/traybay`, `$XDG_DATA_HOME/traybay/modules`, `TRAYBAY_RUN_DIR`, `TRAYBAY_MODULES_DIR`;
- the manifest: `"contract": 3`, the new `$schema`, `%TRAYBAY_APPS%` and `%TRAYBAY_TOOLS%` where used, and the status URL on the new control-plane path;
- the lease: read from the new runtime folder, `"contract": 3`;
- the control plane served on the new path;
- the installer writes the manifest to the new modules folder and deletes the app's own old manifest `N8Tray\modules\<id>.json` if it is there (this line is the app's only migration code, removed in its first release after R2);
- CI: `cargo install --locked --git https://github.com/n8watkins/traybay --tag vX.Y.Z traybay-conformance` at the first contract 3 kit, `traybay-contract check`, `host` and `probe`, `traybay-fake-module`, the `TRAYBAY_*` variables;
- every word "N8 Tray" becomes "Traybay".

| Lane | App and repo | Its own changes beyond the common list |
|---|---|---|
| A1 `voicedock` | VoiceDock, `n8watkins/voicedock` | rename `servers/piper/hub/n8tray.js` to `hub/traybay.js` and `servers/piper/n8tray-manifest.js` to `traybay-manifest.js` (and `npm run setup`); `servers/piper/tray/tray-core.js:176` to `:178` reads the new lease path, and also honors `TRAYBAY_RUN_DIR` (today it ignores `N8TRAY_RUN_DIR`); `hub-main.js` texts; the `/engines` API's `memory` value `"n8tray"` becomes `"traybay"`, in `docs/API.md` and in any reader; the four test files; the `.gitignore` comment; `docs/API.md`, `NAMING.md`, `TRAY_PLAN.md`; the installed checkout at `C:\Users\natha\Projects\Tools\voicedock` runs `npm run setup` again |
| A2 `n8hotkeys` | N8 Hotkeys, moved out of the archived `n8watkins/n8tray-v1` into a repo of its own (decision 11) | `helper/src/contract.rs` (run folder, lease); `install-helper.ps1` (modules folder; its build output moves from `N8Tray\build\n8hotkeys` to `%LOCALAPPDATA%\N8Hotkeys\build`); `n8hotkeys.ps1`, `README.md`, `SETUP.md`; it is installed again outside `Scripts\n8tray`, for example `C:\Users\natha\Scripts\n8hotkeys`, so its `installDir` carries no old name |
| A3 `n8commentary` | N8 Commentary, moved out of the same archived repo (decision 11) | `contract.cs` (run folder, lease); `install.ps1`, `uninstall.ps1`, `packaging.ps1`; the Chrome native messaging host `com.n8tray.commentary` becomes `dev.n8builds.commentary` (`native/native-host.json`, the registry entry the installer writes under Chrome's `NativeMessagingHosts`, `chrome-extension/background.js:11`), its paths in `native/launcher.txt` and `native-host.json` follow the new install folder, the words in `background.js:21`, and the extension is reloaded; installed again outside `Scripts\n8tray` |
| A4 `leadscraper` | Lead Scraper, `Appturnity/n8leadscraper`, and its scraper in the TechForPros monorepo | `contract.cs` (the same code as N8 Commentary's: changed the same way); `install.ps1`; `tools/probe-leadscraper.ps1`; CI; `README.md`; in `~/projects/techforpros/sourcing-engine`, the words in `docs/LEAD_SCRAPER.md` and `src/lib/n8status.js` |

**The order, so nothing breaks in between:**

1. R1 is installed on the owner's PC first: from then on it hosts contract 2 apps through the bridge and contract 3 apps natively.
2. The four app lanes then ship in any order, each installed on his PC as soon as it merges; each app moves from the bridge to contract 3 by itself, with one restart of that app.
   An app updated before R1 would find no Traybay lease and show its own icon, so no app release goes out before R1 is on his PC.
3. R2 follows the last of them (the time box above).
4. Each app's next release after R2 removes its old-manifest line.

**After the apps move:** the PowerShell tray's checkout `C:\Users\natha\Scripts\n8tray`, which still holds `n8tray.ps1`, `n8voice` and the WSL Memory module, is no longer used by anything; on the owner's word it goes to the trash (`trash`, never a delete), and the archived repo is renamed (decision 12).

### The contract crates' new names

- `traybay-contract` (the library), `traybay-conformance` (the kit, with the commands `traybay-contract` and `traybay-fake-module`); all three names are free on crates.io (checked 2026-11-29).
- **Versioning:** as today (D10), the kit's version is the repo's release version; R1's tag is the first kit for contract 3, and the kit's README has a table of which kit versions check which contract.
  The kit checks contract 3 only; the bridge's contract 2 reading lives in the host, not the kit.
- **Publishing:** installed from a git tag, as today, so nothing needs a new secret and every runner can install it; publishing to crates.io stays possible later (decision 13).
- **Other apps' CI** switches in its app lane, in one commit: the install line, the cache key, the command names, the variables.
  Until then an app's CI keeps installing `n8tray-conformance` `v0.1.0` from the old address through the redirect, which is only that app's own check and stops mattering once its lane merges.

### Where the old name may remain

Only in these places, and each one has an end:

| Place | What | Removed in |
|---|---|---|
| `crates/traybay-core/src/legacy/` | The contract 2 bridge | R2 (removed) |
| `crates/traybay-core/src/migrate/`, the installer's migration section | Finding old installs: the data folder and its removal, the install folder, the `Run` value, the Installed-apps entry and shortcut, the old single-instance names, the old WebView folders, an old copy's lock | R3 |
| One line in each app's installer | Deleting its own old manifest | That app's first release after R2 |
| History | Git history, tags, old GitHub releases and their notes, `CHANGELOG.md` and `releases.json` entries (generated, never edited by hand), `docs/DECISIONS.md` D1 to D38 (never rewritten; D39 records the rename), archived repos | never |

The stepping-stone feeds `latest.json` and `beta.json` carry no old name in them; only the address old installs use to reach them does, and that address is compiled into those old installs.

**Enforced:** `scripts/check-text.mjs` fails on `n8tray`, `N8Tray`, `N8 Tray` or `N8TRAY` (any case) in a tracked file outside an allowlist of exactly the places above; R2 and R3 shrink the allowlist, and after R3 only history is on it.
Each app lane adds the same check to its repo.

**When the migration code goes:** R3 is the first release after R2 that the owner names, once R2 has run on his PC without a fault (owner step 8).
After R3, an install from before the rename still has a way: its feed names R2, the stepping stone, which migrates it; R2 then updates to the current release.
So R2 must never be deleted from GitHub.
(Until 2026-12-07 the Bridge job's 0.6.0 run went through it on every pull request that touches the update code; D54 removed that run, so nothing in CI covers this path now.)

### With the switch or as the next release

**Recommendation: the next release, right after the switch is confirmed on the owner's PC, in one lane.**

- The switch release then changes one thing users depend on, the shell, and its installer writes exactly what Tauri's writes, so a rollback to the Tauri app is an ordinary update.
  After the rename the installer writes a different folder, entry and shortcut, and a Tauri rollback would leave two Installed-apps entries.
- A failure in the bridge test then points at one cause.
- The rename lane can be built and tested while the switch release candidate is with the owner, so it costs no waiting.

Shipping both together means one migration instead of two for users, and only one release whose notes say "the window is new"; the owner may prefer that, and the plan supports it, with the rollback then limited to a roll-forward fix (decision 1).

## 6. Owner steps

Each of these is the owner's, and nothing after it starts without his word.

### Owner step 1 (stage 2): the hands-on desktop check

After lanes `a11y` and `e2e-windows` and the focus fix are merged, the agent gives him one command line that starts a native build in a home of its own next to his installed 0.6.0, with a fake app to host.
On his real desktop, with the mouse:

- [ ] Click the tray icon: the window opens next to it, in one piece, and a click elsewhere closes it.
- [ ] Every view opens and goes back: an app's panel, All apps, Details, History, Settings, About.
- [ ] Start and stop the test app from its row; the row moves and the summary follows.
- [ ] In All apps, hovering a row shows Pin in the sparkline's place, and pinning works.
- [ ] Right-click the tray icon: the menu matches today's.
- [ ] The tray icon matches the taskbar when it switches between light and dark.

With the keyboard and Narrator (Windows + Ctrl + Enter):

- [ ] Tab and Shift+Tab reach every control, arrows move between rows, Escape goes back, then closes.
- [ ] Narrator reads each view's title, each row (name and state), each button, and the summary's full words.

With High Contrast (Windows + Left Alt + Print Screen):

- [ ] Every button has a border, the focused control is clear, and the window has its 1 px border.

Then reply "desktop ok", or what looked wrong.

### Owner step 2 (stage 4): install the release candidate over his own copy

- In his installed N8 Tray 0.6.0: Settings, turn on "Beta versions", then Install when the update shows (this is the real bridge, signed with the real key).
  If he prefers, the agent gives him the installer to run by hand instead (decision 2).
- Then, in normal use for as long as he likes: the icon is in the same place, his apps kept running, it starts at sign-in after a restart, his settings are there, Installed apps has one N8 Tray entry, and a notification shows when an app stops.
- A toast appears: CI can only see that Windows took the notification, not that it was shown (on the runner Windows could not say what was set for the sender), so this is checked on his PC; the agent can give him a way to raise one (an app over a memory limit set for it).
- If anything is wrong: Settings, "Beta versions" off, and the agent publishes the rollback build to the beta channel.

### Owner step 3 (stage 4): the go word

"Ship it" releases the switch to the stable channel: the repository variable `NATIVE_STABLE_GO` is set to `true` (Settings, Secrets and variables, Actions, Variables; or `gh variable set NATIVE_STABLE_GO --body true`), then `npm run release`, then App release publishes the native installer.
Until the variable is `true`, App release refuses every real publish and says why, so an unrelated release tag from main cannot hand the native shell to every 0.6.x install before this word.
Do not tag a stable release before the go word; if one is tagged anyway, set `NATIVE_STABLE_GO` and run App release again with that tag, and until then 0.6.x copies find no feed on that release (404) and simply do not update.
From R1 on the gate is per version (D49): `NATIVE_STABLE_GO` is replaced by `STABLE_GO`, whose value must be the tag's major.minor, so this word opens 0.7 only (it ships from main before the rename merges, under `NATIVE_STABLE_GO`).

### Owner step 4 (stage 4b): the rename's go word

- His word before the repo is renamed on GitHub, since the rename changes public links.
- The rename's two pull requests (contract 3 and the rename) merge only after v0.7.0 is published stable and the repository is renamed.
- R1's release candidate goes to his PC through the beta channel, as in steps 2 and 3: his four apps stay hosted (through the bridge), his settings and history are there, `%LOCALAPPDATA%\Traybay` exists, Installed apps shows one Traybay entry, and the tray icon is back on the taskbar (dragged out of the overflow once if Windows hid it).
- Then his go word for R1 to stable: the repository variable `STABLE_GO` is set to `0.8` (`gh variable set STABLE_GO --body 0.8`), then `npm run release`, then App release publishes R1.
  App release refuses every real publish of a tag whose major.minor is not `STABLE_GO`, and says why; each later minor release needs its own word, and patches of a cleared minor (0.8.1) need none.
- Since 2026-12-07 the owner's approval in GitHub replaces `STABLE_GO` ([RELEASE-APPROVAL.md](RELEASE-APPROVAL.md)): every release and every published candidate waits at "Sign with the updater key" until he approves the run, patches included.

### Owner step 5 (stage 4c): cut (D46)

The first macOS and Linux releases are not built, so this step no longer exists.
The text below is the earlier plan.

- His word to put the first macOS and Linux builds on the beta channel, then his word to move them to stable.
- He is not asked to try them himself: CI's install, start and update tests are the evidence, and what CI cannot show (a real Mac's first-open prompt, a real GNOME or KDE tray) is listed in the release notes as not yet tried on real hardware, until someone has (decision 8).
- His word on the website copy that says Traybay runs on Windows, macOS and Linux, with the Mac first-open steps (lane `site-copy`, in the website's own repo).

### Owner step 6 (stage 5): delete the Tauri app

His word once the switch is confirmed on his PC and after the native shell's stable stretch on Windows.
Then the Tauri app (`app/`) and its CI jobs are deleted (D46).

### Owner step 7 (after R1): his apps on contract 3, then the end of the bridge

- As each app lane merges, the agent installs the new version on his PC the way that app installs (VoiceDock's `npm run setup`, the PowerShell installers for N8 Hotkeys, N8 Commentary and Lead Scraper), with his word for each, since they are his running apps; N8 Commentary's extension also needs one reload in Chrome.
- His word for R2 once Details shows no app on the old contract.

### Owner step 8 (after R2): the end of the migration code

His word for R3, once R2 has run on his PC without a fault.

### Owner step 9: the old names outside the repos

- Rename the password store entries under `n8tray/` to `traybay/` (`pass mv`), since agents never touch the store; any `.env.pass` naming them is updated in the same lane as the code that reads it.
- His word to move `C:\Users\natha\Scripts\n8tray` to the trash once N8 Hotkeys and N8 Commentary run from their new folders, and to rename the archived repos (decision 12).

## 7. Lanes

One lane is one pull request.
Order and scope only, no time estimates.
Each lane follows the agent-brief playbook's rules, keeps the native shell out of what users get until lane `switch`, and ends with `npm run lint`, `npm test` and `npm run check:native` green locally and every CI check green.

| Step | Lane | Owns | Runs with | Done when |
|---|---|---|---|---|
| 0 | `tidy` | `crates/n8tray-contract/src/manifest.rs` (the `Budget` doc comments only), `native/src/report.rs`, `native/src/tray.rs` (texts only), a product-name constant in `crates/n8tray-core` and the host texts that use it, `native/Cargo.toml` features | 2a, 2b, 3a, 3b, 3c | `DEFAULT_WARN_MB` and `DEFAULT_MAX_MB` say they are unused by the host since D38 and kept so contract 2 is unchanged; `git grep '"N8 Tray'` in `native/src` finds only words about the PowerShell tray or the installed Tauri app; the `software`-only build is compared with Skia on the merged screens and the default decided, with a D entry |
| 1 | `focus` (in progress, another lane) | `native/src/window.rs`, `native/src/life.rs` | everything but 2b | as its own brief says |
| 2a | `a11y` | `native/ui/**`, `native/src/view/**` | 0, 3a, 3b, 3c | every view passes a keyboard walk (`gallery::tests::tab_through`) and has accessible names and roles for every control, checked by a test over the UI Automation tree on Windows |
| 2b | `e2e-windows` | `native/tests/e2e/**`, a new Windows job in `ci.yml` | 0, 2a, 3a, 3b, 3c; after 1 | on a Windows runner the release exe starts in a test home with the fake module, and a UI Automation driver opens the window from the tray, walks every view, starts and stops the app, toggles a setting, checks the window closes on focus loss and exits cleanly; screenshots uploaded |
| 3a | `notify` | `crates/n8tray-platform/src/win/toast.rs` (new), `native/src/notify.rs` (new), the `Event::Notify` arm in `native/src/shell.rs` | 0, 2a, 2b, 3b, 3c | a toast shows in a test home with a test AppUserModelID; in the real home it uses the installer's ID; a failure is logged, never fatal; tested on the Windows runner |
| 3b | `updater` | `native/src/update.rs` (new), `native/src/main.rs` (start counter, safe mode), the install arms of `native/src/view/intent.rs` and `native/src/tray.rs`, `minisign-verify` in `native/Cargo.toml` | 0, 2a, 2b, 3c; after 3a (shares `shell.rs`) | downloads, verifies against the key built in, refuses a bad signature, runs the installer with `/P /UPDATE /R /ARGS`; installs only with `N8TRAY_UPDATE_FEED` set and in a test home until lane `switch`; safe mode tested with a test build that fails twice |
| 3c | `installer` | `native/installer/**` (NSIS script, build script), a build-the-installer step in CI's Native job | 0, 2a, 2b, 3a, 3b | the script reproduces 0.6.0's install (folder, Installed-apps key, shortcut and its AppUserModelID, exe name), as read from a real 0.6.0 install on a runner and compared in CI; accepts `/P`, `/S`, `/UPDATE`, `/R`, `/ARGS`; closes only `n8tray.exe` from its own folder; the uninstaller keeps `%LOCALAPPDATA%\N8Tray` |
| 3d | `bridge` | `native/tests/bridge/**`, the Bridge (Windows) job in `ci.yml` | after 3b and 3c | old-to-new, new-to-old, safe mode and by-hand runs from "Testing both ways" all pass on the runner |
| 3e | `rc-channel` | `.github/workflows/rc.yml` (new), `scripts/updater-feed.mjs` (a `--feed-name` option) | after 3c; with 3d | "Run workflow" with a commit and a version such as `0.7.0-rc.1` builds the native installer, signs it with the real key in a read-only job, and publishes it to the `beta` release as `beta.json` plus uniquely named files (replacing only `beta.json`); a dry run leaves nothing published |
| 4 | `switch` | `native/src/home.rs` (guard removed), `native/src/main.rs`, the exe name, `native/scripts/check-release.mjs` (inverted), `.github/workflows/app-release.yml` (builds the native installer), `crates/n8tray-core/src/update.rs` (reads `traybay-windows.json` at `n8watkins/traybay` first, then `latest.json`), `README.md`, a D entry | after all of stage 3 and owner step 1 | the bridge job passes on this commit, with a real-home variant added (no `N8TRAY_HOME`, which lane `bridge` needs only while `home.rs` refuses the real home) that asserts the `Run` value as the shells write it, the legacy check of D13, the real AppUserModelID on the shortcut and in the toasts, `N8TRAY_RUN_DIR` as the hosted app sees it, and the WebView data folder gone and its deletion logged, and that tells the native exe apart by something a release build has (not the `test-updates` marker); `rc.yml`'s check job queries the commit's check runs and refuses it unless `Bridge (Windows)` is `success`; App release on a test tag in a fork or a dry run produces the same file names and `latest.json`, and refuses a real publish while the repository variable `NATIVE_STABLE_GO` is not `true`. Then, in order: the lane merges after review and green CI (merging releases nothing); `rc-channel` builds rc.1 from main and the owner tries it (owner step 2); his go word sets `NATIVE_STABLE_GO` (owner step 3); then the stable release |
| 4b-1 | `contract-v3` | `spec/**` (contract 3, its schemas, fixtures and examples), `crates/n8tray-contract` and `crates/n8tray-conformance` renamed to `traybay-contract` and `traybay-conformance` with the new commands, the kit's README | built during owner step 2; merged after owner step 4, just before 4b-2, with no release between | the kit checks and probes contract 3 only; every fixture is contract 3; the fake module and the test tray speak contract 3; `cargo install` from a branch build works on all three runners |
| 4b-2 | `rename` | everything else in "What changes", in the native shell and the installer; `crates/traybay-core/src/migrate/` (the data folder and install migration); `crates/traybay-core/src/legacy/` (the contract 2 bridge); the name check in `scripts/check-text.mjs` with its allowlist; README and a D39 entry | after 4b-1 | the bridge job's rename runs pass (R0 to R1 with a contract 2 fake module hosted through the bridge and a contract 3 one natively; a crash injected after each migration step, then a clean finish; an old copy started after the move is asked to exit); (the macOS and Linux bundle check is not needed, D46); the name check passes with only the allowlisted places |
| A1 to A4 | `voicedock`, `n8hotkeys`, `n8commentary`, `leadscraper` (each in its own repo) | as "The owner's apps: what each must change" | with each other; released only after R1 is on the owner's PC | each app's CI runs the contract 3 kit; installed on the owner's PC, the app is hosted on contract 3 and its old manifest is gone; its repo's name check passes |
| R2 | `end-bridge` | `crates/traybay-core/src/legacy/` (deleted), its call sites, `spec/v2/contract-v2.md` and the contract 1 and 2 schemas and fixtures (deleted), the old-folder removal in `migrate/`, the allowlist | after A1 to A4 and owner step 7 | no contract 2 code; on the bridge job an R1 install with the old folder holding only known files updates and the folder is gone; one holding an unknown file keeps it and shows the Details line (built 2026-12-07, D56: the Bridge job is gone, D54, so these are unit tests in `migrate/`) |
| R3 | `end-migration` | `crates/traybay-core/src/migrate/` and the installer's migration section (deleted), the allowlist (history only), App release freezing `latest.json` and `beta.json` at R2 | after owner step 8 | the name check's allowlist holds only history; the Bridge job's 0.6.0 run reaches the current release through R2 |
| X | `name-sweep` (other repos) | the owner's ops notes (`STATUS.md`, `HANDOFF.md`), the dotfiles hook test string, Scribe's vocabulary sample, Pulse's reference page, the agents' memory files | after R1 | no live mention of the old name outside history in those repos |
| M1 | `tauri-catch-up` (cut, D46; never started) | `app/ui/**`, `app/src-tauri/src/tray.rs`, `hub.rs`, `main.rs` (macOS and Linux parts) | 0 to 3e; not with `shell-common` | the Tauri window shows pins, compact rows, the height limit and the per-app memory warning (D32, D35, D38); the tray menu has an "Open" item at the top; on macOS the app is an accessory (no Dock icon) with a template tray icon; on Wayland the window opens at the top right of the work area; the WebDriver tests on Linux cover the new views |
| M2 | `bundles` (cut, D46; merged in #79 before the decision, its Bundles (Linux) and Bundles (macOS) jobs are deleted by lane 5) | `tauri.conf.json` bundle targets and `bundle.macOS`, new macOS and Linux jobs in `ci.yml`, `app/ui/tests/e2e/` install and update scripts for both, a test-only `--install-update` | 0 to 3e, M1 | on every pull request touching `app/`: a universal dmg and `.tar.gz`, an AppImage and a deb are built; each installs and starts with the fake module hosted; old-to-new updates pass on both systems with a throwaway key |
| M3 | `parity-list` (the upkeep is cut, D46: `docs/PARITY.md` is frozen) | `docs/PARITY.md` (new), `README.md` (the systems it runs on and what each has) | anything | every window feature is listed with the shells that have it; the README says plainly: Windows (native), macOS and Linux (the same app in a web view), with the Mac first-open steps |
| 5a | `shell-common` (cut, D46: with one shell there is nothing to share) | `crates/n8tray-shell` (new), the copied files in `native/src` and `app/src-tauri/src` (`logs.rs`, `recent.rs`, `open.rs`, `report.rs`, the menu model, the badge, the command checks) | after 4 and M1 | each copied file exists once; both shells' tests pass unchanged; one settings-and-commands list with each shell's exceptions |
| 5b | `feeds-per-system` (cut, D46: Windows has the one feed) | `scripts/updater-feed.mjs`, `.github/workflows/app-release.yml` (macOS and Linux jobs, the carry-forward, the `traybay-*.json` feeds next to `latest.json`), `rc.yml` | after 4 and M2 | a release builds only the systems whose files changed and carries the other feeds forward; `latest.json` names only Windows; a dry run shows every feed and the files it names exist |
| 4c | `first-mac-linux` (cut, D46) | the release itself: `npm run release`, App release, the beta feeds; the release notes' first-open steps | after 4b, 5b and owner step 5 | the beta feeds for macOS and Linux name the new builds; installed from the release page on runners, each starts and updates to the next beta; then stable on the owner's word |
| 5 | `retire-tauri-windows` (now: delete the Tauri app) | the Tauri app (`app/`), its remaining CI jobs (the Bundles, App, Update (Windows) and macOS jobs were already removed on 2026-12-07), the Tauri parts of App release, the Bridge job's rollback run, `native/scripts/check-release.mjs`, `docs/PARITY.md` | after the switch is confirmed (owner step 6) | as "What retiring the Tauri app means": no Tauri app, no Tauri or macOS or Linux job in CI or App release, the native shell green on Windows |
| S | `site-copy` (the website's repo, not this one) | the Traybay page | after the switch | the page says Traybay is a Windows app with no macOS or Linux version planned (D53), and links the Windows download; the macOS and Linux parts (downloads, the Mac first-open steps) are cut, D46; approved by the owner |

Merge order (D46: `tauri-catch-up`, `parity-list` upkeep, `shell-common`, `feeds-per-system` and `first-mac-linux` are cut; `bundles` already merged in #79): `tidy`, then `focus`, `a11y`, `notify`, `installer` in any order, then `updater` (after `notify`), `e2e-windows` (after `focus`), then `bridge` and `rc-channel`, then `switch` (R0), then the repo rename, `contract-v3` and `rename` back to back (R1), then the app lanes A1 to A4, then `name-sweep` and `site-copy`, then `end-bridge` (R2), then `retire-tauri-windows` (which deletes the Tauri app, after the owner confirms the switch, owner step 6, and may land earlier than R2 if the rename lanes have merged) and, on the owner's word, `end-migration` (R3).
`a11y` and `e2e-windows` may touch the same view files through test helpers; if so, `a11y` merges first and `e2e-windows` rebases.
`contract-v3` and `rename` touch every lane's files: they are built on their branches during owner step 2, rebased once the lanes before them have merged, and nothing else merges while they are in their final review.
The app lanes are in other repos, so they run in parallel with each other and with this repo's lanes; only their releases wait for R1.
Tell running lanes when main moves under them.

## 8. Risks

| Risk | What it would do | What keeps it from happening |
|---|---|---|
| The bridge fails on a real 0.6.0 install | Installs stuck on the Tauri app, or a broken shell | The bridge job builds the real 0.6.0 from its tag; the owner's own copy takes the candidate first through the real feed and key (owner step 2) |
| The installer differs from Tauri's in a key or a shortcut | Two Installed-apps entries, a lost shortcut, notifications that stop | Lane `installer` reads a real 0.6.0 install on a runner and CI compares; the bridge job checks the entry count and the AppUserModelID |
| The signing key is lost or a different key is used | Installed copies can never update again (D27) | The same `TAURI_SIGNING_PRIVATE_KEY`, its backup in the password store; the bridge job fails on a key mismatch |
| Hosted apps stop or show their own icons during an update | VoiceDock restarts or flickers an icon | The installer closes only `n8tray.exe`; Job Objects reopened by name; the bridge job asserts the fake module's pid and a lease gap under 15 s |
| A native release cannot start | The tray is gone until the user reinstalls | Safe mode installs the next fix after two failed starts; the rollback build is always publishable until stage 5 |
| The rename breaks apps | Apps' manifests ignored, apps show their own icons | The contract 2 bridge in R1; no app release before R1 is on the owner's PC; the bridge job hosts a contract 2 and a contract 3 fake module through the update |
| The data folder migration stops halfway | Settings or history lost, or apps left stopped | Copy first, originals untouched until R2; a journal that makes every step repeatable; the bridge job injects a crash after each step |
| An old N8 Tray starts after the move | Two hosts, apps hosted twice | Traybay holds both host locks while it runs, asks an old copy to exit when it finds one, and removes its `Run` value |
| Someone else's app on contract 2 (the contract was public) | Not hosted after R2 | No such app is known; R1's release notes and the README announce contract 3 and the date the bridge ends by release; such an app still runs standalone |
| An app is forgotten | It runs standalone after R2 | The list in "The owner's apps" was built from the installed manifests on his PC, his projects and his repos; R2 waits until Details shows no contract 2 app |
| N8 Commentary's native messaging host is renamed | The Chrome extension cannot reach its host | Lane `n8commentary` changes the host name, the registry entry and the extension together, and its CI checks the three match |
| An install skips R1 | No bridge for it | The stepping stone R2 migrates it; its contract 2 apps run standalone until updated |
| The feed redirect stops working | Old installs never see an update | R0 already reads the new address; never reuse the old repo name under `n8watkins` |
| The repo rename skips App release | A release with no installer and no feed (`if: github.repository == 'n8watkins/n8tray'`) | Lane `rename` changes the guard; its rename run checks App release on a dry run |
| The native window feels different on the real desktop (focus, a frame at the wrong size on a mixed-scale setup, D33, D36) | The owner's daily use suffers | The focus lane, owner step 1, and the candidate stretch before the go word |
| Windows forgets the tray icon's taskbar placement after the rename | The icon moves into the overflow once | Said in the rename's release notes |
| (Cut, D46) Mac users give up at the first-open prompt | Fewer Mac users, or a report that the app is "damaged" | The steps before the download button and in the README; Developer ID and notarization stay a one-lane addition (decision 7) |
| (Cut, D46) A Linux desktop shows no tray icon (GNOME without the AppIndicator extension) or the AppImage needs FUSE | Traybay runs with no way to open it | The download page names both needs; the deb pulls in the AppIndicator library; the app logs a clear line when no tray host answers |
| (Cut, D46) The two shells drift | A fix or a setting on one system only, unnoticed | One host, one shell crate (`shell-common`), one settings list with declared exceptions, `docs/PARITY.md` |
| (Cut, D46) The feed carry-forward breaks | A Mac or Linux install sees no updates, or a needless one | `feeds-per-system`'s dry run checks every feed names a file that exists on a release; the macOS and Linux update tests read the published feeds' shape |
| (Cut, D46) macOS and Linux releases are tried only in CI | A real-desktop bug ships | Beta first; the notes say what was not tried on real hardware (decision 8) |

## Decisions for the owner

All decided.
On 2026-11-29 the owner settled that everything is renamed: the data folders, the contract (now contract 3), its crates and tools, and the notification id (`dev.n8builds.traybay`); the macOS and Linux parts of that are not needed since D46.
On 2026-11-30 he accepted every recommendation below ("All of these options that you recommend, I'm cool with your recommendations"), so each item is now the plan, recorded as D39 in `docs/DECISIONS.md`.

1. **When the rename ships.**
   Decided 2026-11-30: its own release (R1) right after the switch is confirmed on his PC, built while he tries the switch candidate, because the switch can then roll back to the Tauri app as an ordinary update and a failure has one cause.
   Not chosen: both in one release.
2. **How he gets each release candidate.**
   Decided 2026-11-30: through the "Beta versions" switch in his installed copy (the beta channel for his test copy), so it runs the exact update every user will.
   Not chosen: running the installer by hand.
3. **Version numbers.**
   Decided 2026-11-30: R0 (the switch) is 0.7.0, R1 (the rename) 0.8.0, R2 and R3 the next releases after them, (the first macOS and Linux builds in the release after R1 are cut, D46); one version line for all three systems, each system's feed naming its own last build; 1.0 stays a separate decision.
4. **The Windows rollback path until stage 5.**
   Decided 2026-11-30: the old Windows app stays buildable, with its Windows CI jobs, until the native app has had a stable stretch (stage 5), so a rollback release can be published at once if it is ever needed; after stage 5 a Windows rollback is a native fix release.
5. **First macOS and Linux releases: before or after the Windows switch.**
   Cut 2026-12-01 (D46): there are no macOS or Linux releases.
   Decided 2026-11-30: after the switch and after R1, prepared in parallel from now on, so they start as Traybay on contract 3 with nothing to migrate, and the Windows switch is not held up by them.
6. **Formats.**
   Cut 2026-12-01 (D46): not needed.
   Decided 2026-11-30: one universal dmg download for macOS, an AppImage and a deb for Linux, x86_64 only on Linux; rpm and Linux arm64 when someone asks.
7. **Apple signing.**
   Cut 2026-12-01 (D46): not needed.
   Decided 2026-11-30: no paid Apple account for now; ship ad-hoc signed, not notarized, with the first-open steps on the page and in the README.
   Developer ID and notarization come only if he ever joins the Apple program, which changes nothing else.
8. **How macOS and Linux are verified.**
   Cut 2026-12-01 (D46): not needed.
   Decided 2026-11-30: CI's install, start and update tests on each system plus a beta first, and the release notes say what was not tried by hand on a real Mac or Linux desktop; he is not asked to test them.
9. **Feature pace.**
   Cut 2026-12-01 (D46): there is one shell, so there is no pace difference.
   Decided 2026-11-30: new window features land on Windows first; fixes reach every system in the next release; the Tauri window gets features in batches, through port lanes he calls for, tracked in `docs/PARITY.md`.
10. **The control-plane path.**
    Decided 2026-11-30: the contract address is renamed to `/traybay/v3/` instead of `/n8/v2/`, since every app changes its routes for contract 3 anyway and the path then names the contract it belongs to.
    Not chosen: `/n8/v3/`.
11. **Where N8 Hotkeys and N8 Commentary live.**
    Decided 2026-11-30: each gets a repo of its own (`n8watkins/n8hotkeys`, unarchived, and a new `n8watkins/n8commentary`), moved out of the archived PowerShell tray repo with their history, and each is installed outside `Scripts\n8tray`.
    Not chosen: unarchiving the PowerShell repo for their changes.
12. **The archived repos.**
    Decided 2026-11-30: the archived `n8watkins/n8tray-v1` is renamed to `n8watkins/traybay-v1` (still archived, history kept, the old address redirecting), so no live repo name carries the old name.
13. **Publishing the contract kit.**
    Decided 2026-11-30: the developer kit stays on GitHub, installed from a git tag as today, which needs no new secret; `traybay-contract` and `traybay-conformance` go to crates.io (the names are free) only if an app outside his own wants `cargo install traybay-conformance`.
14. **The bridge's time box, and the old folder.**
    Decided 2026-11-30: R2 follows the last of his four apps' contract 3 releases, and comes no later than the second release after R1 whatever is left; an app not updated by then runs standalone until it is.
    The old folder is removed once all four apps are updated, and at most two releases after the rename.

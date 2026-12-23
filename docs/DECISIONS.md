# Decisions

Why N8 Tray is built the way it is.
Newest last; an entry is never rewritten, only superseded by a later one that says so.

## D1. A public repo for the host and the contract (2026-11-09)

The rebuilt N8 Tray (Tauri 2 at first, Windows only since D46) and its contract live in this public repo, `n8watkins/n8tray`, under the MIT license.
The PowerShell tray and the private modules (N8 Commentary, N8 Hotkeys) moved to the private repo `n8watkins/n8tray-modules` (renamed `n8watkins/n8tray-v1` and archived on 2026-11-11), which held the `n8tray` name until this repo took it.
Lead Scraper stays private in its own repo.
Public, because apps such as VoiceDock that anyone can install must be able to read the contract and run its conformance kit.

## D2. The contract first, alone (2026-11-09)

Phase 1 (the contract: spec, JSON Schema, fixtures, conformance kit) is merged and tagged before any other work starts.
Four tracks then build against it in parallel: the tray app, VoiceDock's engines, the adopters and the other platforms.
After that the contract changes only through a pull request that updates the spec, schema, fixtures and types together, so no track builds on a moving target.

## D3. Rust for the workspace, release-kit for releases (2026-11-09)

The host and the contract crate are Rust, as the plan's Tauri app needs.
release-kit (package mode) owns commits, versions, notes and releases; the root `package.json` exists for it and runs the Cargo checks.
The workspace version lives once, in `Cargo.toml` `[workspace.package]`, and `.release.json` lists it and its `Cargo.lock` entries as version files.

## D4. Our own Dependabot file (2026-11-09)

`.github/dependabot.yml` started as release-kit's and adds a Cargo entry.
It drops the kit's marker line so a re-run of apply keeps it instead of replacing it and losing Cargo; apply still checks the kit's rules on it.
When a kit release changes its Dependabot file, merge the change in by hand.

Since 2026-12-21 the Cargo entry covers the app (`native/`) and the web demo (`native-web-demo/`) as well as the libraries, in one entry, because the demo's test fails when a crate it shares with the app is at another version.
Before that only the libraries' lockfile was updated, not the one the shipped app is built from.
Slint and `n8-update` always wait for a person (`.release.json` `autoMerge.hold`).
A merged update never releases anything: it ships with the next release the owner asks for.

## D5. The JSON Schemas are normative; authoring is strict, run time is lenient (2026-11-09)

The schemas in `spec/schema/` define the shape of every document, and the specification adds only what a schema cannot express, as rule codes (section 11).
The Rust types must read exactly what the schemas accept; the fixture tests check that every valid fixture reads back unchanged through them.
The schemas reject unknown fields so that `n8tray-contract check` catches typos, while hosts ignore unknown fields at run time so that minor additions within contract 2 never break an older host.

## D6. Built-ins are described by manifests too (2026-11-09)

WSL Memory is Rust code inside the host, but it is described by a manifest with `status.type` `builtin`, which the host ships and never accepts from the modules folder.
Every hub row then comes from one kind of description, and the example set covers all five apps.

Note (2026-11-26): WSL Memory was dropped before it shipped (D34); the `builtin` status type stays in contract 2.

## D7. Fewer knobs than the plan's draft (2026-11-09)

The plan's draft manifest had `status.tokenFile` and `run.mode`.
The token file is always `<id>.token` and the status file always `<id>.status.json` in the runtime folder, and the only run mode is a long-running app, so both fields are gone: one less way to get a manifest wrong.
A field can be added later within contract 2 when a second value exists.

## D8. Test overrides for the folders (2026-11-09)

`N8TRAY_RUN_DIR` and `N8TRAY_MODULES_DIR` override the runtime and modules folders, and apps must honor `N8TRAY_RUN_DIR`.
That is what lets an app be tested against the conformance kit's test tray in CI without touching the real folders.

## D9. Phase 0's lease is the contract's lease (2026-11-09)

The lease N8 Tray 0.26.0 writes and VoiceDock 1.2 reads (heartbeat every 5 s, fresh for 15 s either way, host pid alive, a 30 s grace at start, never deleted) is section 8 of the specification unchanged.
A fixture holds exactly what the PowerShell tray writes, so the schema can never drift from the tray that runs today.

## D10. The conformance kit is one crate, installed with Cargo from a tag (2026-11-09)

`crates/n8tray-conformance` builds both tools, `n8tray-contract` (check, probe, the test tray) and `n8tray-fake-module`, so one install gives an adopter everything, and the contract library stays free of the HTTP server and process-table dependencies the tools need.
Adopters install it with `cargo install --locked --git https://github.com/n8watkins/n8tray --tag vX.Y.Z n8tray-conformance`, which works on every GitHub-hosted runner without a release pipeline; prebuilt binaries can come with the Tauri release work.
The probe reads process creation times through sysinfo, which gives whole seconds, so its identity check allows for that; the host will use the precise OS calls.

## D11. One OS crate with unsafe code, and only there (2026-11-09)

The workspace forbids unsafe code.
`crates/n8tray-platform` is the exception: it denies unsafe code too, but allows it in `src/win/`, where each Windows API is wrapped once behind a safe function, and in two `libc::kill` calls on Unix.
`n8tray-core` keeps the workspace's `forbid` and takes the OS only through those safe functions, so its logic is tested with data.
The process snapshot on Windows is one `NtQuerySystemInformation(SystemProcessInformation)` call per pass, the way Task Manager reads processes: pid, parent, creation time to 100 ns, CPU times, working set and private bytes for every process at once.
macOS and Linux read the same through sysinfo until their phases.

## D12. Every app the host starts runs in a named Job Object (2026-11-09)

On Windows the host creates the job `Local\N8Tray.App.<id>` and starts the app suspended, puts it in the job, then resumes it, so nothing the app starts can escape the job.
The job has no kill-on-close: apps keep running when N8 Tray exits, and after a restart the host opens the job by name again.
`resources.hardCapMb` becomes the job's memory limit.
A force stop ends the job, never a process outside it; an app the host did not start (found running) is only ever asked to stop.
Note (2026-12-13): since the rename (D49) the job is `Local\Traybay.App.<id>`; the rule is unchanged.

## D13. The host watches only while the PowerShell tray runs (2026-11-09)

When `Local\N8Tray_SingleInstance` exists, the new host reads every app's status but writes no lease and starts, stops or restarts nothing, so the two trays never fight over an app.
Replacing the old tray (spec 8.1, plan section 15) comes with the switch-over in Phase 9.
With `N8TRAY_HOME`, `N8TRAY_RUN_DIR` or `N8TRAY_MODULES_DIR` set, the folders are not the ones the old tray uses, so the host ignores it; that is how a build is tried next to the running tray.

## D14. "Start with N8 Tray" applies when an app is first found (2026-11-09)

An app whose start-with-N8-Tray setting is on (the manifest's `autoStartDefault` until the user changes it) starts when the host starts, and also when its manifest appears while the host runs, so installing an app makes it run without restarting the tray.
It applies once per app per host run: an app the user stopped stays stopped.
An app that exits unexpectedly while it should run is restarted after 5 s, 30 s and 2 min, and the host gives up at the fourth exit in 10 minutes, as the PowerShell tray did for N8 Hotkeys.

## D15. TypeScript types generated with ts-rs (2026-11-09)

The plan named specta for the bindings between Rust and the window's TypeScript.
The snapshot types in `n8tray-core` derive `ts_rs::TS` instead: ts-rs is stable, needs no Tauri plugin, and keeps `n8tray-core` free of Tauri.
`cargo test` writes the files to `app/ui/src/bindings/`, and CI fails when they differ from what is committed, so a mismatch fails the build as the plan asks.

## D16. A host folder of its own, and `N8TRAY_HOME` (2026-11-09)

Besides the contract's folders (modules, runtime), the host keeps `settings.json`, `status.json`, `logs/` and `history/` in `%LOCALAPPDATA%\N8Tray` on Windows, `~/Library/Application Support/N8Tray` on macOS, and the XDG config and state folders on Linux.
`N8TRAY_HOME` moves all of it, and the contract's folders, under one folder.
The status file is the snapshot the window shows, rewritten every 10 s and on every level change, so tests and scripts can read the host's state without a window.

## D17. The window exists only while it is used (2026-11-09)

The tray icon and its menu are native and need no WebView.
The window (and its WebView2 processes) is created when it opens, hidden when it closes or loses focus, and destroyed 10 s after it was hidden, so its memory goes back to the system; reopening within 10 s is instant, later it takes about 0.3 s to create and draw.
It was 60 s until 0.2.1; measured on the owner's PC on 2026-11-10, the hidden window kept about 100 MB private (six processes, 280 MB working set) for that whole minute, while creating it again took 270 to 350 ms plus about 60 ms to draw.
The owner reopens it within seconds when he does at all, so 10 s keeps that instant and frees the memory 50 s sooner.
The menu is rebuilt only when its shape changes (an app or an action appears or goes); otherwise only the texts and states that changed are updated, so an open menu does not flicker.

## D18. The window gets four commands and no plugins (2026-11-09)

`capabilities/hub.json` gives the window `get_snapshot`, `module_action`, `open_item` and `hide_window`, and the snapshot event, nothing else: no file system, shell, HTTP or opener plugin.
`open_item` takes an app id and the key of an entry the manifest declared, never a path or URL, so the window cannot make N8 Tray open anything an app did not declare.
The only plugin is single-instance, used in Rust: starting N8 Tray again opens the window, `--hide` closes it and `--exit` ends the running copy.

## D20. One measurement pass, at the window's pace (2026-11-09)

The host measures every process with one OS snapshot per pass: every 3 s while the window is open or while something is happening (a start, a stop, an action, a planned restart, an app waiting for its demand process), every 10 s otherwise.
CPU is the CPU time a process used between two passes over the wall time and every logical processor, as Task Manager shows it; the first pass after a process appears has none ("measuring").
GPU counters, the most expensive read, are taken at most every 10 s, and only on Windows.
The figures users see are the host's for every process it counts; an app's own figures are used only for processes inside WSL and, when the host has no counters, for GPU, and a gap over 25% for a minute becomes a note in the panel.
A test measures one pass's CPU cost on every CI runner and fails above 0.1% of the machine at the 10 s pace (0.5% for debug builds).

## D21. Two memory levels from one reading (2026-11-09)

System memory has the PowerShell tray's thresholds and hysteresis: attention below 3.0 GB free, problem below 1.5 GB, back only 10% above the threshold (3.3 and 1.65 GB).
The level shown in the tray dwells 10 s both ways, as before.
The level pushed to apps with the `pressure` feature enters after the same 10 s but recovers only after 60 s, so an engine is not stopped and started again every few seconds while memory hovers (plan 5.5).
A problem notifies once per episode, as do an app's memory alerts; CPU alerts only color the row.

Note (2026-11-26): D34 removes the level shown in the tray and its notification; the level pushed to apps stays as described here.

## D22. History in memory and in day files (2026-11-09)

Every app and the tray itself keep 15 minutes in memory at 10 s resolution (the maximum memory and average CPU of each 10 s), sent with the snapshot for the sparklines.
On disk, one row per app per minute goes to `history/YYYY-MM-DD.csv` (UTC days): minute, app, memory, private memory, CPU, GPU memory and process count, kept for `history.keepDays` days (7).
CSV keeps the files readable without N8 Tray and cheap to append.

## D19. A lean WebView2, and handing memory back when idle (2026-11-09)

Measured on the owner's PC (Windows 11, WebView2 157), with the window open:

| WebView2 arguments | Processes | Working set | Private |
|---|---|---|---|
| Tauri's defaults | 6 | 344 MB | 157 MB |
| plus `--in-process-gpu` | 5 | 297 MB | 118 MB |
| plus `--disable-gpu --in-process-gpu --renderer-process-limit=1 --disable-background-networking` | 5 | 275 MB | 90 MB |

The window is a small static page, so it needs no GPU process and at most one renderer: the last row is the default.
`N8TRAY_WEBVIEW_ARGS` replaces the arguments, for measuring.
Most of WebView2's working set is shared, mapped runtime code; its private bytes are what it costs the system.

The tray hands its unused resident pages back to Windows (EmptyWorkingSet) 30 s after start and after its window is destroyed: start-up and the WebView touch far more memory than an idle tray keeps.
Measured, the idle tray's working set went from 33 MB to 5.4 MB (12.8 MB private), and back to 5.6 MB 70 s after the window closed.

The tray's own figures are its process and its window's processes, never the apps it started, although those are its child processes too.

## D23. App icons may be SVG (2026-11-09)

The hub shows each app's own icon, so users recognize the app at a glance, as the PowerShell tray's hand-drawn icons did.
Contract 2 allowed only `.png` and `.ico`; it now also allows `.svg` (spec 3.11), the preferred format because it stays sharp at every display scale.
This widens what is valid and makes nothing invalid, so it stays within contract 2; a kit release before it rejects an SVG icon in `n8tray-contract check`, and an app checked against it pins that kit.
The host never had a release that read manifests, so no installed host rejects such a manifest.
The host reads an icon itself (at most 256 KB) and the window shows it only as an image, so an SVG's scripts or external references never run; a missing or unusable icon shows the generic app glyph.
`spec/examples/icons/` has the icons for the five example apps, redrawn in SVG from the PowerShell tray's artwork: a speaker for VoiceDock, a keyboard for N8 Hotkeys, a camera for N8 Commentary, a briefcase for Lead Scraper and a memory chip for WSL Memory.

Note (2026-11-26): the WSL Memory icon left with its example manifest (D34); four example icons remain.

## D24. The window's budget is private memory; both figures are shown (2026-11-09)

Plan 3.6 gives N8 Tray budgets: idle with no window at most 30 MB and 0.2% CPU, with the window open at most 150 MB including the WebView, and back under 35 MB within 70 s of closing it.
The budget metric is private memory (private bytes on Windows): what N8 Tray alone costs the system.
The working set also counts WebView2's shared, mapped runtime code, which other WebView2 and Edge processes share, so it overstates the cost and moves with whatever else runs (D19).
The status details show both figures for the tray and for its window, and the snapshot carries `windowPrivateMb` next to `windowMb`.
CI enforces the 70 s as a ceiling of 120 s (2026-12-01): in 22 logged Windows runs the window's processes were gone 8 to 19 s after closing, but once WebView2 took 81 s to shut down on a busy runner with the memory under budget all along, so the script waits for the settled state (window gone, tray under 35 MB), reports a close slower than 70 s as a note, and fails only past the ceiling, printing the timeline of the samples.
`scripts/tray-budget.mjs` measures a release build in its own folders from the host's status file and fails CI on Windows when a figure is over budget; on Linux and macOS it reports the figures, since the budgets were set for the owner's Windows PC and WebKitGTK and WKWebView cost differently.

## D25. The hub (2026-11-09)

The window follows the mockup the owner approved on 2026-11-09, with the apps' own icons instead of letter tiles.
Each row has one action, Stop while the app runs and Start while it does not; Restart is in the app's panel and the right-click menu.
Its views are the hub, an app's panel (state, components, the last 15 minutes, processes, what to open, its settings), status details, settings and resource history (24 hours and 7 days from the day files).
The window is a view: Rust sends the snapshot and answers a fixed list of commands (`capabilities/hub.json`); which actions are possible, levels and texts are the host's, and the window only lays them out and words them.

It opens 2 px from the tray icon, away from the taskbar, inside the work area of the icon's monitor, on every taskbar edge, with an auto-hidden taskbar and from the overflow flyout: the PowerShell tray's rules, ported as `n8tray_core::placement` and unit-tested per edge.
Its height follows its content and it grows away from the taskbar; a window taller than the work area scrolls.
It is created hidden and shown only once it has drawn itself and reported its height (`fit_window`), so it appears in one piece; if it does not draw within 2.5 s it is shown anyway.
On Windows it is a tool window (no Alt-Tab or taskbar entry) with Windows 11's rounded corners.
A frameless Tauri window on Windows keeps invisible resize borders (7 px left and right, 7 px below on the owner's PC), so the placement positions the visible frame that DWM reports (`DWMWA_EXTENDED_FRAME_BOUNDS`), not the window rectangle; measured on the owner's PC, the visible edge sits exactly 2 px from the icon and the taskbar.
The window measures its content during layout, not in an animation frame, since a hidden WebView runs no frames; the native window gets the page's background color, so the first frame shown already matches.
Focus loss hides only a window that is shown: a window still being created can lose a focus it never had, and must still appear.
Keyboard: Tab and Shift+Tab through every control, arrows between rows and within a row, Enter and Space, Escape back to the hub and then closed.
High Contrast uses the system's colors through `forced-colors`, and each level stays a distinct dot.

The pictures for review come from Playwright against recorded snapshots (`app/ui/preview/`), the replacement for the PowerShell tray's `-Render`; the real window is tested through WebDriver on Windows and Linux.

## D26. No frozen prototypes in the window (2026-11-09)

`app.security.freezePrototype` was on since Phase 2, and the window never drew: Preact assigns `constructor` on every component it creates, which throws once `Object.prototype` is frozen, so the window stayed at "Starting".
It is off.
The window loads only N8 Tray's own bundled code under a strict CSP (`default-src 'self'`), with no remote content and no app code, so freezing the prototype guarded against little.
The WebDriver tests run the real window in CI, so a runtime failure like this one fails a pull request now.

## D27. Updates install on a click, signed with N8 Tray's own key (2026-11-10)

The host looks for an update at start (after a minute) and once a day, as before; Install in the window or the tray menu now installs it in place instead of opening the release page.
Tauri's updater plugin downloads it from the channel's feed and verifies its minisign signature against the public key in `tauri.conf.json` before anything runs; the window has no updater permission, only the `install_update` command, and the host shows the progress in the snapshot.
On Windows the per-user NSIS installer runs passively and starts N8 Tray again with the same arguments; the host stops first, so the lock and the lease are released.
The private key and its password are GitHub Actions secrets (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) and live in the owner's password store with an offline backup; losing the key means installed copies can never take another in-app update.

The installer is built and signed by `app-release.yml`, which runs after release-kit's Release workflow has published a release: release-kit verifies and publishes on Linux, and an NSIS installer needs Windows.
Its build job holds the key with read access only; a separate publish job, without the key, uploads the installer as `N8Tray_<version>_x64-setup.exe`, its `.sig`, a checksum file and `latest.json`, and never replaces a file already on the release.
Re-running release-kit's Release workflow after that fails, since it sees files it did not build; retry the app's part with "Run workflow" on App release instead.
Only Windows is built until the macOS and Linux phases.

CI builds two installers signed with a throwaway key (this version and the next patch) and updates one to the other end to end on Windows, through the real window.
`N8TRAY_UPDATE_FEED` points every channel at another feed for that test; the test builds trust the throwaway key and allow a plain-HTTP feed through `--config`, so the shipped app still accepts only HTTPS and only the real key.
The beta channel keeps its feed address but has no feed yet, because release-kit cuts only plain `vX.Y.Z` releases.

## D28. The release check leaves the app crate to CI and App release (2026-11-10)

release-kit's Release workflow verifies a tag by running `npm run release:check` on a bare Ubuntu runner, and offers no way to install system packages first.
The Tauri app (`n8tray`) needs the GTK, GLib and WebKit development packages to compile on Linux, so v0.2.0's Release run failed and nothing was published; the tag stays as it is and the next release carries its notes.
`release:check` now runs the format and text checks on everything and clippy, the tests and the build on every crate but the app (`npm run check:no-app`).
The app is still checked on every pull request (lint, tests and the real window on all three OSes, CI result being required), and App release builds it for real on Windows before anything is signed.
A CI job runs `npm run release:check` on a bare runner too, so a change that would break a release fails its pull request.
If release-kit gains a way to install system packages before its checks, this can go back to the full `lint`, `test` and `build`.

## D29. One list by state, one watch line, the tray's cost in private memory (2026-11-10)

The owner's first look at 0.2.1 found the hub's categories pointless and its watch notice confusing.
With four or five apps, the manifests' groups (Audio, Commentary, Hotkeys, Watchers) put one app under each heading: the headings said nothing a user acts on.
The hub is now one list in the host's order: what runs or is starting first, then what wants to run and does not (it needs a look), then what is stopped, then what is not installed or cannot run here, by name within each (`supervisor::list_order`).
The order is the host's, so the tray menu follows it too; the manifest's `group` stays in the contract and the snapshot and is no longer shown.
A pending action counts as running, so an app moves up as soon as it starts and down only once it has stopped.

While the PowerShell N8 Tray runs (D13), the window says so once: "Your PowerShell N8 Tray is managing these apps. This app is watching only; nothing here starts or stops apps.", with "Learn more" opening the why in place.
That state is how the two trays share the PC during the switch-over, not a fault: it no longer raises the level to "Needs attention" or replaces the status reason, so the pill and the tray icon keep showing the apps' and memory's health, and the tooltip carries a "Watching only" line.
While watching, rows show no Start or Stop button, since none would do anything.
A low-memory reason reads "Low memory"; the meter under it shows the figures.

Note (2026-11-26): D34 removes the PC's memory from the level, the pill and the tray icon, and the "Low memory" reason with it; they show the apps' health only.

The hub showed the tray's window as its working set (about 290 MB on the owner's PC), most of which is WebView2 runtime code shared with Edge (D19, D24).
The N8 Tray row and the status card's "N8 ... in all" now count the tray and its window by private memory, what they cost the system (about 115 MB with the window open); the status details still show both figures.

## D30. The icons are the owner's n8builds artwork (2026-11-25)

N8 Tray's icons are the owner's own n8builds artwork, not drawings made for the tray: a redraw tuned for 16 px was tried and dropped, because his originals shrunk to 16, 24 and 32 px stay legible and he wanted his artwork.
`tools/icons/make-icons.py` makes every file from three sources without redrawing anything; each is only cut out and resized:

- The app icon (every `icon.ico` entry from 16 to 256 px, `icon.png`, `32x32.png`, `128x128.png`, `128x128@2x.png`, and N8 Tray's own icon in the hub) is the Flow monogram on its bordered dark tile (`n8-flow-app.png`, the owner's pick), with the black outside its rounded corners made transparent along the border's own edge.
  At 16 and 20 px the blue border softens into a faint ring; the n8 still reads.
- The tray on a dark taskbar is the glowing logo (`n8builds-logo.png`), cropped to the mark with its black background keyed out (the art is light over black, so alpha is the brightest channel); its glow fades out close to the letters so it does not smear at 16 px.
- The tray on a light taskbar is the cyan and navy monogram (`n8-monogram-light.png`), already transparent, so only cropped; the white n of the logo would vanish there.

The tray follows the taskbar's colour live (owner, 2026-11-25).
On Windows the taskbar's colour is `SystemUsesLightTheme` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`, not `AppsUseLightTheme`, which a window's theme events follow and which can differ.
N8 Tray reads it at start and watches the key with `RegNotifyChangeKeyValue` on a thread of its own (`n8tray_platform::theme`), which sleeps until the registry signals a change: no polling, and no window needed.
The `WM_SETTINGCHANGE` "ImmersiveColorSet" broadcast was the other way; Tauri does not pass the tray's hidden window's messages on, so it would need a window of our own just to receive one message.
macOS and Linux keep the dark-taskbar art until they get a signal of their own.
The level dot over it (`badge.rs`) shows only on trouble (owner, 2026-11-25): healthy is the logo alone, because the dot covers most of the 8; amber, red and grey are as before, on either art.

## D31. The status card no longer shows the system's memory (2026-11-25)

The status card at the top of the window had a "Windows 8.9 / 31.1 GB free" row with a bar under its headline.
The owner asked for it gone, because Pulse, his system monitor, now shows the PC's memory.
The card keeps its headline, the "N8 ... MB in all" line (N8's own apps, not the system) and "Details".
Only the row and its meter were removed from the interface (`memoryMeter`, its markup and its styles).
The system memory reading itself stays, since it still feeds the status level and its "Low memory" reason, the low-memory notification, the tray tooltip, the status report and the free and total figures in "Details".
Per-app memory is untouched.

Note (2026-11-26): D34 removes everything this entry kept except the reading behind the pressure pushed to apps.

## D32. Pinned apps: hide what you do not use, never what runs (2026-11-25)

The owner approved a "pin" design so he can hide apps he does not use without deleting them.
Every hosted app is pinned or unpinned (`pinned` in the app's settings, `Command::SetPinned`); that is separate from whether it runs.
Pinned apps show in the main view; unpinned apps leave it and sit behind one line, such as "2 more", which opens the full list.
Nothing is deleted and the app's settings stay.

Hiding is about what is seen, never about what runs:

- An unpinned app that runs is on the line: "2 more · 1 running, 40 MB", or "2 more · 1 running" while its memory is not measured yet, and "2 more" while none runs.
  The memory is what each row shows (measured plus what the app reports inside WSL), written as the rest of N8 Tray writes memory (GB from 1000 MB).
- An unpinned app in trouble is back in the main view with its warning (`AppView.inMainView`), and is then not counted on the line.
  Trouble is read from the state, not the level: degraded, failed, a problem such as stopped while it should run, or an active resource alert.
  Starting and busy are normal work and pull nothing in, although their level is attention too.
  A turned-off app is never in trouble.
- An app pulled in by trouble stays in the main view for 30 s after the trouble clears, counted from the last snapshot that saw it, so a flapping app does not jump in and out.
  The host keeps this hold (`pins::TroubleHold` in the host's state) and drives it with the snapshot's clock, which tests pass in.
- The level, its reason, the tray icon's dot and N8's memory total count every app, pinned or not.
- `HostSnapshot.running` and `total` stay the hub's figures, every app pinned or not, as before: the shipped window and the copied status read them.
  The new window's headline uses `pinnedRunning` and `pinnedTotal`, pinned apps only; an app pulled in by trouble is shown but not counted there.
  `pinnedText` is that headline ready-made: "2 of 2 running", "Nothing pinned" when no app in the hub is pinned, or "No apps", never "0 of 0 running".
- The tooltip names the running apps the main view shows, pinned or pulled in by trouble, and counts the rest: "Running: N8 Hotkeys · 2 more running", or "2 more running" alone.
  That count is always `more.running`, and it stays whole when the names are cut.

`HostSnapshot.more` is `null` when every app is in the main view, never a line with a count of 0, so a view shows the line exactly when it has something to say.
Pinned applies only to apps shown in N8 Tray: "Show in N8 Tray" (`ownIcon`) and "Turned on" (`enabled`) keep their meaning.
An app with its own icon, or one hidden because it cannot run on this computer, is in no view of the hub and never on the line.
A turned-off app is still in the hub, as it is today, so unpinned it is counted on the line ("1 more") and listed behind it.
`SetPinned` for an id no manifest has saves an entry for it, as `SetOwnIcon` does, and shows nothing.

N8's memory total counts what N8 Tray measures, not memory an app reports inside WSL, while a row and the line add the reported part.
So the line's figure can be larger than its share of the total for an app that runs inside WSL; the total was left as it is, because the shipped window shows it.
Keeping an unused app stopped is the existing "Start with N8 Tray" switch (`autoStart`), not part of the pin.

A settings file without the key reads as pinned, so no migration was needed and the settings schema stays at version 1.
An older N8 Tray keeps the key through a load and a save (unknown keys are preserved), so going back a version loses no choice.
The core publishes the data now and the native window will show it; today's window does not read the new fields, and with every app pinned (the default) the snapshot reads as before apart from the new fields themselves.

## D33. The native shell: Slint next to the Tauri app until the switch (2026-11-25)

The owner decided N8 Tray becomes a native Slint app with no WebView, for memory, and that it must end up looking exactly like today's.
Only the shell and the window are replaced (`app/src-tauri` and `app/ui`); the UI-free crates stay as they are.
Lane N0 adds the skeleton as its own crate and binary, `native/` and `n8tray-native.exe`, so the Tauri app keeps shipping untouched until a later switch.

Its shape:

- `native/` is a Cargo workspace of its own with its own `Cargo.lock`, excluded from the root workspace, until the switch.
  In the shared workspace, Slint moved shared dependencies of the shipping app (icu, image, moxcms, zbus) and the root Lint and Test jobs checked a Tauri build with the native crate's features unified in, which is not the one that ships.
  Its path dependencies on `n8tray-core` and `n8tray-platform` stay members of the root workspace; only CI's Native job compiles Slint, and it runs the crate's format, lint and tests (`npm run check:native`).
  The exe's version resource takes the root workspace's version, which release-kit keeps.
  A release bumps N8 Tray's own crates, which `native/Cargo.lock` records, so the Native job and `check:native` first resolve the lock plainly (`cargo fetch`, which needs no output redirect, so it runs the same under Windows' `cmd`), which updates only those path entries and keeps every other dependency as committed.
  (Until 2026-11-26 they ran `cargo update -p` on the three crates, which also re-resolved those crates' dependencies and flipped the lock between two valid states on every run.)
- It runs only in a home of its own: without `N8TRAY_HOME`, or with it naming the installed N8 Tray's own folder, it exits with code 3 before it writes anything, its log included, and says why on stderr.
  In the real home it would become the host of the user's apps (status, history, lease) and the installed app would find the host lock taken at sign-in.
  `N8TRAY_RUN_DIR` and `N8TRAY_MODULES_DIR` are ignored: everything stays under the home.
- One `Shell` on the UI thread holds the host's handle, the latest snapshot, the tray icon and the window, if there is one.
  Host events, the taskbar's colour, tray and menu clicks and requests from a later copy are posted to the UI thread with `slint::invoke_from_event_loop` and handled one at a time.
- The tray is `tray-icon` 0.27 with `muda` menus, Pulse's version; with a lockfile of its own the GTK it needs on Linux no longer meets Tauri's.
  The menu is a line-for-line port of today's (same items, order, labels, states and in-place updates), the badge is today's drawing on plain RGBA, and the process lets its menus follow the system's dark mode exactly as Tauri's window library does (Windows 10 build 17763 or later, uxtheme from System32).
  "Start at sign-in" shows its state but is disabled: the setting it saves would make the installed app rewrite the real sign-in entry.
  If the tray icon cannot be created, N8 Tray exits, as the Tauri app does.
- The window's life (show, hide, the 400 ms guard after a blur, generations, waiting for the native window, drop or keep) is plain state in `life.rs`, tested without a toolkit; `window.rs` carries out its steps.
  A native window that never appears is dropped after 2 s.
- A panic on the UI thread unwinds out of the event loop to `main`, where the shell is no longer borrowed: the host is stopped and the tray icon removed as on a normal exit, then the process exits with code 101.
  The crate denies unsafe code, each of its own modules forbids it, and only Slint's generated module may allow it.
- The commands are plain Rust functions with today's validation: the window passes ids and keys only, never a path, a URL or a command line (D18).
- Slint is pinned to 1.19.1, Pulse's version, on the winit backend with the `accessibility` feature.
  Slint re-activates a window each time it shows it, so the window is shown once off screen and never activated (owned by a hidden window, so it never has a taskbar button or an Alt-Tab entry), then shown, hidden and placed only through Win32 (`n8tray_platform::window`).
  Its frame insets are 0 on the owner's PC (a frameless winit window keeps no invisible border); the placement still subtracts them, as for the Tauri window (D25).
- Single instance is a named mutex plus one named event per request (show, hide, exit) in `n8tray_platform::single`.
  The name is derived from the N8 Tray home, so the native shell never meets the installed app's lock, and two test homes never meet each other.
  The first copy opens the events before it takes the mutex, so a request from a copy started at the same moment is never lost; if the mutex cannot be created at all, the copy runs as the first one and logs it.
- Until the switch the native shell never writes the sign-in entry (the installed app owns it), shows no notifications (they are logged) and opens the release page for Install update instead of installing in place (D27).
  It runs on Windows only; on macOS and Linux it is compiled and tested in CI.
- Amendment (2026-11-30, native switch lane `notify`): the native shell now shows the host's notifications as Windows toasts (WinRT `ToastNotifier`, handed over from a thread of its own; title cut to 100 and body to 300 characters), so the line above about logging only no longer holds.
  The sender is the installer's AppUserModelID `com.n8watkins.n8tray` in the real home, which logs a warning once if the Start menu shortcut is missing, and `com.n8watkins.n8tray.test` in a home of its own, which registers that ID under `HKCU\Software\Classes\AppUserModelId` at its first toast (a runner still reported it as unverified: only a shortcut gives a sender a readable setting, so toasts from a test home are best effort and logged as such).
  Windows drops toasts from a sender it has no record of without an error, so a toast whose sender cannot be asked for its setting is logged as unverified, never as shown.
  A failure is logged only.
- Nothing users get contains the native shell: `native/scripts/check-release.mjs` checks that the installer bundles no native file (`bundle.externalBin`, `bundle.resources`), that the bundle's build step is unchanged, and that App release's commands (not its comments) run `tauri build` and nothing that builds the native shell.
  It is tested against bad samples in the same CI step.
- Left for the lanes that build the screens: the copied code (`logs.rs`, `recent.rs`, `open.rs`, the menu model, the badge drawing and the command checks) should move to a crate both shells share, or go with the Tauri app at the switch.
  Placement across monitors of different scale shows one frame at the wrong size before the second placement corrects it, and is not tested yet.

Measured on the owner's PC on 2026-11-25 with `native/scripts/measure.ps1` (no input; the foreground window never changed), each run in its own `N8TRAY_HOME` hosting the conformance kit's fake module, the placeholder window 380 by 104 px.
Figures are the tray process's private working set (Task Manager's Memory column) and, after the slash, its private bytes, in MB, the median of three readings.
The PC was quiet at the start (CPU 6%) and busy at the end (87%, other agents building); memory figures do not depend on that.

| Run | Closed, 36 s after start | Window open | Hidden 5 s | 16 s after hiding | After 4 more opens |
|---|---|---|---|---|---|
| Drop, `software` | 2.39 / 13.6 | 4.07 / 14.7 | 4.07 / 14.7 | 3.01 / 15.1 | 0.66 / 14.9 |
| Drop, `skia-software` | 2.35 / 13.3 | 4.03 / 14.4 | 4.09 / 14.4 | 2.94 / 14.7 | 0.61 / 14.7 |
| Keep, `software` | 2.50 / 13.7 | 4.05 / 14.3 | 4.05 / 14.3 | 3.21 / 15.7 | 0.89 / 15.5 |
| Keep, `skia-software` | 2.51 / 13.4 | 4.11 / 14.9 | 4.12 / 14.9 | 3.10 / 15.6 | 0.87 / 15.5 |
| Drop, a build with `software` only | 2.41 / 13.3 | 3.57 / 13.8 | 3.58 / 13.8 | 2.76 / 14.4 | 0.71 / 14.3 |

The installed Tauri N8 Tray 0.5.0 read 4.9 to 5.3 / 18.4 to 18.6 at the same time, closed, and its window costs about 66 MB more in its WebView processes.
So the native shell is about half today's cost closed, and its open window adds about 1.6 MB to the one process instead of starting WebView2.

What the figures decide:

- **The window is dropped 10 s after it hides (D17 stays).**
  Dropping returns about 0.6 to 0.8 MB of private bytes that a kept window holds, and five opens and closes in a row grew nothing.
  Creating the window again took 1 to 6 ms, and opening it measured the same either way (206 to 228 ms from starting a `--show` copy to the window on screen), so dropping costs users nothing.
  The real screens will hold more than the placeholder (text, icons, models), which widens the gap.
- **The renderer is `software`, the default when `N8TRAY_RENDERER` names none.**
  With the placeholder both renderers cost the same within a few hundred KB, but a binary that links Skia loads `OPENGL32.dll` and `dxcore.dll` from the start, even when it draws with `software`; the `software`-only build loads neither (37 modules closed instead of 43 to 44), is 19.3 MB instead of 24.7 MB, and its open window is 0.5 MB smaller.
  Scribe's Slint trial found Skia keeping 5.6 MB of caches after its window closed against 1.8 MB for `software`.
  The `skia-software` feature stays buildable only until the real hub screen has been compared with today's window pixel for pixel in both renderers; if `software` text matches as well, the switch builds without Skia.

The memory script keeps a window on screen about a second per open, shown without activation; it never took the focus in any run.

## D34. The PC's memory leaves N8 Tray (2026-11-26)

The owner decided that whole-PC memory belongs in a system monitor, not in N8 Tray: "Definitely removing the low memory entirely".
D31 had already taken the "Windows ... GB free" row off the status card; this removes the rest.

For users: the tray dot no longer turns amber or red when the PC is low on memory, the "Low memory notifications" setting is gone, and "Details" no longer shows the PC's free memory.
A system monitor is now the place to watch the whole PC's memory; N8 Tray keeps showing what its own apps use.

- Low free memory no longer raises N8 Tray's level: the tray dot turns amber or red only for the apps, and the "Low memory" reason is gone (this supersedes the shown level in D21 and the reason in D29).
- The low-memory notification and its "Low memory notifications" setting are gone.
- The tray tooltip and the tray menu's status line no longer carry "Windows 4.2/31.1 GB free"; they carry N8's own figure, the one the status card shows, in both shells.
  The menu line reads "N8 Tray: Healthy · 310 MB in all", so "N8" is not said twice; the tooltip's last line reads "N8 310 MB in all" and is the first line dropped when the tooltip runs out of room, before "Watching only".
- "Details" no longer has the free and total line, and Copy status no longer has the PC's figures.
- The snapshot's `memory` keeps only `n8Mb` and `text` ("N8 310 MB in all"); `freeGb`, `totalGb`, `level` and `system` are gone, and `settings.memoryNotifications` with them.
  The shape `memory.n8Mb` was kept rather than moved to the top level, so the native window's lanes and the fixtures change as little as possible.

What stays, because it is N8 Tray acting for its apps rather than showing the PC:

- The memory pressure pushed to apps with the `pressure` feature (spec 5.4), with D21's thresholds, 10 s in and 60 s out, and the "Pressure sent" line in "Details".
  It needs the system's free memory, so the platform sampler (`n8tray_platform::memory::system_memory`) stays, read only for this; the level only goes to apps, and the log records it with the free memory whenever it changes, since that reading is the pressure's input.
- `memory.attentionBelowGiB` and `memory.problemBelowGiB` in the settings, which set that pressure.
- Every app's memory, CPU and graphics figures, history, process tables, budgets and their alerts ("over its 1 GB warning"), and "N8 ... in all".

WSL Memory was planned as a built-in (D6): Rust code in the host, described by a manifest with status type `builtin`, showing WSL's free memory and a count of dev servers from devguard's status file.
The host never shipped it; only its example manifest, its icon and the interface's sample rows existed, so no user had the row.
The owner dropped it ("do we need the wsl memory in n8tray i think not right?"), so the example, the icon and the sample rows are gone, and the PowerShell tray's `wslMemory` section is no longer imported.
The `builtin` status type stays in contract 2: removing it would reject manifests valid today, which needs a new contract major, and it costs nothing while no built-in exists.

Settings files need no new schema version.
A file from 0.6.0 loads without an error or a warning: `memory.notify` is kept as it is under `memory`, and app settings or a `wslMemory` section for WSL Memory are kept as unknown entries, as before.
A file this version saves still reads in 0.6.0, which takes a missing `notify` as off.

## D35. Compact rows and a window height limit: two global settings (2026-11-26)

The owner approved two settings for the native window.
This entry adds them to the core only, as D32 did for pins, so a later lane can draw them.
Today's Tauri window does not read or change either.

- `compact` is a boolean, off by default.
  Normal shows two lines per app; compact shows one.
- `windowHeight` is one of three presets, `short` (400 px), `medium` (500 px) or `tall` (600 px), `short` by default.
  It is the height the window stops growing at before its app list scrolls.
- Both are global, not per app, and sit at the top level of the settings file as `compact` and `windowHeight`.
- A file without them reads as the defaults, so there is no new schema version.
  An older build keeps both keys in its unknown entries through a load and a save, so going back a version and forward again loses no choice.
- An unknown `windowHeight` in a hand-edited file (a wrong name, a number, a null) reads as `short`, and the file is not a settings error.
  This differs from the update channel, where an unknown value makes the whole file an error: a cosmetic limit should never switch off saving for every other setting.
  The next save writes `short`.
- `SettingsView` carries `compact`, `windowHeight` and `windowHeightPx`, the pixel value, so a shell does not repeat the mapping.
- The host takes `Command::SetCompact` and `Command::SetWindowHeight`, saved through the same path as the other global settings.
- The native shell's `set_setting` takes `compact`, and its `set_window_height` takes only the three preset names.
  The Tauri app's setting list has neither, as it has no `pinned`: the difference is deliberate, and a test on each side says so.
- The Tauri window receives the same snapshot, so its data gains the three new `settings` fields, which no view reads.
  Its copied status text (`report.rs`) does not mention them.

## D36. The native kit is a base six view lanes can build on alone (2026-11-26)

An independent review of the native window kit (PR 45) found that a view lane could not build its screen without editing shared files, and that the shell differed from today's window in ways a lane would copy.
This entry records how the kit answers it; `native/ui/README.md` is the rulebook the lanes follow.

- One way for a view to reach N8 Tray, `view::intent`: settings and host commands by key, Start at sign-in, an app's actions (armed through `view::confirm`), N8 Tray's own targets by name, an app's `open` and `menu` items, installing an update, a history read on a worker thread with the reply on the UI thread, recent warnings, the status text and the clipboard.
  Views still pass only ids and keys (D18); `view::intent::resolve` maps each request through the same validation as the tray menu and the Tauri commands, and refuses the rest.
  Until the native shell installs updates in place, "install" and "try again" open the release page, as the tray menu's Install update does (D27).
  The clipboard is Win32's (`n8tray_platform::clipboard`), opened with the window's own handle as its owner, and read only within the block's size; elsewhere copying says it is not available yet.
  `press_action` refuses an action that is not possible now or an app busy with another action, as its button shows, so a stale click or key does nothing.
  Copy status copies the same text as today: `native/src/report.rs` is a copy of the Tauri app's, kept equal by a test until the switch removes that one.
- A view's types live in its model file, `views/<name>-model.slint`, exported whole through a chain of `export *` from `main.slint` (Slint allows one per file).
  A struct a view declares is then a plain Rust type; one a model file did not export would reach Rust only as a deprecated alias, which `-D warnings` refuses.
  Model files hold no component, because exporting a component that is not a window is a build warning.
- The router follows today's window: every open by the tray icon shows the hub (`hub.rs` emits "hub" on every show); `show_view` opens another view with only the hub behind it, so the tray's status line opens the status details; a panel or one app's history whose app leaves the snapshot falls back to the hub, and the way back forgets gone apps; any view change and hiding the window disarm every armed action, as today's buttons keep their armed state in the view that shows them; a new view puts the keyboard focus at its top, where a screen reader hears its title (`Nav.title`).
- Compact and the window height (D35) are applied from the snapshot on every fill and every reveal, and the window is fitted after each fill.
- A focus request by app id (`RowFocus.to-id`) stays pending until a row takes it, and a row checks for one when it is created: after a reorder, the moved rows are new instances that exist only from the next layout, which a `changed` handler never sees.
- Each view module lists its golden pictures (`SHOTS`: fixture, app, density, height), rendered in the shell's own window, so a lane adds states without touching the gallery's lists or the shared fixtures.
  A shot's optional `stage` changes its own copy of the fixture, adds recent warnings or arms an action, for states no fixture has; times in the pictures show in UTC on a 24-hour clock, so a picture is the same on every PC and runner.
- `Ctx::arrived` marks a view's first fill of a visit, where today's views mount (History reads its data then), and `Ctx::warnings` hands in the recent warnings, so a view's `fill` reads no global the pictures cannot set.
- Release builds compile `ui/main.slint` alone; debug and test builds compile `ui/debug.slint`, which adds the widget gallery in the same compilation, so both share their Rust types.
  The Native CI job checks the Rust code Slint generated for each build: the test build's must have the gallery's component (so the check can fail) and the release build's must not.
  Measured on Windows (release, LTO, stripped): the exe is 27,452,416 bytes, 24,064 smaller than main's CI build (27,476,480).
  Link-time optimisation had already dropped most of the gallery from release builds, since nothing there creates it: neither exe holds the gallery's words, so looking in the exe could never fail, and the check reads the generated code instead.
- The scroll area brings a focused control into view; only `in-bar` keeps a bar's control from moving the list, since the position check cannot tell a bar's control from content once the list is scrolled.
  So every control of a view is in a bar or in its `ScrollArea`, and `view::gallery::tests::tab_through` checks a view for it.
- Table cells wrap as `td` does, with number columns keeping their width beside a long name, and key-value values wrap instead of eliding (a fixed `height` on any text in a row capped the row at one line).

The window's height changes while it shows (content that grows or shrinks) move its top and its height in one `SetWindowPos`, so a window by a bottom taskbar keeps its bottom on the taskbar, and a refresh that changes nothing no longer calls it at all.
Whether one frame at the old size shows in between depends on when Slint draws relative to that call; it can only be seen on a real desktop with a real taskbar, which this lane did not use (headless renders only).
Check it when the hub lane lands: open the window with a list that grows (start an app) and watch the bottom edge.

## D37. The kit after the hub and panel lanes: one scroll, one product name, today's pixels (2026-11-27)

The hub (#49) and app panel (#50) lanes and their reviews found ten places where the kit drew or behaved unlike today's window.
This entry records what was decided while fixing them; `native/ui/README.md` has the rules the remaining lanes follow.

- **One scroll.** Slint 1.19 scrolls every `Flickable` around a newly focused item into view by itself (`publish_focus_item`, a smooth spring unless Windows' animations are off), so the kit's own scroll (`Reveal`) added a second one and the list overshot.
  Slint's cannot be turned off, so it is the one kept; the kit's is gone and `Reveal` became `FocusProbe`, a probe for the keyboard test only.
  Today's WebView scrolls a focused control into view at once; the native window scrolls smoothly, as Windows' own lists do, and at once when animations are off.
  The headless platform of the tests has a clock that moves only when a test advances it (`gallery::advance`), so a smooth scroll or a timer ends exactly when the test says, on any machine.
- **The hub's summary is "3/4 · 1.9 GB"** (the owner, 2026-11-27), read in full by a screen reader ("3 of 4 running · N8 1.9 GB in all"), with "0 pinned · 1.9 GB" when nothing is pinned.
  Replaced on 2026-11-29 (the owner's choice, as "3/4" was confusing): the summary is the memory only ("1.9 GB", also with nothing pinned), and hovering it shows the full words ("3 of 4 running · N8 1.9 GB in all"), the text a screen reader already gets.
  The hub's bar is 6 px between its parts and 8 px from the logo to the title, and the summary takes the room before the buttons instead of a spacer with a gap on either side; crumb bars keep today's 10 px and their spacer.
- **All apps: Pin and Unpin show only on hover or focus, in the sparkline's slot** (the owner, 2026-11-29, replacing a first pick that dropped the sparkline).
  Each row also carries Start or Stop and Pin, and the always-visible Pin cut the status line short ("Over its 1 GB war...").
  The row keeps its sparkline like the hub's; while it is hovered or has the focus (on the row or any of its parts) the button is drawn over the sparkline's slot, which is as wide as the button, so nothing else moves.
  The button stays in the row when not drawn: Tab, the arrow keys and a screen reader reach it, and focusing it shows it (a pin that moves the row to its other group keeps the focus).
  Undrawn, it takes no mouse: a press there with no hover first (a touch) opens the app's panel, as anywhere else on the row, and never pins unseen; touch has no hover, so there Pin is reached in Compact or by the keyboard.
  A Compact row has no sparkline, so there the button stays drawn.
  The kit's switch is `AppRow.extra-on-hover`, off by default.
- **Fixture icons** are made absolute by `gallery::fixture`, as the host gives the real window absolute paths, so no view rewrites them.
- **Table cells**: `<small>` follows the name while both fit on one line and goes under it when not (the owner's choice over today's word-by-word flow); the first column's least width is the longer of the two longest words, capped by the room the other columns leave in a section, so a table never runs past its card.
  The cell's widths come from hidden measures rather than its laid-out content, which depends on its width.
- **A table's columns share its width as today's `table` does** (Chromium's auto table layout, `width: 100%`), not with the whole spare width to the first column, which put State, Memory, CPU and Since further right than today's window does (found in the Details review).
  Each column has a max-content (its widest cell on one line) and a min-content (its widest cell's longest word; a heading or a tag keeps its width; a number wraps too, as today's "551 MB" does in the Private column at 358 px), each with the padding.
  When the max-contents fit, each column takes its max-content and the spare width in proportion to it; when they do not, each takes its min-content and the room between the sums in proportion to (max-content - min-content).
  Measured in Edge on Windows (`getBoundingClientRect` of the headings, and `width: max-content` and `width: 1px` for the two contents) this is exact for the Processes table (columns of 135.75, 55.91, 49.78, 36.31 and 80.25 px at 358 px) and the Apps table (117.42, 62.28, 64.69, 39.28 and 74.33 px).
  Slint cannot read a figure from one instance of a repeater, so a `Table` holds six hidden `ColumnMeasure`s (one for each column it can hold) and sets each cell's width itself.
  Measuring through a Rust callback (`changed` handlers writing widths into a model) would lay the table out a frame late, and Rust has no text measuring of its own, so the fixed measures stay.
  A seventh column is reported through `Theme.misuse` when the table is laid out, which panics in debug and test builds (every view's golden test draws its tables) and logs an error in release builds.
  The columns fill `card-width` exactly, so it must be the section's inside width: under High Contrast the window's 1 px border takes 2 px of it (356 px, not 358), or the row lines run 1 px through the card's right border.
  Only the first column's min-content is capped by the room the others' max-contents leave; capping every column by that room would break numbers inside their words beside a long name.
  Three measuring details matter to the pixel: texts are measured at 8 times their size (Slint rounds a text's widths up to a whole pixel, which added up to 4 px across five columns; layout is linear in the size, so the measure is exact to 1/8 px), a word-wrapping text's least width needs `overflow: clip` (with `elide` it is the width of an ellipsis), and measured text has tabular figures (`Theme.tabular`, "1" as "0", set in `view::theme::apply`) because today's table is `font-variant-numeric: tabular-nums` and Slint's text cannot ask for them.
  Slint 1.19 passes no OpenType features to its shaper, though Segoe UI Variable has `tnum`; in that font only the "1" differs (776 against 1104 units, 1.84 px narrower at 11.5 px), so "1" as "0" is exact for measuring, and a drawn number's ink is 1.84 px shorter for each "1" in it.
  A number wraps where today's does all the same: its text gets the cell's room less what its "1"s save, never less than its longest word.
  The space between a name and its `<small>` is the cell's own space (3.14 px at 11.5 px), not 4 px; the table measures it once for all its cells.
  Columns now sit within 1 device px of today's window at 2x in every Details and Panel picture.
- **Row lines take their pixel**, as CSS's `border-top` does: the line stays at the top of the row and the padding under it is one more.
- **The watching note's link flows after its words**: Slint's `Text` cannot say where its last line ends, and `StyledText`'s links take no keyboard focus, so a banner with a link lays its words out in a `FlexboxLayout` (one word per item, a space apart, 1.45 line boxes) with the focusable link after the last one.
- **High Contrast** follows `forced-colors` and Windows: buttons have a ButtonText border, Highlight under the mouse, GrayText when disabled (and never a Highlight fill then), and the window has today's 1 px border.
- **The product's name** is one constant for the window, `view::PRODUCT`, which Slint reads as `Product.name`; the owner's rename to Traybay at the native switch is that line.
  Words that name the old PowerShell tray or the installed Tauri app keep their literal; the tray menu and the logs are not covered yet.
- **A row's button carries its action's id** (`RowData.action-id`), so no view keeps a map from app to action.
- **App rows**: the text column keeps the 10 px of today's empty third column, a problem line wraps to two lines as `.app .line.problem` does, and in Compact a row without an action keeps a Compact button's room, so N8 Tray's own figure lines up with the apps' (Normal keeps today's 26 px).
- **Text sits on today's baselines, in today's line boxes.** With Segoe UI Variable the native panel came out about 10 px taller than the reference pictures and its words sat lower.
  Part of that was the reference: Chromium on Linux has no family named "Segoe UI Variable Text", so it drew static Segoe UI, with hinted (VDMX) metrics that put each baseline 1 px higher than Windows does; the reference is now Edge on Windows, which is the engine of today's WebView2 window.
  Another 6 px is today's own: its window measures its content without the first section's top margin (it collapses through `.flyout-inner`), so a window that is not at its height limit is 6 px short and scrolls by 6 px; the native window fits its content and does not copy that.
  The rest was the kit: Chromium rounds the font's ascent and descent to whole pixels and floors half the leading, so a 12 px line in a 16.8 px box has its baseline at 13 px, where Slint's unrounded 13.37 drew it up to a pixel lower; and Slint rounds a text's height up to a whole pixel (16.8 px lines became 17), which added up down the panel.
  `Label` and `WrapLabel` now place their text by Chromium's rule (`Theme.css-baseline`, exact in Edge for 8 sizes and 6 line heights) and report exact line heights, a tag is its font's content area tall as an inline `<span>` is, a `<small>` sits on its cell's baseline, and a heading's links meet its title on one baseline.
  The font's ascent and descent are theme tokens (Segoe UI's by default, the test font's in the golden tests), so the Linux pictures stay the same on every machine.
- **Panel text no longer drifts down the page** (2026-11-29).
  Against Edge on Windows the native panel's text sat 0 to 1 device px lower in the State card and up to 3 lower by the footer, growing down the page.
  Measured at 8 times the scale, the card edges showed the cause: a `FlexboxLayout` rounds every item to whole logical pixels, so a 24.8 px small button was 25 and each row of buttons added 0.2 px (the three components 0.77 px, the Last 15 minutes card 0.5 px lower, and so on).
  `ActionsRow` and a component's buttons now take `Theme.flex-height`, the exact height of their rows, and `SmallButton` draws its own height; the cards then sit within 0.2 px of Edge's.
  What is left is a scatter of 1 device px either way that does not grow: Chromium and Slint both round a baseline to a device pixel, from a position that differs by a fraction of one, and no rule found yet reproduces Chromium's every time.
  The watching note's rows are in the same `FlexboxLayout` (1.45 line boxes of 17.4 px become 17) and are not corrected.
- **A group the arrow keys move within is one Tab stop.** Settings' window height (Short, Medium, Tall) was three stops with arrows between them as well; `Pressable` and `SmallButton` have `tab-stop` (default true), the group sets it false on all but the chosen one, so Tab lands on the chosen height and the arrows move within the group.
  An update banner's button words are one helper, `format::update_buttons`, for the hub and Settings.
- **Times in the pictures are the owner's** (the Details review, PR 53): Pacific Standard Time, a fixed UTC-8, on an American 12-hour clock ("08:01 AM"), instead of D36's UTC on a 24-hour clock.
  A picture then shows what the owner's window shows, and its widths ("08:01 AM" is wider than "16:01") match today's window rendered on his PC, which the side-by-side sheets pin to the same zone and locale.
  The window itself has always used the PC's time zone and the user's 12- or 24-hour setting (`format::since`, `n8tray_platform::locale::clock`), as today's `toLocaleTimeString` does.

## D38. Memory warnings are off until the user sets one per app (2026-11-29)

The owner (2026-11-29): each app should have "their own warning limit that can be set", and "by default, there shouldn't even be a memory warning".
Until now every app had one: the user's hand-edited override, else the manifest's `budget`, else 500 MB to warn and 1500 MB for a problem.

- **Memory alerts come only from the user's settings.** Without a setting an app has no memory warning and no memory problem, whatever its manifest says (`alerts::Budget::resolve`).
- **The manifest's `warnMb` is a suggestion.** The host publishes it as `AppView.suggestedWarningMb`; the panel marks it "suggested" and takes it when the user turns the warning on (1 GB when there is none).
  The manifest's `maxMb` is not used at all: a problem level the user never chose would be the same surprise as a default warning.
- **One user setting per app, "Memory warning"**, off or a value, stored where hand-set overrides always were, `apps.<id>.budget.warnMb`, so there is no new key and no new schema version.
  `AppView.memoryWarningMb` carries it; `Command::SetMemoryWarning` sets or clears it and removes a `budget` left empty, keeping the rest of a hand-set override.
  A value outside 16 MB to 1 TB is refused by the native window's intent and by the host, never clamped.
- **The maximum (the "problem" level that notifies) is not exposed.** A `maxMb` the user set by hand still works as it did, with or without a warning; the panel does not show or change it.
  One control is easier to understand than two that must be ordered, and the owner asked for a warning, not a notification.
- **CPU is left as is**: the user's `cpuWarnPercent`, else the manifest's, else 50%, for two minutes, coloring the row only.
  The owner's words were about memory, and CPU never notifies.
- `sustainSeconds` still comes from the user's override, else the manifest, else 60 s: it applies to the user's warning.
- A threshold turned off, or moved above the last measured figure, ends its episode at once: the host applies the change when the command arrives (`AlertState::rethreshold`), so the snapshot it publishes next shows no alert, rather than one more sample (3 s with the window open) and the 10 s recovery hold later.
  A threshold newly crossed still waits for the samples and `sustainSeconds`.
- A manifest suggestion the host would refuse as a setting (below 16 MB or above 1 TB) is not offered, so the switch never turns on to a value that is then refused.
- Threshold words drop a trailing ".0": "Over its 1 GB warning", as the panel's choices say it, where the host wrote "1.0 GB".
- **The contract does not change.** Manifests with `budget` stay valid and keep their meaning as a suggestion.
  Spec 3.8's sentences on what the host does with a budget are reworded in this pull request to say what it now does: no memory alert without the user's setting, `warnMb` a suggestion, `maxMb` not used.
  That is wording only: nothing about what a manifest may contain changes, so the schema, the fixtures and the contract types are left alone, and `Budget::DEFAULT_WARN_MB` and `DEFAULT_MAX_MB` stay in the contract crate unused by the host.
- **Only the native window has the control.** The Tauri window, which the native one replaces soon, gets the two new fields in its data and no row: its users get the new default and can still set `budget.warnMb` by hand.
- The fixtures' Lead Scraper keeps "Over its 1 GB warning" through a user setting of 1 GB (`memoryWarningMb: 1024`, with 2 GB suggested), so the trouble pictures still show a reachable state; VoiceDock suggests 2 GB and has no warning.

## D39. The native window hides on blur only after it had the focus, and moving between views never activates it (2026-11-29)

A memory test on the owner's PC drove the native window with UI Automation's Invoke, as a screen reader does, while it was shown without the focus (`N8TRAY_NO_ACTIVATE`).
Invoking Settings hid it at once, and it was dropped 10 s later: winit reported a lost focus (`Focused(false)`) right after each view change, though the window was never the foreground window, and the shell hid on every lost focus of a shown window.
A run that ignored those blurs logged one after Settings and one after Back, and the window took the foreground after the hub's own row opened Status details.
winit reports a lost focus only after it saw the window both activated and focused, so each view change activated the window inside N8 Tray's own process; Windows kept the foreground elsewhere twice and let it through once, while a copy started with `--show` had left the right to take the foreground to any process.
The shell's own view change does not activate the window (it fills the view, moves Slint's focus to the view's top and calls `SetWindowPos` with `SWP_NOACTIVATE`), so the activation comes from below it, in Slint, winit or Windows; which call it is needs a live window to see.

- **A blur hides the window only once it has had the focus since it was last shown** (`life::Life::had_focus`).
  It has had the focus when an activating reveal put it in front (`show_active` says so), when the toolkit reports the focus while the window is the foreground window (`GetForegroundWindow`, asked when the event arrives, not a turn later), when a mouse press or touch lands in it while it is in front (the toolkit reports no new focus for a window it already saw activated inside the process), or when Windows reports it came to the front (below).
  A focus inside the process that never reached the front does not count, so a window shown without the focus on purpose (`N8TRAY_NO_ACTIVATE`) stays until it is closed, the tray icon is clicked or the user clicks into it and then elsewhere.
  Where the OS cannot say which window is in front, the toolkit's word counts, as before.
- **Opening from the tray icon behaves as before**: it activates, the window is in front, and a click elsewhere hides it.
- **A window Windows refused the foreground hides when another window comes to the front.**
  Opening asked for the foreground, so the user expects a flyout that goes away when they click elsewhere; without the foreground no blur comes, and the window would stay on screen until the user found the tray icon.
  While the window shows, a `WinEvent` hook on `EVENT_SYSTEM_FOREGROUND` (out of context, on the UI thread, removed on hide) hears every change of foreground window.
  A change to another window after the refusal, by the event's own time, hides the window as a blur does, so the icon click that moved the foreground to the taskbar does not open it again; a change to the window itself counts as the focus, which also covers a focus event the toolkit never sends.
  A click back into the window that kept the foreground changes nothing Windows reports, so the window stays then; the icon, and a click into the window and away, still hide it.
- **Moving between views never activates the window.** A view change is a `Life` step (`navigated`), which only fits and places the window (`Step::Fit`) and does nothing while it is hidden; showing and activating stay with opening (`show_view` and the tray click).
  A focus that brings the shown window to the front later than its opening is logged with the time since the last view change, so a desktop test can tell a user's click from an activation nobody asked for.
- **A copy started to hide or exit N8 Tray no longer hands out the right to take the foreground** (`AllowSetForegroundWindow`); only a copy that shows the window does, as it must for the window to open in front.
- Today's Tauri window hides on every lost focus of a shown window too (`app/src-tauri/src/hub.rs`); its views change inside one web page, with no window call, and it is replaced by the native window, so it is left as it is.

## D40. The native switch and Traybay plan: the owner takes every recommendation (2026-11-30)

The owner (2026-11-30), on the fourteen open points of `docs/NATIVE-SWITCH.md`: "All of these options that you recommend, I'm cool with your recommendations."
Together with his 2026-11-29 decisions (everything is renamed; Windows native, macOS and Linux on the Tauri app), the plan is settled:

- **Order:** the switch (R0, 0.7.0), then the rename as its own release (R1, 0.8.0), then the first macOS and Linux releases; one version line, 1.0 a separate decision.
- **His test copy** takes each release candidate through the beta channel ("Beta versions" switch), so it runs the exact update users get.
- **Windows rollback:** the old Windows app stays buildable, with its CI jobs, until the native app has had a stable stretch (stage 5).
- **Downloads:** one universal dmg for macOS; an AppImage and a deb for Linux (x86_64).
- **Apple:** no paid account for now; ad-hoc signed, not notarized, with first-open steps documented.
- **Verification on macOS and Linux:** automatic CI checks plus beta first; release notes say what was not tried by hand.
- **Pace:** features land on Windows first; fixes reach every system in the next release.
- **Contract address:** renamed to `/traybay/v3/`.
- **N8 Hotkeys and N8 Commentary** get repos of their own (`n8watkins/n8hotkeys`, `n8watkins/n8commentary`) and are installed outside `Scripts\n8tray`.
- **Archived repos:** `n8tray-v1` is renamed `traybay-v1`, still archived.
- **Developer kit:** stays on GitHub; crates.io only if an outside app wants it.
- **Bridge and old folder:** R2 follows the last of his four apps' contract 3 releases and comes no later than the second release after R1; the old folder is removed once all four apps are updated, and at most two releases after the rename.

## D41. The native shell ships with the software renderer only (2026-11-30)

D33 left one choice for the real hub screen: whether the switch builds with `software` only, with no Skia.
The screens are merged, so lane `tidy` compared the two on the owner's PC with `native/scripts/measure.ps1` (release builds, the conformance kit's fake module, no input, each run in its own `N8TRAY_HOME`, windows shown without activation).
Figures are the tray process's private working set / private bytes in MB, one reading per run, with the PC busy (CPU 58%, 3.9 of 31 GB free); the hub window is 380 by 212 px.

| Build | exe | Modules closed | Closed | Window open | 16 s after hiding |
|---|---|---|---|---|---|
| Both renderers, drawing with `software` | 32.0 MB | 45 | 2.36 / 13.78 | 4.72 / 15.76 | 3.17 / 15.48 |
| Both renderers, drawing with `skia-software` | 32.0 MB | 44 | 2.50 / 13.89 | 5.48 / 16.02 | 3.10 / 16.55 |
| `software` only | 26.7 MB | 38 | 2.18 / 13.10 | 4.62 / 15.26 | 3.17 / 15.14 |

The installed Tauri 0.6.0 tray read 4.62 / 18.13 at the same time with its window closed.
Four of the runs were cut short by the script's own guard because the owner's foreground window changed while he used the PC (it also tripped with the window closed, so it was not the tray); the readings above were all taken before that point.

- **The pictures differ by renderer, not by layout.** The window renders the same layout either way.
  The `software` and `software`-only builds are identical pixel for pixel in the title bar, the app rows, N8 Tray's own row and the bottom bar (the only differences are the memory figures, which differ run to run).
  Skia draws the same text and icons with different anti-aliasing and glyph positions: about 8 to 14% of the pixels in those static regions differ, by 91 of 255 at the median.
  The golden pictures of `native/tests/goldens` are rendered by `software`, so `software` is the renderer every test checks and the one whose text matches them.
- **Memory is a wash in this window, and Skia costs the binary.** Skia adds about 5.3 MB to the exe, loads more modules even when drawing with `software` (45 instead of 38; D33 named `OPENGL32.dll` and `dxcore.dll`, not re-listed here), and its open window held 0.8 MB more working set than `software` here (0.3 MB more private bytes).
- **Decision: the default build, and so the switch, links `software` only.** `native/Cargo.toml` has `default = ["software"]`; `skia-software` stays an opt-in feature (`cargo build --features skia-software`, then `N8TRAY_RENDERER=skia-software`) for anyone measuring.
  `main.rs` already falls back to `software` when `N8TRAY_RENDERER` names a renderer the build lacks, so nothing else changes.
  `measure.ps1`'s two `skia` runs need a build with the feature; on a build without it the script marks them invalid and warns, so it cannot report software's figures under a Skia label.
- The product name has one source, `n8tray_core::PRODUCT_NAME`: the host, the tray, the report and `main.rs` use the constant, and `native/build.rs` reads it from `crates/n8tray-core/src/lib.rs` as text (a build script cannot link the crate it builds) for the exe's FileDescription and ProductName. Words for the installed Tauri app or the PowerShell tray stay literal; `view::PRODUCT` is still its own literal (the `a11y` lane's files) until the rename lane points it at the constant. A test pins the value, and the rename must change it together with the title table in `native/tests/e2e/native-e2e.ps1`.
- Not compared: the pictures against today's Tauri window pixel for pixel (a WebView draws text with another engine, so no renderer of ours matches it exactly), and the other screens in Skia (the gallery renders on the headless software platform only).

## D42. The Tauri window takes the native window's features, and two Linux and macOS fixes (2026-11-30)

The Tauri app stays the macOS and Linux build (D40), so its window now shows what D32, D35 and D38 added to the core, and the native window's All apps and About views.

- **Settings keys.** `pinned` and `compact` join `setting_command`, and two commands are new: `set_window_height` (the three preset names, as the native `set_window_height`) and `set_memory_warning` (an app and MiB or null, refused outside `MEMORY_WARNING_MB`, as the native one).
  The tests that said the Tauri list lacks them now say it has them; `native/src/commands.rs` still has comments saying so, which lane `shell-common` removes when the two lists become one.
- **The height limit** is applied by Rust when it sizes the window (`hub::limited`), for every view as in the native window, and an open window is sized again when the setting changes.
- **Pinned has a switch in each panel, in both windows** (the owner, 2026-11-30).
  The "N more" line, the only way into All apps, exists only while an app is unpinned, so with every app pinned there would be no other way to unpin one.
  Label "Pinned", hint "In the main view. Off: it leaves the main view; the app keeps running."; the native panel has the same words (D43), and both put the switch after "Show in N8 Tray".
- **All apps keeps the sparkline** (D32's 2026-11-29 decision): Pin or Unpin is drawn over its slot only while the row is hovered or has the focus, stays in the page for the keyboard and screen readers, and is always drawn in Compact rows.
  A pin made with the keyboard keeps the focus on that app's button when its row moves to the other group.
- **Linux placement.** An AppIndicator reports no rectangle, so the window opens at the top right of the work area under the panel, or the bottom right when the work area shows a bottom panel.
  Wayland cannot place a window, so `main` calls `gdk::set_allowed_backends("x11,wayland")` before GTK starts: GDK tries XWayland first and falls back to Wayland when there is no X server, where the compositor places the window.
  It is a GDK call, not the `GDK_BACKEND` variable, so no child process (hosted apps, the browser, the restart copy) inherits it; a user's own `GDK_BACKEND` wins, and a test checks that `main` never re-executes or sets the variable.
  The trade-off: under XWayland the window does not use fractional scaling, so it can look slightly soft on such displays.
- **macOS.** The app is an accessory (no Dock icon, no app menu) from `setup`, and the tray icon is a template image: every pixel black with its own transparency, so the menu bar colors it.
  The level dot is therefore a plain dot there; the level is also in the menu's status line and the tooltip.
  The bundle's `LSUIElement` key, which stops the Dock icon from showing for the moment before `setup`, belongs to lane `bundles`.
- **Tray menu.** Its first line is "Open N8 Tray", on every system; the native menu gets the line in lane `shell-common`.

## D43. The native panel has the "Pinned" switch D42 asks for (2026-11-30)

D42 gave both windows a "Pinned" switch in each panel, with the label "Pinned" and the hint "In the main view. Off: it leaves the main view; the app keeps running."
The native panel has it in its "In N8 Tray" section, after "Show in N8 Tray"; the Tauri panel was moved to the same place.
An unpinned app in trouble still returns to the main view until the trouble clears (D32), whatever the switch says.

- Turning it on or off sends the same intent as All apps' Pin and Unpin (the app's `pinned` setting, D32), a test checks the two are equal; the hub and All apps follow the next snapshot.
- It is an ordinary switch of the kit: a screen reader gets its name and whether it is on (`a11y.rs` tests both states), the keyboard reaches it in the section's Tab order, and it has light, dark and High Contrast pictures (`view-panel/unpinned-*`, and `whole-*` with it on).

## D44. The native shell installs its own updates through n8-update, and runs safe mode after two failed starts (2026-12-01)

Lane `updater` of `docs/NATIVE-SWITCH.md` (sections 1 and 2): the native shell installs updates the way the Tauri app does, in `native/src/update.rs`.

- **The mechanism is shared.** The plan named `minisign-verify` directly; the owner chose the shared crate `n8-update` from `n8watkins/native-kit` instead, pinned at `v0.1.0`, which Scribe uses too.
  It reads the same `latest.json`, checks the signature the way `tauri-plugin-updater` 2.14.1 does, and starts the setup with the same arguments, so nothing about the feed or the key changes for 0.6.x installs.
- **The signature must name the version** (`SignedVersion::Required`), so an older signed setup cannot be offered as a newer version.
  No change to the signing was needed: `tauri build` already signs with `version:<v>` in the trusted comment (the published `N8Tray_0.6.0_x64-setup.exe.sig` has `version:0.6.0`), and 0.6.x accepts such a signature when the version matches the feed.
  App release now fails if a signature lacks it, and the lanes that sign the native setup (`rc-channel`, `switch`) must use `tauri signer sign --app-version`.
- **No file name prefix** in the trust: the key signs only N8 Tray setups, and their names differ between the Tauri bundle (`N8 Tray_<v>_x64-setup.exe`) and the native one (`N8Tray_<v>_x64-setup.exe`).
- **The key** is `N8TRAY_KEY`, equal to `plugins.updater.pubkey` (a test keeps them equal); a test build (feature `test-updates`) trusts a throwaway key fixed at compile time (`N8TRAY_TEST_UPDATE_PUBKEY`) and accepts a feed on `127.0.0.1` over plain HTTP; CI refuses a release exe that contains that input.
  The lanes that build the shipped native exe (`rc-channel`, `switch`) must run that same test-marker check on the exe they ship and never pass `--features` to its build.
- **The hand-off:** download and verify on a worker thread, reporting progress to the host; then the UI thread stops the host (its `host.lock` and lease are released, apps keep running), the worker starts the setup with `/P /UPDATE /R /ARGS <this launch's arguments>` (without `--restart-after` and the test switch `--install-update`), and the process exits at once, as the plugin's `process::exit(0)` does, after removing the tray icon.
  If the setup does not start, the host starts again in place and the window and tray show the failure; if even that fails, N8 Tray exits with code 1.
  Each install holds a ticket that, when dropped unfinished (a panic included), reports the failure and allows the next click.
- **Until lane `switch`** it installs only with `N8TRAY_UPDATE_FEED` set (and only in a home of its own, as before); without it, Install still opens the release page.
- **Safe mode:** the start counter is `start-count` in the host's folder, counted only by the copy that holds the single-instance name, reset after the event loop has run 30 s, and taken back by an exit on purpose before that (Exit, Restart, an update, another copy's `--exit`, the end of the Windows session, heard as `WM_ENDSESSION` by a hidden window in `n8tray_platform::session`).
  After two failed starts the next one checks the feed before the host starts, even with update checks off, and installs a newer signed version; `safe-mode-tried` records the version, so it is tried at most once and safe mode cannot loop (the record is removed again if the setup did not start).
  It runs before anything is shown, so it has tight limits (10 s to connect, 20 s without data, 2 min in all for the feed and the download together) and logs how long it took; showing the tray while it checks was left out, since the tray is built from the host's snapshot, which comes after.
  A failure before the single-instance name is taken (the window system not starting) is not counted.
  CI tests it with a test build that fails its first two starts on purpose (`N8TRAY_TEST_FAIL_STARTS`, test builds only).
- **The end of the session, and a setup closing N8 Tray, stop it as Exit does** (fixed 2026-12-01; at first the shell only took back the start count, so a setup's Restart Manager waited about 30 s for a copy whose host kept running).
  Both arrive as `WM_ENDSESSION` (a setup's with `ENDSESSION_CLOSEAPP`, after which Windows does not end the process by itself).
  The watch starts right after the start is counted, before safe mode's check, so a sign-out or a setup during that check (up to 2 min) is answered too.
  The session thread answers `WM_QUERYENDSESSION` at once.
  On `WM_ENDSESSION`, once the shell is installed (so the event loop will run), it posts the stop to the UI thread, which stops the host (lock released, apps keep running) and ends the event loop, and `main` removes the tray icon, logs "exited (0)", takes back the start count, writes out the log and exits.
  Before that (safe mode's check, or starting safe mode's setup) there is no host and no tray icon, and nothing would carry out a posted stop: the session thread takes back the start count, writes out the log and exits at once.
  The session thread does not return meanwhile, since at a real sign-out Windows may end the process as soon as it does; if the UI thread has not exited within 3 s (1.5 s more if `main` is already taking the shell apart, so the whole wait stays under the 5 s Windows gives at a sign-out), the session thread exits the process itself, the end still counted as on purpose.
  CI's Native update job runs a setup over a running copy that hosts a fake app and checks all of this.
- **The setup closes only N8 Tray's own copies.** Tauri's template asked the Restart Manager to shut down every process that held `n8tray.exe` (`RmShutdown` with `RmForceShutdown`, and no `RmRestart`), which on a user's PC can end Explorer (reading the exe's icon) or a virus scanner and leave it down.
  The native installer lists the holders (`RmGetList`), writes each one (name, Restart Manager type, pid) to `%TEMP%\<product> setup.log`, and shuts down, in a second session that names only those processes, the ones whose image is `$INSTDIR\n8tray.exe`; every other holder is left alone and does not count as a failure.
  If a copy of ours still runs after five tries, or the Restart Manager failed every time, the install fails (exit code 2 when passive or silent, and `/R` starts the app again) instead of going on: the exe is replaced by renaming, which works while it runs, so going on would report success and leave the old version running.
  The log says which cause it was.
  Test setups (built with a test name, define `TEST_HOOKS`) read `N8TRAY_TEST_SETUP_KEEPS_APP=1` to leave the copy running, and CI checks that such an update fails cleanly; release setups do not contain the switch.
  CI's Native update job checks that a PowerShell holding the exe open survives a setup, which still installs.

## D45. Release candidates go out through the beta feed, signed in a job of their own, from main only (2026-12-01)

The "Release candidate" workflow (`.github/workflows/rc.yml`, lane `rc-channel`) hands the owner a native build through the beta channel (D40, decision 2).
It builds the installer from any commit, signs it, and replaces `beta.json` on the `beta` release.

- **Four jobs, one key.** `build` runs the commit's code with no secrets and no build cache (a cache written while building an unreviewed commit could be restored into a later signed build); `sign-real` is the only job that names `TAURI_SIGNING_PRIVATE_KEY` and runs only the workflow's own ref, with the installer as data and no npm cache; `build` also checks that the exe carries none of the updater's test input, as D44 asks of this lane; `feed` is read-only; `publish` is the only job with write access and is skipped by a dry run.
- **The real key is for real publishes only.** The job that names the secrets, `sign-real`, is skipped outright unless the run is from main and not a dry run, so a dry run's job list and messages never carry them. Every other run goes through `sign-throwaway`, which signs with a throwaway key (`tauri signer generate --ci`) and verifies against that key's public half, so a dry run from any branch proves the signing and the checks. The feed job takes whichever signature exists. The published commit must also be on main.
- **Signed as D44 asks.** `tauri signer sign --app-version <version>` puts `version:<version>` in the trusted comment, which the native updater requires and 0.6.x accepts. `scripts/verify-updater-signature.mjs` checks the result against the public key in `tauri.conf.json` before anything is published (it also verifies the real 0.6.0 setup).
- **Only `beta.json` is replaced, and by a rename.** The setup, its signature, its checksums and `feed-<version>.json` (the lasting copy of that candidate's feed) carry the version in their names and are never overwritten: a name already on the release must have the same bytes, otherwise the run stops. `beta.json` is then deleted and a second copy, `beta-<version>.json`, renamed to it (so that name does not stay), so a failure before that leaves the old feed in place. A version older than the current feed's, in SemVer order as n8-update compares (`0.7.0-rc.2` is older than `0.7.0`), is refused, and one publishing group serializes real runs.
- **Reruns and queues.** A failed publish is run again with "Re-run failed jobs" only: the artifacts of the run are reused, so the bytes match and the clash check passes. A full rerun rebuilds and signs again, gets different bytes and stops at the clash check. GitHub also keeps only one pending run per concurrency group, so a third real dispatch cancels a second one that is still queued behind a running one.
- **The beta tag does not mark the built commit.** The `beta` release is created at the workflow's commit and stays; each feed's notes name the commit that was built.
- **File names in the signature.** A candidate's signature says `file:N8Tray_<version>_x64-setup.exe`, the stable Tauri bundle's says `file:N8 Tray_<version>_x64-setup.exe`; any future file name prefix check in the updater must accept both.
- **Publishing runs only from main.** A non-dry run from any other ref is refused, so the code that touches the key is code that was reviewed; a dry run works from any branch.
- **The candidate knows its version.** The build sets the root `Cargo.toml` version in its own checkout, because release-kit bumps it only at a release, so an installed candidate does not offer itself again.

## D46. Traybay is Windows-only (2026-12-01)

On 2026-12-01 the owner chose to drop the Tauri app for macOS and Linux and make Traybay a Windows-only app: "can't we just drop the tauri element of traybay and just make this a windows only thing and speedline this".
He picked Windows-only over keeping macOS and Linux.
This supersedes the 2026-11-29 plan, recorded in D39 and `docs/NATIVE-SWITCH.md`, to ship the Tauri app on macOS and Linux.

- **Cut:** section 3's macOS and Linux shell work; section 4, "First macOS and Linux releases" (formats, the macOS and Linux CI jobs, per-system feeds, unsigned Mac signing and its first-open steps); lane M1 `tauri-catch-up`; the upkeep of `docs/PARITY.md` (M3), which is frozen; lane 5a `shell-common`; lane 5b `feeds-per-system`; lane 4c `first-mac-linux`; the macOS and Linux parts of lane `site-copy`; and every macOS and Linux row of the rename tables (bundles, sign-in entries, data folders), which are not needed.
- **Lane M2 `bundles`** (the Bundles (Linux) and Bundles (macOS) jobs) was merged in #79 before this decision; its jobs are deleted with the Tauri app.
- **Stays:** the update bridge (3d) for existing Windows 0.6.x Tauri installs, which the owner chose to finish; `rc-channel`; `switch`; `contract-v3`; `rename`; and the app lanes A1 to A4.
- **Lane 5 `retire-tauri-windows`** now deletes the whole Tauri app (`app/`) and its CI jobs, including the Bundles (Linux) and Bundles (macOS) jobs from #79, after the switch is confirmed (owner step 6).
- **README:** Traybay is a Windows app; there is no macOS or Linux version.
- **A Mac or Linux version can come back** on request: whoever wants one opens a GitHub issue on n8watkins/n8tray, as Pulse does.
  The cut text stays in `docs/NATIVE-SWITCH.md`, marked "Cut", as the starting point.

## D47. The switch: Windows users get the native shell (2026-12-02)

Lane `switch` of `docs/NATIVE-SWITCH.md` (section 7, release R0, 0.7.0): from this release the native shell is what App release builds and what every installed 0.6.x takes as its next update.
It is still named N8 Tray and still speaks contract 2; the rename is R1 (D40).
The order (corrected after review): the lane merges after review and green CI, which releases nothing; release candidate rc.1 is built from main with `rc.yml`; the owner runs it over his own copy through the beta channel (owner step 2); his go word (owner step 3) sets the repository variable `NATIVE_STABLE_GO` to `true`; then the stable release.
App release refuses every real publish while that variable is not `true` (below), so a release tag from main before the go word cannot hand the native shell to every 0.6.x install.
Do not tag a stable release before the go word; if one is tagged anyway, set `NATIVE_STABLE_GO` and run App release again with that tag, and until then 0.6.x copies find no feed on that release (404) and simply do not update.

- **The real home.** `native/src/home.rs`, which refused to start without a home of its own (D33), is gone: the shell reads its folders as the Tauri app does (`Folders::from_env`), so `N8TRAY_HOME`, `N8TRAY_RUN_DIR` and `N8TRAY_MODULES_DIR` are test overrides again, and without them it is the user's N8 Tray.
  Everything below that touches the user's system happens only in the real home; a home of its own (tests, measuring on the owner's PC) still never touches the sign-in entry, the WebView data or another copy.
- **The real home is the installed exe's alone** (`native/src/real_home.rs`): only `n8tray.exe` in the folder the installer recorded (`InstallLocation` of the Installed-apps entry, `n8tray_platform::install::installed_location`) or in `%LOCALAPPDATA%\N8 Tray` may use it.
  Any other copy (a developer's build, a copy on the desktop) refuses before it writes anything, its log included, says so in a message box and on stderr with a pointer to `N8TRAY_HOME`, and exits with code 3, unless it is started with `--real-home` on purpose; so it never writes the sign-in entry, asks a running 0.6.x copy to exit, deletes the WebView data or hosts the user's apps by accident.
- **The exe is `n8tray.exe`** (`[[bin]]` in `native/Cargo.toml`), the name 0.6.x's sign-in entry, Start menu shortcut and update restart use; the crate keeps the name `n8tray-native`, and so does the exe's InternalName, which is how a test tells a release build of this shell from the Tauri app's exe of the same name (the bridge used the test-only updater marker before, which a release build lacks).
- **Start at sign-in** is the native shell's: the host gets `"<exe>" --autostart` as the Tauri app passed it, so the entry 0.6.x wrote for the same folder is already "ours" and is not rewritten, and the switch in the menu, the footer and Settings is enabled (locked only for an entry another program made, as in the Tauri window).
  `SIGN_IN_EDITABLE` and its refusals are gone; before the first snapshot a click does nothing, since only the snapshot says which way is the other way.
  The Settings goldens change for it: the switch is enabled and its "another program" hint shows only for such an entry.
- **Updates install without a test feed** in the real home: `N8TRAY_UPDATE_FEED` only replaces the feeds, for tests, and Install and safe mode read the channel's published feeds (D44).
  A copy in a home of its own still installs only from a test feed (`update::installs_enabled`): without one, Install opens the release page and safe mode does nothing, so a test copy never runs a real signed setup over the real install.
- **The feeds** (`n8tray_core::update::feed_urls`, docs/NATIVE-SWITCH.md "The update feed after the repo rename"): stable reads `traybay-windows.json` at `n8watkins/traybay` (`releases/latest/download`) first, then `latest.json` at `n8watkins/n8tray`; beta reads `traybay-beta-windows.json` on the `beta` release of `n8watkins/traybay` first, then `beta.json`.
  The plan named only the stable pair; the beta pair follows the same rule with section 4's name for the beta feed, so the owner's copy on the beta channel also reaches R1's candidate without the redirect.
  A feed that cannot be reached, answers 404 or another error, or cannot be read passes to the next; the first readable one decides, even when it names an older version than the next would (after the rename the new feed is the truth); when none can be read, the last one's outcome stands.
  The host's check, the native updater (`native/src/update.rs`, `find`) and the Tauri app's updater (the plugin's endpoints, tried in order) read the same list, so the version a check finds is the one Install installs.
  Until the repository is renamed the first address answers 404 on every check, which costs one request.
- **A 0.6.x copy that still runs** (a failed exit, a copy started by hand) is asked to exit once at start, in the real home, before the start is counted: the shell finds the Tauri plugin's mutex (`com.n8watkins.n8tray-sim`) and sends its message window (`-sic`, `-siw`) what a later copy started with `--exit` sends (tauri-plugin-single-instance 2.4's `WM_COPYDATA`, data 1542), then waits up to 15 s for the mutex to go.
  This is `n8tray_platform::single::tauri_copy_exit`; a mutex this process may not open (a copy running as administrator) counts as there (`mutex_exists` takes access denied as "exists").
  If it does not go, this copy logs why, tells the user in a message box (it has no tray icon yet) to close the earlier copy, and exits with code 1 without counting a failed start: the old copy holds the host lock, so this one could not host anyway.
  The native single-instance name stays `N8TrayNative-<hash of the home>`.
- **The Tauri window's WebView data** (`%LOCALAPPDATA%\com.n8watkins.n8tray`) is deleted by the first start in the real home, on a thread of its own, and the log says how many files and MB went (`native/src/leftovers.rs`).
  The folder is renamed first and only the renamed folder deleted: Windows refuses to rename a folder while a file in it is open (checked on Windows with a file held open as a WebView2 process holds its profile), so a WebView2 still using it leaves it whole.
  The plan said to look for `msedgewebview2.exe` first; the rename is the same test without naming another product's process, and it also covers a WebView2 started by something else for that folder.
  A folder in use is tried again every 15 s, 20 times, then at the next start; what an interrupted try left (`<folder>.removing-<pid>`) goes too.
- **Notifications** log their sender in the real home as in a test home (`Notification shown (sender com.n8watkins.n8tray)`), so a test can see the installer's AppUserModelID is the one used.
  When Windows cannot say what is set for the sender (`ToastNotifier.Setting()` fails, as it did on a runner even with the installer's shortcut), the toast is still handed over and the log says so at info level, not as a warning that it may be dropped; whether a toast appears on a real desktop is in owner step 2's checklist.
- **App release** (`.github/workflows/app-release.yml`) builds the native shell from the tag (`cargo build --manifest-path native/Cargo.toml --release --locked`, no features), checks the exe for the updater's test input and for WebView code (`WebView2Loader`) and that its version details are the native shell's at the release's version, builds the installer under the product's name, signs it with `tauri signer sign --app-version` and verifies it against the app's key, then writes the same files the 0.6.x updater reads: `N8Tray_<version>_x64-setup.exe`, its `.sig`, `N8Tray_<version>_SHA256SUMS.txt` and `latest.json` (Tauri's format, platform `windows-x86_64`).
  It is split as `rc.yml` is (D45): a build job with no secrets, one signing job that alone names the key and runs main's code with the installer as data, a read-only feed job, and the only job that can write; nothing is ever replaced on a release.
  New: a run that publishes must run from main (a dispatch from another branch can only be a dry run) and needs the repository variable `NATIVE_STABLE_GO` set to `true`, the owner's go word (its check job fails with the reason otherwise, and `check-release.mjs` requires the check), and `dry_run` builds the branch's commit stamped with the given version, signs with a throwaway key and leaves the files as an artifact, publishing nothing.
  From R1 the gate is per version (D49): `STABLE_GO` must be the tag's major.minor, since `true` would have stayed open for every later release.
  The Tauri app is no longer built or released; it stays in the repository as the rollback build (D40, decision 4) until lane 5 deletes it.
- **`native/scripts/check-release.mjs` is turned around**: it requires App release to build the native shell (no cargo features, no test key, no test config, no plain HTTP), to check the shipped exe for both test markers and `WebView2Loader`, to build the installer with `build-installer.ps1` under the real name, to sign with `--app-version` and to verify the signature, and refuses `tauri build`; it requires the installer script to install one file, the exe, as `n8tray.exe`; and it refuses any Tauri or WebView crate in `native/Cargo.lock`.
  It is tested against bad samples in the same CI step, as before.
- **The bridge** (CI, `native/tests/bridge/bridge.ps1`) is now four jobs: "Bridge builds (Windows)" makes every setup once; "Bridge, test home (Windows)" runs the existing steps (old to new, safe mode, new to old, by hand) in `N8TRAY_HOME`; "Bridge, real home (Windows)" (`-RealHome`) installs 0.6.0 and updates it to the native shell through its own window with no `N8TRAY_HOME`, only the test feed, and then checks what only the real home does: the sign-in entry the native shell writes (turned off and on in its own window) is byte-identical to 0.6.0's, the WebView data folder is gone and its deletion logged, a notification goes out as `com.n8watkins.n8tray` (a memory limit set by hand on the fake app makes the host raise a problem), the PowerShell tray's mutex makes the host watch only and its end makes it take over (D13), an app the native host starts again finds the real runtime folder on its own (`N8TRAY_RUN_DIR` is not set for it), and a 0.6.0 copy started from a folder of its own (which may point the sign-in entry at itself) is asked to exit when the native shell starts, which then hosts with the entry byte-identical to 0.6.0's.
  Each run installs the real product name, so each takes a fresh runner. "Bridge (Windows)" is the verdict: it passes only when the builds and both runs passed.
- **Release candidates need a green bridge.** `rc.yml`'s first job reads the commit's check runs and refuses it unless each check suite's latest "Bridge (Windows)" run has completed with success (one must exist), for a dry run as well, so the owner is never handed a candidate whose update path was not proven on that very commit.

## D48. Contract 3 is contract 2 with the names changed (2026-12-02)

Lane `contract-v3` (`docs/NATIVE-SWITCH.md`, section 7, lane 4b-1), the first half of the rename to Traybay.
The owner's rule (2026-11-29): "Everything should be renamed. Nothing should be n8tray." His go word for the rename: 2026-12-02, "go ahead and move the name over to tray bay now".
Renaming the contract's folders, environment variables, placeholders and control plane changes what every app must do, so it is a new major (spec section 10), and nothing else changes in it.

- **What changed, and only that** (`docs/NATIVE-SWITCH.md`, "What changes", the contract table): `spec/contract-v3.md` ("Traybay contract, version 3"), `contract: 3` in manifests, status documents and the lease, the `Traybay` folders (`modules`, `run`, `apps`, `tools`), `TRAYBAY_RUN_DIR` and `TRAYBAY_MODULES_DIR`, `%TRAYBAY_APPS%` and `%TRAYBAY_TOOLS%`, `"host": "traybay"` in the lease, the control plane `/traybay/v3/...` (decision 10), schema `$id`s at `.../n8watkins/traybay/main/spec/schema/...` and "Needs a newer Traybay" (the host's text).
  The Job Object name `Local\Traybay.App.<id>` is host code and moves in lane 4b-2.
  Every field, rule, code and limit is the same as in contract 2.
- **Contract 1 is gone from the kit.** The contract 3 schemas are four (manifest, status, lease, action result); `modular-v1.schema.json`, its fixtures and the `modular-v1` kind are not carried over, because the PowerShell tray they served is deleted by the rename.
  The two `schema.contract-1` invalid fixtures became `schema.contract-2` ones, so the kit proves it rejects the previous major.
- **Contract 2 stays in the tree until the bridge ends (R2).** `spec/v2/contract-v2.md` (byte-identical, so its relative links resolve to the v2 files), its schemas, fixtures and examples moved to `spec/v2/` unchanged (their `$id`s keep the old address, which stays a name, not a link anyone needs to follow).
  Contract 3's text names its predecessor in one line, by tag (`v0.6.0`).
- **The crates are renamed and the kit is contract 3 only.** `crates/n8tray-contract` is now `crates/traybay-contract` and `crates/n8tray-conformance` is `crates/traybay-conformance`, with the commands `traybay-contract` (check, probe, host) and `traybay-fake-module`.
  The kit checks and probes contract 3 only; its fake module and test tray speak contract 3.
  A CI step installs the kit with `cargo install --path` on each OS, checks the contract 3 examples and requires the kit to refuse the contract 2 examples.
- **The host still reads contract 2, from frozen copies.** The host (`n8tray-core`, the native shell, the Tauri app) and the bridge test must keep hosting the contract 2 apps that are installed today until lane 4b-2 builds the bridge, and nothing is released in between.
  So the old contract crate stays as `crates/n8tray-contract` (frozen, reading `spec/v2/schema`, tested against `spec/v2/fixtures`), and the contract 2 fake module the host's tests and the bridge run stays as `crates/n8tray-fake-module`.
  Both are old-name code with an end: lane 4b-2 moves the host to `traybay-contract` and puts contract 2 reading in `traybay-core/src/legacy/`, and R2 deletes what is left; they carry no new features.
  The host's own names (crates, `n8tray.exe`, `N8TRAY_HOME`, folders, installer) are not touched in this lane.
- **Two prose changes beyond the names.**
  Section 10 changed what apps are promised: contract 3 says a host supports its own major, and hosting the previous major is the host's own time-boxed business (`docs/NATIVE-SWITCH.md` line 393), no longer a promise of the contract.
  Section 8.1 no longer mentions the PowerShell tray's single-instance mutex, because that tray is deleted (`docs/NATIVE-SWITCH.md` line 370, and `Local\N8Tray_SingleInstance` would otherwise have been renamed by mistake).
- **Between this lane and 4b-2 the host is still a contract 2 host.** An app already on contract 3 is not hosted by a build from this commit; that is why the two lanes merge back to back with no release between them.

## D49. The rename: N8 Tray is Traybay, with a contract 2 bridge and a one-time move (2026-12-02)

Lane `rename` (`docs/NATIVE-SWITCH.md`, section 7, lane 4b-2; release R1, 0.8.0), the second half of the rename after D48.
The owner's word: "go ahead and move the name over to tray bay now"; his rule: "Everything should be renamed. Nothing should be n8tray. n8 tray is dead."

- **The names.** The host crates are `traybay-core`, `traybay-platform` and `traybay-native`; the exe is `traybay.exe`; the product name is "Traybay" everywhere the shell and the host show one (`PRODUCT_NAME`); the data folder is `%LOCALAPPDATA%\Traybay`; the install folder is `%LOCALAPPDATA%\Programs\Traybay`, so the program and the data never share a name or an uninstall; the Installed-apps entry and the Start menu shortcut are "Traybay", with the AppUserModelID `dev.n8builds.traybay`; the sign-in value is `Traybay`; the single-instance name is `Traybay-<hash of the runtime folder>`; threads and log files are `traybay-*`; every environment variable is `TRAYBAY_*`, with no fallback to the old names; the host's own row and history id is `traybay`; the installer and its files are `Traybay_<version>_x64-setup.exe` and so on.
- **The host speaks contract 3** through `traybay-contract`; the frozen contract 2 crate is deleted.
- **The PowerShell tray's support is deleted** as the plan's table says: the watch-only mode (D13), the contract 1 `modular.json` problem kind, and `--import-settings`.
  The window's "watching" note, its fixture and its golden images went with it; the gallery keeps a sample note so the banner's link stays tested.
  Its mutex `Local\N8Tray_SingleInstance` is still checked until R2, in `legacy/` (`powershell_tray_running`), as a safety net (no PowerShell tray is known to still start): while it exists it counts as an old host holding the old lock, so nothing moves and the bridge hosts nothing.
- **The contract 2 bridge** is `crates/traybay-core/src/legacy/`, as section 5 describes, with one call site per concern in the host.
  A contract 2 manifest is read by changing its names to contract 3's (`contract`, the placeholders, the status URL's path; `$schema` dropped) and checking the result with contract 3's schema and rules, which D48 makes exact: no second copy of the contract crate.
  The bridge's tests run contract 2's own examples and fixtures (`spec/v2/`) through that translation and require the same verdicts and rule codes.
  Each app carries its contract (`discovery::Contract`), which picks its runtime folder, its status documents' `contract` and its control plane (`/n8/v2/...` or `/traybay/v3/...`, `status_io::Protocol`).
  The bridge reads `N8Tray\modules` only while it holds `N8Tray\run\host.lock` (handed on by the move, which held it, without being let go; taken again at each rescan, and tried every 20 s while an old copy holds it), so an old copy that still runs keeps its own apps and nothing is hosted twice; the old lease lists only contract 2 apps, the new one only contract 3 apps; an id in both folders is the contract 3 app's, logged once.
  Until the move is done, `%N8TRAY_APPS%` and `%N8TRAY_TOOLS%` in an old manifest name the old folders, where those apps still are; from then on Traybay's.
  Job Objects of contract 2 apps are looked up by their old names (`Container::open_in`); an app started again gets a job under the new name.
  After an update the old names are gone, though: Windows drops a job's name with its last handle, and the old host has exited before Traybay starts (seen in the Bridge job's runs).
  So Traybay never force-stops a contract 2 app the old host started (D12): it stops it only its own way (its HTTP stop or stop command, or a close request), and the move's step 4 waits for the next start when such an app does not stop.
  In a home of its own the bridge is off unless `TRAYBAY_BRIDGE_HOME` names an old folder (tests); the real home never reads that variable.
  A modules folder that cannot be watched is read again every minute.
- **The contract 2 fake module** stays as `crates/traybay-fake-module-v2`, standing on `traybay-contract`'s lease logic with contract 2's runtime folder, for the bridge's tests and the Bridge job; it goes with the bridge (R2).
- **The move** is `crates/traybay-core/src/migrate/`, run by every start in the real home before the host starts (it does nothing once done):
  an old copy is asked to exit through its single-instance names (the native shell's `N8TrayNative-<hash>`, computed from the old runtime folder exactly as it was, and the Tauri app's); the data folder moves as section 5's five steps say, journaled in `Traybay\migration.json`; the WebView folders and the old install folder (when only our files are left in it) are deleted on a thread of their own.
  The sign-in value `N8 Tray` goes, when it starts our old exe (quoted or not, with or without `--autostart`), only once Traybay has the user's settings: with no old folder, or once the copy is done; while an old copy or the PowerShell tray keeps the move waiting, Traybay runs on default settings, and removing the value then would leave nothing to start at sign-in.
  A value under that name that starts something else is left and logged.
  Steps 1 to 3 run before the host starts; step 4, when there are host-installed apps, is the host's (`Host::advance_move`): once the bridge holds the old lock and has read the old manifests, it writes the apps running from the old `apps` and `tools` to the journal, stops them the way each manifest says (`stop_app`: the app's HTTP stop, its stop command, or a close request, then the grace period and the supervisor's force for what the host started or adopted as the app's, D12; never other processes), renames the folders on a thread of its own (a rename Windows refuses for a file still in use is tried again for 10 s), writes "done", and starts those apps again from the new place.
  If the rename fails (a process the host may not end still uses a folder), the apps it stopped start again where they were, Details says so, and the next start tries again.
  Every step can run again after a crash: the copy overwrites from the originals, the move of `apps` and `tools` renames what is left and the journal lists the apps to start again, which the host starts once (`Options::start_first`).
  The journal keeps that list after "done" until the host has used it (`data::handed_over`, after `auto_start`), so a crash between "done" and the host's start still starts them (found by the Bridge job's crash runs; the rename's retry was found by its test-home run).
  Each old day's log goes under a marked line, at the end of today's file when this start already writes it, else as a file of its own; a copy run again finds the line and adds nothing.
  When an old copy will not exit, Traybay starts without moving anything and says so in Details (`Options::notices`), and tries again at the next start.
  Test builds end the process after a chosen step (`TRAYBAY_TEST_MIGRATION_CRASH`), for the Bridge job's crash runs.
- **The installer** installs into `Programs\Traybay`, then removes the N8 Tray install it replaces (in any mode, not only `/UPDATE`): its running copy from its own folder (the Restart Manager, as for ours, never failing the install), its files, the Start menu and desktop shortcuts that start its exe (Traybay's are created in their place, even in an update), its jump lists, and its Installed-apps and publisher keys.
  A test build names a test product as the one it replaces, so it never removes a real install.
- **The feeds.** Traybay reads `traybay-windows.json` and `traybay-beta-windows.json` at `n8watkins/traybay` only.
  App release writes `traybay-windows.json` and the same feed as `latest.json`, the stepping stone every install from before the rename reads, until R3 freezes it; `rc.yml` now replaces `traybay-beta-windows.json`, and `beta.json` is never touched again (it names the last candidate before the rename, which reads the new feed first).
  The repository guards of App release, Release candidate and release-kit's workflows name `n8watkins/traybay`, so nothing is published before the repository is renamed.
  A dry run of App release or Release candidate publishes nothing, so it runs under either name; their signing and publishing jobs carry the guard themselves as well.
- **The stable gate is per version.** D47's `NATIVE_STABLE_GO=true` would, once set for 0.7.0, also have opened the stable channel for R1 and every release after it without a word.
  App release now publishes a tag only while the repository variable `STABLE_GO` is the tag's major.minor (`0.8` for v0.8.0 and its patches), set on the owner's go word for that release (owner step 4); otherwise its check job fails with the reason, and `check-release.mjs` requires the comparison with the tag (and refuses a gate that ignores the version).
  0.7.0 ships from main under D47's variable before this lands.
  The release check also requires App release to look for `TRAYBAY_TEST_MIGRATION_CRASH` in the exe it ships, with the other test markers.
- **The name check.** `scripts/check-text.mjs` fails on the old name in any spelling, in a tracked file's text or path, outside an allowlist in the script that names each place and the release that removes it.
- **The Tauri app** (`app/`) keeps its own names and builds against the renamed host until lane 5 deletes it; it is on the allowlist.
- **The Bridge jobs test the rename** (`native/tests/bridge/bridge.ps1`, CI's "Bridge" jobs), from R0 as it was released: the native shell built from the switch's merge commit (`944ccae`, 0.7.0, still N8 Tray, contract 2) with the `test-updates` feature, installed with its own installer script, and R1 built from the commit under test; both trust one throwaway key, and R1's setup is built under the real name, so it removes the real N8 Tray install as a user's update does.
  R0 hosts two contract 2 apps (`traybay-fake-module-v2`): one installed outside its folder, and one the host installed in its `apps` folder (`%N8TRAY_APPS%`) with start at sign-in turned off before the update, so only the move's own restart starts it again.
  R0 then installs R1 through its own updater (`--install-update`, what Install in its window runs) from a feed on the runner.
  The run checks the install (one Installed-apps entry, Traybay's, in `Programs\Traybay`; N8 Tray's entry, publisher key, shortcuts and install folder gone; Traybay's Start menu shortcut with `dev.n8builds.traybay`, and a desktop shortcut only where N8 Tray had one), the move (`migration.json` done, every settings key kept, the host's history rows renamed, N8 Tray's log carried over, the originals and the contract 2 manifests left in place), the bridge (the first app kept its process, the second runs from `Traybay\apps`, both in the old lease, which is Traybay's) and a contract 3 app dropped into `Traybay\modules` (in the new lease only).
  An old copy (R0's exe) started while Traybay runs finds the old host lock held and exits; started while Traybay does not run, it hosts the contract 2 apps, and the next Traybay start asks it to exit and hosts them again.
  The test-home job runs it all in folders of the run (`N8TRAY_HOME` for R0, `TRAYBAY_HOME` and `TRAYBAY_BRIDGE_HOME` for Traybay) and checks that the user's folders and sign-in values stay untouched; the real-home jobs run it in the user's folders and also check that the sign-in value `N8 Tray` is replaced by `Traybay`, which then follows the switch in Traybay's window, and that both WebView folders are deleted and logged (the first held open while R0 runs, since R0 deletes it at each start).
  The real-home run is a matrix: once plain, and once with Traybay's first start ended after each step of the move (`copy`, `move`, `done`; `TRAYBAY_TEST_MIGRATION_CRASH`), after which a start from the Start menu's target must reach the same end state.
- **The Bridge jobs' runs from before the rename are gone:** the rollback to the Tauri app and the by-hand 0.6.0 run no longer apply after the rename (a rollback after R1 is a Traybay fix release, section 5), and safe mode is tested by job Native update.
- **From 0.6.0 too:** every 0.6.x install takes R1 straight from the stepping stone `latest.json` (section 5, "The update feed after the repo rename"), so the Bridge jobs also run from the Tauri app 0.6.0 built from its tag (`-R0Kind tauri`), once in a test home and once in the real home: Install in its window's update banner (WebDriver) takes R1 from a feed named `latest.json`, and the same checks follow, the WebView folder its window made included.
  The old copy's steps and the crash runs are R0's only.

## D50. The day log keeps its last 7 days by the date in the file name (2026-12-06)

On the owner's PC, 0.8.0-rc.1 installed over 0.7.0-rc.1 lost `traybay.<day of the move>.log`: Traybay's first start, the move's own lines and N8 Tray's last day carried into it.
The cause was tracing-appender's `max_log_files(7)`, which removes the files that were created first, not the oldest days.
The log opens the day's file before the move runs (the move logs into it), and the move then creates the five earlier days' files, so the day of the move was the oldest file by creation time and the second rollover after the move removed it.
- **The log is `traybay_core::logging::DayLog`**, a `Write` of our own behind tracing-appender's non-blocking writer: one `traybay.<YYYY-MM-DD>.log` per UTC day, opened for appending, and at the start and at each new day the files of this name older than the last 7 days removed by the date in the name, as the history's day files are (`history::History::prune`).
  Other files in the folder are never touched.
- **Not reordered instead:** moving the log's start after the move would lose the move's own lines, and copying the old days with their file times would still leave the creation order to chance (the order a folder lists its files in).
- **Tested** by `the_day_of_the_move_keeps_its_log_for_the_week` (`migrate::data`), the owner's sequence with fixed clocks, and by the Bridge jobs, which check that the day of the move's file holds Traybay's start line and N8 Tray's lines of that day under their marker.
- The lines already lost on the owner's PC are not recoverable from Traybay's folder; N8 Tray's own file of that day is still in the old data folder until R2 removes it.

## D51. Traybay has its own icon; the light taskbar's square is recolored (2026-12-06)

The owner said Traybay should not use the n8builds monogram, so the app icon and the tray icon are now his own Traybay icon (`tools/icons/traybay-icon.png`: a blue tray shape holding a pale square, on near-black).
This supersedes the three sources of D30; the rule of D30 stays: nothing is redrawn, the artwork is only cut out and resized.
`tools/icons/make-icons.py` makes every file from the one source:

- The app icon (every `icon.ico` entry from 16 to 256 px, `icon.png`, `32x32.png`, `128x128.png`, `128x128@2x.png` and Traybay's own icon in the hub) is the mark on the source's own near-black, cropped so the mark fills 70 percent of the tile's width, with rounded corners made transparent.
- The tray on a dark taskbar is the mark alone, cropped to its width, with the near-black keyed out to transparent.
  The art is two flat colors over near-black, so alpha follows the pixel's brightness and each part keeps its own flat color, which leaves no dark fringe.
- The tray on a light taskbar has the same shapes.
  The pale square would vanish on a light taskbar, so only the square is recolored to a dark navy (`#1b2b54`) and the blue tray shape is kept.
  This is a recolor of one flat color, not a redraw.

The tray art is made at each size the notification area asks for (16, 20, 24, 32, 40, 48 and 64 px), each from the full-resolution art with the mark's straight edges moved to whole pixels (a fraction of a pixel at most) so they are crisp and not a gray half-covered row, instead of one 64 px image that Windows scales down.
The native shell asks Windows for the small icon size at the effective DPI of the monitor the tray icon is on (`traybay_platform::theme::tray_icon_size`, from the icon's rectangle, else the primary monitor; not the system DPI, which a per-monitor aware process keeps from sign-in) and takes the art of the smallest size that is at least that big.
It follows a scale change: a hidden top-level window (`traybay_platform::theme::watch_display`) hears `WM_DISPLAYCHANGE`, `WM_DPICHANGED` and `WM_SETTINGCHANGE` and has the tray re-pick and set its icon when the size differs, and every snapshot update re-checks as a catch-up, so it does not depend on the window, which usually does not exist.
The art is drawn on first use and kept per size, so a machine holds only the sizes it asks for.
`tray.png` and `tray-light.png` stay as the 64 px images the Tauri app reads.
The status dot is small (15 percent of the frame as its radius) and sits flush in the frame's bottom-right corner.
It does overlap the tray shape's bottom-right corner, and its transparent ring cuts into the shape there, so the dot reads on any taskbar color; the square stays whole and the shape still reads.

## D52. App icons: ICO, and a default tile per app (2026-12-06)

- The native window reads an app's `icon` as SVG, PNG or ICO (the contract already lists `.ico`, and the contract 2 apps hosted through the bridge name `.ico` files).
  The 256 KB limit stays for every format, and the file is read through a reader that stops one byte past it, so a file that grows after the size check is refused too.
- **ICO files go through a small reader of our own** (`view::icons`), not the `ico` crate.
  Icon files come from other apps' install folders, so they are untrusted input, and a review of `ico` 0.6.0 found that a crafted file of under 1 KB could crash the window (a short color table indexed out of bounds) or make it allocate gigabytes (a PNG header claiming 30000 x 30000, thousands of directory entries each copied, an 8192 x 8192 BMP header).
  Its limits:
  - one read of at most 256 KB, the directory read as slices of it, never copied;
  - the type must be 1 and every entry's span must lie inside the file, or the file is refused; only the first 64 entries are looked at;
  - an entry is decoded only as a PNG of at most 256 x 256 (its own header checked before any pixel is read, the decoder's memory capped) or a 32-bit uncompressed BMP of at most 256 x 256 whose pixels are all in the entry; 1, 4, 8 and 24-bit entries are skipped;
  - a 32-bit BMP with no alpha takes its AND mask, as Windows draws it, and one that is still all transparent is no image;
  - sizes and offsets use checked math, and the whole read runs under `catch_unwind`: a fault is an empty image and one line in the log, never the end of the UI thread.
- The entry is picked for 56 px, the 28 px row icon at 200 %: the smallest at least that large, else the largest; on equal size the higher bit depth (a PNG counts as 32); an entry that fails to decode passes to the next.
  The cache lives as long as the window and is filled before the window knows its monitor, so the size is fixed rather than the window's own scale.
- **No raster icon reaches Slint larger than 56 px a side.**
  The software renderer samples only the 2 x 2 pixels around each point, with no mipmaps, so an image shrunk more than about 2x when drawn aliases: a 256 px entry drawn at 28 px on a 100 % display was a 9x shrink.
  A larger image is shrunk in Rust to 56 px on its longer side, its aspect ratio kept, with an area-averaging (box) filter on premultiplied color and then turned back to straight alpha, so transparent edges get no dark fringe.
  This also bounds what the cache holds.
- A PNG icon (a `.png` file, or a PNG named `.ico`) goes through the same capped PNG decoder, up to 1024 x 1024, and is then shrunk as above.
  Before, a `.png` went to Slint's own loader, which caps its decoder's allocation at 512 MiB but not the conversion to RGBA after it, so a 15000 x 15000 image that compresses under 256 KB still cost hundreds of MB.
  SVG icons are unchanged (Slint's loader, 256 KB).
- An icon that is not shown (missing, over 256 KB, a PNG over 1024 px, an ICO with no entry within the limits, or one that cannot be decoded) goes to the log once per path at info level, with the reason.
- An app with no icon, or one that cannot be read, shows a tile of its own instead of the one generic glyph: its name's initials (first letter or digit of the first two words, upper case and then cut to one character, with a combining accent kept; "?" when there is none) in white on one of eight colors picked by a fixed hash of the app's id.
  Under 20 px (compact rows) the tile shows the first initial only, at 9 px or more.
  A manifest that could not be read shows "!" on the gray tile, so it never looks like an app with no letters in its name.
  The palette (`view::icons::PALETTE`: blue, violet, magenta, fuchsia, sky, olive, slate, teal) is checked in tests for 4.5:1 against white, for a CIELAB distance of 25 or more between any two colors, and for each colored one being 25 degrees of hue or more from both themes' ok, attention and problem colors (no red, orange, amber or ok green).
  Under High Contrast the tile takes the system colors with a 1 px edge in the text color.

## D53. Windows only, with no macOS or Linux version planned (2026-12-07)

On 2026-12-07 the owner settled what D46 left open: "i say we just keep it as a windows project so update documentation accordingly".
Traybay is a Windows app.
There are no macOS or Linux versions, and none are planned.

- **Supersedes the request clause of D46.** D46 said a Mac or Linux version could come back on request through a GitHub issue; that offer is withdrawn.
  The rest of D46 stands.
- **Documentation:** the README, the package description, the plan (`docs/NATIVE-SWITCH.md`), the parity page and the code comments that described macOS and Linux phases now say Windows only.
  The roadmap row for macOS and Linux reads "Not planned", with no invitation to ask for one.
- **The website** says the same on the Traybay page, with no request link (n8builds-web).
- **Unchanged:** the contract's `platforms` values, which are data a hosted app may list, and the code behind `cfg(...)` that CI still compiles and tests on Linux and macOS.
  Older decisions stay as written; this one overrides them where they differ.

## D54. The old-install upgrade test is removed; betas and releases are gated on the native checks (2026-12-07)

The owner on 2026-12-07: "no one has used the old version so lets just focus on the end result i think we can get rid of this bridge ci as long as all of this works".
Nobody but the owner ever installed N8 Tray, the old web view app, and his own PC already runs native Traybay 0.8.0.
So the test that updates an old N8 Tray install onto the native build protects no one, and it cost waiting time on every pull request.

- **Removed from `.github/workflows/ci.yml`:** the jobs `bridge-scope`, `bridge-build`, `bridge-test-home` and `bridge-real-home`, the aggregate "Bridge (Windows)", and everything only they used: `native/tests/bridge/` (`bridge.ps1`, `msedgedriver.ps1`, `set-json.mjs`) and its allowlist entry in `scripts/check-text.mjs`.
  "CI result" now depends on every remaining job.
- **Kept:** the contract 2 bridge inside the app (`crates/traybay-core/src/legacy/`), which hosts the owner's four existing apps, with its Rust tests (`crates/traybay-core/tests/bridge.rs` and the unit tests), which run in the Test jobs.
  `set-version.mjs`, which App release uses to stamp a dry run's version, moved to `native/scripts/`.
- **What gates a beta:** `rc.yml` refuses a commit that is not on main (for a real run), and refuses any commit unless the latest run of each of "CI result", "Native (windows-latest)", "Native window (Windows)" and "Native update (Windows)" completed with success.
  A check a lane skipped reports "skipped" and is refused, so a docs-only commit cannot be a candidate.
- **What gates a release:** nothing in `release.yml` or `app-release.yml` ever required "Bridge (Windows)", so nothing there changes: every commit on main got there through a pull request with a green "CI result", the Release workflow runs `release:check`, and App release signs the installer and verifies the signature and the feed before it publishes.
  The owner's word for stable and beta releases is unchanged.
- **What still proves the end result:** a fresh install under a test name, a bad signature refused, a native-to-native update with the hosted app kept running, safe mode, and a setup closing a running copy ("Native update (Windows)"); the window end to end ("Native window (Windows)"); the release exe and the installer compared with 0.6.0's install ("Native (Windows)"); and App release checking the signed feed before it publishes.
- **No longer covered in CI:** an update from an N8 Tray install (0.6.x or 0.7.x) to Traybay, the move of the old data folder with a crash after each step, the contract 2 apps staying hosted through that update, and the real-home checks (the sign-in entry, the notification identity, the WebView data folder removal).
  Their code (`migrate/`, `legacy/`) stays until R2 and R3, tested by its Rust tests only.
- **NSIS:** a `choco install nsis` that got a 503 from chocolatey.org failed a Windows job.
  Every job now uses the composite action `.github/actions/nsis`: the NSIS on the runner image when it is already 3.11, otherwise Chocolatey retried five times with growing waits, then a check that the version is 3.11.

## D55. Every release and candidate waits for the owner's approval in GitHub, and only that job can read the updater key (2026-12-07)

The owner approved this on 2026-12-07, after a review found that the repository variable `STABLE_GO` (D49) could be set by anyone who can push, and that the updater key was a repository secret every workflow on every branch could read.
The details and the owner's steps are in [RELEASE-APPROVAL.md](RELEASE-APPROVAL.md).

- **The key is a secret of the GitHub environment `release`**: one required reviewer, the owner; admins cannot bypass; only the branch `main` may deploy.
  `sign-real` in `app-release.yml` and `rc.yml` is the only job that names it, so GitHub holds that job until he clicks "Approve and deploy", and a job that does not name the environment cannot read the key.
- **His approval is the go word**, for each stable release and each published candidate, patches included; `STABLE_GO` is gone, since a variable anyone could set was a reminder rather than a gate, and a word for one minor opened every patch of it.
- **Candidates use the same environment**: they are signed with the key every installed copy trusts, so a reviewer-free candidate environment would hand that key to any workflow on main. The cost is one tap per candidate.
- **Fail closed**: a real run first checks the environment's rules (`scripts/release-environment.sh`), because GitHub creates a missing environment with no rules the first time a job names it; `publish` needs `sign-real`'s success; `native/scripts/check-release.mjs` refuses, in every workflow, a job that names the key without the environment, the key named outside a job, `secrets[...]`, `toJSON(secrets)` and `secrets: inherit`.
- **Artifacts used after the approval are kept 30 days**, as long as GitHub holds an approval.
- **Not gated**: release-kit's Release workflow still publishes the notes-only GitHub Release, marked latest, before the click, so the feed returns 404 until he approves (installed copies see no update). Follow-up for release-kit: create it as a draft or not latest, and let App release mark it latest after the feed checks.
- **What agents cannot do**: approve a deployment or change the environment; Claude Code's deny rules block both. His gh token can, so the rule binds through those rules and through other harnesses only as far as they carry the same rules.

## D56. The contract 2 bridge ends; the old data folder goes to the Recycle Bin (R2, 2026-12-07)

The owner on 2026-12-07: "remove the bridge".
All four of his apps (VoiceDock, N8 Hotkeys, N8 Commentary, Lead Scraper) had their contract 3 releases installed on his PC that day, with their manifests in `%LOCALAPPDATA%\Traybay\modules`, and the old modules folder was empty.
This is lane `end-bridge`, R2 of docs/NATIVE-SWITCH.md.

- **Deleted:** `crates/traybay-core/src/legacy/` and every call of it in the host (the second discovery of the old modules folder and its watcher, the old lease `N8Tray\run\host.json`, the old host lock held while running, the old-named Job Objects, the old control-plane path, the "Uses the old contract" note), `crates/traybay-core/tests/bridge.rs`, `crates/traybay-fake-module-v2`, and `spec/v2/` (contract 2's text, schemas, fixtures and examples, and the contract 1 schema).
  With one contract left, the host's `Contract` and `Protocol` types went too: the control plane is `/traybay/v3` and a status must say `contract: 3`.
  Contract 2's text stays findable at tag `v0.6.0` (`spec/contract-v2.md`; the references that said `spec/v2/` were wrong, since that folder never existed at that tag).
- **An app still on contract 2** is not hosted: it runs on its own, with its own tray icon, until it has its contract 3 release; a contract 2 manifest put in Traybay's modules folder shows as a problem, as before.
- **The move's step 4 is the first start's.** Under R1 the host did it, because the bridge could be running apps from the old `apps` and `tools` and had to stop them first. With no bridge, no host runs anything from those folders, so `migrate::data::run` renames them itself (with the same retries while Windows reports a file in use); a folder still in use leaves the journal at "move", a line in Details, and the next start tries again.
  An R1 journal that lists apps its host stopped is still honoured: those apps are started by the next host, as before.
- **The old data folder** (`%LOCALAPPDATA%\N8Tray`) is removed at a start once the journal says done from that folder, no old copy holds its lock, and it holds only the old install's own files: `settings.json`, `status.json`, the files in `history` and `logs`, `start-count`, `settings.pre-import-*.json`, `build` and `cache` (the PowerShell tray's leftovers), an empty `modules`, and in `run` only `host.json`, `host.lock`, `<id>.token` and `<id>.status.json`.
  The plan asked for an empty `run`; the files contract 2 wrote there stay after every app moves (the owner's held the old lease, the lock, two tokens and a status file), and nothing reads them, so they count as the old install's own.
  Anything else keeps the folder, and Details shows one line naming up to four entries (a manifest by its app) and how many more; the next start looks again.
- **The Recycle Bin, not a delete**, though the plan said "deletes": the folder held the user's settings and history, and a recoverable removal costs nothing (`traybay_platform::recycle`, `SHFileOperationW` with `FOF_ALLOWUNDO` and no UI).
  An item too large for the Recycle Bin is deleted by Windows instead; the owner's folder is about 172 MB, nearly all of it `build`.
  The folder is renamed aside and back first, which Windows refuses while a file in it is open, so a folder in use is left whole rather than half recycled.
  The log names each top-level entry with its files and size rather than every file (`build` holds a cargo target folder).
- **The test switch** `TRAYBAY_BRIDGE_HOME` is now `TRAYBAY_OLD_HOME`: it points the move and the removal at an old folder of a test's own; a home of its own without it never reads the real one.
- **Name check:** the allowlist entries for `legacy/`, `tests/bridge.rs`, `traybay-fake-module-v2/` and `spec/v2/` are gone, and so are the `ci.yml` patterns for R0's build, which the removal of the Bridge jobs (D54) left unused.
  What may still carry the old name: `crates/traybay-core/src/migrate/`, the installer's migration section and `verify-installer.ps1`, the README's one line, the 0.6.0 file names in `ci.yml` (all until R3), the Tauri app and the places that name its crate (lane 5), and history.
- **Release note:** "Traybay no longer hosts apps on the old contract 2, and it moves the old data folder from before the rename to the Recycle Bin once only its own old files are left in it."

## D57. A manifest that changes what runs restarts the app Traybay started, and starts a stopped one with Traybay again (2026-12-07)

On 2026-12-07 the owner updated his four apps.
N8 Hotkeys was installed to a new folder with a new manifest; Traybay logged "manifest changed" and went on showing the old process, which kept running from the old folder, until he killed it.
VoiceDock was stopped when its installer rewrote its manifest with `autoStartDefault: true`, and Traybay never started it.
The causes: the host's "manifest changed" branch only replaced the manifest it held, and "start with Traybay" was applied once per app id, never again after a change.

- **What runs** is the version, `installDir` (compared after its placeholder is expanded, so a placeholder rewritten as the same absolute folder is no change) and `run` without `stop`: the program, or the interpreter and script, the arguments, the working folder and `hidden`.
  A change to anything else (the name, description, icon, menu, actions, the stop definition, `autoStartDefault`, budgets, the status settings) only changes what Traybay shows or how it acts, and restarts nothing.
  A manifest written again with the same content changes nothing at all, so an installer that rewrites it cannot start a loop.
  `resources.hardCapMb` and `platforms` are not counted: the first applies at the next start, and an app moved off this OS is shown as not available, as before.
- **Running, started by Traybay, and wanted:** it is stopped the way the new manifest says (its `stop` and `graceSeconds`, then the force-stop of D12 inside its Job Object) and started from the new manifest, the same path as Restart.
  The new manifest's stop is used, not the old one's, because an installer may already have removed the old folder, and an `exec` stop asks the running instance through the app's own channel.
  "Started by Traybay" is the rule force-stop already uses: this host holds the process's handle, or on Windows the process is in the app's Job Object, which only a Traybay creates (so a Traybay restarted while the app ran still counts).
- **Running, but not started by Traybay:** never stopped for a manifest change.
  Details shows "Still runs <old version>, from before its update: Traybay did not start it, so it does not stop it. Quit it; Traybay then starts <new version>" (or "then start it here", when the user does not want it running); the line goes once that copy stops.
- **Not running:** "start with Traybay" applies again, exactly as for a newly installed app: the user's own setting for the app wins over `autoStartDefault`, a turned-off app stays off, and a demand rule still decides when it runs.
  An app the user stopped by hand is started again only through this path, that is only when what runs changed; a rewrite with the same content or a new name leaves it stopped.
  An app the user wanted running before the change (for example one waiting to restart after a crash) stays wanted and starts from the new manifest at once.
- **A fresh start for a new install:** the crash count, "not restarted again" and the last failed start of the old install are cleared, so a fixed version is not held back by the broken one's history.
- A stop already in progress finishes as asked: a user's stop stays a stop, and a restart in progress starts from the new manifest.
- **Tests:** `crates/traybay-core/tests/fake_module.rs` reproduces both cases with the fake module (a running app rewritten with a new `installDir` and version runs from the new folder and the old process is gone; a stopped app with `autoStartDefault: true` starts after a new version) and covers the must-nots (a cosmetic change or an identical rewrite restarts nothing, the user's auto-start off stands, a stopped-by-hand app stays stopped for a cosmetic change, an app Traybay found running keeps running with the Details line); `host::tests::what_a_manifest_change_changes_in_what_runs` pins the rule.

## D58. The tooltip shows Traybay's RAM as Task Manager does (2026-12-07)

The tooltip's first line (added in pull request #104, "Traybay: Healthy · 16 MB") showed Traybay's private bytes, which is commit size.
Task Manager's default Memory column is the private working set, about 4 to 5 MB for the idle tray, so the two never matched and a person could not check the figure.

- The first line now reads "Traybay: Healthy · 4 MB RAM": the private working set, labeled RAM.
  On Windows it is `WorkingSetPrivateSize` from the same `SystemProcessInformation` call that already reads every process, the figure Task Manager shows (`ProcInfo::private_working_set_bytes`, `TrayUsage::ram_mb`).
- Where the OS gives no private working set, the whole working set stands in (a little more, never the commit size); before the first measurement the line is the status alone.
- Commit size is not in the tooltip any more; the snapshot's `privateMb`, the hub's rows, the history and the log keep it.
- **Release note:** "The tray tooltip now shows Traybay's memory as RAM in use, the same figure Task Manager shows."

## D59. Slint is credited with the README badge, option (b) of its license (2026-12-08)

Slint's Royalty-free license 2.0 asks, in section 2, for either the `AboutSlint` widget in an About screen (a) or the Slint attribution badge on a public web page, "preferably where the binaries of your Application can be downloaded from" (b).

- Traybay takes (b): the #MadeWithSlint badge sits in the README's "Built with" section, in Slint's light and dark variants, copied unchanged into `docs/media/slint/`, and links to slint.dev.
  The releases are downloaded from this repository, so the README is the page the license means.
- The n8builds.dev build page for Traybay carries the badge too.
- `THIRD-PARTY-NOTICES.md` names Slint, the license and the badge files' source and license (CC-BY-ND-4.0, not modified).
- The window itself shows no Slint widget, so nothing in the app changes.

## D60. traybay-core's host runtime is a default feature, for the web demo (2026-12-13)

The owner decided that the demo on the n8builds.dev build page is Traybay's real Slint window compiled to WebAssembly on sample data, built from this repository at release so it cannot go stale.
A spike (pull request #114) proved it, but had to copy parts of traybay-core, because the crate did not build for `wasm32-unknown-unknown`: `ureq`'s TLS needs a C compiler there, and traybay-platform knew only Windows and Unix.

- **`host` feature, on by default:** `host`, `supervisor`, `discovery`, `status_io`, `lease`, `verify`, `demand`, `resolve`, `migrate` and `logging`, with `traybay-platform`, `ureq`, `notify`, `globset` and `dunce`, build only with it.
  Without it the crate is the data a window reads and sends (`model`, `settings`, `command`, `alerts`, `history`, `pins`, `update`, `folders`, `tooltip`, `pressure`, `placement`, `util`), which builds for wasm32.
  The app and the Tauri app take the default and change nothing; the demo takes `default-features = false`.
- **Moves that made the split possible:** `Command` lives in `command.rs` (`host::Command` re-exports it, so the host side reads as before); `round1` is in `util`, not `supervisor`; `Folders::old`, the folder the migration moves from, exists only with `host`, so `Folders::under` names nothing of the migration.
- **traybay-platform gets a third arm** for targets that are neither Windows nor Unix (`spawn`, `signal`, `folders`): nothing can be started or stopped there, and the calls say so (`Unsupported`, `false`).
  The alternative was to keep the demo off the crate and pass the clock format and High Contrast in through the window's host; that would have changed `view::format` and `view::theme` for the demo's sake, while the third arm is a few lines that leave every caller as it is, and `locale` and `contrast` already have non-Windows answers.
- **CI:** job Lint runs clippy on traybay-core without `host`, and on it and traybay-platform for `wasm32-unknown-unknown`, so neither half stops building unnoticed.

## D61. The web demo is the app's own window on a sample host (2026-12-13)

`native-web-demo/` compiles the app's `native/ui/main.slint` and the app's own Rust for the window (`native/src/view`, `commands.rs`, `report.rs`, `recent.rs`, by `#[path]`, not copied) to WebAssembly, on traybay-core without its host (D60).
It is a demo on sample data for Traybay's build page, never a product: Traybay stays Windows only.

- **What the demo adds** is what runs the window, behind `view::session::Host`: `shell.rs` (sizes the canvas to the view as the Windows shell sizes its window, the clipboard through the browser, the tips below) and `sample.rs` (the app's own fixtures `busy` and `trouble`, a little deterministic drift, the window's commands carried out on them, Start through "Starting" and Stop through "Stopping", a made-up but irregular 24 hours and 7 days, and the summary worked out again with `pins::level`, `pins::headline` and `pins::counts`, which the host uses too).
- **What needs Traybay on Windows says so in the window's own tooltip** (the `Tip` global, now exported by `main.slint`), where the click was: "On Windows, this opens Traybay's log." That covers the logs, folders and settings file, an app's Open links and own actions, Reload settings, Check now, installing an update, Start at sign-in (its switch still turns) and Close.
- **Renderer:** FemtoVG on WebGL, linked only into the demo; the app keeps the software renderer (D41), which cannot draw images on wasm.
  Slint's `accessibility` feature stays on, as in the app; it costs about 0.5 KB gzipped, and does nothing in a browser yet (AccessKit has no web adapter).
- **Less motion:** `Theme.reduce-motion` makes the switch knob and the scroll bar change at once (the app leaves it off); the demo sets it from `prefers-reduced-motion` and then stops its drift.
- **What the page gets** is three functions, `set_scene(id)`, `reset()` and `set_look(light|dark|contrast|system)`, and the canvas's `data-` attributes and two events (`traybay-demo-ready`, `traybay-demo-error`) to read: nothing of Slint's API, which the Royalty-free license forbids exposing (section 3).
  The scenes are data, `native-web-demo/scenes.json` (now `hub`, `panel`, `details`, `history`, `settings`, `about`, `compact`, `warning`, `update` and `trouble`), so they can follow the window's views without changing what the page calls.
  A panic hides the canvas and the page keeps its poster.
- **Lockfile:** the demo's `Cargo.lock` started from `native/Cargo.lock`, and every crate the two share must stay at the app's version; job Web demo fails otherwise, so the browser shows the Slint the app ships.
- **CI:** job Web demo lints and builds the demo, then drives it in headless Chromium (`native-web-demo/test/demo.test.mjs`): every scene by `set_scene` and by real clicks, every control that needs Windows, the looks, less motion, and no console error.

## D62. A release tag packs the web demo as an artifact and publishes it to R2 (2026-12-13)

For a release tag, workflow Web demo release builds the demo (D61) from the tag's source, runs its headless Chromium test, and packs it with `native-web-demo/scripts/package-demo.mjs` as the workflow artifact `traybay-web-demo-<tag>`.
Job Web demo in CI runs the same packer on every pull request, so it is tested before a tag needs it.

- **The pack:** `pkg/` (the wasm after `wasm-opt -Oz` and its JavaScript glue, with wasm-bindgen's `snippets/`), `poster-light.png` and `poster-dark.png` (the CI golden of the hub, which the page shows until the demo runs and when it cannot), `demo.json` (Traybay's version, the commit, Slint's version, every file's size raw, gzip and brotli with its SHA-256, the functions, scenes, looks, `data-` attributes and events), and `notices/` (a Slint attribution note, Slint's badge files unchanged, and Inter's SIL Open Font License 1.1).
- **The pack changes no release:** it changes no installer, updater feed, release file or version, and the pack job uploads only to the run.
- **Where it is published (decided 2026-12-13):** every desktop app's demo pack goes to one Cloudflare R2 bucket, `n8builds-demos`, from the app's own release job, and the website loads it from there.
  Job `publish` in Web demo release needs the pack job, downloads the artifact and runs `native-web-demo/scripts/publish-demo.mjs`, which uploads with the AWS CLI's `s3api put-object` to R2's S3-compatible API at `https://<account id>.r2.cloudflarestorage.com` (region `auto`).
  The AWS CLI is on GitHub's ubuntu runners, so nothing is installed and no dependency is added.
  The job runs in the GitHub environment `demo-publish`, which only a `v*` tag may use, with no required reviewer (D75), and which holds the secrets `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY` (an R2 API token with Object Read & Write on the bucket `n8builds-demos` only) and `CLOUDFLARE_ACCOUNT_ID`.
- **Why S3 and not wrangler:** an R2 token limited to specific buckets is an object-level token, and Cloudflare's R2 troubleshooting page says object-level tokens work only with the S3-compatible API (SigV4) and are refused by the REST API, which `wrangler r2 object put --remote` uses.
  The first version of this job used wrangler and could not have worked with the bucket-only token the owner requires.
  The script sets `AWS_REQUEST_CHECKSUM_CALCULATION` and `AWS_RESPONSE_CHECKSUM_VALIDATION` to `when_required`, because recent AWS CLI versions add a checksum trailer to every upload and Cloudflare's pages do not document R2 support for it.
- **Layout:** `traybay/<version>/<pack files>` (the version without its leading `v`) and `traybay/latest.json`, which is `{ "version", "path", "demo" }` with the pack's `demo.json` inside.
  Versioned files are sent with `Cache-Control: public, max-age=31536000, immutable`, and `latest.json` with `public, max-age=300`.
  Content types are set by extension (`application/wasm`, `text/javascript`, `application/json`, `image/png`, `image/svg+xml`, `text/plain`, `text/markdown`), and an unknown extension fails the job.
- **Immutable versions:** the script stops when `head-object` finds `traybay/<version>/demo.json`, or fails with anything but a 404 (a 403 or a network error never reads as "free"), and stops when the tag's version differs from the pack's `demo.json`.
  It uploads `demo.json` last among the versioned files, so a half-finished upload can be run again, and `latest.json` only after every other upload succeeded.
- **Checked on every pull request:** job Web demo in CI runs the script with `--dry-run` on the real pack, which prints each key, content type and cache header and calls nothing, and runs `npm run test:publish` on the key list.
- **For other apps:** the script takes `--app`, `--version`, `--dir` and `--bucket`, so Pulse copies it and the `publish` job and changes only the app name.

## D63. The window takes the look Traybay shares with Pulse: details open in place, in a window of one height (2026-12-13)

The owner compared three looks for the native window on a live preview and chose the one it shares with Pulse, then asked for two things on top of it: details that open in place, under what was clicked, and a window that does not change height while he moves around in it.
This is the window's one look; there is no setting for it and no code of the looks that were not chosen.

- **The look:** a plain window, soft tiles and cards, pills for states, a muted link with a chevron for the way to more (`Theme`, `SummaryTile`, `CardFrame`, `PillButton`, `ActionButton`, `QuietLink`, `MoreRow`).
  The sizes, gaps and type are the ones the window had; the neutrals, memory's violet and the radii are the family's.
  Under High Contrast every token still maps to the system's colors.
- **One blue (the owner, round 5: "I don't like the super bright green ... and also a light blue"):** one accent is every interactive thing: a switch that is on, Done and Install, links, the chosen segment and choice, the focus ring (`Theme.accent`, the one place it is set).
  It is #2563eb in light and the lighter #3b82f6 of the same hue in dark, where links and the focus ring must read on the dark window: 5.17:1 and 5.23:1 against the window, 4.68:1 and 4.78:1 against a card, with white words on it in light (5.17:1) and dark words in dark (5.23:1; white would be 3.68:1).
  A switch that is on has a white knob on it (5.17:1 and 3.68:1, over the 3:1 a control's parts need); under High Contrast it is Highlight, as before.
  Pulse's green switches went: green is only a level (a running app's dot, "Healthy").
  The charts keep memory in violet; the processor's dashed line and its "CPU, max" words are the muted gray (`Theme.cpu` is `Theme.muted`), so the window has one blue, which means "press here", and one chart color.
  A chosen segment (History's range) is filled with the accent like any chosen toggle, where it was raised in white on its track.
- **The status layer dims the list under High Contrast too:** the scrim is the system's window color at 80%, so the list fades back behind the layer in the system's own colors as it does in light and dark (round 4 left the list at full strength, and the layer's text read as mixed with the rows beside it).
- **Cards in place:** an app's details open as a card under its row, joined to it.
  One card shows at a time, Escape or a second press on what opened it closes it, and the keyboard focus stays on what opened it.
  A card's "More" row unfolds what is needed less often (the app's other actions, its processes, what it opens, its settings, its version), so a card opens short.
  Settings, with About behind its version line, All apps and the Resource history are pages: they are places to go to, not a detail of one thing on the hub.
  In the router an app's card and the status layer are still views (`View::Panel`, `View::Details`), shown on the hub's page (`Router::page`).
- **No tiles (the owner, on the second preview):** the first cut had two tiles over the list, the memory of all apps and of Traybay itself, which opened the Resource history and the Status details as cards.
  With a chart in every row the first was a drop-down of what already showed, and the two looked alike while opening unlike things, so both went and everything they held has one place on the hub or behind it.
  One quiet line under the title bar says how many apps run and their memory, with the chart of all of them; it is text and opens nothing.
  Traybay's own memory and processor use are quiet words under that line ("Traybay 13 MB · 0.1% CPU"), and its figures in full are in About with its window's memory and the pressure it last sent.
  It was first a plain row at the end of the list; the owner did not want Traybay shown as an item of itself, with part of it at the top and part at the bottom, so everything that is Traybay's own is at the top.
  The pill always opens one status layer over the list: each thing that is wrong on a line of its own (and a count on the pill when there are several), the recent warnings with the app's name, and Copy status; "Status" in the tray icon's menu opens the same layer.
  When an app started is in its card, under More.
  The Resource history is a page, from History in the bottom bar and from an app's card: a card at the top of the list had nothing left to hang from, and a page gives the charts the whole window.
- **Leaving a page (the owner: as Pulse does it, then round 5):** every page has "Done" across the foot of the window, as Pulse's Settings has; Escape does the same.
  History, All apps and About have a back arrow at the top left, beside their title, which does what Done does, and no X at the top right: the owner read the X on the Resource history as "close the window" ("I feel like it should be a back button"), and on those pages it was the window's Hide.
  Settings has no back arrow: its gear stays in the title bar, drawn pressed in, and a press on it leaves, as it entered (an earlier complaint was a way out of Settings at the left); it keeps Hide beside the gear, as the hub has it.
  About opened from Settings goes back to Settings, by the arrow, Done or Escape alike.
- **One height:** the window is as tall as the Window height setting says (Short 400, Medium 500, Tall 600 logical pixels), and 85% of that with Compact rows (340, 425, 510), on every page, with any card open and with any number of apps.
  Compact is for a smaller window, so it takes a share of the same setting and not a second setting.
  The height the tiles took went to the list.
  The setting was a limit before ("how tall the window grows before the list scrolls"); the window grew with the list and changed height from page to page.
  A height that follows the hub's rows was tried first and dropped: Slint reads a layout's preferred height only once a frame is drawn, so a window sized before its first frame, or right after a page change, was sized from a stale figure (131 px for a hub with rows, in a test).
  A fixed height needs no measurement, is the same before and after the first frame, and a short list leaves empty room in the window: the price of a window that never jumps.
- **A row already says what is wrong:** the line under the title bar repeats the reason only when no row carries it (`hub::alert_carried`: an app in the main view at the attention or problem level that the reason names, or a manifest problem, which has a row of its own).
  The pill always opens the status layer, with Close, Escape and a click outside.
- **Sparklines:** a Normal row shows the app's memory over the last 15 minutes as a small line beside its memory figure, as the window had before this look; a Compact row has none.
  The first cut of the look left them out for room at 380 px, and the owner asked for them back when he saw it: the line of each app is what he reads first.
  The line sits on the row's first line, between the name and the memory, and what the app is doing runs under it to the CPU figure, so the chart costs the status line nothing.
  A warning or a problem line is never cut: it wraps, and the row grows by the lines it needs.
  A number stays on one line with its unit wherever such a line wraps ("10 s", "1 GB": `format::keep_units` puts a no-break space between them).
  All apps' rows have it too, and Pin and Unpin are buttons of their own beside the row, not behind the chart as they were, so a touch reaches them.
  In Compact, which has one line for each app and no chart, a warning or a problem wraps under itself the same way.
- **View:** Settings has a "View" choice, Normal or Compact, where the Compact switch was; it is the same setting (`compact`), and Normal is the default.
  A Compact row keeps its one action (Start or Stop), and a press on it opens the same card in place with the same actions as a Normal row.
- **A short card:** an app's card opens with its figures, what it is doing, Start or Stop and Restart, anything that is wrong, and one small chart (30 px, no legend), so the open row, its card and two more rows show in the 400 px window without scrolling.
  The chart's legend, the way to 24 hours and 7 days, the app's description and its components are under "More" with the rest; the owner found the first card too tall for the window.
- **Motion:** a card unfolds down from its row and folds back up; the status layer drops from the pill and leaves the way it came; a page slides in from the side it is entered from (Settings, All apps and About from the right, what Back returns to from the left), and the page that leaves just goes.
  Each takes 180 ms with an ease-out curve (`Theme.motion`), and none holds a click: what is under a card that is closing, or behind a layer that is leaving, takes the click at once.
  There is none where the user turned animations off in Windows (`traybay_platform::contrast::reduce_motion`, read on every reveal into `Theme.reduce-motion`), none in the tests and the golden pictures, and none in the web demo under the browser's reduce-motion preference.
  Every timer of it is a single shot that a press starts, so a hidden window runs none.
- **A change of View or Window height glides (the owner, round 5: "should be more clear"):** the window eases to its new height over 240 ms (cubic ease-out, `session::Glide`), a step each frame (`GLIDE_STEP`, 16 ms), its bottom staying on the taskbar; the list inside grows or shrinks with it, and the chosen choice's fill fades from one button to the other (180 ms).
  The native window is moved and sized by `SetWindowPos` at each step, as it is placed anyway; showing or being placed again (a scale change) lands at once, and so does every step under `Theme.reduce-motion`.
  The web demo's canvas does not glide: it lands on the new height at once.
  Slint resets a canvas's drawing whenever its size changes and draws again only on the next frame, so a canvas resized each frame stayed blank for the whole glide (seen in the browser's own frames).
  The steps' timer runs only while the height is on its way and stops when the window hides.
  The rows do not morph between Normal and Compact: the setting is only in Settings, where no app row shows, and the hub is drawn in its new form when Done or Escape slides it back in.
- **Start at sign-in** is in Settings only; the hub's bottom bar keeps History and Log.
  The state it could show in the hub (another program made the sign-in entry, so Traybay leaves it alone) is shown where the setting is: the switch is locked with that reason under its name (`settings::tests`, golden `view-settings/sign-in-foreign`).
- **Words:** an app whose memory is inside WSL says "1.2 GB inside WSL · 3% CPU" in its card, and its row shows its CPU where every other row does (it said "in WSL" there); a button with words ("Stop" in the app's own row and card, a card's "Open folder") has no tooltip that only says them again (`SmallButton.tip`, `ActionButton`).
- **What it costs:** the software renderer and Segoe UI stay (D41), no font or image was added besides one small glyph, and two glyphs left with the sign-in box.
  The memory of the hidden app and of the open window is measured against main on a Windows runner by the manually started workflow `Native memory` (`native/scripts/measure.ps1`), never on a PC someone is using.

## D65. The tools folder stays trusted for ownership (2026-12-13)

The 2026-12-13 audit noted that `host::location_ok` accepts any program under the host's `tools` folder, which nothing creates yet, and asked that the trust be removed or explained.
It stays.

- **It is contract 3.** Section 2 names the folder (`%LOCALAPPDATA%\Traybay\tools\`, "the host's private tools"), section 3.2 gives manifests the `%TRAYBAY_TOOLS%` placeholder, section 3.10's `owns` example uses it, and section 7.2, step 4 counts a program inside it as passing the location check.
  Removing it would refuse processes and manifests that contract 3 allows, which the spec's versioning section makes a new major.
- **It adds no trust.** The folder is inside the user's own data folder, next to `modules`: whoever can put a program there can already write a manifest whose `installDir` points anywhere (audit finding T1), and the location step is the same one a program in `installDir` passes.
- **Where it is written down:** the comment on `Folders::tools`.
  When Traybay installs tools itself (uv for script apps was the plan), this folder is where they go.

## D66. A settings file that cannot be read changes nothing (2026-12-13)

The 2026-12-13 audit (finding S1) found that a `settings.json` Traybay could not read (a typo, a wrong value type, a newer `schemaVersion`, a read error) made it act on the defaults before anyone saw the error.
The default "Start at sign-in" is off, so the sign-in entry was removed, and every app's own "start with Traybay: off" was gone, so its manifest's `autoStartDefault` started it.
The rule now: a broken settings file must change nothing.

- **The last good copy:** `settings.last-good.json`, next to `settings.json`, is the file byte for byte as it last read or was saved.
  The host writes it atomically after each load without an error (only when it differs) and after each save; `settings::load` itself never writes.
- **A file that cannot be read, with a last good copy:** Traybay runs on that copy, the sign-in entry and every app's "start with Traybay" included.
  This is the usual case, since every start of this version leaves a copy.
- **With no last good copy** (the first start of this version, or the copy deleted or unreadable too): the host holds.
  It leaves the sign-in entry as it is and shows the switch as the entry is, and it starts no app on its own; an app is not marked as handled, so a reload that reads applies "start with Traybay" then.
  What the user starts or stops by hand still works.
  The rest runs on the defaults while it holds, including which apps the lease lists as hosted, because those change nothing that outlives the error.
- **A newer `schemaVersion`** is the same case with its own message ("schemaVersion 2 is newer than this Traybay reads (1)").
  A later version writes its own last good copy too, so after going back a version the copy is usually newer as well, and Traybay holds.
- **What the user sees:** a problem row for the settings file, first among the problem rows, with the error and what Traybay does about it, and the tray at "Needs attention" with the same reason; the Settings page keeps its error line and its controls stay off.
  The type is now read straight from the text, so a wrong value names its line as a syntax error does (`"keepDays": -1` reads "invalid value: integer `-1`, expected u32 at line 3 column 29"); before, only a syntax error named its line.
- **Nothing is written over the file** while it cannot be read, as before; "Reload settings" reads it again and, once it reads, applies it without a restart.
- **A hand edit is no longer undone by the next click (finding S2):** before a save, the host compares the file with the text it last read or saved, and when they differ it reads the file again first, so the click's change goes on top of the edit.
  When the edited file does not read, the click changes nothing and the error shows.
  The file is still not watched; a hand edit applies at the next click or "Reload settings".
- **Unknown keys in `startup`, `updates`, `history` and an app's `budget` are kept on save (finding S3)**, as they already were at the top level, in `memory` and in each app.

## D67. What the native app and the releases need leaves the Tauri app's folder (2026-12-13)

The 2026-12-13 audit found that the Tauri app (`app/`), which D46, D47 and D56 say is deleted, is still built and tested on every run.
It cannot simply go: the shipped app and the release workflows still read four things from it.
This is the first of two pull requests; the second deletes `app/`.
(D66 is the settings fix's.)

- **The icons.** `icon.ico` (the exe's, the installer's and the uninstaller's icon) and the 14 tray images (`tray/dark-<size>.png`, `tray/light-<size>.png`, embedded by `native/src/badge.rs`) move to `native/icons/` with `git mv`, byte for byte, so the exe and the tray are unchanged; `tools/icons/make-icons.py` writes them there.
  `128x128.png`, the window's own icon, stays in `app/src-tauri/icons/` until the window lanes that use it have merged, and moves with the second pull request.
- **The updater's public key** is `native/updater-key.pub`: the base64 string of `plugins.updater.pubkey` in `tauri.conf.json`, byte for byte, then one line break (the text check requires a final newline; the reader trims it).
  App release and Release candidate verify every signature against it (`scripts/verify-updater-signature.mjs --pubkey`, which now reads a key file; a dry run passes the throwaway key's `.pub` file the same way).
  A native test and a script test require the file to be exactly `TRAYBAY_KEY`, the key the app builds in, and that line break.
- **The signer** is `@tauri-apps/cli` as a root devDependency at exactly 2.12.4, the version and lockfile integrity `app/ui` had, so the signature format does not change.
  The release workflows install it with `npm ci --ignore-scripts` at the root and sign with `node_modules/.bin/tauri signer sign --app-version`; job Native update signs its test setups with the same CLI.
  Dependabot leaves it alone: a person moves it, after a dry run of both release workflows.
- **Enforced:** `native/scripts/check-release.mjs` refuses, in App release and Release candidate, any other signer, `--pubkey-conf`, anything under `app/`, and a workflow that never verifies against `native/updater-key.pub`; it also requires the exact pin in `package.json`.
- **The release scripts' tests** (`scripts/*.test.mjs`) run in job Lint, which installs the root's dependencies, rather than in job Window, which goes with `app/`.

## D68. An app that exits on purpose says so, and installers can ask Traybay to stop an app (2026-12-13)

On 2026-12-13 the owner updated N8 Hotkeys.
Its installer refuses to copy over a running helper, so he stopped it with `n8hotkeys.exe --stop`, and Traybay logged "n8hotkeys: exited unexpectedly; restarting in 5 s" two seconds before the installer wrote the new files.
Any exit Traybay had not asked for counted as a crash (D14), and the contract had no way for an app to say otherwise; with a slower copy, Traybay would have started the old program again and the installer would have failed with the file in use.

- **The signal is a status field, `exiting: true`, in a last status the app writes before its process ends** (spec 5.5).
  The audit suggested a final state `off`, but a new state is a new value in an enum that every contract 3 host parses strictly: an older Traybay would reject that last status as invalid.
  A new optional field is the change the versioning rules allow inside contract 3 (spec 10): an older host ignores it and treats the exit as a crash, as before, and an app that never writes it is treated as before.
  No contract bump was needed.
- **One file for both status transports.** The app writes that last document to `<id>.status.json`, atomically, even when its status is served over HTTP.
  An HTTP host polls every 1 to 60 s, so a last status served only over HTTP would be seen or missed by chance; a file written before the process ends is always there when the host sees the exit.
  A status with `exiting: true` the host already read over HTTP counts too.
- **No race.** The host reads the file once, when it sees the root process gone and before it decides anything (`Exited::on_purpose` in `supervisor.rs`, called from `observe` before `crashed`).
  The document counts only for the process that ended: its `pid` and `pidStartedAt` (within 1 s; for a process no snapshot saw, a document from after its launch) and an `updatedAt` under 30 s old, so a word left by an earlier run, or by a process that changed its mind long ago, never turns a later crash into a stop.
- **A stop on purpose is the user's Stop**, after the fact: the app is no longer wanted, no restart is planned, the row says "Installed but not running" and the outcome "It stopped itself on purpose".
  It starts again when the user starts it, through `--start-app`, or when a new install changes what runs and "start with Traybay" gets its turn again (D57), which is what an installer that stops, copies and writes a new manifest needs.
- **Exit code 0 without the signal stays a crash.** An exit code says how a process ended, not whether it meant to: a PowerShell script ends with 0 when it falls off its end after an error it caught, Node exits with 0 when its event loop empties by mistake, and an adopted app's exit code is not known at all.
  Treating 0 as a stop would leave such an app stopped without a word, while D14's restarts with their give-up after four exits cost little when the exit was in fact meant.
  The explicit word is the only signal, so its meaning is the same for every app and both transports.
- **`traybay --stop-app <id>` and `traybay --start-app <id>`** let an installer ask the running Traybay to stop an app before replacing its files and to start it afterwards.
  The single-instance channel a second copy uses for `--exit` and `--hide` is a set of named events with no room for an app id or an answer, so these use files in the runtime folder Traybay already owns: the asking copy writes `run\requests\<nonce>.json` atomically, the host takes and deletes it on its next tick (one directory read a second, and none of it on any app's path), carries it out exactly as the window's Stop or Start, and writes `<nonce>.result.json`.
  A stop is answered only once the app's process has ended, so the files are free when the command returns; it is the manifest's stop, then the force stop of D12 after the grace period, and fails with the reason when even that does not end it.
  A stop already in progress ends as a stop, and an app waiting to restart after a crash stays stopped.
  With no fresh lease from a live Traybay, the command writes nothing and says Traybay is not running; a request the host does not take within 10 s is deleted again, and the host drops a request over 30 s old, so a later Traybay never acts on one its asker gave up.
  Exit codes: 0 done (or it already was), 1 did not stop or start (the reason on standard error), 2 no valid app id, 4 Traybay is not running (nothing changed), 5 no such app, 6 no answer.
  Like `--exit`, the commands run from any copy of the exe and write no log of their own; the host logs the request and its answer.
  These request files are Traybay's own, not part of the contract.
- **Tests:** `crates/traybay-core/tests/fake_module.rs` reproduces the fault with the fake module's new `--quit-after-seconds` (a file app and an HTTP app that stop themselves stay stopped past the first restart time; it failed before the fix with "Exited; restarting in 5 s"), shows that an exit with code 0 and no word is still restarted after 5 s and then 30 s, and runs `--stop-app` and `--start-app` end to end; `status_io` unit tests pin which documents count, and `control` unit tests pin the request files.

## D69. A crash names its exit code, and an app's error output is kept (2026-12-13)

The 2026-12-13 audit found that when Traybay gave up on an app after four exits (D14), neither the row nor the log said why the app exited: no exit code, and the app's standard error went nowhere, so its last words (a panic, a missing file) were lost.

- **Every unexpected exit names how it ended**, in the log line and on the app's row once Traybay gives up: "exit code 3".
  On Windows a code with its top bit set is an NTSTATUS, shown in hex with its common name: access violation (0xC0000005), stack overflow (0xC00000FD), heap corruption (0xC0000374), Ctrl+C (0xC000013A), fast fail (0xC0000409) and a few more.
  Exit code 1 on Windows also says it is the code of a process ended by force, since `TerminateProcess`, Task Manager's End task included, uses it; a plain 1 is not proof of either.
  On other systems a signal is named ("killed by signal 9 (SIGKILL, killed)").
  A copy Traybay adopted from its status (it did not start it) has no handle to read a code from, and says so.
- **When Traybay gives up, the row and the log point where to look**: "Not restarted again: it exited 4 times in 10 minutes. It last exited with exit code 3. Its error output: <path>. Its own log: <open.logs>."
  The row's summary is unchanged ("Stopped: it exited 4 times in 10 minutes"); the detail line carries the rest.
- **An app's standard error goes to `logs\apps\<id>.log`, as a file, not a pipe.**
  Traybay opens the file for appending and hands it to the process as its standard error, so the app writes to disk itself: it never blocks on Traybay, and Traybay has no pipe to drain and no reader thread, for a quiet app or a chatty one.
  The cost to Traybay is one open handle while it starts the app and one file-size read per running app and tick.
  Traybay adds a line when it starts the app and one when it exits unexpectedly, with its code, so a run's output reads in order.
- **Capped and pruned.** Past 1 MB the file keeps its last 64 KB from the first whole line, checked each tick; the app keeps writing to the end of the same file.
  On Windows the handle is shared for reading, writing and deleting by default, so the trim works while the app holds it.
  The file of an app that has not written for 7 days (`LOG_KEEP_DAYS`, as for Traybay's own log) is removed when Traybay starts.
- **Standard output is not kept.** It is where a console program chats (progress, requests), and keeping it would mix noise into the file that is meant for why an app failed, and cost disk writes for apps that print a lot; an app that wants a log keeps its own and names it in `open.logs`.
  Standard input stays empty, as before.
- **Contract:** no change; the spec's new informative section 5.6 tells app authors where their standard error goes and that naming `open.logs` helps.
- **Tests:** `a_crash_loop_is_restarted_then_given_up_and_says_why` in `crates/traybay-core/tests/fake_module.rs` runs the fake module's new `--crash-after-seconds` with `--exit-code 3` through four exits with short delays (`Options::restart_delays`, D14's 5 s, 30 s and 2 min outside tests), and checks the planned delays, the restarts, the give-up row and log line with the code and both paths, the four runs' last words in the kept file, no fifth start, and Start running it again; before this change it failed with no exit code in the row.
  Unit tests in `app_log` and `supervisor` pin the trim, the pruning and the wording of exit codes.
- **Memory was not measured.** `native/scripts/measure.ps1` runs only on a Windows desktop and there is no memory job in CI; the change adds no thread and no buffer, only a file handle per started app.

## D70. R3: the move from the old name is removed, and the old feeds stay frozen at R2 (2026-12-13)

R2 (0.9.0) has run on the owner's PC without a fault (owner step 8), and the owner asked for nothing of the old name to remain, so the next release is R3 (docs/NATIVE-SWITCH.md, "When the migration code goes").

- **Removed:** `crates/traybay-core/src/migrate/` (the move of the data folder, the install folder, the sign-in value, the old single-instance names and the old WebView folders) and everything only it used.
  That is `Options::start_first`, `Options::notices` and the host's hand-over journal; `Folders::old` and `TRAYBAY_OLD_HOME`; `ProblemKind::Migration`; `traybay_platform::single::tauri_copy_exit` and `mutex_exists`; `autostart::remove_other`; and the `recycle` module with the `Win32_UI_Shell` feature it alone needed.
  In the native app: the first-start call, the leftovers' clean-up, the `TRAYBAY_TEST_MIGRATION_CRASH` test hook (and the release checks that looked for it), and the test that compared the old instance names.
- **The installer** loses its migration section: it no longer looks for, closes or removes an N8 Tray install, and an update keeps the shortcuts as they are.
  `verify-installer.ps1` now compares a fresh install with R2's own (v0.9.0's installer, checked against its checksums) instead of with 0.6.0's under the old name, and runs this build's `/P /UPDATE` over R2's install.
- **A leftover `migration.json`, or an old data folder, is left alone.**
  Nothing reads them any more and nothing deletes them: Traybay never removes a file of the user's that it does not own today.
- **The old feeds stay frozen at R2.**
  Installs from before the rename read `latest.json` on the latest release, so App release still publishes one, but as a byte copy of v0.9.0's own `latest.json`, downloaded from that release and checked to name 0.9.0's installer on v0.9.0; it is never written from the new feed again.
  Such an install takes R2, which still carries the move, and R2 then takes the current release from `traybay-windows.json`.
  `beta.json` stays as D49 left it, untouched.
  `native/scripts/check-release.mjs` enforces both (`checkFrozenFeeds`, with self-tests), and v0.9.0 must never be deleted from GitHub.
- **0.7.x needs no stepping stone:** 0.7.x (R0) and 0.7.0-rc.1 read `traybay-windows.json` and `traybay-beta-windows.json` first, so a copy still on one of those would update straight to R3 and skip the move (a fresh Traybay with default settings, and the old install left in place; nothing deleted).
  The owner confirmed on 2026-12-13 that no PC but his ever ran the app under its old name, and his is on 0.9.0, so no copy takes that path.
- **The name check** (`scripts/check-text.mjs`) now allows the old name only in history and in the Tauri app and the places that name its crate, until lane 5 deletes it; its section rule, used only by the installer's migration section, is gone.
- **The Bridge job's 0.6.0 run**, which the R3 lane names as its proof, was removed by D54; R2's path from 0.6.0 was proven when R2 shipped and does not change here.

## D71. The Tauri app is deleted; its CLI stays as the release signer (2026-12-13)

The owner, on 2026-12-13: Traybay (and Pulse) will only ever be Windows native apps, so the Tauri app goes; it stays in the git history, and neither Tauri nor the old name is supported.
The switch (D47) made the native app what users get, and the Tauri app had been kept only as a rollback build since (D46).

- **Deleted:** `app/` (the Tauri crate, its window `app/ui`, their tests and `app/ui/package-lock.json`); the crate from the root workspace and its 428 packages from `Cargo.lock` (no other version changed); ts-rs, its derives in `traybay-core`'s model, `.cargo/config.toml` (only `TS_RS_EXPORT_DIR`) and a stray copy of the bindings at the repository root; `check:no-app`; the Tauri crate's version pattern in `.release.json`.
  `release:check` is now `release-kit check`, `npm run lint`, `npm test` and `npm run build`, all of which a bare runner can run now that nothing needs WebKit (D28).
- **CI:** the Window job (the old window's Vitest), the window build in Lint, Lint (Windows) and Test, the WebKit and GTK packages the root jobs installed for the Tauri crate, the e2e-feature clippy of the Tauri crate and the TypeScript bindings check are gone.
- **Moved:** the window's header image, `app/src-tauri/icons/128x128.png`, to `native/icons/128x128.png` (byte for byte), which `native/build.rs`, `view::icons`, the title bar, the gallery and `tools/icons/make-icons.py` now name.
  `make-icons.py` writes only `native/icons/`.
- **The sample snapshots** in `native/fixtures/*.json` were generated from `app/ui/preview/fixtures.ts`; they are now the source, kept by hand.
- **What stays, on purpose:** the Tauri CLI (`@tauri-apps/cli`, pinned to 2.12.4 in the root `package.json`, D67) signs every installer in App release and Release candidate, and the updater key keeps its format (`native/updater-key.pub`, minisign in Tauri's base64 form).
  Every installed Traybay, and every 0.6.x install on its way to R2, verifies an update against that key and that signature form, so removing the signer or changing the key would stop installed copies from updating.
  The feed's shape (`latest.json`, `traybay-windows.json`) is likewise the one Tauri's updater reads.
  `native/scripts/check-release.mjs` still refuses `tauri build`, a Tauri or WebView crate in the native tree, and any other signer.
- **Also kept:** `tray-icon` and `muda` in the native app (they come from the Tauri project's repositories but are plain crates, not Tauri), and the attribution in `native/installer/traybay.nsi` for the macros it took from Tauri's NSIS template (Apache-2.0 or MIT).

## D72. Updates install by themselves, only when Traybay starts (2026-12-13)

The owner asked for updates that install without a click, with a way to keep today's behavior or turn updates off.
He plays full-screen games, so nothing Traybay does may take the focus while it runs.

- **One setting, Updates, with three choices.**
  Install automatically (the default) downloads and checks an update in the background after a check finds it, keeps it ready in `<home>/update/`, and installs it the next time Traybay starts (at sign-in or by hand).
  Ask me is the behavior before D72: the window and the tray menu show the update, and nothing installs without a click.
  Off makes no check at all.
- **An update installs only at start, never while Traybay runs.**
  At start, before safe mode, the host or the window, the kept setup is checked again against the key built in and started with `/S /UPDATE /R /ARGS <the launch's arguments>`: no window at all, and `/R` starts Traybay again as it was started.
  The setup closes the old Traybay as a click's install does; the apps it hosted keep running.
  A setup kept ready runs only from Traybay's own folder, only under its own name, only while held open so no other program can change it, and only after it passes the signature check again; a setup that fails is removed and never run.
- **A version that did not install is never tried again by itself.**
  The start records the version it handed to the setup; when the next start is still the old version, that version is recorded as failed.
  The window says so with Try again, later checks do not keep it ready again, and only a click installs it; a newer version is kept ready as usual.
- **Install now works in every choice** whenever an update is known, kept ready or not.
- **Update notifications** is its own switch, on by default, apart from the notifications about problems: it says "Traybay {v} is ready. It installs the next time Traybay starts." once per version, and "Traybay updated to {v}." once on the first start of a new version.
- **Nothing runs while idle.**
  The download runs on a worker thread that ends when the update is kept ready; the schedule stays the host's (a minute after start, then daily), and Check now stays.
- **What does not change.**
  Safe mode (D44) installs a newer version after two failed starts in every choice, Off included.
  Beta versions works with all three choices; changing the channel or leaving Install automatically drops what was kept ready.
  A settings file that cannot be read installs nothing at start and keeps the update ready (D66).
- **The old switch carries over.**
  `updates.check: false` reads as Off and `true` as Install automatically; the file keeps `check` beside the new `mode` so an older Traybay reads the choice too, and unknown keys are kept (D66).
- The logic lives in Traybay (`native/src/auto_update.rs`), not in `n8-update`: it uses only that crate's public download, verify and quoting functions, so the pinned native-kit tag does not change.

## D73. The settings file is watched; schema 2 drops the dead keys and old apps' entries (2026-12-16)

From the settings-file items of the audit of 2026-12-13 (section 1; the broken-file case was D66).

- **A hand edit applies by itself.**
  The host watches `settings.json` through its folder, as it watches `modules`, and reads the file again about 300 ms after a change when it differs from what was last read or saved (a save of its own does not count).
  A typo is told with its line while the last good copy runs, and the fix applies without a click.
  Without a watcher the file is looked at every minute, as the modules folder is.
  A save still reads the file again first when it changed, so a click never undoes an edit.
- **"Reload settings" stays.**
  It is now only a second way to the same read, but it is the one that works when the folder cannot be watched, and removing it changes the Settings window's pictures (the Files row of the Settings goldens) for no gain in simplicity.
- **Unknown keys are kept in `startup`, `updates`, `history` and each app's `budget`**, as at the top level, in `memory` and in each app (done with D66; D73 only adds the test over every section).
- **Schema 2.**
  A version 1 file (or one with no `schemaVersion`) is migrated when it is read, once: `memory.notify` (0.6), the top-level `wslMemory` section and `apps.wslmemory` (the WSL Memory built-in, D34) are dropped, since D54 records that nobody but the owner ran 0.6.
  A load writes nothing; the host writes the migrated file once, at start.
  A version 2 file is never migrated again, so a key the user adds by hand afterwards stays like any unknown key.
  The cost: an older Traybay reads a version 2 file as newer than it knows and holds, as D66 says, so going back a version needs the settings file deleted or `schemaVersion` set to 1 by hand.
- **Settings of an app with no manifest are forgotten after 30 days.**
  The first time the host finds an app's entry without a manifest it writes `missingSince` into the entry; a manifest that comes back clears it; an entry gone for 30 days is removed, with a line in the log.
  A manifest that cannot be read still counts as the app's, so a broken file never costs the app its settings.
  Nothing is written unless one of these changes.

## D74. The log is quieter, capped and in local time (2026-12-16)

The 2026-12-13 audit (section 2, items G1, G3, G4, G5) found that three quarters of the log were the memory pressure level and its push to an app, that nothing capped a day's file or checked an app's text for line breaks, that the file used UTC while "Recent warnings" used local HH:MM, and that "Recent warnings" started empty after every start.
G2 (the crash loop) shipped with D69.

- **Pressure.**
  Each change of level and each successful push to an app is logged at DEBUG, which the file does not keep.
  `pressure::HourlySummary` gives one INFO line an hour: the minutes at each level and the lowest free memory (`Memory pressure for apps in the last hour: Ok 52 min, Attention 6 min, Problem 2 min; lowest 0.7 GB free`).
  A gap between readings of more than 2 minutes (the PC slept) counts for no level.
  A push an app refuses is still logged as a warning, once per 5 minutes.
- **A day's file is capped at 5 MiB.**
  The write that would pass the cap is dropped and replaced by one line, `log full for today (5 MB); nothing more is written until tomorrow`; the next UTC day starts a new file, and a start later the same day finds the file full and says nothing more.
  A healthy day is about 20 KB, so the cap only matters to a flapping app.
- **One write is one line.**
  `DayLog` turns line breaks and other control characters inside a write into spaces, so a status summary or an action result from an app cannot start a line that looks like Traybay's own; "Recent warnings" does the same to its messages so the two agree.
- **Local time with the date and offset.**
  A line reads `2026-12-16T09:12:01.204-08:00  WARN ...`; the file's name still holds the UTC day (D50), so a late evening in the Pacific zone is in the next day's file.
  Older files, written in UTC with a `Z`, are read the same way.
  "Recent warnings" shows `Dec 16 09:12` (the time column is 76 px instead of 40).
- **"Recent warnings" starts from today's file.**
  Before the first line of a start is written, the WARN and ERROR lines of today's file (UTC day) are read back into the list, repeats folded into a count; only the last 20 are kept.
- **Left as it was: `Folders::tools`.**
  The audit asked about the trust `location_ok` gives it again; D65 decided it stays and why, and the comment on `Folders::tools` says so.

## D75. The web demo always matches the version people can install (2026-12-22)

The owner's policy, the same for Pulse.
Until now a pushed tag started Web demo release (D62), so the demo went live before the owner approved the installer, and would have stayed live if he had rejected it.

- **One approval, installer first.**
  App release starts Web demo release on the tag as its last job, once the installer and `traybay-windows.json` are on the release.
  A rejected or failed release leaves the live demo as it was.
- **The demo checks for itself.**
  Web demo release stops unless the tag's release is public and has `traybay-windows.json`, so running it by hand cannot get ahead of the installer either.
- **Not at every merge.**
  Pull requests build and test the demo and publish nothing, so the page never shows a feature nobody can download.
- **New features show in the demo.**
  A pull request that adds a feature people see also shows it in the demo, or says why it cannot (it needs real Windows data, say).
  CI fails when the demo breaks, not when a feature is missing from it, so this is for the author and the reviewer.
- **A fix to the demo alone ships in a patch release,** so the two versions never differ.

## D76. A release is a draft until the owner approves it (2026-12-22)

The Release workflow used to publish the GitHub Release with its notes alone, as the latest, before App release asked for the approval.
Until the click, visitors found a release without an installer, the website's download link had no file, and installed copies found no feed.
The owner asked for Pulse's order: nothing public before the approval, then everything at once.

- **The draft.**
  Job `draft` in `release.yml` makes a draft release for the tag before release-kit's own job runs.
  The kit's publish step finishes a release it finds instead of making one, so it adds the notes and `releases.json` and leaves the draft a draft; release-kit itself is unchanged.
  A release-kit update that rewrites `release.yml` would drop the job, so `native/scripts/check-release.mjs`, which CI runs, fails without it.
- **Public last.**
  `scripts/publish-release.mjs` uploads the installer, its signature, the checksums and the feeds, checks their SHA-256 on GitHub, and only then makes the release public and the latest.
  It refuses a draft that is not newer than the latest release, and never replaces a public release's files.
- **The cost.**
  GitHub shows drafts only to a token that may write, so App release's first job has `contents: write` to read the draft; it writes nothing.
- **A baseline tag** (release-kit's `--baseline`) would get a draft too, which the owner would delete; Traybay had its baseline long ago.

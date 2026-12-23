# Changelog

## 0.12.2 - 2026-12-22

_Maintenance release: no user-facing changes._

## 0.12.1 - 2026-12-21

_Maintenance release: no user-facing changes._

## 0.12.0 - 2026-12-20

### New

- Hand edits to the settings file apply at once; old keys are cleaned up ([#135](https://github.com/n8watkins/traybay/pull/135))
- A quieter, capped log in local time, and Recent warnings that survive a restart ([#136](https://github.com/n8watkins/traybay/pull/136))

## 0.11.0 - 2026-12-16

### New

- Updates install by themselves at the next start; or choose Ask me or Off ([#132](https://github.com/n8watkins/traybay/pull/132))

## 0.10.1 - 2026-12-13

### Fixed

- Draw at the screen's pixel ratio on phones and scaled displays ([#133](https://github.com/n8watkins/traybay/pull/133))

## 0.10.0 - 2026-12-13

### New

- Apps that stop themselves on purpose stay stopped, and installers can stop or start an app ([#127](https://github.com/n8watkins/traybay/pull/127))
- A new look in the Pulse family: rows with charts, details in place, one status layer ([#121](https://github.com/n8watkins/traybay/pull/121))

### Fixed

- Measure.ps1 writes its report.json again ([#120](https://github.com/n8watkins/traybay/pull/120))
- A broken settings file no longer turns off start at sign-in or starts apps ([#126](https://github.com/n8watkins/traybay/pull/126))
- A crash loop names the exit code and keeps the app's error output in logs\apps ([#128](https://github.com/n8watkins/traybay/pull/128))

## 0.9.0 - 2026-12-08

### New

- Hovering over the tray icon now shows how much memory Traybay itself is using, next to its status.
- Traybay removes its leftover data folder from before the rename (to the Recycle Bin) and no longer supports apps made for the old contract.

### Fixed

- Restart an updated app and start a stopped one when its manifest changes ([#109](https://github.com/n8watkins/traybay/pull/109))
- The tray tooltip now shows Traybay's memory as RAM in use, the same figure Task Manager shows.

## 0.8.0 - 2026-12-07

### New

- Apps can now be built against contract 3, the contract under its Traybay names.
- N8 Tray is now Traybay. The update moves your settings, history and apps over, and your apps keep running.
- Traybay has its own icon, in the tray and everywhere else the app shows one.
- Apps with .ico icons show them, and an app without an icon gets a tile with its initials instead of a blank square.

### Fixed

- The log of the day you update to Traybay is kept for the week, like any other day.

## 0.7.0 - 2026-12-04

### New

- N8 Tray no longer shows or warns about your PC's free memory ([#44](https://github.com/n8watkins/n8tray/pull/44))
- Memory warnings are now off by default; turn one on per app in its panel.
- Windows: N8 Tray moves to the native shell, lighter and faster, and updates itself from 0.6.x.

## 0.6.0 - 2026-11-25

### New

- Simpler summary, without the Windows memory bar ([#38](https://github.com/n8watkins/n8tray/pull/38))

### Fixed

- Escape works right after opening a panel ([#40](https://github.com/n8watkins/n8tray/pull/40))

## 0.5.0 - 2026-11-25

### New

- New n8builds icons, with a tray icon that matches a light or dark taskbar ([#36](https://github.com/n8watkins/n8tray/pull/36))

## 0.4.1 - 2026-11-25

### Fixed

- Windows shows n8builds.dev as the publisher ([#34](https://github.com/n8watkins/n8tray/pull/34))

## 0.4.0 - 2026-11-24

PowerShell and Node apps start again on Windows, safer handling of apps the tray did not start, and low-memory alerts are off unless you turn them on.

### New

- Low-memory notifications are off unless you turn them on ([#30](https://github.com/n8watkins/n8tray/pull/30))

### Fixed

- An app N8 Tray did not start is never force-stopped ([#27](https://github.com/n8watkins/n8tray/pull/27))
- PowerShell and node apps start on Windows again ([#25](https://github.com/n8watkins/n8tray/pull/25))
- The memory line shows small amounts in MB, and a few quiet host fixes ([#29](https://github.com/n8watkins/n8tray/pull/29))
- An app found running is adopted only when the process is really the app's ([#26](https://github.com/n8watkins/n8tray/pull/26))
- The tray says so when its app monitor fails, and starts it again ([#28](https://github.com/n8watkins/n8tray/pull/28))
- On Windows, apps stay stoppable after the app monitor restarts ([#31](https://github.com/n8watkins/n8tray/pull/31))

## 0.3.0 - 2026-11-10

### New

- The hub lists running apps first and says once that the PowerShell tray manages them ([#16](https://github.com/n8watkins/n8tray/pull/16))

### Faster

- The closed window hands its memory back after 10 s instead of 60 s ([#17](https://github.com/n8watkins/n8tray/pull/17))

## 0.2.1 - 2026-11-10

First published release: ships everything listed under 0.2.0 (host core, tray, resource tracking, app icons, the hub and signed one-click updates), whose release failed its checks.

## 0.2.0 - 2026-11-10

### New

- Add the host core that discovers, supervises and verifies apps ([#5](https://github.com/n8watkins/n8tray/pull/5))
- Add the tray app with its icon, menu, window and sign-in start ([#6](https://github.com/n8watkins/n8tray/pull/6))
- Measure every app's memory, CPU and GPU, keep its history and alert on its budget ([#8](https://github.com/n8watkins/n8tray/pull/8))
- Apps can ship an SVG icon, with icons for the five example apps ([#9](https://github.com/n8watkins/n8tray/pull/9))
- The hub shows every app with its own icon, one action per row, panels and status details ([#10](https://github.com/n8watkins/n8tray/pull/10))
- Install N8 Tray updates in place with one click, signed and verified ([#11](https://github.com/n8watkins/n8tray/pull/11))

## 0.1.0 - 2026-11-09

### New

- N8 Tray's app contract is published: the manifest an app installs, the status and resource figures it reports, the shared status vocabulary, the security rules and the host lease, with JSON Schemas and example manifests.
- App authors can check their manifests and status documents, probe a running app's security, status and resources, and test their tray icon handling against a test tray, with the new n8tray-contract tool.


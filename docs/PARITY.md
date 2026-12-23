# Window features by shell

**History:** this is a comparison of two windows, of which only the native one is left; for how things are today see [README.md](../README.md), [DEVELOPMENT.md](DEVELOPMENT.md) and [DECISIONS.md](DECISIONS.md).

> **Frozen since 2026-12-01 (D46).**
> Traybay is Windows-only, so there is no second shell to compare and this page is no longer kept in step.
> It is kept as a record of the Tauri window and goes away with the Tauri app.

This page lists every feature of the window and which shell has it.
N8 Tray is renamed Traybay in the plan; the window still says N8 Tray until the rename ships.
The list was written by reading the code on `main`, not from the release notes.
Keep it in step when a window feature changes.

## The two shells

- **Windows (native):** `native/ui` (Slint) with `native/src/view`, with no web view.
  It ships with the switch to the native build (plan stage 4); until then the released Windows app is the Tauri one.
- **macOS and Linux (Tauri):** `app/ui` (Preact) with `app/src-tauri`, the same app in a web view (WKWebView on macOS, WebKitGTK on Linux).
  Its first release was cut (D46) and no macOS or Linux version is planned (D53).

Both shells run the same host (`n8tray-core`) and read the same snapshot, so a feature the host provides works in both.
This table covers the window only.

Every row marked Yes for Windows (native) ships with the switch; none of the native window is released yet.

"Since" gives the release that CHANGELOG.md names for the Tauri window.
Where CHANGELOG names no release, the cell says "not dated".

## Hub: the main window

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| Status button with its headline; opens Details | Yes | Yes | 0.2.0 |
| Status pill in the title bar | Yes | Yes | 0.2.0 |
| Settings gear and Hide button | Yes | Yes | 0.2.0 |
| One row per app: name, state line, memory, 15-minute sparkline | Yes | Yes | 0.2.0 |
| One Start or Stop per row; a second click confirms | Yes | Yes | 0.2.0 |
| Manifests that could not be read, listed in the hub | Yes | Yes | 0.2.0 |
| Update banner with its download action | Yes | Yes | 0.2.0 |
| Notice while the PowerShell N8 Tray runs, with "Learn more" | Yes | Yes | 0.3.0 |
| Running apps listed first | Yes | Yes | 0.3.0 |
| N8 Tray's own row: its memory and its window's memory | Yes | Yes | 0.2.0 |
| Footer: Start at sign-in, History, Log | Yes | Yes | 0.2.0 |
| Pinned apps only in the main view, with an "N more" line | Yes | Yes | D32; Tauri: lane `tauri-catch-up` |
| Window opens at the tray icon | Yes | Yes | Linux never reports the icon's place: the window opens at the top right of the work area (the bottom right with a bottom panel), and a Wayland session starts on XWayland so the window can be placed |
| Compact rows: one line per app | Yes | Yes | D35; Tauri: lane `tauri-catch-up` |
| Height limit: the window stops growing, the list scrolls | Yes | Yes | D35; Tauri: lane `tauri-catch-up` |

## Panel: one app

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| Title bar: Back, icon, name, state, Start or Stop, Restart, Hide | Yes | Yes | 0.2.0 |
| State: state line, detail, memory and CPU, GPU, description, attention notes | Yes | Yes | 0.2.0 |
| Components, each with its own actions | Yes | Yes | 0.2.0 |
| Last 15 minutes chart, with a link to 24 hours and 7 days | Yes | Yes | 0.2.0 |
| Processes table with a verdict on each | Yes | Yes | 0.2.0 |
| Open items: settings, log, folder, readme, and the manifest's menu items | Yes | Yes | 0.2.0 |
| In N8 Tray: Start with N8 Tray, Show in N8 Tray, Turned on | Yes | Yes | 0.2.0 |
| Memory warning switch with presets (D38) | Yes | Yes | D38; Tauri: lane `tauri-catch-up` |
| Pinned switch | Yes | Yes | D42, D43: both windows have it (the owner, 2026-11-30) |
| Version line | Yes | Yes | not dated |

## Status details

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| Overall: status, apps running, pressure sent, N8's memory, this window's memory | Yes | Yes | 0.2.0 |
| Copy status, with a confirmation | Yes | Yes | not dated |
| Apps table: state, memory, CPU, since | Yes | Yes | 0.2.0 |
| Problems: manifests that could not be read | Yes | Yes | 0.2.0 |
| Recent warnings | Yes | Yes | not dated |
| Open tray log and Open tray folder | Yes | Yes | 0.2.0 |

## Resource history

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| 24 hours and 7 days ranges, one section per app and one for N8 Tray | Yes | Yes | 0.2.0 |
| Opened for one app from its panel | Yes | Yes | 0.2.0 |

## Settings

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| Start at sign-in | Yes | Yes | 0.2.0 |
| Notifications, for problems only, once each | Yes | Yes | not dated; Windows shows toasts, Tauri uses the system's notification plugin |
| Check for updates, Beta versions, Check now | Yes | Yes | 0.2.0 for updates; beta not dated |
| Shown in N8 Tray: one switch per app | Yes | Yes | 0.2.0 |
| Files: Settings file, Reload settings, Tray folder, Tray log | Yes | Yes | not dated |
| Banner when the settings file cannot be read | Yes | Yes | not dated |
| Compact rows (D35) | Yes | Yes | D35; Tauri: lane `tauri-catch-up` |
| Window height: Short (400 px), Medium (500 px), Tall (600 px) (D35) | Yes | Yes | D35; Tauri: lane `tauri-catch-up` |
| The version line opens About | Yes | Yes | Tauri: lane `tauri-catch-up` |

## About

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| About N8 Tray: the version, and the release page while an update is named | Yes | Yes | Tauri: lane `tauri-catch-up`; Back returns to Settings |

## All apps

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| Two groups: "In the main view" and "Not in the main view" | Yes | Yes | D32; reached from the "N more" line; Tauri: lane `tauri-catch-up` |
| Pin or Unpin per app, and Start or Stop per row | Yes | Yes | D32; the sparkline stays and Pin or Unpin replaces it on hover or focus (always drawn in Compact rows) |

## Every view

| Feature | Windows (native) | macOS and Linux (Tauri) | Since / note |
|---|---|---|---|
| Escape goes back; in the hub it hides the window | Yes | Yes | 0.6.0 fixed Escape right after opening a panel |
| Keyboard: Tab order and arrow keys in lists | Yes | Yes | not dated |
| Screen reader names and roles for every control | Yes | Yes | Native: a UI Automation test on Windows; Tauri: an accessibility scan |
| Light, dark and High Contrast | Yes | Yes | Tauri: `npm run screens` in `app/ui` |

## What the Tauri window lacks

Nothing of the native window's features: every row above is Yes for both shells.

## Outside the window

- **Tray menu:** the Tauri menu starts with "Open N8 Tray" (Linux indicators deliver no clicks, only the menu); the native menu does not have the line.
- **macOS:** the app runs as an accessory (no Dock icon, no app menu) and the tray icon is a template image, drawn in the menu bar's color.

The table above covers the window only.

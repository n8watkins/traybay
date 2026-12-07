# Icons

Traybay's icons are made from the owner's Traybay icon; nothing is redrawn (D30 and D50 in `docs/DECISIONS.md`).
The one source, `traybay-icon.png` (1254 x 1254, a blue tray shape holding a pale square on near-black), is only cut out, resized and, for a light taskbar, has one flat color swapped:

| Output | Treatment |
| --- | --- |
| The app icon: `icon.ico`, `icon.png`, `32x32.png`, `128x128.png`, `128x128@2x.png`, and the hub's `app/ui/src/assets/n8tray.png` | the mark on the source's own near-black, filling 70 percent of the tile's width, corners rounded and transparent |
| `tray/dark-<size>.png`, the tray on a dark taskbar | the mark alone, the near-black keyed out to transparent, cropped to its width |
| `tray/light-<size>.png`, the tray on a light taskbar | the same, with only the pale square recolored to dark navy so it does not vanish; the blue shape is kept |

To make them again, from the repository root, with Pillow installed:

```sh
python3 tools/icons/make-icons.py
```

It writes `app/src-tauri/icons/` and the hub's icon:

- `icon.ico`: entries at 16, 20, 24, 32, 40, 48, 64, 128 and 256 px, each made at its own size;
- `32x32.png`, `128x128.png`, `128x128@2x.png` and `icon.png` (512 px), the files `tauri.conf.json` lists;
- `tray/dark-<size>.png` and `tray/light-<size>.png` at 16, 20, 24, 32, 40, 48 and 64 px, each made at its own size, which the native shell picks from by the notification area's icon size (`native/src/badge.rs`), and over which the app draws the level dot when something needs a look;
- `tray.png` and `tray-light.png` (64 px), the same art for the Tauri app (`app/src-tauri/src/badge.rs`);
- `app/ui/src/assets/n8tray.png` (64 px), Traybay's own icon in the hub.

The native shell also takes the exe's icon from `icon.ico` (`native/build.rs`), the installer's and uninstaller's icon from the same file (`native/installer/build-installer.ps1`), the window's header image from `128x128.png`, and the toast's icon from the exe through the Start menu shortcut.

Python and Pillow are needed only to make these files; the app reads the PNG and ICO files and has no Python at run time.

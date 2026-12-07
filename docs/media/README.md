# Traybay media

Screenshots of the native Windows window for the README, the website and posts.
Everything here was recorded from a test copy of the app in a home of its own, hosting three stand-in apps (the conformance kit's fake module under the contract's example names), never from a real desktop and never from the installed app.
The product name in the window still reads "Traybay" because the rename to Traybay has not landed in the app yet.

| File | What it shows |
| --- | --- |
| `traybay-hub-dark.png` | The hub in the dark theme, cropped to the window (380 by 310 pixels, 100% scale). |
| `traybay-hub-light.png` | The same window in the light theme. |

There are no 2x stills: the window follows the monitor's scale and the app has no hook to force one, so a 200% display is needed.

## How they were made

`native/scripts/shots.ps1` starts the release exe in an isolated home (`TRAYBAY_HOME`) with `TRAYBAY_THEME` set per case and `TRAYBAY_NO_ACTIVATE=1`, waits until the three stand-in apps report ready, and captures the window with `PrintWindow` by its window handle.
It sends no keys, makes no clicks, never takes the focus and never captures the screen.
The stand-in apps' summary lines come from the fake module's `--summary` flag.

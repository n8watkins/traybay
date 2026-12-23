# Traybay media

Pictures of the Windows window for the README, the website and posts.

| File | What it shows |
| --- | --- |
| `traybay-hub-dark.png` | The hub in the dark theme (380 by 400 pixels, 100% scale). |
| `traybay-hub-light.png` | The same window in the light theme. |

The apps in them are sample data, never a real desktop.

## How they are made

Both are copies of the window's golden images, `native/tests/goldens/view-hub/healthy-dark.png` and `healthy-light.png`, which the tests render from `native/fixtures/healthy.json`.
They are drawn with the tests' bundled font (Inter), so the lettering differs a little from the window on a real PC.
After a change to the hub, update the goldens (see [docs/DEVELOPMENT.md](../DEVELOPMENT.md)) and copy the two files here again.

For a picture of the real window, `native/scripts/shots.ps1` captures a release exe in a home of its own with stand-in apps, without taking the focus or capturing the screen.
The `slint/` folder holds Slint's own badge files, unchanged (see [THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md)).

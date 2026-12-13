"""Makes Traybay's icons from the owner's Traybay artwork.

Run from the repository root:

    python3 tools/icons/make-icons.py

Needs Pillow (only to make these files; the app has no Python at run time).
Nothing is redrawn (D30, D51); traybay-icon.png, the owner's icon, is only cut
out, resized and, for the light taskbar, has one flat color swapped:

- The app icon (icon.ico, icon.png, 32x32.png, 128x128.png, 128x128@2x.png and
  the hub's own icon, app/ui/src/assets/n8tray.png) is the mark on the
  source's own near-black, cropped so the mark fills the tile, with rounded
  corners made transparent.
- The tray images are the mark alone, the near-black keyed out to transparent
  (the art is two flat colors over near-black, so alpha follows the pixel's
  brightness and the color is the flat color of its part), cropped tight to
  the mark's width. native/icons/tray/dark-<size>.png is for a dark taskbar,
  native/icons/tray/light-<size>.png for a light one, where the pale square is made dark
  navy and the blue tray shape is kept. Each size is made at its own size from
  the full-resolution art, with the mark's straight edges moved to whole
  pixels so they stay crisp; the app picks the size the taskbar asks for. tray.png and
  tray-light.png are the 64 px ones, for the Tauri app.
"""

from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ICONS = ROOT / "app/src-tauri/icons"
# What the native app builds in: the exe's and the installer's icon, and the
# tray's art.
NATIVE = ROOT / "native/icons"
TRAY = NATIVE / "tray"
HUB = ROOT / "app/ui/src/assets/n8tray.png"

SOURCE = HERE / "traybay-icon.png"

# The source's near-black background (its corner), measured once. Brightness
# above it is the mark's coverage of the pixel.
BACKGROUND = 8
# The two flat colors of the mark (blue tray shape, pale square), measured
# once, and the pale square's rectangle (source px, edges included).
BLUE = (91, 164, 248)
PALE = (220, 238, 252)
SQUARE = (531, 429, 724, 635)
# The pale square recolored for a light taskbar: dark navy, the blue kept.
NAVY = (27, 43, 84)
# Alpha below this is noise around the mark, not part of it.
SPECK = 0.04

# How much of the app tile's width the mark fills: the source has a lot of
# empty margin around it.
MARK_FILL = 0.70
# The tile's corner radius as a share of its side.
CORNER = 0.22
SUPERSAMPLE = 4

ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
# What the notification area asks for at 100 to 300 percent scaling, and 64.
TRAY_SIZES = [16, 20, 24, 32, 40, 48, 64]


def runs(line: list[float]) -> list[tuple[int, int]]:
    """The stretches [start, end) of a line of coverage that are solid."""
    found, start = [], None
    for i, v in enumerate(line + [0.0]):
        if v > 0.97 and start is None:
            start = i
        elif v <= 0.97 and start is not None:
            found.append((start, i))
            start = None
    # The source's edges ring a little (a dip in a solid run); runs closer
    # than 8 px are one, and runs shorter than 20 px are noise.
    merged = []
    for a, b in found:
        if merged and a - merged[-1][1] < 8:
            merged[-1] = (merged[-1][0], b)
        else:
            merged.append((a, b))
    return [(a, b) for a, b in merged if b - a >= 20]


def key_mark() -> tuple[Image.Image, tuple[list[int], list[int]]]:
    """The mark as RGBA at full size, and the pixel positions (source px) of
    its straight edges, from the first and last solid pixel of each part:
    the x edges along a row through both arms and the square, the y edges
    along a column through the arm's top and one through the square and floor."""
    src = Image.open(SOURCE).convert("RGB")
    w, h = src.size
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    sp, op = src.load(), out.load()
    bg = (BACKGROUND, BACKGROUND, BACKGROUND)
    x0, y0, x1, y1 = SQUARE
    for y in range(h):
        for x in range(w):
            in_square = x0 - 8 <= x <= x1 + 8 and y0 - 8 <= y <= y1 + 8
            color = PALE if in_square else BLUE
            # Coverage: how far the pixel is from the background towards the
            # part's flat color, over all three channels, so a gray or dark
            # edge pixel is not mistaken for a half-covered one.
            d = [c - b for c, b in zip(color, bg)]
            v = [p - b for p, b in zip(sp[x, y], bg)]
            a = sum(i * j for i, j in zip(v, d)) / sum(j * j for j in d)
            if a < SPECK:
                continue
            op[x, y] = (*color, round(min(1.0, a) * 255))
    ap = out.getchannel("A").load()
    row = [ap[x, 600] / 255 for x in range(w)]
    arm = [ap[400, y] / 255 for y in range(h)]
    middle = [ap[630, y] / 255 for y in range(h)]
    xs = sorted({e for r in runs(row) for e in r})
    # The arms' tops (their bottoms curve away), the square's top and bottom,
    # the tray floor's top and the tray's bottom.
    ys = sorted({runs(arm)[0][0]} | {e for r in runs(middle) for e in r})
    return out, (xs, ys)


def recolored_for_light(art: Image.Image) -> Image.Image:
    """The same shapes with only the pale square made navy."""
    out = art.copy()
    x0, y0, x1, y1 = SQUARE
    px = out.load()
    for y in range(y0 - 8, y1 + 9):
        for x in range(x0 - 8, x1 + 9):
            r, g, b, a = px[x, y]
            if a and (r, g, b) == PALE:
                px[x, y] = (*NAVY, a)
    return out


def fit(edges: list[int], scale: float, offset: int, limit: int) -> list[int]:
    """Where the source edges land in the frame: scaled, rounded to whole
    pixels (so every straight edge is crisp), and kept at least one pixel
    apart."""
    out = [offset]
    for e in edges[1:]:
        out.append(max(out[-1] + 1, offset + round((e - edges[0]) * scale)))
    # Never past the frame: pull back from the end if rounding pushed it out.
    for i in range(len(out) - 1, 0, -1):
        out[i] = min(out[i], limit - (len(out) - 1 - i))
    return out


def tray_image(art: Image.Image, edges: tuple[list[int], list[int]], size: int) -> Image.Image:
    """The mark alone in a size x size frame, as wide as the frame, made at
    this size from the full art. The mark is one scale factor; its straight
    edges (the arms, the tray's floor, the square) are each moved to the
    nearest whole pixel, a fraction of a pixel at most, so they stay crisp
    instead of a gray half-covered row or column. Each piece between two
    edges is box-filtered to its own size, so the curves keep their own
    antialiasing and nothing is blurred across an edge."""
    xs, ys = edges
    scale = size / (xs[-1] - xs[0])
    height = round((ys[-1] - ys[0]) * scale)
    tx = fit(xs, scale, 0, size)
    ty = fit(ys, scale, (size - height) // 2, size)
    premult = art.convert("RGBa")
    out = Image.new("RGBa", (size, size), (0, 0, 0, 0))
    for i in range(len(xs) - 1):
        for j in range(len(ys) - 1):
            w, h = tx[i + 1] - tx[i], ty[j + 1] - ty[j]
            box = (xs[i], ys[j], xs[i + 1], ys[j + 1])
            out.paste(premult.resize((w, h), Image.BOX, box=box), (tx[i], ty[j]))
    art = out.convert("RGBA")
    # A sliver of alpha left by the antialiased edge beside a piece is not
    # part of the mark.
    art.putalpha(art.getchannel("A").point(lambda v: 0 if v < 8 else v))
    return art


def app_tile() -> Image.Image:
    """The mark on the source's own near-black, cropped so it fills the tile,
    with the corners rounded and transparent."""
    src = Image.open(SOURCE).convert("RGB")
    _, (xs, ys) = key_mark()
    side = round((xs[-1] - xs[0]) / MARK_FILL)
    cx, cy = (xs[0] + xs[-1]) / 2, (ys[0] + ys[-1]) / 2
    box = (round(cx - side / 2), round(cy - side / 2), round(cx - side / 2) + side, round(cy - side / 2) + side)
    tile = src.crop(box).convert("RGBA")
    big = side * SUPERSAMPLE
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, big - 1, big - 1], radius=CORNER * big, fill=255)
    tile.putalpha(mask.resize((side, side), Image.LANCZOS))
    return tile


def resized(art: Image.Image, size: int) -> Image.Image:
    # Resize premultiplied so transparent pixels do not darken the edges.
    return art.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")


def main() -> None:
    app = app_tile()
    ICONS.mkdir(parents=True, exist_ok=True)
    for name, size in (("32x32.png", 32), ("128x128.png", 128), ("128x128@2x.png", 256), ("icon.png", 512)):
        resized(app, size).save(ICONS / name)
    # Each .ico entry is made at its own size, not shrunk from the largest.
    images = [resized(app, s) for s in ICO_SIZES]
    NATIVE.mkdir(parents=True, exist_ok=True)
    images[-1].save(
        NATIVE / "icon.ico",
        sizes=[(s, s) for s in ICO_SIZES],
        append_images=images[:-1],
        bitmap_format="png",
    )
    # The hub shows Traybay's own icon next to the apps' tiles (spec 3.11)
    # at up to 32 CSS px; 64 covers 200 percent.
    HUB.parent.mkdir(parents=True, exist_ok=True)
    resized(app, 64).save(HUB)
    # The tray's base images, for a dark and a light taskbar; the app draws
    # the level dot over the one in use (badge.rs).
    dark, edges = key_mark()
    light = recolored_for_light(dark)
    TRAY.mkdir(parents=True, exist_ok=True)
    for size in TRAY_SIZES:
        tray_image(dark, edges, size).save(TRAY / f"dark-{size}.png")
        tray_image(light, edges, size).save(TRAY / f"light-{size}.png")
    tray_image(dark, edges, 64).save(ICONS / "tray.png")
    tray_image(light, edges, 64).save(ICONS / "tray-light.png")
    print(f"wrote {NATIVE.relative_to(ROOT)}, {ICONS.relative_to(ROOT)} and {HUB.relative_to(ROOT)}")


if __name__ == "__main__":
    main()

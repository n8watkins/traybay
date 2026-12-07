//! App icons for the views: an app's own icon (SVG, PNG or ICO, at most
//! 256 KB), read once per path while the window lives, and Traybay's own
//! (the real N8 icon). An icon that cannot be read is an empty image; the
//! views pair the icon with a tile of the app's own (`AppMark`: its initials
//! on a color picked from its id), which `AppIcon` draws in its place.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::AppMark;

/// Today's limit on an icon file.
pub const MAX_BYTES: u64 = 256 * 1024;

const TRAYBAY_PNG: &[u8] = include_bytes!("../../../app/src-tauri/icons/128x128.png");

/// The largest an icon is drawn, in physical pixels (28 px at 200 %): an ICO
/// entry is picked for it.
pub const DRAWN_PX: u32 = 56;

/// The default tile's colors: dark enough for white initials at 4.5:1 or
/// better, and clear of both themes' surfaces.
pub const PALETTE: [u32; 8] = [
    0x2563eb, // blue
    0x7c3aed, // violet
    0xbe185d, // pink
    0xb91c1c, // red
    0xc2410c, // orange
    0xa16207, // amber
    0x15803d, // green
    0x0f766e, // teal
];

#[derive(Default)]
pub struct Icons {
    cache: HashMap<PathBuf, Image>,
}

/// The color of an app's default tile: the same for the same id, always.
pub fn tint(id: &str) -> Color {
    let rgb = PALETTE[palette_slot(id)];
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The slot of `PALETTE` for an id: FNV-1a, so it never changes between builds.
fn palette_slot(id: &str) -> usize {
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    (hash % PALETTE.len() as u64) as usize
}

/// The first letter or digit of the name's first two words, upper case; one
/// letter for a one-word name, "?" for a name with none.
pub fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters
    }
}

impl Icons {
    /// An app's icon and its default tile: the icon at `path` when it reads,
    /// the tile (initials of `name`, color of `id`) when it does not.
    pub fn mark(&mut self, id: &str, name: &str, path: Option<&str>) -> AppMark {
        AppMark {
            image: self.get(path),
            initials: initials(name).into(),
            tint: tint(id),
        }
    }

    /// The icon at `path` (an app's `icon`), or an empty image.
    pub fn get(&mut self, path: Option<&str>) -> Image {
        let Some(path) = path else {
            return Image::default();
        };
        self.cache
            .entry(PathBuf::from(path))
            .or_insert_with_key(|p| load(p))
            .clone()
    }
}

fn load(path: &Path) -> Image {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let fits = std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_BYTES);
    if !fits {
        return Image::default();
    }
    match ext.as_deref() {
        Some("svg" | "png") => Image::load_from_path(path).unwrap_or_default(),
        Some("ico") => std::fs::read(path)
            .ok()
            .and_then(|bytes| decode_ico(&bytes, DRAWN_PX))
            .unwrap_or_default(),
        _ => Image::default(),
    }
}

/// The entry of an ICO file best for `px` pixels (the smallest at least that
/// large, else the largest; PNG-compressed and BMP entries alike), or `None`
/// when the file or the entry cannot be read.
fn decode_ico(bytes: &[u8], px: u32) -> Option<Image> {
    let dir = ico::IconDir::read(std::io::Cursor::new(bytes)).ok()?;
    let size = |e: &&ico::IconDirEntry| e.width().max(e.height());
    let entries = dir.entries();
    let best = entries
        .iter()
        .filter(|e| size(e) >= px)
        .min_by_key(size)
        .or_else(|| entries.iter().max_by_key(size))?;
    let image = best.decode().ok()?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    let pixels =
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(image.rgba_data(), width, height);
    Some(Image::from_rgba8(pixels))
}

/// Traybay's own icon.
pub fn traybay() -> Image {
    decode_png(TRAYBAY_PNG).unwrap_or_default()
}

fn decode_png(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &buffer[..info.buffer_size()],
        info.width,
        info.height,
    );
    Some(Image::from_rgba8(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traybays_icon_decodes() {
        let icon = traybay();
        assert_eq!((icon.size().width, icon.size().height), (128, 128));
    }

    #[test]
    fn a_missing_or_foreign_icon_is_empty() {
        let mut icons = Icons::default();
        assert_eq!(icons.get(None).size().width, 0);
        assert_eq!(icons.get(Some("/nowhere/icon.svg")).size().width, 0);
        assert_eq!(icons.get(Some("/etc/hostname")).size().width, 0);
        let svg = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../spec/examples/icons/voicedock.svg"
        );
        assert!(icons.get(Some(svg)).size().width > 0);
    }

    fn fixture(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/icons")
            .join(name);
        std::fs::read(path).unwrap()
    }

    /// The pixel at (`x`, `y`) of a decoded icon.
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let buffer = image.to_rgba8().expect("an image with pixels");
        let p = buffer.as_slice()[(y * buffer.width() + x) as usize];
        [p.r, p.g, p.b, p.a]
    }

    #[test]
    fn the_best_entry_is_the_smallest_big_enough_else_the_largest() {
        let multi = fixture("multi.ico");
        let size = |px| decode_ico(&multi, px).unwrap().size().width;
        assert_eq!(size(10), 16);
        assert_eq!(size(16), 16);
        assert_eq!(size(17), 32);
        assert_eq!(size(56), 64);
        assert_eq!(size(500), 64);
    }

    #[test]
    fn png_and_bmp_entries_decode_with_their_alpha() {
        let multi = fixture("multi.ico");
        // 32 px entry: PNG, green; 16 and 64 px entries: 32-bit BMP.
        let png = decode_ico(&multi, 32).unwrap();
        assert_eq!(pixel(&png, 5, 5), [40, 200, 60, 255]);
        assert_eq!(pixel(&png, 0, 0)[3], 0);
        let bmp = decode_ico(&multi, 16).unwrap();
        assert_eq!(pixel(&bmp, 5, 5), [220, 40, 40, 255]);
        assert_eq!(pixel(&bmp, 0, 0)[3], 0);
        let big = decode_ico(&multi, 64).unwrap();
        assert_eq!(pixel(&big, 40, 9), [40, 60, 220, 255]);
        assert_eq!(
            pixel(&decode_ico(&fixture("bmp-only.ico"), 56).unwrap(), 5, 5)[3],
            255
        );
        assert_eq!(
            decode_ico(&fixture("png-only.ico"), 56)
                .unwrap()
                .size()
                .width,
            24
        );
    }

    #[test]
    fn a_truncated_or_broken_ico_is_not_an_icon() {
        let multi = fixture("multi.ico");
        for cut in [0, 3, 6, 20, 54, 100, multi.len() / 2, multi.len() - 1] {
            assert!(decode_ico(&multi[..cut], 56).is_none(), "{cut}");
        }
        assert!(decode_ico(b"not an icon at all", 56).is_none());
    }

    #[test]
    fn an_ico_file_loads_and_an_oversize_one_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut icons = Icons::default();
        let good = dir.path().join("good.ico");
        std::fs::write(&good, fixture("multi.ico")).unwrap();
        assert_eq!(icons.get(good.to_str()).size().width, 64);
        let cut = dir.path().join("cut.ICO");
        std::fs::write(&cut, &fixture("multi.ico")[..100]).unwrap();
        assert_eq!(icons.get(cut.to_str()).size().width, 0);
        let big = dir.path().join("big.ico");
        let mut bytes = fixture("multi.ico");
        bytes.resize(MAX_BYTES as usize + 1, 0);
        std::fs::write(&big, bytes).unwrap();
        assert_eq!(icons.get(big.to_str()).size().width, 0);
    }

    #[test]
    fn initials_are_the_first_letters_of_the_first_two_words() {
        assert_eq!(initials("N8 Hotkeys"), "NH");
        assert_eq!(initials("Lead Scraper"), "LS");
        assert_eq!(initials("VoiceDock"), "V");
        assert_eq!(initials("my cool tool"), "MC");
        assert_eq!(initials("  spaced   out  "), "SO");
        assert_eq!(initials("8bit Tools"), "8T");
        assert_eq!(initials("- (beta) Notes"), "BN");
        assert_eq!(initials("***"), "?");
        assert_eq!(initials(""), "?");
        assert_eq!(initials("   "), "?");
        assert_eq!(initials("\u{e9}lan vital"), "\u{c9}V");
    }

    #[test]
    fn a_tile_color_is_stable_for_an_id_and_the_palette_is_all_used() {
        assert_eq!(tint("n8hotkeys"), tint("n8hotkeys"));
        let seen: std::collections::HashSet<_> =
            (0..200).map(|i| palette_slot(&format!("app{i}"))).collect();
        assert_eq!(seen.len(), PALETTE.len());
        // Pinned: a change of the hash or the palette would recolor every app.
        assert_eq!(palette_slot("n8hotkeys"), 6);
        assert_eq!(palette_slot("n8commentary"), 2);
    }

    #[test]
    fn white_initials_read_on_every_color() {
        fn linear(c: u8) -> f64 {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        for rgb in PALETTE {
            let l = 0.2126 * linear((rgb >> 16) as u8)
                + 0.7152 * linear((rgb >> 8) as u8)
                + 0.0722 * linear(rgb as u8);
            let ratio = 1.05 / (l + 0.05);
            assert!(ratio >= 4.5, "{rgb:06x}: {ratio:.2}");
        }
    }

    #[test]
    fn a_mark_carries_the_icon_the_initials_and_the_tint() {
        let mut icons = Icons::default();
        let mark = icons.mark("lead-scraper", "Lead Scraper", Some("/nowhere/a.ico"));
        assert_eq!(mark.image.size().width, 0);
        assert_eq!(mark.initials, "LS");
        assert_eq!(mark.tint, tint("lead-scraper"));
    }
}

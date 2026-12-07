//! App icons for the views: an app's own icon (SVG, PNG or ICO, at most
//! 256 KB), read once per path while the window lives, and Traybay's own
//! (the real N8 icon). An icon that cannot be read is an empty image; the
//! views pair the icon with a tile of the app's own (`AppMark`: its initials
//! on a color picked from its id), which `AppIcon` draws in its place
//! (docs/DECISIONS.md, D52).
//!
//! Icon files come from other apps' folders, so they are untrusted input.
//! ICO files go through this module's own small reader, not a crate: one
//! capped read of the file, the directory read as slices of it, and only
//! PNG and 32-bit uncompressed BMP entries of at most 256 px decoded. No
//! file can make it allocate more than a few MB, and a fault in it is caught
//! before it reaches the UI thread (`guarded`).
#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};
use tracing::warn;

use crate::ui::AppMark;

/// Today's limit on an icon file.
pub const MAX_BYTES: u64 = 256 * 1024;

/// The size an ICO entry is picked for, in physical pixels: the 28 px row
/// icon at 300 %. The cache lives as long as the window and is filled before
/// the window knows its monitor, so it takes the largest scale Windows
/// commonly uses rather than the window's own.
pub const WANTED_PX: u32 = 84;

/// The largest ICO entry read, in pixels a side (an ICO directory cannot
/// name more; 0 there means 256).
pub const MAX_ICO_PX: u32 = 256;

/// The largest PNG icon read, in pixels a side (a `.png` file, or a PNG
/// named `.ico`).
pub const MAX_PNG_PX: u32 = 1024;

/// The most ICO directory entries looked at; the rest are ignored.
pub const MAX_ENTRIES: usize = 64;

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

const TRAYBAY_PNG: &[u8] = include_bytes!("../../../app/src-tauri/icons/128x128.png");

/// The default tile's colors: dark enough for white initials at 4.5:1 or
/// better, clear of both themes' surfaces, and apart from each other and
/// from the status colors (no red, no amber).
pub const PALETTE: [u32; 8] = [
    0x2563eb, // blue
    0x7c3aed, // violet
    0xbe185d, // pink
    0xa21caf, // fuchsia
    0xc2410c, // orange
    0x4d7c0f, // olive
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

/// A combining mark that belongs to the letter before it (the common
/// blocks; "e" + U+0301 is "é").
fn is_combining(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036f}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}'
    )
}

/// A word's initial: its first letter or digit, upper case and then cut to
/// one character ("ß" is "S", not "SS"), with the combining marks written
/// after it kept.
fn initial(word: &str) -> Option<String> {
    let mut chars = word.chars().skip_while(|c| !c.is_alphanumeric());
    let first = chars.next()?;
    let mut out: String = first.to_uppercase().take(1).collect();
    out.extend(chars.take_while(|c| is_combining(*c)));
    Some(out)
}

/// The first letter or digit of the name's first two words, upper case; one
/// letter for a one-word name, "?" for a name with none.
pub fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter_map(initial)
        .take(2)
        .collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters
    }
}

/// The first of `initials`, for a tile too small for two letters.
fn first_initial(initials: &str) -> String {
    let mut chars = initials.chars();
    let mut out: String = chars.next().into_iter().collect();
    out.extend(chars.take_while(|c| is_combining(*c)));
    out
}

impl Icons {
    /// An app's icon and its default tile: the icon at `path` when it reads,
    /// the tile (initials of `name`, color of `id`) when it does not.
    pub fn mark(&mut self, id: &str, name: &str, path: Option<&str>) -> AppMark {
        let initials = initials(name);
        AppMark {
            image: self.get(path),
            initial: first_initial(&initials).into(),
            initials: initials.into(),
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
            .or_insert_with_key(|p| guarded(p, || load(p)))
            .clone()
    }
}

/// Runs `read` for the icon at `path`; a panic in it is an empty image and
/// one line in the log (once per path while Traybay runs), never the end of
/// the UI thread.
fn guarded(path: &Path, read: impl FnOnce() -> Image) -> Image {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)) {
        Ok(image) => image,
        Err(_) => {
            static LOGGED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
            let first = LOGGED
                .get_or_init(Mutex::default)
                .lock()
                .map(|mut seen| seen.insert(path.to_path_buf()))
                .unwrap_or(true);
            if first {
                warn!(
                    "The icon {} could not be read (its reader failed); the app's tile shows instead",
                    path.display()
                );
            }
            Image::default()
        }
    }
}

fn load(path: &Path) -> Image {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let fits = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES);
    if !fits {
        return Image::default();
    }
    match ext.as_deref() {
        Some("svg") => Image::load_from_path(path).unwrap_or_default(),
        Some("png" | "ico") => read_capped(path)
            .and_then(|bytes| decode_icon_file(&bytes))
            .unwrap_or_default(),
        _ => Image::default(),
    }
}

/// The file's bytes, read through a reader that stops one byte past the
/// limit, so a file that grew after the size check is refused too.
fn read_capped(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}

/// A `.png` or `.ico` file's image: by its first bytes, a PNG (also one
/// named `.ico`) or an ICO.
fn decode_icon_file(bytes: &[u8]) -> Option<Image> {
    if bytes.starts_with(PNG_MAGIC) {
        decode_png(bytes, MAX_PNG_PX)
    } else {
        decode_ico(bytes, WANTED_PX)
    }
}

fn u16_le(bytes: &[u8], at: usize) -> Option<u16> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u32_be(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// What an ICO entry holds, from its own header (never the directory's
/// claims alone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Png,
    /// 32-bit uncompressed BMP: the pixels start at `pixels`.
    Bmp {
        pixels: usize,
    },
}

/// An entry worth decoding: its data (a slice of the file), its size and
/// its bit depth (a PNG counts as 32).
#[derive(Debug, Clone, Copy)]
struct Candidate<'a> {
    data: &'a [u8],
    kind: Kind,
    width: u32,
    height: u32,
    bits: u16,
}

impl Candidate<'_> {
    fn px(&self) -> u32 {
        self.width.max(self.height)
    }
}

/// The entries of an ICO file that can be decoded, in directory order, or
/// `None` when the file is not an icon (the type is not 1, the directory is
/// cut, or an entry's span is outside the file).
fn candidates(bytes: &[u8]) -> Option<Vec<Candidate<'_>>> {
    if u16_le(bytes, 0)? != 0 || u16_le(bytes, 2)? != 1 {
        return None;
    }
    let count = usize::from(u16_le(bytes, 4)?).min(MAX_ENTRIES);
    let mut out = Vec::new();
    for i in 0..count {
        let at = 6 + 16 * i;
        let entry = bytes.get(at..at + 16)?;
        // The directory's width, height and bit count are only claims (an
        // entry of 256 px stores 0); the entry's own header decides.
        let len = usize::try_from(u32_le(entry, 8)?).ok()?;
        let offset = usize::try_from(u32_le(entry, 12)?).ok()?;
        let data = bytes.get(offset..offset.checked_add(len)?)?;
        if let Some(c) = sniff(data) {
            out.push(c);
        }
    }
    Some(out)
}

/// The entry's own header, when it is one this reader decodes: a PNG of at
/// most 256 px a side, or a 32-bit uncompressed BMP of at most 256 px whose
/// pixels are all in the entry.
fn sniff(data: &[u8]) -> Option<Candidate<'_>> {
    let sane = |w: u32, h: u32| (1..=MAX_ICO_PX).contains(&w) && (1..=MAX_ICO_PX).contains(&h);
    if data.starts_with(PNG_MAGIC) {
        // The first chunk is IHDR: its length, its name, then the size.
        if data.get(12..16)? != b"IHDR" {
            return None;
        }
        let (width, height) = (u32_be(data, 16)?, u32_be(data, 20)?);
        return sane(width, height).then_some(Candidate {
            data,
            kind: Kind::Png,
            width,
            height,
            bits: 32,
        });
    }
    let header = u32_le(data, 0)?;
    if header < 40 {
        return None;
    }
    let width = i32::from_le_bytes(u32_le(data, 4)?.to_le_bytes());
    // The height counts the color rows and the AND mask's rows.
    let height2 = i32::from_le_bytes(u32_le(data, 8)?.to_le_bytes());
    let (planes, bits) = (u16_le(data, 12)?, u16_le(data, 14)?);
    let (compression, colors) = (u32_le(data, 16)?, u32_le(data, 32)?);
    if planes > 1 || bits != 32 || compression != 0 || colors > 256 {
        return None;
    }
    let width = u32::try_from(width).ok()?;
    let height2 = u32::try_from(height2).ok()?;
    if height2 % 2 != 0 {
        return None;
    }
    let height = height2 / 2;
    if !sane(width, height) {
        return None;
    }
    let pixels = usize::try_from(header)
        .ok()?
        .checked_add(usize::try_from(colors).ok()?.checked_mul(4)?)?;
    let color_bytes = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if pixels.checked_add(color_bytes)? > data.len() {
        return None;
    }
    Some(Candidate {
        data,
        kind: Kind::Bmp { pixels },
        width,
        height,
        bits,
    })
}

/// The order to try the entries in for `px` pixels: the smallest at least
/// that large first, else the largest; on equal size the higher bit depth,
/// then the earlier entry.
fn ranked(mut list: Vec<Candidate<'_>>, px: u32) -> Vec<Candidate<'_>> {
    list.sort_by_key(|c| {
        let big_enough = c.px() >= px;
        // Big enough ones first, smallest first; then the rest, largest first.
        let size = if big_enough {
            i64::from(c.px())
        } else {
            -i64::from(c.px())
        };
        (!big_enough, size, std::cmp::Reverse(c.bits))
    });
    list
}

/// The image of an ICO file best for `px` pixels, or `None` when the file
/// is not an icon or none of its entries decodes.
fn decode_ico(bytes: &[u8], px: u32) -> Option<Image> {
    ranked(candidates(bytes)?, px)
        .into_iter()
        .find_map(|c| match c.kind {
            Kind::Png => decode_png(c.data, MAX_ICO_PX),
            Kind::Bmp { pixels } => decode_bmp(c.data, pixels, c.width, c.height),
        })
}

/// A 32-bit BMP entry: rows bottom-up, BGRA, straight alpha. When no pixel
/// has alpha (an old-style icon), the AND mask says which are transparent,
/// as Windows draws it; an image that is still all transparent is none.
fn decode_bmp(data: &[u8], pixels: usize, width: u32, height: u32) -> Option<Image> {
    let (w, h) = (width as usize, height as usize);
    let stride = w.checked_mul(4)?;
    let color = data.get(pixels..pixels.checked_add(stride.checked_mul(h)?)?)?;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let out = buffer.make_mut_bytes();
    // Bottom-up: the file's last row is the image's first.
    for (dst, src) in out
        .chunks_exact_mut(stride)
        .zip(color.chunks_exact(stride).rev())
    {
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
    }
    if out.chunks_exact(4).all(|p| p[3] == 0) {
        let mask_stride = w.div_ceil(32).checked_mul(4)?;
        let start = pixels.checked_add(color.len())?;
        let mask = data.get(start..start.checked_add(mask_stride.checked_mul(h)?)?);
        if let Some(mask) = mask {
            for (dst, row) in out
                .chunks_exact_mut(stride)
                .zip(mask.chunks_exact(mask_stride).rev())
            {
                for (x, d) in dst.chunks_exact_mut(4).enumerate() {
                    let bit = row.get(x / 8).is_some_and(|b| b & (0x80 >> (x % 8)) != 0);
                    d[3] = if bit { 0 } else { 255 };
                }
            }
        }
        if out.chunks_exact(4).all(|p| p[3] == 0) {
            return None;
        }
    }
    Some(Image::from_rgba8(buffer))
}

/// Traybay's own icon.
pub fn traybay() -> Image {
    decode_png(TRAYBAY_PNG, MAX_PNG_PX).unwrap_or_default()
}

/// A PNG of at most `max_px` pixels a side, in any color type (indexed and
/// gray ones too), as straight RGBA. The size is checked before the pixels
/// are read, and the decoder's own memory is capped.
fn decode_png(bytes: &[u8], max_px: u32) -> Option<Image> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let side = max_px as usize;
    decoder.set_limits(png::Limits {
        bytes: side
            .checked_mul(side)?
            .checked_mul(8)?
            .checked_add(1 << 20)?,
    });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if !(1..=max_px).contains(&width) || !(1..=max_px).contains(&height) {
        return None;
    }
    let mut decoded = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut decoded).ok()?;
    if frame.bit_depth != png::BitDepth::Eight || (frame.width, frame.height) != (width, height) {
        return None;
    }
    let channels = match frame.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let row_in = (width as usize).checked_mul(channels)?;
    let row_out = (width as usize).checked_mul(4)?;
    let line = frame.line_size;
    if line < row_in {
        return None;
    }
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let out = buffer.make_mut_bytes();
    let rows = decoded.get(..line.checked_mul(height as usize)?)?;
    for (dst, src) in out.chunks_exact_mut(row_out).zip(rows.chunks_exact(line)) {
        for (d, s) in dst
            .chunks_exact_mut(4)
            .zip(src.get(..row_in)?.chunks_exact(channels))
        {
            let rgba = match *s {
                [g] => [g, g, g, 255],
                [g, a] => [g, g, g, a],
                [r, g, b] => [r, g, b, 255],
                [r, g, b, a] => [r, g, b, a],
                _ => return None,
            };
            d.copy_from_slice(&rgba);
        }
    }
    Some(Image::from_rgba8(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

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

    fn size(image: &Image) -> (u32, u32) {
        (image.size().width, image.size().height)
    }

    // Fixtures made here: an ICO around entries, PNG and BMP entries.

    /// One directory entry: the directory's width and height bytes (0 is
    /// 256), its bit count, and the entry's bytes.
    struct Entry {
        side: u8,
        bits: u16,
        data: Vec<u8>,
    }

    fn ico(entries: &[Entry]) -> Vec<u8> {
        let mut v = vec![0, 0, 1, 0];
        v.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        let mut offset = 6 + 16 * entries.len() as u32;
        for e in entries {
            v.extend_from_slice(&[e.side, e.side, 0, 0, 1, 0]);
            v.extend_from_slice(&e.bits.to_le_bytes());
            v.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
            v.extend_from_slice(&offset.to_le_bytes());
            offset += e.data.len() as u32;
        }
        for e in entries {
            v.extend_from_slice(&e.data);
        }
        v
    }

    /// A BITMAPINFOHEADER for an ICO entry (the height counts the mask too).
    fn bmp_header(w: i32, h: i32, bits: u16, colors: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes());
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&(h * 2).to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&bits.to_le_bytes());
        v.extend_from_slice(&[0u8; 16]);
        v.extend_from_slice(&colors.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v
    }

    /// A 32-bit BMP entry of one BGRA color, with an AND mask whose bit is
    /// set (transparent) on the top row when `mask_top` is.
    fn bmp32(side: u32, bgra: [u8; 4], mask_top: bool) -> Vec<u8> {
        let mut v = bmp_header(side as i32, side as i32, 32, 0);
        for _ in 0..side * side {
            v.extend_from_slice(&bgra);
        }
        let stride = side.div_ceil(32) * 4;
        for row in 0..side {
            // Bottom-up: the last row written is the top one.
            let top = row == side - 1;
            let byte = if top && mask_top { 0xff } else { 0 };
            v.extend(std::iter::repeat_n(byte, stride as usize));
        }
        v
    }

    fn png_with(w: u32, h: u32, color: png::ColorType, palette: Option<(&[u8], &[u8])>) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, w, h);
            e.set_color(color);
            e.set_depth(png::BitDepth::Eight);
            if let Some((plte, trns)) = palette {
                e.set_palette(plte.to_vec());
                if !trns.is_empty() {
                    e.set_trns(trns.to_vec());
                }
            }
            let mut wr = e.write_header().unwrap();
            let channels = match color {
                png::ColorType::Grayscale | png::ColorType::Indexed => 1,
                png::ColorType::GrayscaleAlpha => 2,
                png::ColorType::Rgb => 3,
                png::ColorType::Rgba => 4,
            };
            let mut s = wr.stream_writer().unwrap();
            let row = vec![1u8; w as usize * channels];
            for _ in 0..h {
                std::io::Write::write_all(&mut s, &row).unwrap();
            }
            s.finish().unwrap();
        }
        out
    }

    fn png_rgba(side: u32) -> Vec<u8> {
        png_with(side, side, png::ColorType::Rgba, None)
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    /// A real 1 x 1 PNG whose IHDR then claims `side` x `side`.
    fn png_claiming(side: u32) -> Vec<u8> {
        let mut p = png_rgba(1);
        p[16..20].copy_from_slice(&side.to_be_bytes());
        p[20..24].copy_from_slice(&side.to_be_bytes());
        let crc = crc32(&p[12..29]);
        p[29..33].copy_from_slice(&crc.to_be_bytes());
        p
    }

    /// The reviewer's crafted files (scratchpad `icoprobe`), each with what
    /// it did to the `ico` crate.
    fn probe_cases() -> Vec<(&'static str, Vec<u8>)> {
        let mut cases = Vec::new();
        // B1: 8 and 1 bpp with a one-color table; `ico` indexed past it.
        let mut e = bmp_header(16, 16, 8, 1);
        e.extend_from_slice(&[0, 0, 0, 0]);
        e.extend(std::iter::repeat_n(200u8, 16 * 16));
        e.extend(std::iter::repeat_n(0u8, 4 * 16));
        cases.push((
            "bmp8-palette",
            ico(&[Entry {
                side: 16,
                bits: 8,
                data: e,
            }]),
        ));
        let mut e = bmp_header(16, 16, 1, 1);
        e.extend_from_slice(&[0, 0, 0, 0]);
        e.extend(std::iter::repeat_n(0xffu8, 4 * 16));
        e.extend(std::iter::repeat_n(0u8, 4 * 16));
        cases.push((
            "bmp1-palette",
            ico(&[Entry {
                side: 16,
                bits: 1,
                data: e,
            }]),
        ));
        // B4: a 32-bit header claiming 8192 x 8192 with no pixels.
        let e = bmp_header(8192, 8192, 32, 0);
        cases.push((
            "bmp32-huge-header",
            ico(&[Entry {
                side: 0,
                bits: 32,
                data: e,
            }]),
        ));
        // B2: a PNG claiming 60000 and 30000 a side.
        for side in [60000, 30000] {
            let name = if side == 60000 {
                "png-huge-ihdr"
            } else {
                "png-patched"
            };
            cases.push((
                name,
                ico(&[Entry {
                    side: 0,
                    bits: 32,
                    data: png_claiming(side),
                }]),
            ));
        }
        // B4: a real, complete 2048 x 2048 PNG that fits in a few KB.
        let bomb = png_with(2048, 2048, png::ColorType::Grayscale, None);
        assert!(bomb.len() < MAX_BYTES as usize);
        cases.push((
            "png-valid-bomb",
            ico(&[Entry {
                side: 0,
                bits: 32,
                data: bomb,
            }]),
        ));
        // B3: thousands of entries each spanning the whole file.
        let n: u16 = 4000;
        let len = 6 + 16 * u32::from(n);
        let mut v = vec![0, 0, 1, 0];
        v.extend_from_slice(&n.to_le_bytes());
        for _ in 0..n {
            v.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0]);
            v.extend_from_slice(&len.to_le_bytes());
            v.extend_from_slice(&0u32.to_le_bytes());
        }
        cases.push(("overlap", v));
        // 65535 entries naming a 0-byte span.
        let mut v = vec![0, 0, 1, 0, 0xff, 0xff];
        for _ in 0..65535 {
            v.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0]);
            v.extend_from_slice(&[0; 8]);
        }
        cases.push(("many-entries", v));
        cases
    }

    #[test]
    fn every_crafted_file_of_the_review_is_no_image_and_quick() {
        for (name, bytes) in probe_cases() {
            let started = Instant::now();
            let image = decode_ico(&bytes, WANTED_PX);
            assert!(image.is_none(), "{name}: {:?}", image.map(|i| size(&i)));
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "{name}: {:?}",
                started.elapsed()
            );
        }
    }

    #[test]
    fn a_large_png_file_is_refused_before_its_pixels_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut icons = Icons::default();
        let bomb = dir.path().join("bomb.png");
        std::fs::write(&bomb, png_with(2048, 2048, png::ColorType::Grayscale, None)).unwrap();
        let claim = dir.path().join("claim.png");
        std::fs::write(&claim, png_claiming(30000)).unwrap();
        let started = Instant::now();
        assert_eq!(icons.get(bomb.to_str()).size().width, 0);
        assert_eq!(icons.get(claim.to_str()).size().width, 0);
        assert!(started.elapsed() < Duration::from_secs(2));
        // At the limit it still reads.
        let edge = dir.path().join("edge.png");
        std::fs::write(&edge, png_with(1024, 1024, png::ColorType::Grayscale, None)).unwrap();
        assert_eq!(size(&icons.get(edge.to_str())), (1024, 1024));
    }

    #[test]
    fn the_best_entry_is_the_smallest_big_enough_else_the_largest() {
        let multi = fixture("multi.ico");
        let width = |px| decode_ico(&multi, px).unwrap().size().width;
        assert_eq!(width(10), 16);
        assert_eq!(width(16), 16);
        assert_eq!(width(17), 32);
        assert_eq!(width(56), 64);
        assert_eq!(width(500), 64);
        let made = ico(&[
            Entry {
                side: 32,
                bits: 32,
                data: bmp32(32, [0, 0, 255, 255], false),
            },
            Entry {
                side: 0,
                bits: 32,
                data: png_rgba(256),
            },
            Entry {
                side: 128,
                bits: 32,
                data: png_rgba(128),
            },
            Entry {
                side: 48,
                bits: 32,
                data: bmp32(48, [0, 255, 0, 255], false),
            },
        ]);
        let pick = |px| size(&decode_ico(&made, px).unwrap());
        assert_eq!(pick(WANTED_PX), (128, 128));
        assert_eq!(pick(40), (48, 48));
        assert_eq!(pick(200), (256, 256));
        assert_eq!(pick(8), (32, 32));
    }

    #[test]
    fn a_256_entry_is_stored_as_zero() {
        let file = ico(&[Entry {
            side: 0,
            bits: 32,
            data: bmp32(256, [9, 8, 7, 255], false),
        }]);
        let image = decode_ico(&file, WANTED_PX).unwrap();
        assert_eq!(size(&image), (256, 256));
        assert_eq!(pixel(&image, 100, 100), [7, 8, 9, 255]);
    }

    #[test]
    fn on_equal_size_the_higher_bit_depth_wins() {
        // A 4-bit entry first (not one this reader decodes), then 32-bit.
        let mut four = bmp_header(32, 32, 4, 16);
        four.extend(std::iter::repeat_n(0x11u8, 16 * 4 + 32 * 16 + 32 * 4));
        let file = ico(&[
            Entry {
                side: 32,
                bits: 4,
                data: four,
            },
            Entry {
                side: 32,
                bits: 32,
                data: bmp32(32, [255, 0, 0, 255], false),
            },
        ]);
        let image = decode_ico(&file, 32).unwrap();
        assert_eq!(pixel(&image, 3, 3), [0, 0, 255, 255]);
        // Equal size and depth: the PNG and the BMP are both 32; the first wins.
        let file = ico(&[
            Entry {
                side: 16,
                bits: 32,
                data: bmp32(16, [0, 0, 255, 255], false),
            },
            Entry {
                side: 16,
                bits: 32,
                data: png_rgba(16),
            },
        ]);
        assert_eq!(
            pixel(&decode_ico(&file, 16).unwrap(), 3, 3),
            [255, 0, 0, 255]
        );
    }

    #[test]
    fn a_failing_entry_falls_back_to_the_next() {
        // The 64 px PNG is cut short; the 32 px BMP is used instead.
        let mut cut = png_rgba(64);
        cut.truncate(cut.len() - 20);
        let file = ico(&[
            Entry {
                side: 64,
                bits: 32,
                data: cut,
            },
            Entry {
                side: 32,
                bits: 32,
                data: bmp32(32, [0, 255, 0, 255], false),
            },
        ]);
        assert_eq!(size(&decode_ico(&file, WANTED_PX).unwrap()), (32, 32));
    }

    #[test]
    fn an_indexed_png_entry_decodes() {
        let plte = [10, 20, 30, 200, 100, 50];
        for trns in [&[][..], &[0, 128][..]] {
            let data = png_with(24, 24, png::ColorType::Indexed, Some((&plte, trns)));
            let file = ico(&[Entry {
                side: 24,
                bits: 8,
                data,
            }]);
            let image = decode_ico(&file, WANTED_PX).unwrap();
            assert_eq!(size(&image), (24, 24));
            // Every pixel is index 1.
            let alpha = if trns.is_empty() { 255 } else { 128 };
            assert_eq!(pixel(&image, 5, 5), [200, 100, 50, alpha]);
        }
        let gray = png_with(16, 16, png::ColorType::GrayscaleAlpha, None);
        let image = decode_ico(
            &ico(&[Entry {
                side: 16,
                bits: 32,
                data: gray,
            }]),
            16,
        )
        .unwrap();
        assert_eq!(pixel(&image, 0, 0), [1, 1, 1, 1]);
    }

    #[test]
    fn a_bmp_with_no_alpha_takes_its_and_mask() {
        let file = ico(&[Entry {
            side: 16,
            bits: 32,
            data: bmp32(16, [0, 0, 200, 0], true),
        }]);
        let image = decode_ico(&file, 16).unwrap();
        assert_eq!(pixel(&image, 3, 0), [200, 0, 0, 0]);
        assert_eq!(pixel(&image, 3, 1), [200, 0, 0, 255]);
        assert_eq!(pixel(&image, 15, 15), [200, 0, 0, 255]);
        // No mask in the entry: still all transparent, so no image.
        let mut data = bmp32(16, [0, 0, 200, 0], false);
        data.truncate(40 + 16 * 16 * 4);
        assert!(
            decode_ico(
                &ico(&[Entry {
                    side: 16,
                    bits: 32,
                    data
                }]),
                16
            )
            .is_none()
        );
        // A mask with every bit set: all transparent, no image.
        let mut data = bmp32(16, [0, 0, 200, 0], false);
        let n = data.len();
        data[40 + 16 * 16 * 4..n].fill(0xff);
        assert!(
            decode_ico(
                &ico(&[Entry {
                    side: 16,
                    bits: 32,
                    data
                }]),
                16
            )
            .is_none()
        );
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

    fn small_ico() -> Vec<u8> {
        ico(&[
            Entry {
                side: 16,
                bits: 32,
                data: bmp32(16, [1, 2, 3, 255], false),
            },
            Entry {
                side: 8,
                bits: 32,
                data: png_rgba(8),
            },
        ])
    }

    #[test]
    fn a_cut_file_never_panics_at_any_length() {
        for bytes in [small_ico(), fixture("multi.ico")] {
            assert!(decode_ico(&bytes, WANTED_PX).is_some());
            for cut in 0..bytes.len() {
                let image = decode_ico(&bytes[..cut], WANTED_PX);
                assert!(image.is_none(), "{cut}");
            }
        }
        assert!(decode_ico(b"not an icon at all", 56).is_none());
    }

    #[test]
    fn spans_outside_the_file_refuse_it_and_overlapping_ones_are_harmless() {
        let mut file = small_ico();
        // The second entry's offset past the end.
        let at = 6 + 16 + 12;
        let past = (file.len() as u32).to_le_bytes();
        file[at..at + 4].copy_from_slice(&past);
        assert!(decode_ico(&file, 8).is_none());
        // An offset + size that overflows.
        let mut file = small_ico();
        file[6 + 8..6 + 16].copy_from_slice(&[0xff; 8]);
        assert!(decode_ico(&file, 8).is_none());
        // Both entries naming the same span: it decodes, once per entry.
        let mut file = small_ico();
        let first: [u8; 8] = file[6 + 8..6 + 16].try_into().unwrap();
        file[6 + 16 + 8..6 + 32].copy_from_slice(&first);
        assert_eq!(size(&decode_ico(&file, 8).unwrap()), (16, 16));
        // The type must be 1 (2 is a cursor).
        let mut file = small_ico();
        file[2] = 2;
        assert!(decode_ico(&file, 8).is_none());
    }

    #[test]
    fn only_the_first_64_entries_are_read() {
        let mut entries: Vec<Entry> = (0..64)
            .map(|_| Entry {
                side: 16,
                bits: 4,
                data: vec![0; 8],
            })
            .collect();
        entries.push(Entry {
            side: 16,
            bits: 32,
            data: bmp32(16, [1, 2, 3, 255], false),
        });
        let file = ico(&entries);
        assert!(decode_ico(&file, 16).is_none());
        entries.remove(0);
        assert!(decode_ico(&ico(&entries), 16).is_some());
    }

    #[test]
    fn a_png_named_ico_reads_as_a_png() {
        let dir = tempfile::tempdir().unwrap();
        let mut icons = Icons::default();
        let renamed = dir.path().join("renamed.ico");
        std::fs::write(&renamed, png_rgba(300)).unwrap();
        assert_eq!(size(&icons.get(renamed.to_str())), (300, 300));
        let plain = dir.path().join("plain.png");
        std::fs::write(&plain, png_rgba(48)).unwrap();
        assert_eq!(size(&icons.get(plain.to_str())), (48, 48));
    }

    /// A few thousand random mutations of a valid file (a fixed seed): none
    /// panics, and nothing larger than an ICO allows comes out.
    #[test]
    fn mutated_files_never_panic_or_grow() {
        let base = small_ico();
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..4000 {
            let mut bytes = base.clone();
            for _ in 0..1 + next() % 8 {
                let at = (next() % bytes.len() as u64) as usize;
                bytes[at] = match next() % 4 {
                    0 => 0,
                    1 => 0xff,
                    _ => next() as u8,
                };
            }
            if next() % 8 == 0 {
                bytes.truncate((next() % bytes.len() as u64) as usize);
            }
            let result =
                std::panic::catch_unwind(|| decode_ico(&bytes, WANTED_PX).map(|i| size(&i)));
            let image = result.unwrap_or_else(|_| panic!("panicked on {bytes:?}"));
            if let Some((w, h)) = image {
                assert!(w <= MAX_ICO_PX && h <= MAX_ICO_PX, "{w}x{h}");
            }
        }
    }

    #[test]
    fn a_reader_that_panics_is_an_empty_image() {
        let image = guarded(Path::new("/nowhere/boom.ico"), || panic!("a fault"));
        assert_eq!(image.size().width, 0);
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
    fn a_capped_read_refuses_a_file_over_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("grown.ico");
        std::fs::write(&path, vec![0; MAX_BYTES as usize]).unwrap();
        assert_eq!(
            read_capped(&path).map(|b| b.len()),
            Some(MAX_BYTES as usize)
        );
        std::fs::write(&path, vec![0; MAX_BYTES as usize + 1]).unwrap();
        assert!(read_capped(&path).is_none());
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
        // Cut after upper case: the sharp s is one letter, not "SS".
        assert_eq!(initials("\u{df}tool b"), "SB");
        // A letter written with a combining mark keeps it.
        assert_eq!(initials("e\u{301}lan vital"), "E\u{301}V");
        assert_eq!(first_initial("E\u{301}V"), "E\u{301}");
        assert_eq!(first_initial("NH"), "N");
        assert_eq!(first_initial("?"), "?");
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
        assert_eq!(
            PALETTE,
            [
                0x2563eb, 0x7c3aed, 0xbe185d, 0xa21caf, 0xc2410c, 0x4d7c0f, 0x15803d, 0x0f766e
            ]
        );
    }

    fn luminance(rgb: u32) -> f64 {
        fn linear(c: u8) -> f64 {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear((rgb >> 16) as u8)
            + 0.7152 * linear((rgb >> 8) as u8)
            + 0.0722 * linear(rgb as u8)
    }

    #[test]
    fn white_initials_read_on_every_color() {
        for rgb in PALETTE {
            let ratio = 1.05 / (luminance(rgb) + 0.05);
            assert!(ratio >= 4.5, "{rgb:06x}: {ratio:.2}");
        }
    }

    /// The tile colors' hues stay apart from each other, and from the light
    /// theme's attention and problem colors (`theme.slint`): no tile reads
    /// as a warning.
    #[test]
    fn the_tile_colors_stay_apart_from_each_other_and_the_status_colors() {
        fn hue(rgb: u32) -> f64 {
            let [r, g, b] =
                [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff].map(|c| f64::from(c) / 255.0);
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let d = max - min;
            let h = if max == r {
                ((g - b) / d).rem_euclid(6.0)
            } else if max == g {
                (b - r) / d + 2.0
            } else {
                (r - g) / d + 4.0
            };
            h * 60.0
        }
        fn apart(a: u32, b: u32) -> f64 {
            let d = (hue(a) - hue(b)).abs();
            d.min(360.0 - d)
        }
        for (i, &a) in PALETTE.iter().enumerate() {
            for &b in &PALETTE[i + 1..] {
                assert!(apart(a, b) >= 15.0, "{a:06x} {b:06x}: {:.0}", apart(a, b));
            }
            for status in [0x8f5400, 0xc42b1c] {
                assert!(
                    apart(a, status) >= 10.0,
                    "{a:06x} {status:06x}: {:.0}",
                    apart(a, status)
                );
            }
        }
    }

    #[test]
    fn a_mark_carries_the_icon_the_initials_and_the_tint() {
        let mut icons = Icons::default();
        let mark = icons.mark("lead-scraper", "Lead Scraper", Some("/nowhere/a.ico"));
        assert_eq!(mark.image.size().width, 0);
        assert_eq!(mark.initials, "LS");
        assert_eq!(mark.initial, "L");
        assert_eq!(mark.tint, tint("lead-scraper"));
    }
}

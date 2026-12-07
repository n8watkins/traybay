//! The tray icon for the overall level, in the art for the taskbar's colour
//! and the size the notification area wants: the mark alone when healthy, and a dot on it otherwise: amber, red or grey.
//! The drawing is the Tauri app's (app/src-tauri/src/badge.rs), on plain RGBA
//! for `tray_icon::Icon::from_rgba`.
#![forbid(unsafe_code)]

use std::sync::OnceLock;

use traybay_core::model::LevelName;
use traybay_platform::theme::Taskbar;

/// The sizes the art is made at, one image each (tools/icons/make-icons.py):
/// what the notification area asks for at 100 to 300 percent scaling, and 64.
/// Each is drawn at its own size, so Windows has nothing to scale.
const SIZES: [u32; 7] = [16, 20, 24, 32, 40, 48, 64];

/// The mark for a dark taskbar, one image per size.
const DARK: [&[u8]; SIZES.len()] = [
    include_bytes!("../../app/src-tauri/icons/tray/dark-16.png"),
    include_bytes!("../../app/src-tauri/icons/tray/dark-20.png"),
    include_bytes!("../../app/src-tauri/icons/tray/dark-24.png"),
    include_bytes!("../../app/src-tauri/icons/tray/dark-32.png"),
    include_bytes!("../../app/src-tauri/icons/tray/dark-40.png"),
    include_bytes!("../../app/src-tauri/icons/tray/dark-48.png"),
    include_bytes!("../../app/src-tauri/icons/tray/dark-64.png"),
];
/// The same mark for a light taskbar (its pale square made dark navy).
const LIGHT: [&[u8]; SIZES.len()] = [
    include_bytes!("../../app/src-tauri/icons/tray/light-16.png"),
    include_bytes!("../../app/src-tauri/icons/tray/light-20.png"),
    include_bytes!("../../app/src-tauri/icons/tray/light-24.png"),
    include_bytes!("../../app/src-tauri/icons/tray/light-32.png"),
    include_bytes!("../../app/src-tauri/icons/tray/light-40.png"),
    include_bytes!("../../app/src-tauri/icons/tray/light-48.png"),
    include_bytes!("../../app/src-tauri/icons/tray/light-64.png"),
];

/// Every level and every taskbar; `slot` places each pair in the cache.
const LEVELS: [LevelName; 5] = [
    LevelName::Hidden,
    LevelName::Off,
    LevelName::Ok,
    LevelName::Attention,
    LevelName::Problem,
];
#[cfg(test)]
const TASKBARS: [Taskbar; 2] = [Taskbar::Dark, Taskbar::Light];

/// An image as 8-bit RGBA, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

fn base(taskbar: Taskbar, size: usize) -> &'static [u8] {
    match taskbar {
        Taskbar::Dark => DARK[size],
        Taskbar::Light => LIGHT[size],
    }
}

/// Which of `SIZES` serves a requested side: the smallest at least as large
/// (Windows then shrinks it a little rather than stretching it), and the
/// largest when the request is bigger than all.
fn size_index(wanted: u32) -> usize {
    SIZES
        .iter()
        .position(|&s| s >= wanted)
        .unwrap_or(SIZES.len() - 1)
}

fn color(level: LevelName) -> [u8; 3] {
    match level {
        LevelName::Ok => [0x2e, 0x9e, 0x5b],
        LevelName::Attention => [0xe8, 0xa3, 0x17],
        LevelName::Problem => [0xd6, 0x45, 0x45],
        LevelName::Off | LevelName::Hidden => [0x9c, 0xa3, 0xaf],
    }
}

/// Where the icon for a taskbar, a level and a size sits in the cache.
/// A new taskbar or level fails to compile here until it has a place.
fn slot(taskbar: Taskbar, level: LevelName, size: usize) -> usize {
    let t = match taskbar {
        Taskbar::Dark => 0,
        Taskbar::Light => 1,
    };
    let l = match level {
        LevelName::Hidden => 0,
        LevelName::Off => 1,
        LevelName::Ok => 2,
        LevelName::Attention => 3,
        LevelName::Problem => 4,
    };
    (t * LEVELS.len() + l) * SIZES.len() + size
}

/// The icon for a taskbar, a level and a side in pixels, drawn on first use
/// and then kept: only the sizes this machine asks for are ever held.
pub fn icon(taskbar: Taskbar, level: LevelName, wanted: u32) -> &'static Rgba {
    const SLOTS: usize = 2 * LEVELS.len() * SIZES.len();
    static ICONS: [OnceLock<Rgba>; SLOTS] = [const { OnceLock::new() }; SLOTS];
    let size = size_index(wanted);
    ICONS[slot(taskbar, level, size)].get_or_init(|| draw(base(taskbar, size), level))
}

/// The icon for `tray-icon` at a side in pixels (`tray_icon_size`).
pub fn tray_icon(taskbar: Taskbar, level: LevelName, wanted: u32) -> Option<tray_icon::Icon> {
    let image = icon(taskbar, level, wanted);
    tray_icon::Icon::from_rgba(image.pixels.clone(), image.width, image.height).ok()
}

/// Decodes a PNG into 8-bit RGBA, whatever its colour type.
pub fn decode(png_bytes: &[u8]) -> Result<Rgba, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("the PNG is too large")?;
    let mut buffer = vec![0; size];
    let frame = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    buffer.truncate(frame.buffer_size());
    let pixels = match frame.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 0xff])
            .collect(),
        png::ColorType::GrayscaleAlpha => buffer
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|&g| [g, g, g, 0xff]).collect(),
        png::ColorType::Indexed => return Err("an indexed PNG was not expanded".into()),
    };
    Ok(Rgba {
        width: frame.width,
        height: frame.height,
        pixels,
    })
}

fn draw(png_bytes: &[u8], level: LevelName) -> Rgba {
    let mut image = decode(png_bytes).expect("the tray icon is a valid PNG");
    // Healthy shows the mark alone: the dot appears only when something needs
    // a look (D30), so the mark is not half covered all day.
    if level == LevelName::Ok {
        return image;
    }
    let (w, h) = (image.width, image.height);
    let rgba = &mut image.pixels;
    // A small dot in the bottom-right corner. It overlaps the tray shape's
    // bottom-right corner, and the transparent ring around it cuts the shape
    // there so the dot reads on any taskbar color; the square stays whole.
    let r = w as f32 * 0.15;
    let ring = w as f32 * 0.05;
    let (cx, cy) = (w as f32 - r, h as f32 - r);
    let [cr, cg, cb] = color(level);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let i = ((y * w + x) * 4) as usize;
            if d <= r {
                let alpha = (r - d + 0.5).clamp(0.0, 1.0);
                rgba[i] = cr;
                rgba[i + 1] = cg;
                rgba[i + 2] = cb;
                rgba[i + 3] = (alpha * 255.0) as u8;
            } else if d <= r + ring {
                rgba[i + 3] = 0;
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_art_decodes_to_square_rgba_at_its_own_size() {
        for taskbar in TASKBARS {
            for (i, size) in SIZES.into_iter().enumerate() {
                let image = decode(base(taskbar, i)).unwrap();
                assert_eq!((image.width, image.height), (size, size), "{taskbar:?}");
                assert_eq!(
                    image.pixels.len(),
                    (image.width * image.height * 4) as usize
                );
                // Cut out: some pixels are transparent, some are not.
                let alphas: Vec<u8> = image.pixels.chunks_exact(4).map(|p| p[3]).collect();
                assert!(alphas.contains(&0) && alphas.iter().any(|&a| a > 200));
            }
        }
    }

    #[test]
    fn a_size_is_served_by_the_smallest_art_that_is_big_enough() {
        for (i, size) in SIZES.into_iter().enumerate() {
            assert_eq!(size_index(size), i);
            assert_eq!(icon(Taskbar::Dark, LevelName::Ok, size).width, size);
        }
        assert_eq!(size_index(0), 0);
        assert_eq!(size_index(17), 1);
        assert_eq!(size_index(36), 4);
        assert_eq!(size_index(500), SIZES.len() - 1);
    }

    /// A display scale change picks other art: what the tray does when the
    /// effective DPI of its monitor changes (100, 125, 150, 200, 250, 300
    /// percent).
    #[test]
    fn a_scale_change_picks_the_art_for_the_new_size() {
        use traybay_platform::theme::icon_size_for_dpi;
        let art = |dpi| icon(Taskbar::Dark, LevelName::Ok, icon_size_for_dpi(dpi));
        let sides: Vec<u32> = [96, 120, 144, 192, 240, 288]
            .into_iter()
            .map(|dpi| art(dpi).width)
            .collect();
        assert_eq!(sides, [16, 20, 24, 32, 40, 48]);
        assert_ne!(art(96), art(144));
    }

    #[test]
    fn the_dot_sits_inside_the_frame_at_every_size() {
        for size in SIZES {
            let plain = icon(Taskbar::Dark, LevelName::Ok, size);
            let dotted = icon(Taskbar::Dark, LevelName::Problem, size);
            let corner = |image: &Rgba| {
                let at = (size as f32 * 0.85) as u32;
                let i = ((at * size + at) * 4) as usize;
                image.pixels[i..i + 4].to_vec()
            };
            assert_eq!(
                &corner(dotted)[..3],
                &color(LevelName::Problem)[..],
                "{size}"
            );
            assert_eq!(corner(dotted)[3], 0xff, "{size}");
            assert_ne!(corner(plain), corner(dotted), "{size}");
        }
    }

    #[test]
    fn healthy_is_the_mark_alone_and_trouble_has_a_dot() {
        for taskbar in TASKBARS {
            let plain = decode(base(taskbar, SIZES.len() - 1)).unwrap();
            assert_eq!(icon(taskbar, LevelName::Ok, 64), &plain, "{taskbar:?}");
            for level in [
                LevelName::Attention,
                LevelName::Problem,
                LevelName::Off,
                LevelName::Hidden,
            ] {
                let drawn = icon(taskbar, level, 64);
                assert_eq!((drawn.width, drawn.height), (plain.width, plain.height));
                assert_ne!(drawn.pixels, plain.pixels, "{taskbar:?} {level:?}");
            }
        }
    }

    #[test]
    fn each_taskbar_has_its_own_art() {
        assert_ne!(
            icon(Taskbar::Dark, LevelName::Ok, 64).pixels,
            icon(Taskbar::Light, LevelName::Ok, 64).pixels
        );
        // The dot is the same on both: a level has one colour on any taskbar.
        let corner = |image: &Rgba| {
            let w = image.width;
            let i = (((image.height - 8) * w + (w - 8)) * 4) as usize;
            image.pixels[i..i + 4].to_vec()
        };
        let (dark, light) = (
            icon(Taskbar::Dark, LevelName::Problem, 64),
            icon(Taskbar::Light, LevelName::Problem, 64),
        );
        assert_eq!(corner(dark), corner(light));
        assert_eq!(&corner(dark)[..3], &color(LevelName::Problem)[..]);
        // Fully opaque at the dot's centre, a transparent ring around it.
        assert_eq!(corner(dark)[3], 0xff);
    }

    #[test]
    fn every_level_has_its_own_dot_colour() {
        let corner = |level| {
            let image = icon(Taskbar::Dark, level, 64);
            let w = image.width;
            let i = (((image.height - 8) * w + (w - 8)) * 4) as usize;
            image.pixels[i..i + 3].to_vec()
        };
        assert_eq!(corner(LevelName::Attention), color(LevelName::Attention));
        assert_eq!(corner(LevelName::Off), color(LevelName::Off));
        assert_ne!(corner(LevelName::Attention), corner(LevelName::Problem));
    }

    #[test]
    fn every_taskbar_and_level_has_a_place_of_its_own() {
        let mut seen = Vec::new();
        for taskbar in TASKBARS {
            for level in LEVELS {
                for size in 0..SIZES.len() {
                    seen.push(slot(taskbar, level, size));
                }
            }
        }
        seen.sort();
        assert_eq!(
            seen,
            (0..TASKBARS.len() * LEVELS.len() * SIZES.len()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_tray_icon_takes_every_drawing() {
        for taskbar in TASKBARS {
            for level in LEVELS {
                assert!(
                    tray_icon(taskbar, level, 16).is_some(),
                    "{taskbar:?} {level:?}"
                );
            }
        }
    }

    #[test]
    fn what_is_not_a_png_is_refused() {
        assert!(decode(b"not a png").is_err());
    }
}

//! The tray icon for the overall level, in the art for the taskbar's colour:
//! the mark alone when healthy, and a dot on it otherwise: amber, red or grey.

use std::sync::OnceLock;

use tauri::image::Image;
use traybay_core::model::LevelName;
use traybay_platform::theme::Taskbar;

/// The Traybay mark (pale square, blue tray), for a dark taskbar.
const DARK: &[u8] = include_bytes!("../icons/tray.png");
/// The same mark with a navy square, for a light taskbar.
const LIGHT: &[u8] = include_bytes!("../icons/tray-light.png");

/// Every level and every taskbar; `slot` places each pair in the cache.
const LEVELS: [LevelName; 5] = [
    LevelName::Hidden,
    LevelName::Off,
    LevelName::Ok,
    LevelName::Attention,
    LevelName::Problem,
];
const TASKBARS: [Taskbar; 2] = [Taskbar::Dark, Taskbar::Light];

fn base(taskbar: Taskbar) -> &'static [u8] {
    match taskbar {
        Taskbar::Dark => DARK,
        Taskbar::Light => LIGHT,
    }
}

fn color(level: LevelName) -> [u8; 3] {
    match level {
        LevelName::Ok => [0x2e, 0x9e, 0x5b],
        LevelName::Attention => [0xe8, 0xa3, 0x17],
        LevelName::Problem => [0xd6, 0x45, 0x45],
        LevelName::Off | LevelName::Hidden => [0x9c, 0xa3, 0xaf],
    }
}

/// Where the icon for a taskbar and a level sits in the cache.
/// A new taskbar or level fails to compile here until it has a place.
fn slot(taskbar: Taskbar, level: LevelName) -> usize {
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
    t * LEVELS.len() + l
}

/// The icon for a taskbar and a level, drawn once each.
pub fn icon(taskbar: Taskbar, level: LevelName) -> Image<'static> {
    static ICONS: OnceLock<Vec<Image<'static>>> = OnceLock::new();
    let icons = ICONS.get_or_init(|| {
        let mut icons = vec![None; TASKBARS.len() * LEVELS.len()];
        for t in TASKBARS {
            for l in LEVELS {
                icons[slot(t, l)] = Some(draw(base(t), l));
            }
        }
        icons
            .into_iter()
            .map(|i| i.expect("every slot is drawn"))
            .collect()
    });
    icons[slot(taskbar, level)].clone()
}

fn draw(png: &[u8], level: LevelName) -> Image<'static> {
    let base = Image::from_bytes(png).expect("the tray icon is a valid PNG");
    let (w, h) = (base.width(), base.height());
    let mut rgba = base.rgba().to_vec();
    // Healthy shows the mark alone: the dot appears only when something needs
    // a look (D30), so the mark is not half covered all day.
    if level == LevelName::Ok {
        return finish(rgba, w, h);
    }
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
    finish(rgba, w, h)
}

/// The finished icon. macOS draws a template image from its shape alone, in
/// the menu bar's color, light or dark: every pixel keeps its transparency
/// and loses its color (so the dot is a plain dot there; the level is in the
/// menu's first line and the tooltip). Elsewhere the art is as drawn.
fn finish(mut rgba: Vec<u8>, w: u32, h: u32) -> Image<'static> {
    if cfg!(target_os = "macos") {
        template(&mut rgba);
    }
    Image::new_owned(rgba, w, h)
}

/// Every pixel black, with its own transparency.
fn template(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[..3].fill(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(image: &Image<'_>) -> Vec<u8> {
        image.rgba().to_vec()
    }

    /// A template keeps each pixel's transparency and nothing of its color.
    #[test]
    fn a_template_keeps_the_shape_and_drops_the_color() {
        let mut rgba = vec![255, 128, 0, 200, 10, 20, 30, 0, 1, 2, 3, 255];
        template(&mut rgba);
        assert_eq!(rgba, [0, 0, 0, 200, 0, 0, 0, 0, 0, 0, 0, 255]);
    }

    /// The transparency alone: what a macOS template keeps.
    fn alpha(image: &Image<'_>) -> Vec<u8> {
        image.rgba().chunks_exact(4).map(|p| p[3]).collect()
    }

    #[test]
    fn healthy_is_the_mark_alone_and_trouble_has_a_dot() {
        for taskbar in TASKBARS {
            let plain = Image::from_bytes(base(taskbar)).unwrap();
            assert_eq!(
                alpha(&icon(taskbar, LevelName::Ok)),
                alpha(&plain),
                "{taskbar:?}"
            );
            if cfg!(not(target_os = "macos")) {
                assert_eq!(
                    pixels(&icon(taskbar, LevelName::Ok)),
                    pixels(&plain),
                    "{taskbar:?}"
                );
            }
            for level in [
                LevelName::Attention,
                LevelName::Problem,
                LevelName::Off,
                LevelName::Hidden,
            ] {
                let drawn = icon(taskbar, level);
                assert_eq!(
                    (drawn.width(), drawn.height()),
                    (plain.width(), plain.height())
                );
                assert_ne!(alpha(&drawn), alpha(&plain), "{taskbar:?} {level:?}");
            }
        }
    }

    // A macOS template has the menu bar's color, not the taskbar's art.
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn each_taskbar_has_its_own_art() {
        assert_ne!(
            pixels(&icon(Taskbar::Dark, LevelName::Ok)),
            pixels(&icon(Taskbar::Light, LevelName::Ok))
        );
        // The dot is the same on both: a level has one colour on any taskbar.
        let (dark, light) = (
            icon(Taskbar::Dark, LevelName::Problem),
            icon(Taskbar::Light, LevelName::Problem),
        );
        let corner = |image: &Image<'_>| {
            let w = image.width();
            let i = (((image.height() - 8) * w + (w - 8)) * 4) as usize;
            image.rgba()[i..i + 4].to_vec()
        };
        assert_eq!(corner(&dark), corner(&light));
        assert_eq!(&corner(&dark)[..3], &color(LevelName::Problem)[..]);
    }

    #[test]
    fn every_taskbar_and_level_has_a_place_of_its_own() {
        let mut seen = Vec::new();
        for taskbar in TASKBARS {
            for level in LEVELS {
                seen.push(slot(taskbar, level));
            }
        }
        seen.sort();
        assert_eq!(seen, (0..TASKBARS.len() * LEVELS.len()).collect::<Vec<_>>());
    }
}

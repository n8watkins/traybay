//! The window: created hidden when it first opens and shown only once it has
//! drawn itself (so it appears in one piece), placed 2 px from the tray icon
//! (`traybay_core::placement`), hidden when it closes or loses focus, and
//! destroyed 10 s after it was hidden, so the WebView's memory goes back to
//! the system while nobody looks (plan 3.6 and 9.2, D17).

use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tracing::{info, warn};
use traybay_core::host::Command;
use traybay_core::placement::{self, Rect};

use crate::state::AppState;

pub const LABEL: &str = "hub";
/// How long a hidden window is kept before it is destroyed: long enough
/// that clicking away and back reopens it at once, short enough that its
/// WebView (about 90 MB private) is not kept around for nothing. A new
/// window takes about 0.3 s to create and draw (D17).
pub const KEEP_HIDDEN: Duration = Duration::from_secs(10);
/// The window's width in CSS pixels; its height follows its content.
const WIDTH: f64 = 380.0;
const START_HEIGHT: f64 = 420.0;
/// How long a new window may take to draw before it is shown anyway.
const DRAW_LIMIT: Duration = Duration::from_millis(2500);

#[derive(Default)]
pub struct HubState {
    generation: u64,
    /// When focus loss hid it: the tray click that caused it must not reopen it.
    hidden_by_blur: Option<Instant>,
    /// The window has drawn itself since it was created.
    drawn: bool,
    /// Show it as soon as it has drawn itself.
    show_on_draw: bool,
    /// The tray icon's rectangle, in physical pixels.
    anchor: Option<Rect>,
    /// The content's height in CSS pixels, as the window last reported it.
    content_height: Option<f64>,
    /// The view a new window opens on.
    view: Option<String>,
    /// The height limit (CSS pixels) the window was last placed with, so a
    /// change of the setting places an open window again (D35).
    height_limit: Option<u32>,
}

impl HubState {
    pub fn take_view(&mut self) -> Option<String> {
        self.view.take()
    }
}

/// A left click on the icon: open, or close when open.
pub fn toggle(app: &AppHandle, anchor: Option<tauri::Rect>) {
    let state = app.state::<AppState>();
    let just_hidden = state
        .hub
        .lock()
        .unwrap()
        .hidden_by_blur
        .is_some_and(|t| t.elapsed() < Duration::from_millis(400));
    match app.get_webview_window(LABEL) {
        Some(w) if w.is_visible().unwrap_or(false) => hide(app),
        _ if just_hidden => {}
        _ => show(app, anchor, None),
    }
}

/// Opens the window on `view` (`hub` when `None`) next to the tray icon.
pub fn show(app: &AppHandle, anchor: Option<tauri::Rect>, view: Option<&str>) {
    let anchor = anchor.or_else(|| {
        app.tray_by_id(crate::tray::TRAY_ID)
            .and_then(|t| t.rect().ok().flatten())
    });
    let state = app.state::<AppState>();
    let existing = app.get_webview_window(LABEL);
    let drawn = {
        let mut hub = state.hub.lock().unwrap();
        hub.generation += 1;
        if let Some(rect) = anchor {
            hub.anchor = Some(physical(rect));
        }
        if existing.is_none() {
            hub.drawn = false;
            hub.content_height = None;
            hub.view = view.map(str::to_string);
        }
        hub.drawn
    };
    let window = match existing {
        Some(w) => {
            let _ = w.emit_to(LABEL, "navigate", view.unwrap_or("hub"));
            w
        }
        None => match create(app) {
            Ok(w) => w,
            Err(e) => {
                warn!("The window could not be created: {e}");
                return;
            }
        },
    };
    if drawn {
        reveal(app, &window);
    } else {
        state.hub.lock().unwrap().show_on_draw = true;
        let generation = state.hub.lock().unwrap().generation;
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(DRAW_LIMIT);
            let state = app.state::<AppState>();
            let late = {
                let mut hub = state.hub.lock().unwrap();
                let late = hub.generation == generation && hub.show_on_draw && !hub.drawn;
                if late {
                    hub.show_on_draw = false;
                }
                late
            };
            if late && let Some(window) = app.get_webview_window(LABEL) {
                warn!("The window did not draw within {DRAW_LIMIT:?}; shown anyway");
                reveal(&app, &window);
            }
        });
    }
}

/// The window reported its content height (CSS pixels) after drawing.
pub fn fit(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let state = app.state::<AppState>();
    let first = {
        let mut hub = state.hub.lock().unwrap();
        hub.content_height = Some(height.clamp(80.0, 4000.0));
        let first = !hub.drawn && hub.show_on_draw;
        hub.drawn = true;
        if first {
            hub.show_on_draw = false;
        }
        first
    };
    if first {
        reveal(app, &window);
    } else if window.is_visible().unwrap_or(false) {
        place(app, &window, false);
    }
}

/// A new snapshot: when the window's height limit changed (D35) and the
/// window is open, size and place it again, as the native window does.
pub fn snapshot_changed(app: &AppHandle, limit: u32) {
    let state = app.state::<AppState>();
    let changed = limit_changed(&mut state.hub.lock().unwrap().height_limit, limit);
    if changed
        && let Some(window) = app.get_webview_window(LABEL)
        && window.is_visible().unwrap_or(false)
    {
        place(app, &window, false);
    }
}

fn reveal(app: &AppHandle, window: &WebviewWindow) {
    place(app, window, true);
    if std::env::var_os("TRAYBAY_NO_ACTIVATE").is_some() && show_inactive(window) {
        // Testing on a PC someone uses: shown without taking the focus.
    } else {
        let _ = window.show();
        let _ = window.set_focus();
    }
    app.state::<AppState>().send(Command::WindowOpen(true));
}

#[cfg(windows)]
fn frame_insets(window: &WebviewWindow) -> Option<(i32, i32, i32, i32)> {
    let hwnd = window.hwnd().ok()?;
    traybay_platform::window::frame_insets(hwnd.0 as isize)
}

#[cfg(not(windows))]
fn frame_insets(_window: &WebviewWindow) -> Option<(i32, i32, i32, i32)> {
    None
}

#[cfg(windows)]
fn show_inactive(window: &WebviewWindow) -> bool {
    window
        .hwnd()
        .is_ok_and(|h| traybay_platform::window::show_inactive(h.0 as isize))
}

#[cfg(not(windows))]
fn show_inactive(_window: &WebviewWindow) -> bool {
    false
}

/// `TRAYBAY_THEME=light|dark`: the window's theme instead of the system's,
/// for screenshots of both on one PC.
fn test_theme() -> Option<tauri::Theme> {
    match std::env::var("TRAYBAY_THEME").ok()?.as_str() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// `TRAYBAY_ANCHOR=x,y,w,h[;x,y,w,h]`: a tray icon rectangle, and optionally
/// a work area, in physical pixels, instead of the real ones. For testing
/// placement on taskbar edges the PC does not have.
fn test_anchor() -> Option<(Rect, Option<Rect>)> {
    let value = std::env::var("TRAYBAY_ANCHOR").ok()?;
    let rect = |text: &str| -> Option<Rect> {
        let n: Vec<i32> = text
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        (n.len() == 4).then(|| Rect::new(n[0], n[1], n[2], n[3]))
    };
    let mut parts = value.split(';');
    let anchor = rect(parts.next()?)?;
    Some((anchor, parts.next().and_then(rect)))
}

pub fn hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let _ = window.hide();
    // Shown without activation (TRAYBAY_NO_ACTIVATE), the toolkit does not
    // know the window is shown and leaves it: hide it natively.
    #[cfg(windows)]
    if window.is_visible().unwrap_or(false)
        && let Ok(hwnd) = window.hwnd()
    {
        traybay_platform::window::hide(hwnd.0 as isize);
    }
    let state = app.state::<AppState>();
    let generation = {
        let mut hub = state.hub.lock().unwrap();
        hub.generation += 1;
        hub.show_on_draw = false;
        hub.generation
    };
    state.send(Command::WindowOpen(false));
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(KEEP_HIDDEN);
        let state = app.state::<AppState>();
        if state.hub.lock().unwrap().generation != generation {
            return;
        }
        if let Some(window) = app.get_webview_window(LABEL)
            && !window.is_visible().unwrap_or(true)
        {
            info!("The window was hidden for {KEEP_HIDDEN:?}: destroyed to free its memory");
            let _ = window.destroy();
            // Give the pages the WebView left behind back to the system.
            std::thread::sleep(Duration::from_secs(2));
            traybay_platform::memory::trim_own_working_set();
        }
    });
}

/// WebView2's browser arguments: Tauri's defaults plus what keeps a small
/// window small (D19). `TRAYBAY_WEBVIEW_ARGS` replaces them, for measuring.
#[cfg(windows)]
fn webview_args() -> String {
    if let Ok(args) = std::env::var("TRAYBAY_WEBVIEW_ARGS") {
        return args;
    }
    // Arguments set for every WebView2 (msedgedriver's remote debugging
    // port, for WebDriver tests) would be replaced by ours: keep them.
    match std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") {
        Ok(given) if !given.trim().is_empty() => format!("{given} {WEBVIEW_ARGS}"),
        _ => WEBVIEW_ARGS.to_string(),
    }
}

#[cfg(windows)]
const WEBVIEW_ARGS: &str = concat!(
    // Tauri's defaults.
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection",
    // A small static page needs no GPU process and one renderer at most.
    " --disable-gpu --in-process-gpu --renderer-process-limit=1",
    " --disable-background-networking",
);

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let started = Instant::now();
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()));
    #[cfg(windows)]
    let builder = builder.additional_browser_args(&webview_args());
    let window = builder
        .title(traybay_core::PRODUCT_NAME)
        .inner_size(WIDTH, START_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(true)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .theme(test_theme())
        .build()?;
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        traybay_platform::window::style_flyout(hwnd.0 as isize);
    }
    // The page's own background, so the first frame after showing matches
    // what the page then draws (style.css: --bg).
    let dark = window.theme().is_ok_and(|t| t == tauri::Theme::Dark);
    let _ = window.set_background_color(Some(if dark {
        tauri::window::Color(0x20, 0x20, 0x20, 0xff)
    } else {
        tauri::window::Color(0xf9, 0xf9, 0xf9, 0xff)
    }));
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        // Only a shown window hides on focus loss: a window still being
        // created can lose a focus it never had, and must still appear.
        WindowEvent::Focused(false)
            if handle
                .get_webview_window(LABEL)
                .is_some_and(|w| w.is_visible().unwrap_or(false)) =>
        {
            handle
                .state::<AppState>()
                .hub
                .lock()
                .unwrap()
                .hidden_by_blur = Some(Instant::now());
            hide(&handle);
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&handle);
        }
        WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(window) = handle.get_webview_window(LABEL)
                && window.is_visible().unwrap_or(false)
            {
                place(&handle, &window, false);
            }
        }
        _ => {}
    });
    info!(
        "The window was created in {} ms",
        started.elapsed().as_millis()
    );
    Ok(window)
}

fn physical(rect: tauri::Rect) -> Rect {
    // The tray reports physical pixels; a logical rectangle is taken at 1x.
    let p = rect.position.to_physical::<i32>(1.0);
    let s = rect.size.to_physical::<i32>(1.0);
    Rect::new(p.x, p.y, s.width, s.height)
}

/// Whether the height limit differs from the one the window was placed with
/// (never on the first snapshot), remembering the new one.
fn limit_changed(last: &mut Option<u32>, limit: u32) -> bool {
    let changed = last.is_some_and(|last| last != limit);
    *last = Some(limit);
    changed
}

/// The window's height in physical pixels for its content and limit (CSS
/// pixels), the most the screen leaves, and whether the content is cut.
fn fitted(content: f64, limit: Option<f64>, scale: f64, room: i32) -> (i32, bool) {
    let wanted = (limited(content, limit) * scale).round() as i32;
    let height = wanted.min(room);
    (height, height < (content * scale).round() as i32)
}

/// The window's height in CSS pixels: the content's, up to the height limit
/// the user chose (D35), never under the 80 px a window needs.
fn limited(content: f64, limit: Option<f64>) -> f64 {
    content.min(limit.map_or(f64::MAX, |l| l.max(80.0)))
}

/// Where the window goes when the tray icon's position is unknown: the corner
/// of the work area by the taskbar. Linux never says where its icon is (an
/// AppIndicator has no rectangle), and its panel is at the top unless the
/// work area shows it elsewhere, so there it is the top right, where GNOME's
/// and most other desktops' indicators are; elsewhere it is the bottom right.
fn fallback_anchor(screen: Rect, work: Rect, linux: bool) -> Rect {
    let bottom_panel = screen.bottom() - work.bottom() > 0
        && work.y == screen.y
        && work.x == screen.x
        && work.right() == screen.right();
    if linux && !bottom_panel {
        // A point, not a pixel: the corner itself is on the right and top
        // edges both, so the top edge (listed first) wins when no panel
        // shows in the work area.
        Rect::new(work.right(), work.y, 0, 0)
    } else {
        Rect::new(work.right(), work.bottom(), 1, 1)
    }
}

/// Sizes the window to its content and places it next to the icon, inside
/// the work area of the icon's monitor.
fn place(app: &AppHandle, window: &WebviewWindow, log: bool) {
    let (mut anchor, content_height) = {
        let state = app.state::<AppState>();
        let hub = state.hub.lock().unwrap();
        (hub.anchor, hub.content_height.unwrap_or(START_HEIGHT))
    };
    let test = test_anchor();
    if let Some((rect, _)) = test {
        anchor = Some(rect);
    }
    let monitors = app.available_monitors().unwrap_or_default();
    let bounds = |m: &tauri::Monitor| {
        Rect::new(
            m.position().x,
            m.position().y,
            m.size().width as i32,
            m.size().height as i32,
        )
    };
    let monitor = anchor
        .and_then(|a| {
            let (cx, cy) = (a.x + a.width / 2, a.y + a.height / 2);
            monitors
                .iter()
                .find(|m| bounds(m).contains(cx, cy))
                .cloned()
        })
        .or_else(|| app.primary_monitor().ok().flatten())
        .or_else(|| monitors.first().cloned());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor();
    let screen = bounds(&monitor);
    let area = monitor.work_area();
    let work = test.and_then(|(_, work)| work).unwrap_or(Rect::new(
        area.position.x,
        area.position.y,
        area.size.width as i32,
        area.size.height as i32,
    ));
    // Without an icon (no tray rectangle: never on Linux, and before the
    // first click elsewhere): a corner of the work area (`fallback_anchor`).
    let anchor = anchor.unwrap_or(fallback_anchor(screen, work, cfg!(target_os = "linux")));
    let width = (WIDTH * scale).round() as i32;
    // As tall as the content, up to the height-limit setting (D35); the
    // window's own scroll area takes the rest.
    let limit = app
        .state::<AppState>()
        .latest()
        .map(|s| f64::from(s.settings.window_height_px));
    let wanted = (limited(content_height, limit) * scale).round() as i32;
    // What users see is the visible frame: the inner size plus any border
    // the OS draws, inside invisible resize borders (Windows). Place that.
    let insets = frame_insets(window);
    let border = |outer: i32, inner: i32| (outer - inner).max(0);
    let (extra_w, extra_h) = match (insets, window.outer_size(), window.inner_size()) {
        (Some((l, t, r, b)), Ok(o), Ok(i)) => (
            border(o.width as i32 - l - r, i.width as i32),
            border(o.height as i32 - t - b, i.height as i32),
        ),
        _ => (0, 0),
    };
    let room = placement::place(
        width + extra_w,
        wanted + extra_h,
        anchor,
        screen,
        work,
        placement::GAP,
    )
    .max_height
        - extra_h;
    let (height, clipped) = fitted(content_height, limit, scale, room);
    let _ = window.set_size(PhysicalSize::new(width as u32, height as u32));
    let spot = placement::place(
        width + extra_w,
        height + extra_h,
        anchor,
        screen,
        work,
        placement::GAP,
    );
    let (left, top) = insets.map(|(l, t, _, _)| (l, t)).unwrap_or((0, 0));
    let _ = window.set_position(PhysicalPosition::new(spot.x - left, spot.y - top));
    let _ = window.emit_to(LABEL, "fit", clipped);
    if log {
        info!(
            "The window opens at {},{} ({}x{}, scale {scale}) by the {:?} taskbar; icon at {},{} ({}x{}), work area {},{} ({}x{})",
            spot.x,
            spot.y,
            width + extra_w,
            height + extra_h,
            spot.edge,
            anchor.x,
            anchor.y,
            anchor.width,
            anchor.height,
            work.x,
            work.y,
            work.width,
            work.height
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window grows with its content up to the chosen height, then scrolls.
    #[test]
    fn the_window_stops_growing_at_the_height_limit() {
        assert_eq!(limited(300.0, Some(400.0)), 300.0);
        assert_eq!(limited(700.0, Some(400.0)), 400.0);
        assert_eq!(limited(700.0, Some(600.0)), 600.0);
        assert_eq!(limited(700.0, None), 700.0);
        assert_eq!(limited(700.0, Some(0.0)), 80.0);
    }

    /// A taller limit chosen while the window is open places it again, and the
    /// window grows to the new limit; the same limit again does nothing.
    #[test]
    fn a_new_height_limit_resizes_an_open_window_whose_content_is_taller() {
        let mut last = None;
        assert!(
            !limit_changed(&mut last, 400),
            "the first snapshot only notes it"
        );
        let content = 700.0;
        assert_eq!(fitted(content, Some(400.0), 1.0, 1000), (400, true));
        assert!(limit_changed(&mut last, 600));
        assert_eq!(fitted(content, Some(600.0), 1.0, 1000), (600, true));
        assert_eq!(
            fitted(content, Some(600.0), 2.0, 1000),
            (1000, true),
            "the screen has less room"
        );
        assert!(!limit_changed(&mut last, 600));
        // Content under the limit is not cut.
        assert_eq!(fitted(300.0, Some(600.0), 1.0, 1000), (300, false));
    }

    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);
    const W: i32 = 380;
    const H: i32 = 500;

    fn spot(work: Rect, linux: bool) -> placement::Placement {
        let anchor = fallback_anchor(SCREEN, work, linux);
        placement::place(W, H, anchor, SCREEN, work, placement::GAP)
    }

    /// GNOME's top bar: the window opens at the top right of the work area,
    /// under the bar, whether or not the work area shows the bar.
    #[test]
    fn linux_without_an_icon_opens_at_the_top_right_under_the_bar() {
        for work in [Rect::new(0, 32, 1920, 1048), SCREEN] {
            let p = spot(work, true);
            assert_eq!(p.edge, placement::Edge::Top, "{work:?}");
            assert_eq!(p.x + W, work.right() - placement::GAP, "{work:?}");
            assert!(p.y >= work.y + placement::GAP, "{work:?}");
            assert!(p.y <= work.y + 6, "right under the bar: {p:?}");
        }
    }

    /// A panel at the bottom (KDE's default) keeps the bottom-right corner.
    #[test]
    fn linux_with_a_bottom_panel_and_other_systems_keep_the_bottom_right() {
        let work = Rect::new(0, 0, 1920, 1032);
        for (work, linux) in [(work, true), (work, false), (SCREEN, false)] {
            let p = spot(work, linux);
            assert_eq!(p.edge, placement::Edge::Bottom, "{work:?} {linux}");
            assert_eq!(p.x + W, work.right() - placement::GAP);
            assert_eq!(p.y + H, work.bottom() - placement::GAP);
        }
    }
}

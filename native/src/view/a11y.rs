//! What a screen reader gets from each view: the window's accessibility
//! tree (roles, names, states), read from Slint's element tree, which is the
//! tree Slint hands to UI Automation, VoiceOver and AT-SPI.
//!
//! Tests only. The Windows test of the live UI Automation tree is
//! `uia` below.
#![cfg(test)]

use i_slint_backend_testing::{AccessibleLiveness, AccessibleRole, ElementHandle, ElementRoot};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, SharedString};

use super::gallery::{Font, Look, VIEWS, ViewWindow, view_window};
use super::router::{Models, Shot};

/// One element a screen reader sees: it has a role other than `none`.
#[derive(Debug, Clone)]
pub struct Node {
    pub role: AccessibleRole,
    pub label: SharedString,
    pub description: SharedString,
    pub enabled: bool,
    pub checkable: bool,
    pub checked: bool,
    pub type_name: SharedString,
    pub live: Option<AccessibleLiveness>,
    /// Where it is in the window, logical pixels (top, bottom).
    pub top: f32,
    pub bottom: f32,
}

/// Every element of the window with a role, in tree order.
pub fn nodes(w: &ViewWindow) -> Vec<Node> {
    let mut out = Vec::new();
    for e in w.ui.root_element().query_descendants().find_all() {
        let Some(role) = e.accessible_role() else {
            continue;
        };
        if role == AccessibleRole::None {
            continue;
        }
        out.push(node(&e, role));
    }
    out
}

fn node(e: &ElementHandle, role: AccessibleRole) -> Node {
    let pos = e.absolute_position();
    let size = e.size();
    Node {
        role,
        label: e.accessible_label().unwrap_or_default(),
        description: e.accessible_description().unwrap_or_default(),
        enabled: e.accessible_enabled().unwrap_or(true),
        checkable: e.accessible_checkable().unwrap_or(false),
        checked: e.accessible_checked().unwrap_or(false),
        type_name: e.type_name().unwrap_or_default(),
        live: e.accessible_live_region(),
        top: pos.y,
        bottom: pos.y + size.height,
    }
}

/// A view's window drawn once, as the window shows it.
pub fn drawn(view: crate::ui::View, shot: &Shot, look: Look) -> ViewWindow {
    let w = view_window(view, shot, look, Font::Test).unwrap();
    w.draw().unwrap();
    w
}

/// Presses and releases a key in `w`, then draws.
#[allow(dead_code)]
pub fn key(w: &ViewWindow, k: slint::platform::Key) {
    let text: SharedString = k.into();
    w.window
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.window.dispatch_event(WindowEvent::KeyReleased { text });
    w.draw().unwrap();
}

/// Every view in every state gives a screen reader a title, names for every
/// control and group, and states for what has one.
#[test]
fn every_view_names_everything_a_screen_reader_reaches() {
    for (name, view, shots) in VIEWS {
        for shot in *shots {
            let what = format!("{name} / {}", shot.state);
            let w = drawn(*view, shot, Look::Light);
            let tree = nodes(&w);
            // The view's title: the window's first element, then the title
            // bar says the same.
            let first = tree.first().unwrap_or_else(|| panic!("{what}: empty tree"));
            assert_eq!(first.role, AccessibleRole::Groupbox, "{what}");
            assert!(!first.label.is_empty(), "{what}: the view has no title");
            let bars: Vec<_> = tree
                .iter()
                .filter(|n| n.role == AccessibleRole::WindowTitleBar)
                .collect();
            assert_eq!(bars.len(), 1, "{what}: one title bar");
            assert_eq!(bars[0].label, first.label, "{what}: the title bar's name");
            for n in &tree {
                // The live region that announces "Copied" is empty until
                // there is something to say (`the_copy_result_is_announced`).
                let announcer = n.role == AccessibleRole::Text && n.type_name == "Rectangle";
                if !announcer {
                    assert!(
                        !n.label.trim().is_empty(),
                        "{what}: a {:?} ({}) at {}..{} has no name",
                        n.role,
                        n.type_name,
                        n.top,
                        n.bottom
                    );
                }
                match n.role {
                    AccessibleRole::Switch => {
                        assert!(n.checkable, "{what}: switch {:?} says no state", n.label)
                    }
                    AccessibleRole::Image => {
                        // Decorative pictures are hidden; the only picture
                        // left is a chart, and it says what it shows.
                        assert_eq!(n.type_name, "Chart", "{what}: image {:?}", n.label);
                        assert!(n.label.contains(" at most "), "{what}: chart {:?}", n.label);
                    }
                    _ => {}
                }
            }
            w.ui.hide().unwrap();
        }
    }
}

/// The controls a screen reader lists (enabled buttons and switches) are the
/// controls Tab stops at, so nothing that acts is out of the keyboard's
/// reach and nothing takes the focus unnamed. A group the arrow keys move
/// within is one Tab stop (Window height, the only one). Views whose list
/// scrolls in the shot (`Stops::bottom > 0`) are skipped: Slint's element
/// tree holds only what is inside the window, so it lists less than Tab
/// reaches there. The tests of each view walk those with `tab_through`.
#[test]
fn tab_stops_match_the_controls_a_screen_reader_lists() {
    let mut checked = 0;
    for (name, view, shots) in VIEWS {
        // Five states of each view keep the test short; the keyboard walk
        // of every state is the views' own tests.
        for shot in shots.iter().take(5) {
            let what = format!("{name} / {}", shot.state);
            let w = drawn(*view, shot, Look::Light);
            let tree = nodes(&w);
            w.ui.hide().unwrap();
            let stops = super::gallery::tests::tab_through(*view, shot);
            if stops.bottom > 0.0 {
                continue;
            }
            let listed = tree
                .iter()
                .filter(|n| matches!(n.role, AccessibleRole::Button | AccessibleRole::Switch))
                .filter(|n| n.enabled)
                .count();
            let group = tree
                .iter()
                .filter(|n| n.type_name == "HeightChoice" && n.enabled)
                .count();
            let views = tree
                .iter()
                .filter(|n| n.type_name == "ViewChoice" && n.enabled)
                .count();
            let updates = tree
                .iter()
                .filter(|n| n.type_name == "UpdateChoice" && n.enabled)
                .count();
            // Window height's three choices are one Tab stop, View's two are
            // another, and Updates' three (D72) a third; no other group.
            assert!(group == 0 || group == 3, "{what}: {group} height choices");
            assert!(views == 0 || views == 2, "{what}: {views} view choices");
            assert!(
                updates == 0 || updates == 3,
                "{what}: {updates} update choices"
            );
            let expected = listed
                - group.saturating_sub(1)
                - views.saturating_sub(1)
                - updates.saturating_sub(1);
            assert_eq!(
                stops.in_bars + stops.in_list,
                expected,
                "{what}: Tab stops and listed controls differ"
            );
            checked += 1;
        }
    }
    assert!(checked >= CHECKED, "only {checked} shots checked");
}

/// How many of the first five shots of each view do not scroll: the number the
/// tab-stop test must check, so a regression that skips more fails it.
const CHECKED: usize = 23;

/// Copy status announces its result: a polite live region with real bounds
/// (a zero-size node can be dropped by UI Automation), empty until there is a
/// result. The Windows test below finds the same words in the live tree.
#[test]
fn the_copy_result_is_announced() {
    let shot = super::details::SHOTS
        .iter()
        .find(|s| s.state == "healthy")
        .unwrap();
    let w = drawn(crate::ui::View::Details, shot, Look::Light);
    let announcer = |w: &ViewWindow| {
        let found: Vec<_> = nodes(w)
            .into_iter()
            .filter(|n| n.role == AccessibleRole::Text && n.type_name == "Rectangle")
            // The table's rows are Rectangles too; the region is 1 px.
            .filter(|n| n.bottom - n.top <= 1.0)
            .collect();
        assert_eq!(found.len(), 1, "one live region");
        found.into_iter().next().unwrap()
    };
    assert_eq!(announcer(&w).label, "");
    for words in ["Copied", "Could not copy"] {
        w.ui.details().set_copied(words.into());
        w.draw().unwrap();
        let n = announcer(&w);
        assert_eq!(n.label, words);
        assert_eq!(n.live, Some(AccessibleLiveness::Polite));
        assert!(n.bottom - n.top == 1.0, "bounds {}..{}", n.top, n.bottom);
    }
    w.ui.hide().unwrap();
}

/// The panel's "Pinned" switch has a name and says whether it is on, in
/// both states (D43).
#[test]
fn the_panels_pinned_switch_has_a_name_and_a_state() {
    for (state, on) in [("whole", true), ("unpinned", false)] {
        let shot = super::panel::SHOTS
            .iter()
            .find(|s| s.state == state)
            .unwrap();
        let w = drawn(crate::ui::View::Panel, shot, Look::Light);
        let found: Vec<Node> = nodes(&w)
            .into_iter()
            .filter(|n| n.role == AccessibleRole::Switch && n.label.starts_with("Pinned"))
            .collect();
        w.ui.hide().unwrap();
        assert_eq!(found.len(), 1, "{state}: {found:?}");
        assert!(found[0].checkable && found[0].enabled, "{found:?}");
        assert_eq!(found[0].checked, on, "{state}");
    }
}

/// Prints the tree of every shot: `TRAYBAY_A11Y_DUMP=1 cargo test a11y_dump -- --nocapture`.
#[test]
fn a11y_dump() {
    if std::env::var_os("TRAYBAY_A11Y_DUMP").is_none() {
        return;
    }
    for (name, view, shots) in VIEWS {
        for shot in *shots {
            let w = drawn(*view, shot, Look::Light);
            println!("== {name} / {}", shot.state);
            for n in nodes(&w) {
                println!(
                    "{:>7.1} {:>7.1} {:?} [{}] {:?} d={:?} en={} ck={}/{}",
                    n.top,
                    n.bottom,
                    n.role,
                    n.type_name,
                    n.label,
                    n.description,
                    n.enabled,
                    n.checkable,
                    n.checked
                );
            }
            w.ui.hide().unwrap();
        }
    }
}

/// The live window's UI Automation tree on Windows: what Narrator reads.
///
/// The shell's real window (the winit backend, off screen, owned by a hidden
/// window and never activated, as `main.rs` creates it) shows a few states of
/// each view in turn, and a client thread reads the window's tree through UI
/// Automation, the way a screen reader does. For each state the view's title
/// is in the tree, and each enabled button or switch of Slint's own tree is
/// in it by name: a button the keyboard can focus, a switch that says
/// whether it is on, the same as Slint says. Details with a copy result also
/// has the result's words in the tree (the live region); Settings is read
/// with its toggles all on and all off.
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "a test client of UI Automation's COM interfaces; the product's OS calls are in traybay-platform (D11)"
)]
mod uia {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use i_slint_backend_testing::{AccessibleRole, ElementRoot};
    use slint::ComponentHandle;
    use traybay_core::model::HostSnapshot;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTogglePattern,
        ToggleState_On, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_TogglePatternId,
    };

    use crate::ui::{FlyoutWindow, Nav};
    use crate::view::gallery::{VIEWS, fixture};
    use crate::view::router::{self, Models, Router};
    use crate::view::theme;

    /// One state of a view to read: the shot it starts from, a change to the
    /// snapshot, and a copy result for Details.
    struct Case {
        view: &'static str,
        state: &'static str,
        edit: Option<fn(&mut HostSnapshot)>,
        copied: &'static str,
    }

    const fn case(view: &'static str, state: &'static str) -> Case {
        Case {
            view,
            state,
            edit: None,
            copied: "",
        }
    }

    fn toggles_on(s: &mut HostSnapshot) {
        s.settings.notifications = true;
        s.settings.update_mode = "auto".into();
        s.settings.update_notifications = true;
        s.settings.compact = true;
        s.settings.update_channel = "beta".into();
    }

    fn toggles_off(s: &mut HostSnapshot) {
        s.settings.notifications = false;
        s.settings.update_mode = "off".into();
        s.settings.update_notifications = false;
        s.settings.compact = false;
        s.settings.update_channel = "stable".into();
    }

    fn cases() -> Vec<Case> {
        vec![
            case("view-hub", "busy"),
            case("view-hub", "trouble"),
            case("view-hub", "empty"),
            case("view-all-apps", "pinned"),
            case("view-all-apps", "healthy"),
            case("view-panel", "busy"),
            case("view-panel", "off"),
            case("view-panel", "memory-on"),
            case("view-panel", "unpinned"),
            case("view-details", "healthy"),
            Case {
                copied: "Copied",
                ..case("view-details", "healthy")
            },
            Case {
                copied: "Could not copy",
                ..case("view-details", "warnings")
            },
            Case {
                edit: Some(toggles_on),
                ..case("view-settings", "busy")
            },
            Case {
                edit: Some(toggles_off),
                ..case("view-settings", "busy")
            },
            case("view-about", "release"),
            case("view-history", "app"),
        ]
    }

    /// One control of the UI Automation tree.
    struct Ctl {
        name: String,
        /// The keyboard can focus it, or it is a switch that says whether it
        /// is on (Slint 1.19 gives a switch no Focus action, so UI
        /// Automation calls it not focusable, and Tab reaches it all the
        /// same: `tab_stops_match_...`).
        reached: bool,
        /// The toggle state, for a control that has one.
        on: Option<bool>,
    }

    /// What the client thread found for one case.
    struct Found {
        what: String,
        /// The view's title as the shell says it.
        shown: String,
        controls: Vec<Ctl>,
        /// Every name in the tree, of any kind of element.
        all: Vec<String>,
        /// What Slint's own tree lists as enabled buttons and switches, and
        /// whether a switch is on.
        expected: Vec<(String, Option<bool>)>,
        copied: &'static str,
    }

    /// What the UI thread says about the window.
    #[derive(Default)]
    struct Said {
        title: String,
        controls: Vec<(String, Option<bool>)>,
    }

    fn hwnd(window: &slint::Window) -> Option<isize> {
        use slint::winit_030::WinitWindowAccessor;
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        window
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                _ => None,
            })
            .flatten()
    }

    /// Every element under `el`: each name goes in `all`; each button or
    /// check box (what a switch is) goes in `out`.
    fn controls(
        uia: &IUIAutomation,
        el: &IUIAutomationElement,
        depth: usize,
        out: &mut Vec<Ctl>,
        all: &mut Vec<String>,
    ) {
        let Ok(walker) = (unsafe { uia.RawViewWalker() }) else {
            return;
        };
        let mut child = unsafe { walker.GetFirstChildElement(el) }.ok();
        while let Some(c) = child {
            let kind = unsafe { c.CurrentControlType() }.unwrap_or_default();
            let name = unsafe { c.CurrentName() }
                .map(|n| n.to_string())
                .unwrap_or_default();
            if !name.is_empty() {
                all.push(name.clone());
            }
            if kind == UIA_ButtonControlTypeId || kind == UIA_CheckBoxControlTypeId {
                let focusable = unsafe { c.CurrentIsKeyboardFocusable() }
                    .map(|b| b.as_bool())
                    .unwrap_or(false);
                let on = unsafe {
                    c.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                }
                .ok()
                .and_then(|t| unsafe { t.CurrentToggleState() }.ok())
                .map(|state| state == ToggleState_On);
                out.push(Ctl {
                    name,
                    reached: focusable || on.is_some(),
                    on,
                });
            }
            if depth < 40 {
                controls(uia, &c, depth + 1, out, all);
            }
            child = unsafe { walker.GetNextSiblingElement(&c) }.ok();
        }
    }

    /// Slint's own tree for the window, read on the UI thread.
    fn listed(ui: &FlyoutWindow) -> Vec<(String, Option<bool>)> {
        ui.root_element()
            .query_descendants()
            .find_all()
            .into_iter()
            .filter(|e| {
                matches!(
                    e.accessible_role(),
                    Some(AccessibleRole::Button | AccessibleRole::Switch)
                )
            })
            .filter(|e| e.accessible_enabled().unwrap_or(true))
            .filter_map(|e| {
                let on = e
                    .accessible_checkable()
                    .unwrap_or(false)
                    .then(|| e.accessible_checked().unwrap_or(false));
                Some((e.accessible_label()?.to_string(), on))
            })
            .collect()
    }

    #[test]
    fn the_live_ui_automation_tree_names_every_control() {
        let owner = traybay_platform::window::create_owner();
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .with_winit_window_attributes_hook(move |attributes| {
                use slint::winit_030::winit::dpi::PhysicalPosition;
                use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
                let attributes = attributes
                    .with_active(false)
                    .with_resizable(false)
                    .with_decorations(false)
                    .with_skip_taskbar(true)
                    .with_position(PhysicalPosition::new(-32000, -32000));
                match owner {
                    Some(owner) => attributes.with_owner_window(owner),
                    None => attributes,
                }
            })
            .select()
            .unwrap();
        let ui = FlyoutWindow::new().unwrap();
        router::wire(&ui);
        ui.show().unwrap();
        // The native window exists once the event loop runs.
        let (hwnd_tx, hwnd_rx) = mpsc::channel::<isize>();
        let (found_tx, found_rx) = mpsc::channel::<Found>();
        let (ask_tx, ask_rx) = mpsc::channel::<(Option<usize>, mpsc::Sender<Said>)>();
        let all_cases = cases();
        let count = all_cases.len();
        let names: Vec<(String, &'static str)> = all_cases
            .iter()
            .map(|c| (format!("{} / {}", c.view, c.state), c.copied))
            .collect();
        // The client: asks the UI thread to show a case, then reads the tree.
        let client = std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let handle = hwnd_rx
                    .recv_timeout(Duration::from_secs(20))
                    .expect("a native window");
                unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
                let uia: IUIAutomation =
                    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
                        .unwrap();
                for (i, (what, copied)) in names.iter().enumerate() {
                    let ask = |which: Option<usize>| {
                        let (reply_tx, reply_rx) = mpsc::channel();
                        ask_tx.send((which, reply_tx)).unwrap();
                        reply_rx.recv_timeout(Duration::from_secs(20)).unwrap()
                    };
                    // Show the case, let it lay out, then ask what Slint lists.
                    ask(Some(i));
                    std::thread::sleep(Duration::from_millis(300));
                    let said = ask(None);
                    // The tree follows the view a moment later: read it until
                    // it has every control Slint lists, in the state it lists.
                    let start = Instant::now();
                    let (controls_found, all) = loop {
                        let root = unsafe {
                            uia.ElementFromHandle(windows::Win32::Foundation::HWND(
                                handle as *mut _,
                            ))
                        }
                        .unwrap();
                        let mut found = Vec::new();
                        let mut all = Vec::new();
                        controls(&uia, &root, 0, &mut found, &mut all);
                        let ready = said.controls.iter().all(|(w, on)| {
                            found
                                .iter()
                                .any(|c| &c.name == w && c.reached && (on.is_none() || c.on == *on))
                        }) && (copied.is_empty() || all.iter().any(|n| n == copied));
                        if ready || start.elapsed() > Duration::from_secs(10) {
                            break (found, all);
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    };
                    found_tx
                        .send(Found {
                            what: what.clone(),
                            shown: said.title,
                            controls: controls_found,
                            all,
                            expected: said.controls,
                            copied,
                        })
                        .unwrap();
                }
            }));
            // The loop ends whatever happened here.
            slint::invoke_from_event_loop(|| {
                slint::quit_event_loop().ok();
            })
            .ok();
            if let Err(e) = result {
                std::panic::resume_unwind(e);
            }
        });
        // The UI thread: shows the case asked for and says what Slint lists.
        let weak = ui.as_weak();
        let timer = slint::Timer::default();
        let mut sent = false;
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(20),
            move || {
                let ui = weak.unwrap();
                if !sent && let Some(handle) = hwnd(ui.window()) {
                    hwnd_tx.send(handle).ok();
                    sent = true;
                }
                let Ok((which, reply)) = ask_rx.try_recv() else {
                    return;
                };
                let Some(i) = which else {
                    reply
                        .send(Said {
                            title: ui.global::<Nav>().get_title().to_string(),
                            controls: listed(&ui),
                        })
                        .ok();
                    return;
                };
                let c = &all_cases[i];
                let (_, view, shots) = VIEWS.iter().find(|(n, _, _)| *n == c.view).unwrap();
                let shot = shots.iter().find(|s| s.state == c.state).unwrap();
                let mut snapshot = fixture(shot.fixture).unwrap();
                snapshot.settings.compact = shot.compact;
                if let Some(edit) = c.edit {
                    edit(&mut snapshot);
                }
                let mut router = Router::default();
                router.open_at(*view, shot.app);
                // No stage: some need the pictures' headless platform.
                router.warnings = Some(Vec::new());
                theme::apply_settings(&ui.global::<crate::ui::Theme>(), &snapshot.settings);
                // Tall enough for the whole view: Slint's tree holds what is in
                // the window, not what is scrolled out of it.
                ui.window().set_size(slint::LogicalSize::new(380.0, 3000.0));
                router.fill(&ui, &snapshot);
                crate::view::session::arrived(&ui);
                ui.details().set_copied(c.copied.into());
                reply.send(Said::default()).ok();
            },
        );
        slint::run_event_loop().unwrap();
        client.join().unwrap();
        let mut seen = 0;
        let mut problems = Vec::new();
        while let Ok(found) = found_rx.try_recv() {
            seen += 1;
            let what = &found.what;
            let names: Vec<&str> = found.controls.iter().map(|c| c.name.as_str()).collect();
            if found.controls.iter().any(|c| c.name.trim().is_empty()) {
                problems.push(format!("{what}: an unnamed control"));
            }
            if !found.all.contains(&found.shown) {
                problems.push(format!(
                    "{what}: the view's title {:?} is not in the tree {:?}",
                    found.shown, found.all
                ));
            }
            if !found.copied.is_empty() && !found.all.iter().any(|n| n == found.copied) {
                problems.push(format!("{what}: {:?} is not announced", found.copied));
            }
            for (want, on) in &found.expected {
                let ok = found
                    .controls
                    .iter()
                    .any(|c| &c.name == want && c.reached && (on.is_none() || c.on == *on));
                if !ok {
                    problems.push(format!(
                        "{what}: {want:?} (on: {on:?}) is not a keyboard-reachable control in the same state in the tree {names:?}"
                    ));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        assert_eq!(seen, count, "every case was read");
    }
}

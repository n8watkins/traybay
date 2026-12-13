//! About Traybay (the version line at the end of `Settings.tsx`, on a view
//! of its own; lane: settings and about, which owns this file,
//! `ui/views/about.slint`, `ui/views/about-model.slint` and
//! `native/tests/goldens/view-about/`): the version, and the release page
//! while an update names one.
#![forbid(unsafe_code)]

use super::intent::{self, HostTarget, Intent};
use super::router::{Ctx, Models};
use crate::ui::KeyValue;
use slint::{ModelRc, VecModel};
use std::rc::Rc;
use traybay_core::model::HostSnapshot;

/// The view's golden images (`router::Shot`).
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    // No update: the version alone.
    super::router::Shot::of("busy", "busy"),
    // An update that names its release page.
    super::router::Shot::of("release", "updating"),
    // The same in Compact rows.
    super::router::Shot {
        compact: true,
        ..super::router::Shot::of("compact", "updating")
    },
];

/// The link's words while an update names a release page, else nothing.
pub fn release_text(snapshot: &traybay_core::model::HostSnapshot) -> &'static str {
    if snapshot.update.url.is_some() {
        "Release page"
    } else {
        ""
    }
}

pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let m = ui.about();
    m.set_version_line(format!("{} {}", super::PRODUCT, ctx.snapshot.version).into());
    m.set_release_text(release_text(ctx.snapshot).into());
    m.set_facts(ModelRc::from(Rc::new(VecModel::from(facts(ctx.snapshot)))));
}

/// What Traybay itself costs right now (this app, and its window while it
/// has one) and the pressure it last sent to the apps: the rows of
/// `details::overall` that have no place on the hub.
pub fn facts(s: &HostSnapshot) -> Vec<KeyValue> {
    super::details::overall(s)
        .into_iter()
        .filter(|kv| {
            matches!(
                kv.key.as_str(),
                "This app" | "This window" | "Pressure sent"
            )
        })
        .collect()
}

pub fn wire(ui: &dyn Models) {
    ui.about()
        .on_open_release(|| intent::send(Intent::OpenHost(HostTarget::ReleasePage)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::gallery::tests::tab_through;
    use crate::view::gallery::{Font, Look, view_window};
    use crate::view::router::Shot;
    use slint::ComponentHandle;

    fn shot(state: &str) -> &'static Shot {
        SHOTS.iter().find(|s| s.state == state).unwrap()
    }

    #[test]
    fn it_says_the_version_and_links_the_release_page_only_when_there_is_one() {
        let w = view_window(
            crate::ui::View::About,
            shot("busy"),
            Look::Light,
            Font::Test,
        )
        .unwrap();
        let m = w.ui.about();
        assert_eq!(
            m.get_version_line(),
            format!("Traybay {}", w.snapshot.version)
        );
        assert_eq!(m.get_release_text(), "");
        w.ui.hide().unwrap();
        let w = view_window(
            crate::ui::View::About,
            shot("release"),
            Look::Light,
            Font::Test,
        )
        .unwrap();
        assert_eq!(w.ui.about().get_release_text(), "Release page");
        w.ui.hide().unwrap();
    }

    #[test]
    fn the_title_says_the_product_and_every_control_takes_the_focus() {
        let stops = tab_through(crate::ui::View::About, shot("release"));
        // Close and Done, and the release link.
        assert_eq!(stops.in_bars, 2, "{stops:?}");
        assert!(stops.in_list >= 1, "{stops:?}");
    }
}

//! Resource alerts per app (plan 3.5): memory over the user's warning for
//! `sustainSeconds` is attention, over the user's maximum for 10 s is a
//! problem, CPU over its warning for 2 minutes is attention. Recovery needs
//! the figure 10% below the threshold for 10 s. A problem notifies once per
//! episode; CPU never notifies, it only colors the row.
//!
//! Memory alerts are the user's alone (D38): without a setting an app has
//! no memory warning and no memory problem, whatever its manifest says. The
//! manifest's `warnMb` is only the value suggested when the user turns a
//! warning on ([`suggested_warning_mb`]).

use chrono::{DateTime, Duration, Utc};
use traybay_contract::manifest::Budget as ManifestBudget;

use crate::model::LevelName;
use crate::settings::BudgetOverride;

/// The thresholds in force for one app. A memory threshold that is `None`
/// is off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    pub warn_mb: Option<f64>,
    pub max_mb: Option<f64>,
    pub cpu_warn_percent: f64,
    pub sustain_seconds: i64,
}

/// The memory warning the app's manifest suggests (`budget.warnMb`), shown
/// when the user turns a warning on; never in force by itself (D38). One the
/// host would refuse as a setting (below 16 MB, above 1 TB) is not offered.
pub fn suggested_warning_mb(manifest: Option<&ManifestBudget>) -> Option<u64> {
    manifest
        .and_then(|b| b.warn_mb)
        .filter(|mb| crate::settings::MEMORY_WARNING_MB.contains(mb))
}

impl Budget {
    /// Memory: the user's setting only. CPU and the sustain time: the user's
    /// override over the manifest's budget over the defaults.
    pub fn resolve(manifest: Option<&ManifestBudget>, user: Option<&BudgetOverride>) -> Budget {
        let pick_u32 = |u: Option<u32>, m: Option<u32>, d: u32| u.or(m).unwrap_or(d);
        Budget {
            warn_mb: user.and_then(|b| b.warn_mb).map(|mb| mb as f64),
            max_mb: user.and_then(|b| b.max_mb).map(|mb| mb as f64),
            cpu_warn_percent: pick_u32(
                user.and_then(|b| b.cpu_warn_percent),
                manifest.and_then(|b| b.cpu_warn_percent),
                ManifestBudget::DEFAULT_CPU_WARN_PERCENT,
            ) as f64,
            sustain_seconds: pick_u32(
                user.and_then(|b| b.sustain_seconds),
                manifest.and_then(|b| b.sustain_seconds),
                60,
            ) as i64,
        }
    }
}

pub const HOLD_SECONDS: i64 = 10;
pub const CPU_SUSTAIN_SECONDS: i64 = 120;
const RECOVER: f64 = 0.9;

/// One condition held over time.
#[derive(Debug, Clone, Default)]
struct Held {
    on: bool,
    since: Option<DateTime<Utc>>,
}

impl Held {
    /// `over` with the threshold as it is; `clear` with the recovery margin.
    fn step(&mut self, over: bool, clear: bool, enter: Duration, now: DateTime<Utc>) {
        let target = if self.on { !clear } else { over };
        if target == self.on {
            self.since = None;
            return;
        }
        let since = *self.since.get_or_insert(now);
        let dwell = if target {
            enter
        } else {
            Duration::seconds(HOLD_SECONDS)
        };
        if now - since >= dwell {
            self.on = target;
            self.since = None;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AlertState {
    warn: Held,
    max: Held,
    cpu: Held,
    notified: bool,
    /// The memory of the last sample, for [`AlertState::rethreshold`].
    memory_mb: Option<f64>,
}

/// What the alerts say now.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub level: LevelName,
    pub text: Option<String>,
    /// A notification to show now (once per episode).
    pub notify: Option<String>,
}

/// A threshold in words: "500 MB", "1 GB", "1.5 GB" (GB from 1024 MB, as
/// the panel's choices say it).
pub fn mb_text(mb: f64) -> String {
    if mb >= 1024.0 {
        let gb = mb / 1024.0;
        if mb % 1024.0 == 0.0 {
            format!("{gb:.0} GB")
        } else {
            format!("{gb:.1} GB")
        }
    } else {
        format!("{mb:.0} MB")
    }
}

impl AlertState {
    pub fn step(
        &mut self,
        memory_mb: Option<f64>,
        cpu_percent: Option<f64>,
        budget: &Budget,
        now: DateTime<Utc>,
    ) -> Alert {
        let mem = memory_mb.unwrap_or(0.0);
        // A threshold turned off ends its episode at once.
        match budget.max_mb {
            Some(max) => self.max.step(
                mem > max,
                mem < max * RECOVER,
                Duration::seconds(HOLD_SECONDS),
                now,
            ),
            None => self.max = Held::default(),
        }
        match budget.warn_mb {
            Some(warn) => self.warn.step(
                mem > warn,
                mem < warn * RECOVER,
                Duration::seconds(budget.sustain_seconds.max(HOLD_SECONDS)),
                now,
            ),
            None => self.warn = Held::default(),
        }
        if let Some(cpu) = cpu_percent {
            self.cpu.step(
                cpu > budget.cpu_warn_percent,
                cpu < budget.cpu_warn_percent * RECOVER,
                Duration::seconds(CPU_SUSTAIN_SECONDS),
                now,
            );
        }
        self.memory_mb = Some(mem);
        self.report(budget)
    }

    /// The user changed the thresholds between two samples: a memory
    /// threshold turned off, or moved above the last measured figure, ends
    /// its episode now rather than at the next sample and its 10 s recovery
    /// hold; one that is newly crossed waits for the samples as usual.
    pub fn rethreshold(&mut self, budget: &Budget) -> Alert {
        let mem = self.memory_mb.unwrap_or(0.0);
        for (held, threshold) in [
            (&mut self.max, budget.max_mb),
            (&mut self.warn, budget.warn_mb),
        ] {
            if threshold.is_none_or(|t| held.on && mem <= t) {
                *held = Held::default();
            }
        }
        self.report(budget)
    }

    /// What the held conditions say under `budget`.
    fn report(&mut self, budget: &Budget) -> Alert {
        let (level, text) = if let (true, Some(max)) = (self.max.on, budget.max_mb) {
            (
                LevelName::Problem,
                Some(format!("Over its {} limit", mb_text(max))),
            )
        } else if let (true, Some(warn)) = (self.warn.on, budget.warn_mb) {
            (
                LevelName::Attention,
                Some(format!("Over its {} warning", mb_text(warn))),
            )
        } else if self.cpu.on {
            (
                LevelName::Attention,
                Some(format!(
                    "CPU over {:.0}% for 2 minutes",
                    budget.cpu_warn_percent
                )),
            )
        } else {
            (LevelName::Ok, None)
        };
        let notify = if level == LevelName::Problem && !self.notified {
            self.notified = true;
            text.clone()
        } else {
            None
        };
        if level == LevelName::Ok {
            self.notified = false;
        }
        Alert {
            level,
            text,
            notify,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + s, 0).unwrap()
    }

    fn budget() -> Budget {
        Budget {
            warn_mb: Some(500.0),
            max_mb: Some(1000.0),
            cpu_warn_percent: 50.0,
            sustain_seconds: 60,
        }
    }

    fn manifest() -> ManifestBudget {
        ManifestBudget {
            warn_mb: Some(900),
            max_mb: Some(1600),
            cpu_warn_percent: None,
            sustain_seconds: Some(30),
        }
    }

    /// No setting: no memory warning and no memory problem, with or without
    /// a manifest budget; CPU keeps its default.
    #[test]
    fn without_a_user_setting_memory_has_no_threshold() {
        let d = Budget::resolve(None, None);
        assert_eq!((d.warn_mb, d.max_mb), (None, None));
        assert_eq!((d.cpu_warn_percent, d.sustain_seconds), (50.0, 60));
        let m = Budget::resolve(Some(&manifest()), None);
        assert_eq!((m.warn_mb, m.max_mb), (None, None));
        assert_eq!(
            m.sustain_seconds, 30,
            "the manifest's sustain still applies"
        );
        // An empty override (a file with `"budget": {}`) is no setting.
        let e = Budget::resolve(Some(&manifest()), Some(&BudgetOverride::default()));
        assert_eq!((e.warn_mb, e.max_mb), (None, None));

        // However much memory, never an alert.
        let mut s = AlertState::default();
        for t in 0..600 {
            let a = s.step(Some(64_000.0), None, &m, at(t));
            assert_eq!((a.level, a.text, a.notify), (LevelName::Ok, None, None));
        }
    }

    /// The manifest's warning is a suggestion only; its maximum is not used.
    #[test]
    fn the_manifest_warning_is_only_a_suggestion() {
        assert_eq!(suggested_warning_mb(Some(&manifest())), Some(900));
        assert_eq!(suggested_warning_mb(None), None);
        let no_warn = ManifestBudget {
            warn_mb: None,
            ..manifest()
        };
        assert_eq!(suggested_warning_mb(Some(&no_warn)), None);
        let zero = ManifestBudget {
            warn_mb: Some(0),
            ..manifest()
        };
        assert_eq!(suggested_warning_mb(Some(&zero)), None);
        // One the host would refuse would make the switch do nothing.
        for (mb, offered) in [(15, None), (16, Some(16)), (2_000_000, None)] {
            let b = ManifestBudget {
                warn_mb: Some(mb),
                ..manifest()
            };
            assert_eq!(suggested_warning_mb(Some(&b)), offered, "{mb}");
        }
    }

    /// The user's warning is in force; the manifest's maximum is not.
    #[test]
    fn the_user_setting_is_the_warning() {
        let user = BudgetOverride {
            warn_mb: Some(2048),
            ..Default::default()
        };
        let b = Budget::resolve(Some(&manifest()), Some(&user));
        assert_eq!(
            (b.warn_mb, b.max_mb, b.cpu_warn_percent, b.sustain_seconds),
            (Some(2048.0), None, 50.0, 30)
        );
        let mut s = AlertState::default();
        s.step(Some(3000.0), None, &b, at(0));
        let a = s.step(Some(3000.0), None, &b, at(30));
        assert_eq!(a.level, LevelName::Attention);
        assert_eq!(a.text.as_deref(), Some("Over its 2 GB warning"));
        assert_eq!(a.notify, None, "a warning never notifies");
        // Turned off: the episode ends at once.
        let off = Budget::resolve(Some(&manifest()), None);
        assert_eq!(
            s.step(Some(3000.0), None, &off, at(31)).level,
            LevelName::Ok
        );
    }

    /// A hand-set override from before the panel had the setting (any of
    /// its four keys) keeps working as it did.
    #[test]
    fn hand_set_overrides_keep_working() {
        let user = BudgetOverride {
            warn_mb: Some(700),
            max_mb: Some(2000),
            cpu_warn_percent: Some(80),
            sustain_seconds: Some(15),
            ..Default::default()
        };
        let b = Budget::resolve(Some(&manifest()), Some(&user));
        assert_eq!(
            (b.warn_mb, b.max_mb, b.cpu_warn_percent, b.sustain_seconds),
            (Some(700.0), Some(2000.0), 80.0, 15)
        );
        // A maximum alone: a problem without a warning first.
        let max_only = BudgetOverride {
            max_mb: Some(2000),
            ..Default::default()
        };
        let b = Budget::resolve(None, Some(&max_only));
        assert_eq!((b.warn_mb, b.max_mb), (None, Some(2000.0)));
        let mut s = AlertState::default();
        s.step(Some(2500.0), None, &b, at(0));
        let a = s.step(Some(2500.0), None, &b, at(10));
        assert_eq!(a.level, LevelName::Problem);
        assert_eq!(a.notify.as_deref(), Some("Over its 2.0 GB limit"));
    }

    /// A change between two samples: off, or above the last figure, ends
    /// the episode now; lowered, it waits for the samples.
    #[test]
    fn a_changed_threshold_applies_before_the_next_sample() {
        let warn = |mb| Budget {
            warn_mb: mb,
            max_mb: None,
            ..budget()
        };
        let over = |s: &mut AlertState, b: &Budget| {
            s.step(Some(3000.0), None, b, at(0));
            s.step(Some(3000.0), None, b, at(60))
        };
        let mut s = AlertState::default();
        assert_eq!(
            over(&mut s, &warn(Some(2048.0))).level,
            LevelName::Attention
        );
        let a = s.rethreshold(&warn(None));
        assert_eq!((a.level, a.text), (LevelName::Ok, None));

        let mut s = AlertState::default();
        over(&mut s, &warn(Some(2048.0)));
        let a = s.rethreshold(&warn(Some(4096.0)));
        assert_eq!((a.level, a.text), (LevelName::Ok, None));

        // Still over the new value: the episode goes on, in its words.
        let mut s = AlertState::default();
        over(&mut s, &warn(Some(2048.0)));
        let a = s.rethreshold(&warn(Some(1024.0)));
        assert_eq!(a.text.as_deref(), Some("Over its 1 GB warning"));

        // Newly crossed: nothing until it has held for `sustainSeconds`.
        let mut s = AlertState::default();
        s.step(Some(3000.0), None, &warn(Some(4096.0)), at(0));
        assert_eq!(s.rethreshold(&warn(Some(2048.0))).level, LevelName::Ok);
        // A hand-set maximum is kept when the warning goes.
        let both = Budget {
            warn_mb: Some(2048.0),
            max_mb: Some(2500.0),
            ..budget()
        };
        let mut s = AlertState::default();
        over(&mut s, &both);
        let a = s.rethreshold(&Budget {
            warn_mb: None,
            ..both
        });
        assert_eq!(a.level, LevelName::Problem);
        assert_eq!(a.notify, None, "already notified in this episode");
    }

    #[test]
    fn thresholds_read_as_the_panel_says_them() {
        assert_eq!(mb_text(250.0), "250 MB");
        assert_eq!(mb_text(1000.0), "1000 MB");
        assert_eq!(mb_text(1024.0), "1 GB");
        assert_eq!(mb_text(1536.0), "1.5 GB");
        assert_eq!(mb_text(4096.0), "4 GB");
    }

    #[test]
    fn memory_warning_after_sustain_then_problem_notifies_once() {
        let mut s = AlertState::default();
        let b = budget();
        assert_eq!(s.step(Some(600.0), None, &b, at(0)).level, LevelName::Ok);
        assert_eq!(s.step(Some(600.0), None, &b, at(59)).level, LevelName::Ok);
        let a = s.step(Some(600.0), None, &b, at(60));
        assert_eq!(a.level, LevelName::Attention);
        assert_eq!(a.text.as_deref(), Some("Over its 500 MB warning"));
        s.step(Some(1200.0), None, &b, at(61));
        let a = s.step(Some(1200.0), None, &b, at(71));
        assert_eq!(a.level, LevelName::Problem);
        assert_eq!(a.notify.as_deref(), Some("Over its 1000 MB limit"));
        assert_eq!(
            s.step(Some(1200.0), None, &b, at(80)).notify,
            None,
            "once per episode"
        );
        // 950 is not 10% below 1000: still a problem.
        assert_eq!(
            s.step(Some(950.0), None, &b, at(100)).level,
            LevelName::Problem
        );
        s.step(Some(100.0), None, &b, at(101));
        assert_eq!(s.step(Some(100.0), None, &b, at(111)).level, LevelName::Ok);
        s.step(Some(1200.0), None, &b, at(200));
        assert!(
            s.step(Some(1200.0), None, &b, at(210)).notify.is_some(),
            "a new episode notifies"
        );
    }

    #[test]
    fn cpu_only_colors_the_row() {
        let mut s = AlertState::default();
        let b = budget();
        s.step(Some(10.0), Some(80.0), &b, at(0));
        assert_eq!(
            s.step(Some(10.0), Some(80.0), &b, at(119)).level,
            LevelName::Ok
        );
        let a = s.step(Some(10.0), Some(80.0), &b, at(120));
        assert_eq!(a.level, LevelName::Attention);
        assert_eq!(a.notify, None);
    }
}

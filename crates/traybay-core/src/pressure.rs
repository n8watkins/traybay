//! The memory pressure level pushed to apps with the `pressure` feature
//! (spec 5.4, D21), from the system's free memory, with the PowerShell tray's
//! hysteresis and a dwell: getting worse uses the thresholds as they are,
//! getting better needs the figure 10% above the threshold it crosses (in
//! below 3.0 GB, out above 3.3 GB), and a new level counts only after it held
//! for the dwell time, so a figure hovering at a threshold never flips the
//! level back and forth.
//!
//! The level enters after 10 s but recovers only after 60 s, so engines do
//! not flap between stopping and starting. It is Traybay acting for its apps:
//! it is not shown, never colors the tray and never notifies (D34).

use chrono::{DateTime, Duration, Utc};

use crate::model::LevelName;

/// How far above a threshold free memory must be to count as recovered.
pub const RECOVER_MARGIN: f64 = 0.10;

/// One figure's level over time.
#[derive(Debug, Clone)]
pub struct Hysteresis {
    pub attention_below: f64,
    pub problem_below: f64,
    pub enter_dwell: Duration,
    pub recover_dwell: Duration,
    shown: Option<LevelName>,
    pending: Option<(LevelName, DateTime<Utc>)>,
}

fn rank(level: LevelName) -> u8 {
    match level {
        LevelName::Problem => 2,
        LevelName::Attention => 1,
        _ => 0,
    }
}

/// The raw level of a free-memory figure.
pub fn raw_level(free: f64, attention_below: f64, problem_below: f64) -> LevelName {
    if free < problem_below {
        LevelName::Problem
    } else if free < attention_below {
        LevelName::Attention
    } else {
        LevelName::Ok
    }
}

impl Hysteresis {
    pub fn new(
        attention_below: f64,
        problem_below: f64,
        enter_dwell: Duration,
        recover_dwell: Duration,
    ) -> Self {
        Hysteresis {
            attention_below,
            problem_below,
            enter_dwell,
            recover_dwell,
            shown: None,
            pending: None,
        }
    }

    /// The level pushed to apps: 10 s in, 60 s out.
    pub fn push(attention_below: f64, problem_below: f64) -> Self {
        Self::new(
            attention_below,
            problem_below,
            Duration::seconds(10),
            Duration::seconds(60),
        )
    }

    pub fn level(&self) -> Option<LevelName> {
        self.shown
    }

    /// Takes one reading and returns the level now. The first reading
    /// counts at once.
    pub fn step(&mut self, free: f64, now: DateTime<Utc>) -> LevelName {
        let raw = raw_level(free, self.attention_below, self.problem_below);
        let Some(shown) = self.shown else {
            self.shown = Some(raw);
            return raw;
        };
        let target = if rank(raw) > rank(shown) {
            raw
        } else if rank(raw) < rank(shown) {
            let factor = 1.0 + RECOVER_MARGIN;
            let recovered = raw_level(
                free,
                self.attention_below * factor,
                self.problem_below * factor,
            );
            if rank(recovered) < rank(shown) {
                recovered
            } else {
                shown
            }
        } else {
            shown
        };
        if target == shown {
            self.pending = None;
            return shown;
        }
        let worse = rank(target) > rank(shown);
        // Moving the same way as the pending change keeps its clock, so
        // sliding from attention into problem is not delayed twice.
        let since = match self.pending {
            Some((p, since)) if (rank(p) > rank(shown)) == worse => since,
            _ => now,
        };
        self.pending = Some((target, since));
        let dwell = if worse {
            self.enter_dwell
        } else {
            self.recover_dwell
        };
        if now - since >= dwell {
            self.shown = Some(target);
            self.pending = None;
        }
        self.shown.unwrap_or(target)
    }

    /// Forgets the figure (it went away); the next reading counts at once.
    pub fn reset(&mut self) {
        self.shown = None;
        self.pending = None;
    }
}

/// How long the level is summed before it is logged.
pub const SUMMARY_EVERY: Duration = Duration::hours(1);

/// Readings further apart than this leave a gap that no level is counted for.
const MAX_GAP: Duration = Duration::minutes(2);

fn slot(level: LevelName) -> usize {
    usize::from(rank(level))
}

/// The level over one hour for the log: the time spent at each level and the
/// lowest free memory, so the log says how the hour went in one line and each
/// change of level stays at DEBUG.
#[derive(Debug, Clone, Default)]
pub struct HourlySummary {
    from: Option<DateTime<Utc>>,
    last: Option<(DateTime<Utc>, LevelName)>,
    seconds: [f64; 3],
    lowest: Option<f64>,
}

impl HourlySummary {
    /// Takes one reading (`level` is what `Hysteresis::step` returned for
    /// `free_gb`); returns the summary line once an hour has passed, and
    /// starts the next hour.
    pub fn record(&mut self, now: DateTime<Utc>, level: LevelName, free_gb: f64) -> Option<String> {
        let from = *self.from.get_or_insert(now);
        // The time since the last reading was spent at the level it showed;
        // a longer gap (the PC slept) is not counted at all.
        if let Some((at, before)) = self.last.replace((now, level)) {
            let gap = now - at;
            if gap > Duration::zero() && gap <= MAX_GAP {
                self.seconds[slot(before)] += gap.num_milliseconds() as f64 / 1000.0;
            }
        }
        self.lowest = Some(self.lowest.map_or(free_gb, |l| l.min(free_gb)));
        if now - from < SUMMARY_EVERY {
            return None;
        }
        let minutes = |i: usize| (self.seconds[i] / 60.0).round() as i64;
        let line = format!(
            "Memory pressure for apps in the last hour: Ok {} min, Attention {} min, Problem {} min; lowest {:.1} GB free",
            minutes(0),
            minutes(1),
            minutes(2),
            self.lowest.unwrap_or(free_gb),
        );
        self.from = Some(now);
        self.seconds = [0.0; 3];
        self.lowest = Some(free_gb);
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + s, 0).unwrap()
    }

    /// 10 s both ways, to test entering and recovering with one dwell.
    fn even(attention_below: f64, problem_below: f64) -> Hysteresis {
        Hysteresis::new(
            attention_below,
            problem_below,
            Duration::seconds(10),
            Duration::seconds(10),
        )
    }

    #[test]
    fn enters_below_3_after_10_s_and_leaves_above_3_3() {
        let mut h = even(3.0, 1.5);
        assert_eq!(
            h.step(4.0, at(0)),
            LevelName::Ok,
            "the first reading counts at once"
        );
        assert_eq!(h.step(2.9, at(1)), LevelName::Ok, "not yet: dwell");
        assert_eq!(h.step(2.9, at(10)), LevelName::Ok);
        assert_eq!(h.step(2.9, at(11)), LevelName::Attention, "held 10 s");
        assert_eq!(
            h.step(3.2, at(30)),
            LevelName::Attention,
            "3.2 is not 10% above 3.0"
        );
        assert_eq!(h.step(3.2, at(60)), LevelName::Attention);
        assert_eq!(
            h.step(3.4, at(61)),
            LevelName::Attention,
            "recovery dwells too"
        );
        assert_eq!(h.step(3.4, at(71)), LevelName::Ok);
    }

    #[test]
    fn a_one_off_reading_never_counts() {
        let mut h = Hysteresis::push(3.0, 1.5);
        h.step(4.0, at(0));
        assert_eq!(h.step(1.0, at(1)), LevelName::Ok);
        assert_eq!(h.step(4.0, at(2)), LevelName::Ok);
        assert_eq!(h.step(4.0, at(20)), LevelName::Ok);
    }

    #[test]
    fn sliding_into_problem_keeps_the_clock() {
        let mut h = Hysteresis::push(3.0, 1.5);
        h.step(4.0, at(0));
        h.step(2.5, at(1));
        assert_eq!(h.step(1.0, at(6)), LevelName::Ok);
        assert_eq!(
            h.step(1.0, at(11)),
            LevelName::Problem,
            "10 s since it got worse"
        );
    }

    #[test]
    fn the_pushed_level_recovers_after_60_s() {
        let mut h = Hysteresis::push(3.0, 1.5);
        h.step(1.0, at(0));
        assert_eq!(h.level(), Some(LevelName::Problem));
        assert_eq!(h.step(5.0, at(1)), LevelName::Problem);
        assert_eq!(h.step(5.0, at(30)), LevelName::Problem);
        assert_eq!(h.step(5.0, at(61)), LevelName::Ok);
    }

    /// The production setting: in at once below 3.0, out only above 3.3 and
    /// only after 60 s there.
    #[test]
    fn the_pushed_level_needs_10_percent_and_60_s_to_recover() {
        let mut h = Hysteresis::push(3.0, 1.5);
        assert_eq!(h.step(2.9, at(0)), LevelName::Attention);
        assert_eq!(
            h.step(3.2, at(1)),
            LevelName::Attention,
            "3.2 is not 10% above 3.0"
        );
        assert_eq!(
            h.step(3.2, at(120)),
            LevelName::Attention,
            "however long it stays in the band"
        );
        assert_eq!(h.step(3.4, at(121)), LevelName::Attention);
        assert_eq!(h.step(3.4, at(180)), LevelName::Attention, "59 s above 3.3");
        assert_eq!(h.step(3.4, at(181)), LevelName::Ok, "60 s above 3.3");

        // Problem gives way to attention only above 1.65.
        let mut h = Hysteresis::push(3.0, 1.5);
        h.step(1.0, at(0));
        assert_eq!(h.step(1.6, at(100)), LevelName::Problem);
        h.step(1.7, at(101));
        assert_eq!(h.step(1.7, at(161)), LevelName::Attention);
    }

    #[test]
    fn problem_recovers_to_attention_above_1_65() {
        let mut h = even(3.0, 1.5);
        h.step(1.0, at(0));
        assert_eq!(h.step(1.6, at(20)), LevelName::Problem);
        h.step(1.7, at(21));
        assert_eq!(h.step(1.7, at(31)), LevelName::Attention);
    }

    #[test]
    fn one_line_an_hour_with_the_time_at_each_level_and_the_lowest_free_memory() {
        let mut s = HourlySummary::default();
        let mut lines = Vec::new();
        // A reading a minute: 20 min Ok, 10 min Attention, then Problem.
        for m in 0..=120_i64 {
            let (level, free) = match m % 60 {
                0..=19 if m < 60 => (LevelName::Ok, 5.0),
                20..=29 if m < 60 => (LevelName::Attention, 2.5),
                30 if m < 60 => (LevelName::Problem, 0.7),
                31..=59 if m < 60 => (LevelName::Problem, 1.0),
                _ => (LevelName::Ok, if m == 90 { 4.0 } else { 6.0 }),
            };
            if let Some(line) = s.record(at(m * 60), level, free) {
                lines.push((m, line));
            }
        }
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0].0, 60);
        assert_eq!(
            lines[0].1,
            "Memory pressure for apps in the last hour: Ok 20 min, Attention 10 min, Problem 30 min; lowest 0.7 GB free"
        );
        // The next hour starts clean and reads only its own figures.
        assert_eq!(lines[1].0, 120);
        assert_eq!(
            lines[1].1,
            "Memory pressure for apps in the last hour: Ok 60 min, Attention 0 min, Problem 0 min; lowest 4.0 GB free"
        );
    }

    #[test]
    fn a_gap_in_readings_is_not_counted() {
        let mut s = HourlySummary::default();
        s.record(at(0), LevelName::Ok, 5.0);
        // The PC slept for 3 hours: one summary for the time awake only.
        let line = s.record(at(3 * 3600), LevelName::Ok, 5.0).unwrap();
        assert!(line.contains("Ok 0 min"), "{line}");
    }
}

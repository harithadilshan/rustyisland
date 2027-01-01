//! How much of the user's Claude plan is used: the two figures Claude Code keeps a copy of on disk.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! Claude Code does not document that copy, so everything here takes "not there" for an answer: the island then
//! shows no figure.

use serde_json::{Map, Value};

use crate::calendar::{days_from_civil, days_in_month};

/// The version of the small file a hook writes.
const VERSION: u64 = 1;
/// After this many seconds the figures are old.
const STALE_SECS: u64 = 30 * 60;

/// One window of the plan: the five hours, or the week.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Per cent of the window's allowance that is used. Can pass 100.
    pub used: f32,
    /// When the window starts anew, in Unix seconds, where that is known.
    pub resets_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    /// When Claude Code fetched the figures, in Unix seconds.
    pub fetched_at: u64,
    pub five_hour: Option<Window>,
    pub week: Option<Window>,
}

/// From the text of Claude Code's own config file.
///
/// Its shape is not ours to rely on: a window that cannot be read is left out and the other one still counts.
pub fn from_config(text: &str) -> Option<Usage> {
    let root = json(text)?;
    let cached = root.get("cachedUsageUtilization")?;
    let millis = cached.get("fetchedAtMs")?.as_u64()?;
    let windows = cached.get("utilization")?;
    let window = |name: &str| {
        let one = windows.get(name)?;
        let used = one.get("utilization_precise").and_then(Value::as_f64);
        let used = used.or_else(|| one.get("utilization").and_then(Value::as_f64))?;
        counted(used, one.get("resets_at").and_then(Value::as_str).and_then(timestamp))
    };
    usage(millis / 1000, window("five_hour"), window("seven_day"))
}

/// From the text of the small file a hook writes.
///
/// The format is the island's own, so a piece that is not as agreed means the whole file is not to be trusted.
pub fn parse(text: &str) -> Option<Usage> {
    let root = json(text)?;
    if root.get("v")?.as_u64()? != VERSION {
        return None;
    }
    let fetched = root.get("fetched")?.as_u64()?;
    let root = root.as_object()?;
    usage(fetched, written(root, "five_hour")?, written(root, "week")?)
}

/// A window of the small file. The outer `None` says the file is malformed, the inner one that there is no window.
fn written(root: &Map<String, Value>, name: &str) -> Option<Option<Window>> {
    let one = match root.get(name) {
        None | Some(Value::Null) => return Some(None),
        Some(one) => one.as_object()?,
    };
    let used = one.get("used")?.as_f64()?;
    let resets_at = match one.get("resets") {
        None | Some(Value::Null) => None,
        Some(Value::String(iso)) => Some(timestamp(iso)?),
        // a shell may well write a fraction of a second
        Some(other) => Some(other.as_f64().filter(|seconds| *seconds >= 0.0)? as u64),
    };
    Some(counted(used, resets_at))
}

/// The text as JSON, whether or not an editor has put a byte order mark before it.
fn json(text: &str) -> Option<Value> {
    serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()
}

/// A window, unless its figure cannot be one.
fn counted(used: f64, resets_at: Option<u64>) -> Option<Window> {
    let used = used as f32;
    (used.is_finite() && used >= 0.0).then_some(Window { used, resets_at })
}

/// The figures, unless there are none.
fn usage(fetched_at: u64, five_hour: Option<Window>, week: Option<Window>) -> Option<Usage> {
    (five_hour.is_some() || week.is_some()).then_some(Usage {
        fetched_at,
        five_hour,
        week,
    })
}

/// An ISO 8601 time with an offset ("2027-01-01T14:20:00+00:00", "...Z", "...00.123-05:30") as Unix seconds.
///
/// A fraction of a second is dropped.
pub fn timestamp(iso: &str) -> Option<u64> {
    let (date, rest) = iso.split_once('T')?;
    let (year, month, day) = triple(date, '-', [4, 2, 2])?;
    let (time, rest) = rest.split_at_checked(8)?;
    let (hour, minute, second) = triple(time, ':', [2, 2, 2])?;
    let zone = match rest.strip_prefix('.') {
        Some(fraction) => {
            let zone = fraction.trim_start_matches(|c: char| c.is_ascii_digit());
            if zone.len() == fraction.len() {
                return None;
            }
            zone
        }
        None => rest,
    };
    let offset = offset(zone)?;

    // `days_in_month` has no days for a month that is none
    let month = u8::try_from(month).ok()?;
    let day = u8::try_from(day).ok()?;
    let year = i32::try_from(year).ok()?;
    if day == 0 || day > days_in_month(year, month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let of_day = i64::from(hour * 3600 + minute * 60 + second);
    u64::try_from(days_from_civil(year, month, day) * 86_400 + of_day - offset).ok()
}

/// How many seconds a time written with this zone is ahead of UTC.
fn offset(zone: &str) -> Option<i64> {
    if zone == "Z" {
        return Some(0);
    }
    let (sign, clock) = match zone.split_at_checked(1)? {
        ("+", clock) => (1, clock),
        ("-", clock) => (-1, clock),
        _ => return None,
    };
    let (hours, minutes) = clock.split_once(':')?;
    let (hours, minutes) = (number(hours, 2)?, number(minutes, 2)?);
    (hours <= 23 && minutes <= 59).then(|| sign * i64::from(hours * 3600 + minutes * 60))
}

/// Three numbers of the given widths with `between` between them.
fn triple(text: &str, between: char, widths: [usize; 3]) -> Option<(u32, u32, u32)> {
    let mut parts = text.split(between);
    let first = number(parts.next()?, widths[0])?;
    let second = number(parts.next()?, widths[1])?;
    let third = number(parts.next()?, widths[2])?;
    parts.next().is_none().then_some((first, second, third))
}

/// Exactly `width` digits: `parse` alone would take a sign too.
fn number(text: &str, width: usize) -> Option<u32> {
    if text.len() != width || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The newest of several (one from each place Claude Code runs).
pub fn freshest(all: impl IntoIterator<Item = Usage>) -> Option<Usage> {
    all.into_iter().max_by_key(|usage| usage.fetched_at)
}

impl Usage {
    /// Seconds since the figures were fetched.
    pub fn age(&self, now: u64) -> u64 {
        now.saturating_sub(self.fetched_at)
    }

    /// Old enough that the island should say so and show the figures dimmed: half an hour.
    pub fn stale(&self, now: u64) -> bool {
        self.age(now) >= STALE_SECS
    }
}

impl Window {
    /// The figure as a whole per cent for display, 0 to 999.
    pub fn percent(&self) -> u16 {
        // the cast takes what is below 0, and what is no number, for 0
        (self.used.round() as u16).min(999)
    }

    /// Seconds until the window starts anew; None where that is not known or has passed.
    pub fn left(&self, now: u64) -> Option<u64> {
        self.resets_at?.checked_sub(now).filter(|left| *left > 0)
    }

    /// Whether the window has started anew since the figures were fetched: the figure then says nothing any more.
    pub fn passed(&self, now: u64) -> bool {
        self.resets_at.is_some_and(|resets| now >= resets)
    }
}

/// "2 h 14 m", "47 m", "3 d 5 h": how long until a window starts anew, in two units at most, for display.
///
/// What is dropped from the end counts as a whole one of the last unit shown, so that a window does not claim to be
/// open before it is.
pub fn span(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60).max(1);
    if minutes < 60 {
        format!("{minutes} m")
    } else if minutes < 24 * 60 {
        two(minutes / 60, "h", minutes % 60, "m")
    } else {
        let hours = minutes.div_ceil(60);
        two(hours / 24, "d", hours % 24, "h")
    }
}

/// The larger unit, and the smaller one where there is any of it.
fn two(large: u64, large_unit: &str, small: u64, small_unit: &str) -> String {
    if small == 0 {
        format!("{large} {large_unit}")
    } else {
        format!("{large} {large_unit} {small} {small_unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2027-01-01T00:00:00Z
    const NEW_YEAR: u64 = 1_798_761_600;

    fn window(used: f32, resets_at: Option<u64>) -> Window {
        Window { used, resets_at }
    }

    fn fetched(fetched_at: u64) -> Usage {
        Usage {
            fetched_at,
            five_hour: Some(window(1.0, None)),
            week: None,
        }
    }

    fn config(windows: &str) -> String {
        format!(
            r#"{{"numStartups":3,"cachedUsageUtilization":{{"accountUuid":"a","fetchedAtMs":1798790013123,
                "utilization":{{{windows}}}}}}}"#
        )
    }

    #[test]
    fn the_figures_are_read_from_claude_code_s_config() {
        let text = config(
            r#""five_hour":{"utilization":39,"utilization_precise":38.5,"resets_at":"2027-01-01T14:20:00+00:00",
                "limit_dollars":null},
               "seven_day":{"utilization":24,"utilization_precise":24,"resets_at":"2027-01-08T02:30:00+00:00"},
               "seven_day_opus":null,"extra_usage":{"is_enabled":false}"#,
        );
        assert_eq!(
            from_config(&text),
            Some(Usage {
                fetched_at: 1_798_790_013,
                five_hour: Some(window(38.5, Some(NEW_YEAR + 14 * 3600 + 20 * 60))),
                week: Some(window(24.0, Some(NEW_YEAR + 7 * 86_400 + 2 * 3600 + 30 * 60))),
            })
        );
    }

    #[test]
    fn the_rounded_figure_serves_where_there_is_no_precise_one() {
        let text = config(r#""five_hour":{"utilization":39},"seven_day":{"utilization":7,"utilization_precise":null}"#);
        let usage = from_config(&text).unwrap();
        assert_eq!(usage.five_hour, Some(window(39.0, None)));
        assert_eq!(usage.week, Some(window(7.0, None)));
    }

    #[test]
    fn one_window_is_enough() {
        let null = from_config(&config(r#""five_hour":null,"seven_day":{"utilization":24,"resets_at":null}"#)).unwrap();
        assert_eq!((null.five_hour, null.week), (None, Some(window(24.0, None))));
        let missing = from_config(&config(r#""five_hour":{"utilization":39}"#)).unwrap();
        assert_eq!((missing.five_hour, missing.week), (Some(window(39.0, None)), None));
    }

    #[test]
    fn a_figure_that_cannot_be_one_leaves_its_window_out() {
        for bad in ["-1", "1e300", "\"39\"", "null"] {
            let text = config(&format!(
                r#""five_hour":{{"utilization":{bad}}},"seven_day":{{"utilization":24}}"#
            ));
            let usage = from_config(&text).unwrap();
            assert_eq!((usage.five_hour, usage.week), (None, Some(window(24.0, None))), "{bad}");
        }
    }

    #[test]
    fn a_config_without_figures_gives_nothing() {
        assert_eq!(from_config(&config("")), None);
        assert_eq!(from_config(&config(r#""five_hour":null,"seven_day":null"#)), None);
        for text in [
            "",
            "not JSON",
            "{",
            "[]",
            "null",
            "{}",
            r#"{"cachedUsageUtilization":null}"#,
            r#"{"cachedUsageUtilization":{"utilization":{"five_hour":{"utilization":1}}}}"#,
            r#"{"cachedUsageUtilization":{"fetchedAtMs":"then","utilization":{"five_hour":{"utilization":1}}}}"#,
            r#"{"cachedUsageUtilization":{"fetchedAtMs":1,"utilization":7}}"#,
        ] {
            assert_eq!(from_config(text), None, "{text}");
        }
    }

    #[test]
    fn a_byte_order_mark_is_no_hindrance() {
        let text = format!("\u{feff}{}", config(r#""five_hour":{"utilization":39}"#));
        assert!(from_config(&text).is_some());
        assert!(parse("\u{feff}{\"v\":1,\"fetched\":5,\"week\":{\"used\":2}}").is_some());
    }

    #[test]
    fn the_hook_s_file_is_read_with_either_kind_of_time() {
        let text = r#"{"v":1,"fetched":1798790013,"five_hour":{"used":38.5,"resets":1798813200},
            "week":{"used":24,"resets":"2027-01-08T02:30:00+00:00"}}"#;
        assert_eq!(
            parse(text),
            Some(Usage {
                fetched_at: 1_798_790_013,
                five_hour: Some(window(38.5, Some(1_798_813_200))),
                week: Some(window(24.0, Some(NEW_YEAR + 7 * 86_400 + 2 * 3600 + 30 * 60))),
            })
        );
    }

    #[test]
    fn what_the_hook_s_file_may_leave_out_or_add_is_taken_in_stride() {
        let usage = parse(r#"{"v":1,"fetched":5,"new":[1],"five_hour":null,"week":{"used":2,"extra":{}}}"#).unwrap();
        assert_eq!((usage.five_hour, usage.week), (None, Some(window(2.0, None))));
        let usage = parse(r#"{"v":1,"fetched":5,"five_hour":{"used":-3},"week":{"used":2,"resets":null}}"#).unwrap();
        assert_eq!((usage.five_hour, usage.week), (None, Some(window(2.0, None))));
    }

    #[test]
    fn a_malformed_file_gives_nothing() {
        for text in [
            "",
            "not JSON",
            "[1,5]",
            r#"{"fetched":5,"week":{"used":2}}"#,
            r#"{"v":2,"fetched":5,"week":{"used":2}}"#,
            r#"{"v":"1","fetched":5,"week":{"used":2}}"#,
            r#"{"v":1,"week":{"used":2}}"#,
            r#"{"v":1,"fetched":-5,"week":{"used":2}}"#,
            r#"{"v":1,"fetched":5}"#,
            r#"{"v":1,"fetched":5,"week":{"used":-2}}"#,
            r#"{"v":1,"fetched":5,"week":{}}"#,
            r#"{"v":1,"fetched":5,"week":7}"#,
            r#"{"v":1,"fetched":5,"week":{"used":"2"}}"#,
            r#"{"v":1,"fetched":5,"week":{"used":2},"five_hour":[]}"#,
            r#"{"v":1,"fetched":5,"week":{"used":2,"resets":"soon"}}"#,
            r#"{"v":1,"fetched":5,"week":{"used":2,"resets":-1}}"#,
            r#"{"v":1,"fetched":5,"week":{"used":2,"resets":true}}"#,
            r#"{"v":1,"fetched":5,"week":{"used":2}"#,
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_time_with_an_offset_is_the_same_instant_everywhere() {
        for text in [
            "2027-01-01T00:00:00Z",
            "2027-01-01T00:00:00+00:00",
            "2027-01-01T02:00:00+02:00",
            "2026-12-31T18:30:00-05:30",
            "2027-01-01T00:00:00.999999Z",
            "2026-12-31T18:30:00.123-05:30",
        ] {
            assert_eq!(timestamp(text), Some(NEW_YEAR), "{text}");
        }
        assert_eq!(timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(timestamp("2028-02-29T12:00:00Z"), Some(NEW_YEAR + (365 + 59) * 86_400 + 12 * 3600));
    }

    #[test]
    fn what_is_no_time_is_turned_down() {
        for text in [
            "",
            "now",
            "2027-01-01",
            "2027-01-01T00:00:00",
            "2027-01-01 00:00:00Z",
            "2027-01-01T00:00Z",
            "2027-1-1T00:00:00Z",
            "2027-00-01T00:00:00Z",
            "2027-13-01T00:00:00Z",
            "2027-01-00T00:00:00Z",
            "2027-01-32T00:00:00Z",
            "2027-02-29T00:00:00Z",
            "2027-01-01T24:00:00Z",
            "2027-01-01T00:60:00Z",
            "2027-01-01T00:00:60Z",
            "2027-01-01T00:00:00.Z",
            "2027-01-01T00:00:00z",
            "2027-01-01T00:00:00+0000",
            "2027-01-01T00:00:00+24:00",
            "2027-01-01T00:00:00+00:60",
            "2027-01-01T00:00:00Z ",
            "2027-01-01-01T00:00:00Z",
            "+027-01-01T00:00:00Z",
            "2027-01-01T+1:00:00Z",
            "2027-01-01T00:00:0\u{e9}Z",
            "2027-01-01T00:00:00\u{e9}",
            "1969-12-31T23:59:59Z",
            "1970-01-01T00:00:00+01:00",
        ] {
            assert_eq!(timestamp(text), None, "{text}");
        }
    }

    #[test]
    fn the_latest_fetched_figures_win() {
        assert_eq!(freshest([fetched(5), fetched(9), fetched(7)]), Some(fetched(9)));
        assert_eq!(freshest(Vec::new()), None);
    }

    #[test]
    fn figures_are_old_after_half_an_hour() {
        let usage = fetched(1000);
        assert_eq!(usage.age(1090), 90);
        assert_eq!(usage.age(999), 0);
        assert!(!usage.stale(1000 + 1799));
        assert!(usage.stale(1000 + 1800));
    }

    #[test]
    fn a_figure_is_shown_as_a_whole_per_cent() {
        for (used, shown) in [(0.0, 0), (0.4, 0), (38.5, 39), (100.4, 100), (130.0, 130), (5000.0, 999), (-1.0, 0)] {
            assert_eq!(window(used, None).percent(), shown, "{used}");
        }
        assert_eq!(window(f32::NAN, None).percent(), 0);
    }

    #[test]
    fn a_window_is_over_from_the_moment_it_starts_anew() {
        let one = window(50.0, Some(1000));
        assert_eq!((one.left(999), one.passed(999)), (Some(1), false));
        assert_eq!((one.left(1000), one.passed(1000)), (None, true));
        assert_eq!((one.left(1001), one.passed(1001)), (None, true));
        let unknown = window(50.0, None);
        assert_eq!((unknown.left(1000), unknown.passed(1000)), (None, false));
    }

    #[test]
    fn a_span_has_two_units_at_most_and_is_never_too_short() {
        for (seconds, text) in [
            (0, "1 m"),
            (1, "1 m"),
            (60, "1 m"),
            (61, "2 m"),
            (47 * 60, "47 m"),
            (59 * 60, "59 m"),
            (59 * 60 + 1, "1 h"),
            (3600, "1 h"),
            (2 * 3600, "2 h"),
            (2 * 3600 + 14 * 60, "2 h 14 m"),
            (2 * 3600 + 13 * 60 + 1, "2 h 14 m"),
            (86_400 - 60, "23 h 59 m"),
            (86_400 - 59, "1 d"),
            (86_400, "1 d"),
            (86_400 + 1, "1 d 1 h"),
            (3 * 86_400, "3 d"),
            (3 * 86_400 + 5 * 3600, "3 d 5 h"),
            (3 * 86_400 + 4 * 3600 + 60, "3 d 5 h"),
            (4 * 86_400 - 60, "4 d"),
        ] {
            assert_eq!(span(seconds), text, "{seconds}");
        }
        assert!(span(u64::MAX).ends_with(" h"));
    }
}

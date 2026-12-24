// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! ALERTS: every alert heard on any of the seven channels, newest first: when,
//! on which channel, what, and for how many places. A click plays the message
//! read after it. Under the map on a wide screen; on a narrower one the last
//! of them is a line at the foot of the channels.
//!
//! A red or yellow name is a message that still holds. One whose time is up
//! goes quiet, and a header that began and could not be read says that.

use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

use super::{in_force, now_ms, readings, shown, MAP_FROM};
use crate::engine::view::noaa::{Alert, Noaa};
use crate::state::listen::PlayKind;
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::core::log::fmt_clock;
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;
use crate::ui::panels::radio::watch::mmss;

pub struct NoaaAlertsPanel;

/// The columns of a row: when, the channels, what.
const AT: (u16, u16, u16) = (1, 9, 13);
const DAY_MS: i64 = 86_400_000;

/// A moment as the clock on the wall says it; a day off or more, how far.
pub(super) fn at_words(ms: i64, now: i64) -> String {
    match (now - ms) / DAY_MS {
        ..0 => format!("in {} h", (ms - now) / 3_600_000),
        10.. => format!("{} d", (now - ms) / DAY_MS),
        0 => fmt_clock((ms / 1000).max(0) as u64)[..5].to_string(),
        days => format!("{days} d ago"),
    }
}

/// What an alert is called.
pub(super) fn name(a: &Alert) -> String {
    match a.header.value() {
        Some(h) => h
            .name
            .value()
            .map_or_else(|| format!("Event {}", h.event), |n| n.to_string()),
        None => "Could not be read".to_string(),
    }
}

/// How many places it is for.
fn places(a: &Alert) -> String {
    match a.header.value().map_or(0, |h| h.places.len()) {
        0 => String::new(),
        1 => "1 place".to_string(),
        n => format!("{n} places"),
    }
}

/// The channels it was heard on, in three cells: the clearest, and the other
/// or how many more.
fn channels(a: &Alert) -> String {
    let mut on: Vec<u8> = Vec::new();
    for c in &a.on {
        if !on.contains(&c.number) {
            on.push(c.number);
        }
    }
    match &on[..] {
        [] => String::new(),
        [one] => one.to_string(),
        [one, two] => format!("{one},{two}"),
        [one, rest @ ..] => format!("{one}+{}", rest.len()),
    }
}

/// The ink of an alert's name: its kind's while its message holds.
fn ink(a: &Alert, now: i64, theme: &crate::Theme) -> Style {
    let kind = a.header.value().and_then(|h| h.kind.value().copied());
    Style::default().fg(match kind {
        None => theme.label,
        _ if !a.holds(now) => theme.value,
        Some("warning" | "emergency") => theme.status_crit,
        Some("watch") => theme.status_warn,
        Some(_) => theme.value,
    })
}

/// How the watch for alerts stands, and its lamp's colour.
fn standing(
    r: &Noaa,
    state: &crate::ui::View<'_>,
    now: i64,
    theme: &crate::Theme,
) -> (String, Style) {
    let lamp = |c| Style::default().fg(c);
    if let Some(p) = state.listen.playback.filter(|p| p.kind == PlayKind::Alert) {
        let words = format!(
            "▶ {} of {}   [Esc] live",
            mmss(p.played_s),
            mmss(p.length_s)
        );
        return (words, lamp(theme.value_hi));
    }
    let force = in_force(r, now);
    if let Some(newest) = force.first() {
        let words = match shown(&force, state.ui.noaa_put_by) {
            Some(a) => format!("● {} in force", name(a)),
            None => format!("● {} in force   [Bksp] show it", name(newest)),
        };
        return (words, lamp(theme.status_crit));
    }
    // The levels of the last hour outlive a stop.
    if !state.radio.hw_streaming {
        return (
            "○ the radio is stopped, not listening".to_string(),
            lamp(theme.label),
        );
    }
    let held = r
        .channels
        .iter()
        .filter(|c| c.level_db.value().is_some())
        .count();
    match held {
        0 => ("○ not listening".to_string(), lamp(theme.label)),
        7 => (
            "● listening on all seven, no warning in force".to_string(),
            lamp(theme.status_ok),
        ),
        n => (format!("● listening on {n} of 7"), lamp(theme.status_warn)),
    }
}

/// Words whose first cell is a lamp of `style`, the rest quiet.
fn lamp(
    buf: &mut Buffer,
    area: Rect,
    (x, y): (u16, u16),
    words: &str,
    style: Style,
    theme: &crate::Theme,
) -> u16 {
    let mut rest = words.chars();
    let first: String = rest.by_ref().take(1).collect();
    let x = put(buf, area, x, y, &first, style);
    put(
        buf,
        area,
        x,
        y,
        rest.as_str(),
        Style::default().fg(theme.label),
    )
}

/// The channels' own area and, on a screen with no room for the panel, the
/// line under them for the last alert.
pub(super) fn with_line(area: Rect, state: &crate::ui::View<'_>) -> (Rect, Option<Rect>) {
    if state.ui.screen_cols >= MAP_FROM || area.height < 10 {
        return (area, None);
    }
    let above = Rect {
        height: area.height - 1,
        ..area
    };
    let line = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    (above, Some(line))
}

/// The one line: how the watch stands, and the last alert heard.
pub(super) fn line(
    buf: &mut Buffer,
    at: Rect,
    r: &Noaa,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let now = now_ms();
    let label = Style::default().fg(theme.label);
    let x = put(buf, at, at.x + 1, at.y, "ALERTS", label) + 2;
    let Some(a) = r.alerts.first() else {
        let (words, style) = standing(r, state, now, theme);
        lamp(buf, at, (x, at.y), &words, style, theme);
        return;
    };
    let (words, style) = standing(r, state, now, theme);
    // The line has the last alert to say: the lamp says the rest.
    let words = if words.starts_with('▶') {
        words
    } else {
        "● last".to_string()
    };
    let x = lamp(buf, at, (x, at.y), &words, style, theme) + 2;
    let when = format!("{} on {}", at_words(a.heard_unix_ms, now), channels(a));
    let x = put(buf, at, x, at.y, &when, label) + 2;
    let room = |x: u16| at.right().saturating_sub(x + 1) as usize;
    let x = put(
        buf,
        at,
        x,
        at.y,
        &fit(&name(a), room(x)),
        ink(a, now, theme),
    ) + 2;
    put(buf, at, x, at.y, &fit(&places(a), room(x)), label);
}

impl Panel for NoaaAlertsPanel {
    fn name(&self) -> &'static str {
        "noaa_alerts"
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 4)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        Some(if column >= 22 { 7 } else { 5 })
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let n = readings(state).readings.alerts.len();
        let chrome = PanelChrome::deck("ALERTS").stale_when(Staleness::NotStreaming);
        match n {
            0 => chrome,
            n => chrome.suffix(format!(" · {n} heard · a click plays one")),
        }
    }

    fn hit(
        &self,
        inner: Rect,
        _bond: Bond,
        _column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let k = usize::from(row.checked_sub(inner.y)?);
        if k + 1 >= usize::from(inner.height) {
            return None;
        }
        let r = readings(state).readings;
        r.alerts.get(k)?.on.first().map(|c| Target::Alert(c.id))
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(theme.value);
        let now = now_ms();
        let r = readings(state).readings;
        let buf = f.buffer_mut();
        let rows = inner.height.saturating_sub(1);
        if r.alerts.is_empty() && rows >= 2 {
            let lines = [
                "None heard yet. Every channel is listened to,",
                "and the message after an alert is kept to play.",
            ];
            let lines = if state.radio.hw_streaming {
                &lines[..]
            } else {
                &["None heard yet."]
            };
            for (k, words) in lines.iter().enumerate() {
                let words = fit(words, usize::from(inner.width).saturating_sub(2));
                put(buf, inner, inner.x + 1, inner.y + k as u16, &words, label);
            }
        }
        for (k, a) in r.alerts.iter().take(usize::from(rows)).enumerate() {
            let y = inner.y + k as u16;
            let playing = a.on.iter().any(|c| c.playing);
            if playing {
                put(
                    buf,
                    inner,
                    inner.x,
                    y,
                    "▶",
                    Style::default().fg(theme.value_hi),
                );
            }
            let when = at_words(a.heard_unix_ms, now);
            put(buf, inner, inner.x + AT.0, y, &when, value);
            put(buf, inner, inner.x + AT.1, y, &channels(a), label);
            let places = places(a);
            let px = inner
                .right()
                .saturating_sub(places.chars().count() as u16 + 1);
            let x = inner.x + AT.2;
            let room = usize::from(px.saturating_sub(x + 1));
            put(buf, inner, x, y, &fit(&name(a), room), ink(a, now, theme));
            if px > x {
                put(buf, inner, px, y, &places, label);
            }
        }
        if inner.height > 0 {
            let (words, style) = standing(&r, state, now, theme);
            let words = fit(&words, usize::from(inner.width).saturating_sub(2));
            lamp(
                buf,
                inner,
                (inner.x + 1, inner.bottom() - 1),
                &words,
                style,
                theme,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::{alerted, tuned, ui, warned};
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::View;

    fn screen(m: &crate::state::SdrMetrics) -> String {
        draw_view(NoaaAlertsPanel, 53, 8, &View::new(m, &ui(191, 41))).join("\n")
    }

    #[test]
    fn each_alert_is_a_row_the_newest_first() {
        let t = screen(&warned());
        let at = |w: &str| t.find(w).unwrap_or_else(|| panic!("{w}:\n{t}"));
        assert!(at("Tornado Warning") < at("Tornado Watch"), "{t}");
        assert!(at("Tornado Watch") < at("Required Weekly Test"), "{t}");
        assert!(t.contains("4 places") && t.contains("4,6"), "{t}");
        assert!(t.contains("● Tornado Warning in force"), "{t}");
    }

    #[test]
    fn with_none_heard_it_says_it_is_listening() {
        let t = screen(&tuned());
        assert!(t.contains("None heard yet"), "{t}");
        assert!(t.contains("listening on all seven"), "{t}");
        assert!(screen(&alerted()).contains("no warning in force"));
    }

    #[test]
    fn a_moment_more_than_a_day_off_says_how_far() {
        let (now, hour) = (1_800_000_000_000, 3_600_000);
        assert_eq!(at_words(now + 47 * hour, now), "in 47 h");
        assert_eq!(at_words(now - 47 * hour, now), "1 d ago");
        assert_eq!(at_words(now + 2 * hour, now).len(), 5);
    }

    /// An hour of levels outlives the radio's stop; the listening does not.
    #[test]
    fn a_stopped_radio_is_not_listening() {
        let mut m = tuned();
        m.radio.hw_streaming = false;
        let t = screen(&m);
        assert!(
            t.contains("not listening") && !t.contains("on all seven"),
            "{t}"
        );
    }

    #[test]
    fn a_channel_that_heard_it_twice_is_named_once() {
        let m = warned();
        let again = m.alerts.list()[0].clone();
        m.alerts
            .begin(3, 162_475_000, again.heard_s, again.message, 1);
        let t = screen(&m);
        assert!(t.contains("4,6") && !t.contains("+2"), "{t}");
    }

    /// A test in force asks nothing of anyone, and must not look like a
    /// watch.
    #[test]
    fn a_test_is_as_quiet_as_a_message_whose_time_is_up() {
        let (m, u) = (warned(), ui(191, 41));
        let r = readings(&View::new(&m, &u)).readings;
        let theme = crate::Theme::sdr();
        let of = |event: &str| {
            let is = |a: &&Alert| a.header.value().is_some_and(|h| h.event == event);
            let a = r.alerts.iter().find(is).unwrap();
            let sent = *a.header.value().unwrap().issued_unix_ms.value().unwrap();
            ink(a, sent + 60_000, &theme).fg
        };
        assert_eq!(of("RWT"), Some(theme.value));
        assert_eq!(of("TOA"), Some(theme.status_warn));
        assert_eq!(of("TOR"), Some(theme.status_crit));
    }

    #[test]
    fn a_header_not_read_says_so() {
        let m = tuned();
        m.alerts
            .begin(2, 162_450_000, now_ms() as f64 / 1e3, None, 1);
        assert!(screen(&m).contains("Could not be read"));
    }

    #[test]
    fn a_click_on_a_row_plays_that_alert() {
        let m = warned();
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let inner = Rect::new(1, 1, 51, 6);
        let hit = |row| NoaaAlertsPanel.hit(inner, Bond::None, 20, row, &v, false);
        let r = readings(&v).readings;
        assert_eq!(hit(2), Some(Target::Alert(r.alerts[1].on[0].id)));
        assert_eq!(hit(6), None, "the foot is no alert");
    }

    /// No two words of a row touch, the longest name there is among them.
    #[test]
    fn a_long_name_stops_short_of_the_places() {
        let t = screen(&warned());
        let row = t.lines().find(|l| l.contains("Severe Thund")).unwrap();
        assert!(row.contains("Severe Thunderstorm Warning  "), "{row}");
    }

    #[test]
    fn a_narrow_screen_has_the_last_one_on_a_line() {
        let m = warned();
        let u = ui(100, 30);
        let t = draw_view(super::super::NoaaChannelsPanel, 100, 17, &View::new(&m, &u)).join("\n");
        assert!(t.contains("ALERTS") && t.contains("Tornado Warning"), "{t}");
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = warned();
        for (w, h) in [(1, 1), (12, 3), (30, 4), (53, 5), (120, 20)] {
            draw_view(NoaaAlertsPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }
}

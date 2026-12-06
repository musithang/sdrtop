// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! OVERS: every over kept this session, newest first: when, where, how
//! long and how loud, whether it was heard live, the one on the air and the
//! one playing back.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{level_glyph, mhz, mmss, readings, OVERS_FROM};
use crate::engine::view::airband::{AirOver, Airband};
use crate::ui::panel::{Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;
use crate::ui::panels::radio::watch::clock_of;

pub struct AirOversPanel;

/// The column's width beside TALK.
pub const WIDTH: u16 = 52;

impl Panel for AirOversPanel {
    fn name(&self) -> &'static str {
        "air_overs"
    }

    fn min_size(&self) -> (u16, u16) {
        (WIDTH, 6)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('o')
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= OVERS_FROM { WIDTH } else { 0 })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_OVERS").stale_when(Staleness::Never);
        let r = readings(state).readings;
        let since = r
            .remembered_since_unix_ms
            .or_else(|| r.overs.last().map(|o| o.began_unix_ms));
        match since {
            Some(ms) => {
                let hhmm: String = clock_of(ms).chars().take(5).collect();
                chrome.suffix(format!(" · {} since {hhmm}", r.overs.len()))
            }
            None => chrome,
        }
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        area: Rect,
        _bond: crate::ui::panel::Bond,
        _column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        if row <= area.y || row + 1 >= area.bottom() {
            return None;
        }
        let r = readings(state).readings;
        r.overs
            .get(usize::from(row - area.y - 1))
            .map(|o| Target::Over(o.id))
    }

    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(theme.value);
        let lead = Style::default().fg(theme.value_hi);
        let warn = Style::default().fg(theme.status_warn);
        let dim = Style::default().fg(theme.stale);
        let r = readings(state).readings;
        let buf = f.buffer_mut();
        let x = area.x + 1;
        if area.height < 2 {
            return;
        }
        if r.overs.is_empty() {
            put(buf, area, x, area.y, "nothing heard yet", dim);
            return;
        }
        put(
            buf,
            area,
            x,
            area.y,
            "when      where                    long  level",
            label,
        );
        let foot = area.bottom() - 1;
        put(
            buf,
            area,
            x,
            foot,
            &fit(
                "R plays the last, again the one before",
                usize::from(area.width - 1),
            ),
            label,
        );
        let playing = r.playback.value().map(|p| p.id);
        for (k, o) in r.overs.iter().enumerate() {
            let y = area.y + 1 + k as u16;
            if y >= foot {
                break;
            }
            let on = Some(o.id) == playing;
            let style = if on {
                warn
            } else if o.ended_ago_s.is_none() {
                lead
            } else {
                value
            };
            put(buf, area, x, y, &clock_of(o.began_unix_ms), style);
            put(buf, area, x + 10, y, &fit(&where_words(&r, o), 24), style);
            put(
                buf,
                area,
                x + 35,
                y,
                &format!("{:>4}", mmss(o.length_s)),
                style,
            );
            put(
                buf,
                area,
                x + 41,
                y,
                &level_glyph(o.peak_db).to_string(),
                style,
            );
            if on {
                put(buf, area, x + 43, y, "▶ now", warn);
            } else if o.ended_ago_s.is_none() {
                put(buf, area, x + 43, y, "on air", lead);
            } else if o.heard {
                put(buf, area, x + 45, y, "♪", label);
            }
        }
    }
}

/// Where an over was heard: its role and MHz, the airport's ident first
/// when it was another airport's.
fn where_words(r: &Airband, o: &AirOver) -> String {
    let here = r.airport.value().is_some_and(|a| a.ident == o.desk);
    let freq = mhz(o.hz as f64 / 1e6);
    match (here, o.kind.is_empty()) {
        (true, false) => format!("{} {freq}", o.kind),
        (true, true) => freq,
        (false, false) => format!("{} {} {freq}", o.desk, o.kind),
        (false, true) => format!("{} {freq}", o.desk),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::airband::sample::*;
    use crate::ui::View;

    fn row<'a>(l: &'a [String], has: &str) -> &'a str {
        l.iter()
            .find(|r| r.contains(has))
            .unwrap_or_else(|| panic!("no row with {has}:\n{}", l.join("\n")))
    }

    fn lines(m: &crate::state::SdrMetrics) -> Vec<String> {
        draw_view(AirOversPanel, WIDTH, 17, &View::new(m, &ui(191, 41)))
    }

    #[test]
    fn overs_lists_only_watched_lanes_newest_first() {
        let l = lines(&tuned());
        assert!(l[0].contains("OVERS╶ · 11 since "), "{}", l[0]);
        assert!(l[1].contains("when") && l[1].contains("level"), "{}", l[1]);
        assert!(
            l[2].contains("TWR 119.400") && l[2].contains("0:04") && l[2].contains("on air"),
            "{}",
            l[2]
        );
        assert!(
            l[3].contains("GND 121.600") && l[3].contains("0:03"),
            "{}",
            l[3]
        );
        assert!(l[4].contains("DIR 119.800"), "{}", l[4]);
        assert!(
            l[5].contains("TWR 119.400") && l[5].contains('♪'),
            "{}",
            l[5]
        );
        assert!(row(&l, "R plays the last").contains("again the one before"));
    }

    #[test]
    fn the_over_playing_says_now() {
        let l = lines(&replaying());
        assert!(row(&l, "▶ now").contains("GND 121.600"));
    }

    #[test]
    fn at_100_columns_overs_gives_way() {
        assert_eq!(AirOversPanel.column_width(100), Some(0));
        assert_eq!(AirOversPanel.column_width(191), Some(WIDTH));
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (10, 3), (52, 6), (80, 40)] {
            draw_view(AirOversPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }
}

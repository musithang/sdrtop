// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! BEACONS: the eighteen NCDXF/IARU beacons on the band's beacon frequency,
//! in two columns of nine. Each has the dashes heard in its last turn, four
//! boxes from 100 W down to 0.1 W; the one sending now, by the clock,
//! stands on the glass. Only on a band with a beacon frequency, and only on
//! a screen with room for it.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{readings, BEACONS_FROM};
use crate::engine::view::ham::BeaconRow;
use crate::engine::view::Reading;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;

pub struct HamBeaconsPanel;

/// The beacons in a column.
const PER_COLUMN: usize = 9;
/// The panel's rows: nine beacons and the frame.
const ROWS: u16 = PER_COLUMN as u16 + 2;
/// A column's width, and its parts: the call, the place, the dashes.
const COLUMN_W: u16 = 28;
const PLACE_AT: u16 = 7;
const PLACE_W: usize = 11;
const DASHES_AT: u16 = 19;

/// A beacon's dashes as four boxes, or dots where no turn of its was
/// heard lately.
fn dash_boxes(row: &BeaconRow) -> (String, bool) {
    match &row.dashes {
        Reading::Value(d) => (
            d.iter().map(|&on| if on { '▮' } else { '▯' }).collect(),
            true,
        ),
        Reading::Absent(_) => ("····".to_string(), false),
    }
}

impl Panel for HamBeaconsPanel {
    fn name(&self) -> &'static str {
        "ham_beacons"
    }

    fn min_size(&self) -> (u16, u16) {
        (58, ROWS)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('c')
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= BEACONS_FROM.0 && screen.height >= BEACONS_FROM.1
    }

    fn column_height(&self, _column: u16) -> Option<u16> {
        Some(ROWS)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("BEA_CONS").stale_when(Staleness::NotStreaming);
        let g = readings(state);
        match g.readings.beacons.value() {
            Some(b) => {
                let now = &b.rows[b.sending];
                chrome.suffix(format!(
                    " · {:.3} · {} {} now · {:.0} s",
                    b.freq_hz as f64 / 1e6,
                    now.call,
                    now.place,
                    b.left_s.max(0.0)
                ))
            }
            None => chrome,
        }
    }

    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let value = Style::default().fg(theme.value);
        let label = Style::default().fg(theme.label);
        let lead = Style::default().fg(theme.value_hi);
        let dim = Style::default().fg(theme.stale);
        let accent = Style::default().fg(theme.border_accent);
        let g = readings(state);
        let buf = f.buffer_mut();
        let board = match &g.readings.beacons {
            Reading::Value(b) => b,
            Reading::Absent(why) => {
                let text = fit(why, area.width.saturating_sub(2) as usize);
                let x = area.x + area.width.saturating_sub(text.chars().count() as u16) / 2;
                put(buf, area, x, area.y + area.height / 2, &text, value);
                return;
            }
        };
        for (i, b) in board.rows.iter().enumerate() {
            let (col, line) = (i / PER_COLUMN, i % PER_COLUMN);
            let x = area.x + 1 + col as u16 * COLUMN_W;
            let y = area.y + line as u16;
            if y >= area.bottom() || x >= area.right() {
                continue;
            }
            if b.sending {
                for cx in x.saturating_sub(1)..(x + COLUMN_W - 2).min(area.right()) {
                    buf[(cx, y)].set_bg(theme.passband());
                }
            }
            put(
                buf,
                area,
                x,
                y,
                &b.call,
                if b.sending { lead } else { value },
            );
            put(buf, area, x + PLACE_AT, y, &fit(&b.place, PLACE_W), label);
            let (boxes, heard) = dash_boxes(b);
            put(
                buf,
                area,
                x + DASHES_AT,
                y,
                &boxes,
                if heard { accent } else { dim },
            );
            if b.sending {
                put(buf, area, x + DASHES_AT + 6, y, "◂", lead);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw_buffer_view, draw_view};
    use crate::ui::panels::radio::ham::sample::{twenty, ui};
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics) -> Vec<String> {
        draw_view(HamBeaconsPanel, 58, 11, &View::new(m, &ui(191, 41)))
    }

    #[test]
    fn the_sender_on_the_glass_with_dashes() {
        let m = twenty();
        let l = lines(&m);
        assert!(
            l[0].contains("BEACONS╶ · 14.100 · VR2B Hong Kong now · 10 s"),
            "{}",
            l[0]
        );
        let vr2b = l.iter().skip(1).position(|r| r.contains("VR2B")).unwrap() + 1;
        assert!(
            l[vr2b].contains("VR2B   Hong Kong   ▮▯▯▯  ◂"),
            "{}",
            l[vr2b]
        );
        assert!(
            l.iter().any(|r| r.contains("OH2B   Finland     ▮▮▮▮")),
            "{}",
            l.join("\n")
        );
        assert!(
            l.iter().any(|r| r.contains("4U1UN  New York    ▮▯▯▯")),
            "{}",
            l.join("\n")
        );
        // A beacon with no turn heard lately has dots, not empty boxes.
        assert!(
            l.iter().any(|r| r.contains("W6WX") && r.contains("····")),
            "{}",
            l.join("\n")
        );
        let x = l[vr2b]
            .find("VR2B")
            .map(|i| l[vr2b][..i].chars().count())
            .unwrap() as u16;
        let buf = draw_buffer_view(HamBeaconsPanel, 58, 11, &View::new(&m, &ui(191, 41)));
        assert_eq!(buf[(x, vr2b as u16)].bg, crate::Theme::sdr().passband());
    }

    #[test]
    fn a_wrong_clock_says_so() {
        let mut m = twenty();
        if let Some(b) = m.watch.beacon.as_mut() {
            b.clock_off_s = Some(2.4);
        }
        let l = lines(&m);
        assert!(
            l.join("\n").contains("the clock is off by 2.4 s: set NTP"),
            "{}",
            l.join("\n")
        );
    }
}

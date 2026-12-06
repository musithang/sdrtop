// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! AIRBAND: the whole airband as a ruler, the desk's frequencies marked on
//! it, the radio's window drawn bold with the live spectrum over it, and
//! what lies outside the window named beside its bracket.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{mhz, readings, watched, TALL_FROM};
use crate::engine::view::airband::AirSpectrum;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;

pub struct AirBandPanel;

/// The airband's edges, MHz: ICAO Annex 10's VHF band for air traffic.
const LO_MHZ: f64 = 118.0;
const HI_MHZ: f64 = 137.0;
/// The inner width from which the MHz are labelled every two.
const EVERY_TWO_FROM: u16 = 150;
/// The span over the floor the spectrum's dots climb, dB.
const SPECTRUM_DB: f64 = 30.0;
/// The braille dots of a cell's left and right column, bottom up.
const LEFT_DOTS: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
const RIGHT_DOTS: [u32; 4] = [0x80, 0x20, 0x10, 0x08];

/// The column of a frequency on the ruler, `w` columns wide.
fn col(hz: f64, w: u16) -> u16 {
    let at = (hz / 1e6 - LO_MHZ) / (HI_MHZ - LO_MHZ);
    (at.clamp(0.0, 1.0) * f64::from(w.saturating_sub(1))).round() as u16
}

/// One braille cell with its left and right columns lit to `l` and `r`
/// dots, from the bottom.
fn braille(l: usize, r: usize) -> char {
    let bits = LEFT_DOTS.iter().take(l).sum::<u32>() + RIGHT_DOTS.iter().take(r).sum::<u32>();
    char::from_u32(0x2800 + bits).unwrap_or(' ')
}

/// The dots for a level, one to four: a line along the bottom with
/// nothing on it, climbing as the level does.
fn dots(db: f32, s: &AirSpectrum) -> usize {
    let over = (f64::from(db) - s.floor_dbfs).max(0.0);
    1 + ((over / SPECTRUM_DB) * 3.0).round().min(3.0) as usize
}

impl Panel for AirBandPanel {
    fn name(&self) -> &'static str {
        "air_band"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 5)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('b')
    }

    fn preferred_height(&self, _width: u16, state: &crate::ui::View<'_>) -> u16 {
        // On a short screen the spectrum and the bracket give way: what
        // lies outside the window TALK names too, and a lane needs the row.
        if state.ui.screen_rows >= TALL_FROM {
            6
        } else {
            4
        }
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("AIR_BAND")
            .stale_when(Staleness::NotStreaming)
            .suffix(" · 118-137 MHz");
        match readings(state).readings.window.value() {
            Some(w) => chrome.suffix(format!(
                " · 118-137 MHz · the radio sees {}-{}",
                mhz(w.lo_hz / 1e6),
                mhz(w.hi_hz / 1e6)
            )),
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
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(theme.value);
        let lead = Style::default().fg(theme.value_hi);
        let dim = Style::default().fg(theme.stale);
        let ok = Style::default().fg(theme.status_ok);
        let faint = Style::default().fg(theme.border_dim);
        let r = readings(state).readings;
        let buf = f.buffer_mut();
        if area.width < 20 || area.height < 3 {
            return;
        }
        let x0 = area.x + 1;
        let w = area.width - 2;
        let tall = area.height >= 4;
        let ruler_y = area.y + u16::from(tall);
        let window = r
            .window
            .value()
            .map(|win| (col(win.lo_hz, w), col(win.hi_hz, w)));
        let inside = |c: u16| window.is_some_and(|(a, b)| (a..=b).contains(&c));
        // The ruler: a tick each MHz, the window bold, the desk's
        // frequencies marked, the one listened to an arrow.
        for c in 0..w {
            let (glyph, style) = if inside(c) {
                ("━", lead)
            } else {
                ("─", faint)
            };
            put(buf, area, x0 + c, ruler_y, glyph, style);
        }
        for m in LO_MHZ as u32..=HI_MHZ as u32 {
            let c = col(f64::from(m) * 1e6, w);
            let (glyph, style) = if inside(c) {
                ("┿", lead)
            } else {
                ("┼", faint)
            };
            put(buf, area, x0 + c, ruler_y, glyph, style);
        }
        for l in &r.desk {
            let Some(ch) = l.channel.value() else {
                continue;
            };
            let c = col(ch.hz as f64, w);
            let (glyph, style) = if l.listened {
                ("▼", lead.add_modifier(Modifier::BOLD))
            } else if watched(l) {
                ("┃", value)
            } else {
                ("┃", dim)
            };
            put(buf, area, x0 + c, ruler_y, glyph, style);
        }
        // The MHz under it.
        let every = if area.width >= EVERY_TWO_FROM { 2 } else { 4 };
        for m in (LO_MHZ as u32..HI_MHZ as u32).step_by(every) {
            let c = col(f64::from(m) * 1e6, w);
            put(
                buf,
                area,
                (x0 + c).saturating_sub(1),
                ruler_y + 1,
                &m.to_string(),
                label,
            );
        }
        // The window's bracket, and what lies outside it.
        if let (Some((a, b)), true) = (window, ruler_y + 2 < area.bottom()) {
            let by = ruler_y + 2;
            let span = usize::from(b.saturating_sub(a));
            let words = " the radio's window ";
            let mut line = String::from("└");
            if span > words.chars().count() + 4 {
                let left = (span - 1 - words.chars().count()) / 2;
                let right = span - 1 - words.chars().count() - left;
                line += &"─".repeat(left);
                line += words;
                line += &"─".repeat(right);
            } else {
                line += &"─".repeat(span.saturating_sub(1));
            }
            line.push('┘');
            let ex = put(buf, area, x0 + a, by, &line, label);
            let outside: Vec<String> = r
                .desk
                .iter()
                .filter(|l| !l.inside && l.channel.value().is_some())
                .map(|l| format!("{} {}", l.kind, mhz(l.listed_mhz)))
                .collect();
            if !outside.is_empty() {
                let room = area.right().saturating_sub(ex + 2) as usize;
                put(
                    buf,
                    area,
                    ex + 2,
                    by,
                    &fit(&format!("outside: {}", outside.join(", ")), room),
                    dim,
                );
            }
        }
        if !tall {
            return;
        }
        // The live spectrum over the window, dots outside it.
        let sy = area.y;
        for c in (0..w).step_by(3) {
            if !inside(c) {
                put(buf, area, x0 + c, sy, "·", faint);
            }
        }
        if let Some(s) = r.spectrum.value() {
            let (a, b) = (col(s.lo_hz, w), col(s.hi_hz, w));
            let n = s.dbfs.len();
            let cells = usize::from(b.saturating_sub(a)) + 1;
            if n > 0 {
                let level = |half: usize| {
                    let from = half * n / (2 * cells);
                    let to = ((half + 1) * n / (2 * cells)).max(from + 1).min(n);
                    let peak = s.dbfs[from.min(n - 1)..to]
                        .iter()
                        .copied()
                        .fold(f32::MIN, f32::max);
                    dots(peak, s)
                };
                for k in 0..cells {
                    let glyph = braille(level(2 * k), level(2 * k + 1));
                    put(buf, area, x0 + a + k as u16, sy, &glyph.to_string(), ok);
                }
            }
        }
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

    #[test]
    fn the_band_ruler_brackets_the_window() {
        let m = tuned();
        let l = draw_view(AirBandPanel, 191, 6, &View::new(&m, &ui(191, 41)));
        assert!(
            l[0].contains("AIRBAND╶ · 118-137 MHz · the radio sees "),
            "{}",
            l[0]
        );
        assert!(
            l[2].contains('▼') && l[2].contains('━') && l[2].contains('┃'),
            "{}",
            l[2]
        );
        assert!(l[3].contains("118") && l[3].contains("136"), "{}", l[3]);
        let bracket = row(&l, "the radio's window");
        assert!(
            bracket.contains("outside: RMP 131.625, APP 134.675"),
            "{bracket}"
        );
        assert!(
            l[1].chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)),
            "{}",
            l[1]
        );
    }

    #[test]
    fn a_short_screen_drops_the_spectrum_row() {
        let m = tuned();
        let l = draw_view(AirBandPanel, 100, 5, &View::new(&m, &ui(100, 30)));
        assert!(l[1].contains('━'), "{}", l[1]);
        assert!(l[2].contains("118"), "{}", l[2]);
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (10, 3), (60, 5), (250, 6)] {
            draw_view(AirBandPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }
}

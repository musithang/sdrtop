// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! DIAL: the scale under a fixed needle, like the glass of an old receiver.
//!
//! Over the spectrum it draws the spectrum's own scale, so a station's name
//! stands over its trace; the needle is where the spectrum draws the
//! listening frequency. With no spectrum yet, its own scale: the needle in
//! the middle, the scale moving under it one step to [`CELLS_PER_STEP`]
//! cells. Under the scale, the stations whose names RDS gave
//! where they were heard, and on a band the channels by the names its source
//! gives them. A click on the scale listens there. Where three rows do not
//! fit, one row that steps.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{decimals, mhz, put, readings, steady_mhz, step};
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};

/// Cells one step takes on the scale.
pub const CELLS_PER_STEP: u16 = 5;
/// Steps between two labels.
const LABEL_EVERY: i64 = 5;
/// The body column's height from which the dial has its three rows.
const SHORT_COLUMN: u16 = 16;
/// The screen width from which the dial has three rows.
const FULL_FROM: u16 = 120;

pub struct ListenDialPanel;

use crate::ui::panels::core::spectrum::GUTTER_W;

/// The spectrum's window, when the dial can draw on it: wide enough, and
/// with the listening frequency in it. Just after a retune the spectrum
/// still shows where the radio was, and a dial on that scale would have no
/// needle and the wrong numbers; its own scale is right until the spectrum
/// catches up.
fn spectrum_window(area: Rect, state: &crate::ui::View<'_>, hz: i64) -> Option<(f64, f64)> {
    crate::ui::panels::core::spectrum::drawn_window(state).filter(|&(left, span)| {
        area.width > GUTTER_W + 10 && (left..=left + span).contains(&(hz as f64))
    })
}

/// Where the dial draws each frequency, and which it marks.
struct Scale {
    /// The spectrum's window, (left, span) Hz, and the canvas columns; None
    /// for the dial's own scale under a fixed needle.
    window: Option<(f64, f64, Rect)>,
    /// The needle's column and frequency, and Hz per cell, for the dial's
    /// own scale.
    mid: i64,
    hz: i64,
    step: i64,
    /// The frequencies it covers.
    lo: i64,
    hi: i64,
    /// Hz between two ticks, and between two labels.
    tick: i64,
    label_every: i64,
    /// Whether this is the spectrum's scale.
    spectrum: bool,
    /// The columns it may draw in, the last one past.
    cols: (i64, i64),
}

impl Scale {
    /// The spectrum's own scale where the dial stands over it in the same
    /// column, so a station's name is over its trace; else the dial's own,
    /// [`CELLS_PER_STEP`] cells to a step under a fixed needle.
    fn of(area: Rect, state: &crate::ui::View<'_>, hz: i64, step: i64) -> Scale {
        let window = spectrum_window(area, state, hz);
        if let Some((left, span)) = window {
            let canvas = Rect {
                x: area.x + GUTTER_W,
                width: area.width - GUTTER_W,
                ..area
            };
            let cells_per_hz = canvas.width as f64 / span;
            // A tick every step if they stand two cells apart, else every
            // 2, 5, 10, ... steps; a label wherever one fits with room.
            let ladder = |at_least: f64, of: i64| {
                [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000]
                    .into_iter()
                    .map(|k| k * step)
                    .find(|&d| d % of == 0 && d as f64 * cells_per_hz >= at_least)
                    .unwrap_or(1000 * step)
            };
            let tick = ladder(2.0, step);
            let label_every = ladder(10.0, tick);
            return Scale {
                window: Some((left, span, canvas)),
                mid: 0,
                hz,
                step,
                lo: left.ceil() as i64,
                hi: (left + span).floor() as i64,
                tick,
                label_every,
                spectrum: true,
                cols: (canvas.x as i64, canvas.right() as i64),
            };
        }
        let mid = (area.x + area.width / 2) as i64;
        let each_side = (area.width / 2 / CELLS_PER_STEP) as i64 + 1;
        Scale {
            window: None,
            mid,
            hz,
            step,
            lo: hz - each_side * step,
            hi: hz + each_side * step,
            tick: step,
            label_every: LABEL_EVERY * step,
            spectrum: false,
            cols: (area.x as i64, area.right() as i64),
        }
    }

    /// The column `f` is drawn in, None off the scale.
    fn col(&self, f: i64) -> Option<i64> {
        match self.window {
            Some((left, span, canvas)) => {
                crate::ui::panels::core::spectrum::hz_to_col(f as f64, canvas.width, left, span)
                    .map(|c| (canvas.x + c) as i64)
            }
            None => Some(self.mid + (f - self.hz) * CELLS_PER_STEP as i64 / self.step),
        }
        .filter(|c| (self.cols.0..self.cols.1).contains(c))
    }
}

impl Panel for ListenDialPanel {
    fn name(&self) -> &'static str {
        "listen_dial"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 3)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('d')
    }

    fn preferred_height(&self, width: u16, _state: &crate::ui::View<'_>) -> u16 {
        if width >= FULL_FROM {
            5
        } else {
            3
        }
    }

    /// Over the spectrum in the body, the scale, its ticks and the names
    /// under them: three rows and the frame.
    /// On a short screen, one row that steps, so the spectrum and the
    /// waterfall keep rows to draw in.
    fn column_height(&self, column: u16) -> Option<u16> {
        Some(if column >= SHORT_COLUMN { 5 } else { 3 })
    }

    /// On a band, its grid: how many channels, and the first and the last;
    /// where nobody assigned channels, the step.
    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_DIAL").stale_when(Staleness::NotStreaming);
        let Some(band) = state.ui.listen_band else {
            return chrome;
        };
        let c = band.channels();
        match (c.first(), c.last()) {
            (Some(lo), Some(hi)) if !band.assigned() => chrome.suffix(format!(
                " · {} kHz steps, {}-{} MHz",
                band.step_hz as f64 / 1e3,
                mhz(lo.hz),
                mhz(hi.hz)
            )),
            (Some(lo), Some(hi)) => chrome.suffix(format!(
                " · {} channels, {}-{} MHz",
                c.len(),
                mhz(lo.hz),
                mhz(hi.hz)
            )),
            _ => chrome,
        }
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    /// The scale means the frequency under the pointer, a step to
    /// [`CELLS_PER_STEP`] cells from the needle.
    fn hit(
        &self,
        area: Rect,
        _bond: Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let g = readings(state);
        let t = g.readings.tuned.value()?;
        if !area.contains(ratatui::layout::Position { x: column, y: row }) {
            return None;
        }
        if area.height >= 3 {
            if let Some((left, span)) = spectrum_window(area, state, t.hz as i64) {
                let x = area.x + GUTTER_W;
                return column
                    .checked_sub(x)
                    .and_then(|c| {
                        crate::ui::panels::core::spectrum::col_to_hz(
                            c,
                            area.width - GUTTER_W,
                            left,
                            span,
                        )
                    })
                    .map(Target::Frequency);
            }
        }
        let s = step(&state.ui, t.mode) as f64;
        let mid = (area.x + area.width / 2) as f64;
        let cells = CELLS_PER_STEP as f64 / if area.height >= 3 { 1.0 } else { 2.0 };
        Some(Target::Frequency(
            t.hz as f64 + (column as f64 - mid) / cells * s,
        ))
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
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let Some(t) = r.tuned.value() else {
            put(
                buf,
                area,
                area.x + 1,
                area.y,
                "the dial turns once something is listened to",
                label,
            );
            return;
        };
        let s = step(&state.ui, t.mode) as i64;
        let hz = t.hz as i64;
        let name_at = |f: i64| {
            r.names
                .iter()
                .find(|n| n.hz as i64 == f)
                .map(|n| n.ps.trim())
        };

        if area.height < 3 {
            // One row that steps: every second step, the listened one bracketed.
            let mut x = area.x + 1;
            // Every second step, counted from the one listened to, so it is
            // always among them: counted from anywhere else, half the widths
            // stepped over it.
            // Off the grid, the stop it falls in carries the frequency itself.
            let on = hz.div_euclid(s) * s;
            let first = on - 2 * s * (area.width as i64 / 32);
            let mut f = first;
            while x + 8 < area.right() {
                let text = if f == on {
                    let name = name_at(hz).map(|n| format!(" {n}")).unwrap_or_default();
                    let text = steady_mhz(&state.ui, t.mode, hz as u64);
                    // The bracket holds the digits, the blanks stay before it.
                    let digits = text.trim_start();
                    let blanks = " ".repeat(text.len() - digits.len());
                    format!("{blanks}[{digits}{name}]")
                } else {
                    steady_mhz(&state.ui, t.mode, f as u64)
                };
                let style = if f == on {
                    Style::default()
                        .fg(theme.value_hi)
                        .add_modifier(Modifier::BOLD)
                } else if name_at(f).is_some() {
                    Style::default().fg(theme.status_ok)
                } else {
                    label
                };
                x = put(buf, area, x, area.y, &text, style);
                x = put(
                    buf,
                    area,
                    x,
                    area.y,
                    " ─ ",
                    Style::default().fg(theme.stale),
                );
                f += 2 * s;
            }
            return;
        }

        let (labels_y, ticks_y, names_y) = (area.y, area.y + 1, area.y + 2);
        let scale = Scale::of(area, state, hz, s);
        let col = |f: i64| scale.col(f);
        let (lo, hi) = (scale.lo, scale.hi);
        let digits = decimals(scale.label_every as u64, 1);
        if scale.spectrum {
            put(buf, area, area.x, labels_y, "MHz", label);
        }
        let mut f = lo.div_euclid(scale.tick) * scale.tick;
        while f <= hi {
            let (tf, c) = (f, col(f));
            f += scale.tick;
            let Some(c) = c else { continue };
            let major = tf.rem_euclid(scale.label_every) == 0;
            put(
                buf,
                area,
                c as u16,
                ticks_y,
                if major { "│" } else { "╵" },
                if major { value } else { label },
            );
            if major {
                let text = format!("{:.*}", digits, tf as f64 / 1e6);
                let at = (c - text.len() as i64 / 2).max(area.x as i64);
                // A label cut by the edge reads as another number.
                if at + text.len() as i64 <= scale.cols.1 {
                    put(buf, area, at as u16, labels_y, &text, value);
                }
            }
        }

        // The band's channels by their names, where a name fits and RDS
        // has not named the frequency already.
        if let Some(band) = state.ui.listen_band.filter(|b| b.names_on_dial) {
            let mut free_from = area.x as i64;
            for ch in band.channels() {
                let (f, Some(name)) = (ch.hz as i64, ch.name.as_deref()) else {
                    continue;
                };
                if f < lo || f > hi || r.names.iter().any(|n| n.hz as i64 == f) {
                    continue;
                }
                let short = name.split(' ').next().unwrap_or(name);
                let Some(c) = col(f) else { continue };
                let at = c - short.chars().count() as i64 / 2;
                let end = at + short.chars().count() as i64;
                if at < free_from || end > area.right() as i64 {
                    continue;
                }
                let style = if (f - hz).abs() <= 2 {
                    Style::default()
                        .fg(theme.value_hi)
                        .add_modifier(Modifier::BOLD)
                } else {
                    label
                };
                put(buf, area, at as u16, names_y, short, style);
                free_from = end + 1;
            }
        }
        for n in &r.names {
            let Some(c) = col(n.hz as i64) else { continue };
            let style = if n.hz as i64 == hz {
                Style::default()
                    .fg(theme.value_hi)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.status_ok)
            };
            // The name centred under its station, as a channel's is, and
            // the station's tick lit: a name hanging off to the right of a
            // marker read as a station a few channels up.
            let name = n.ps.trim();
            let at = (c - name.chars().count() as i64 / 2).max(area.x as i64) as u16;
            put(buf, area, at, names_y, name, style);
            put(buf, area, c as u16, ticks_y, "┃", style);
        }
        // The needle last, on the scale itself, where it hides no label.
        if let Some(c) = col(hz) {
            put(
                buf,
                area,
                c as u16,
                ticks_y,
                "▼",
                Style::default()
                    .fg(theme.status_crit)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    /// On a band the frame says its grid: how many channels, first to last.
    #[test]
    fn the_frame_says_the_bands_grid() {
        let m = super::super::sample::listening();
        let ui = crate::ui::UiState {
            listen_screen: true,
            listen_band: crate::signal::listen::bands::band("pmr446"),
            ..Default::default()
        };
        let chrome = ListenDialPanel.chrome(&crate::ui::View::new(&m, &ui));
        assert_eq!(
            chrome.suffix.as_deref(),
            Some(" · 16 channels, 446.00625-446.19375 MHz")
        );
        let ui = crate::ui::UiState {
            listen_band: crate::signal::listen::bands::band("ham_70cm")
                .map(|b| b.here(Some((40.0, -89.0)))),
            ..ui
        };
        let steps = ListenDialPanel.chrome(&crate::ui::View::new(&m, &ui));
        assert_eq!(
            steps.suffix.as_deref(),
            Some(" · 12.5 kHz steps, 420.000-450.000 MHz")
        );
        let free = ListenDialPanel.chrome(&crate::ui::View::of(&m));
        assert_eq!(free.suffix, None);
    }

    use super::*;

    /// On a band, the channels around the needle by their names, the one
    /// listened to among them.
    #[test]
    fn a_band_prints_its_channels_along_the_dial() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        m.listen.tuning = Some(crate::state::listen::ListenTuning {
            mode: crate::signal::listen::ListenMode::Nfm,
            hz: 156_800_000,
            bandwidth_hz: 16_000.0,
            deemphasis: crate::signal::listen::Deemphasis::Us50,
        });
        let ui = crate::ui::UiState {
            listen_band: crate::signal::listen::bands::band("marine"),
            ..Default::default()
        };
        let view = crate::ui::View::new(&m, &ui);
        let lines = crate::ui::fixture::draw_view(ListenDialPanel, 140, 5, &view).join("\n");
        for want in ["16", "76", "15", "17"] {
            assert!(lines.contains(want), "{want} missing:\n{lines}");
        }
    }

    /// Over the spectrum, the dial draws the spectrum's own scale: the
    /// needle stands in the column the spectrum draws the listened
    /// frequency in, and the station's name is centred under it.
    #[test]
    fn the_dial_stands_on_the_spectrums_scale() {
        let m = super::super::sample::listening();
        let ui = crate::ui::UiState {
            listen_screen: true,
            ..Default::default()
        };
        let view = crate::ui::View::new(&m, &ui);
        let rows = crate::ui::fixture::draw_view(ListenDialPanel, 140, 5, &view);
        let col = |row: &str, pat: &str| row.find(pat).map(|b| row[..b].chars().count());
        let needle = rows.iter().find_map(|r| col(r, "▼")).expect("needle");
        let name = rows.iter().find_map(|r| col(r, "DANKO")).expect("name");
        let (left, span) = crate::ui::panels::core::spectrum::drawn_window(&view).unwrap();
        // The panel's border, then the spectrum's dB gutter, then its canvas.
        let want = 1
            + GUTTER_W as usize
            + crate::ui::panels::core::spectrum::hz_to_col(
                m.listen.tuning.unwrap().hz as f64,
                140 - 2 - GUTTER_W,
                left,
                span,
            )
            .unwrap() as usize;
        assert_eq!(needle, want, "{}", rows.join("\n"));
        assert_eq!(name + "DANKO".len() / 2, needle, "{}", rows.join("\n"));
    }

    /// Just after a retune the spectrum still shows the old window: the
    /// dial then keeps its own scale around the listening frequency rather
    /// than draw the old numbers with no needle.
    #[test]
    fn off_the_spectrum_the_dial_keeps_its_own_scale() {
        let mut m = super::super::sample::listening();
        m.listen.tuning.as_mut().unwrap().hz = 145_500_000;
        m.listen.names.clear();
        let ui = crate::ui::UiState {
            listen_screen: true,
            ..Default::default()
        };
        let view = crate::ui::View::new(&m, &ui);
        let rows = crate::ui::fixture::draw_view(ListenDialPanel, 140, 5, &view).join("\n");
        assert!(rows.contains('▼'), "{rows}");
        assert!(rows.contains("145.5"), "{rows}");
        assert!(!rows.contains("92."), "{rows}");
    }

    /// A short body column gets the one-row dial, so the spectrum and the
    /// waterfall under it are not squeezed to nothing.
    #[test]
    fn a_short_column_gets_the_one_row_dial() {
        assert_eq!(ListenDialPanel.column_height(10), Some(3));
        assert_eq!(ListenDialPanel.column_height(18), Some(5));
    }

    /// The one-row dial brackets the frequency listened to at every width.
    #[test]
    fn the_one_row_dial_always_shows_the_frequency_listened_to() {
        let m = super::super::sample::listening();
        for w in 60..=200 {
            let row = crate::ui::fixture::draw(ListenDialPanel, w, 3, &m).join("\n");
            assert!(row.contains("[92.800"), "at {w}:\n{row}");
        }
        let mut m = m;
        m.listen.tuning.as_mut().unwrap().hz = 92_850_000;
        let row = crate::ui::fixture::draw(ListenDialPanel, 120, 3, &m).join("\n");
        assert!(row.contains("[92.850]"), "off the grid:\n{row}");
    }

    #[test]
    fn a_label_has_the_decimals_its_spacing_needs() {
        assert_eq!(decimals(500_000, 1), 1);
        assert_eq!(decimals(1_000_000, 1), 1);
        assert_eq!(decimals(62_500, 1), 4);
        assert_eq!(decimals(125_000, 1), 3);
    }
}

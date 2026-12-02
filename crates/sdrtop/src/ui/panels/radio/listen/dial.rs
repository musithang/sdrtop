// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! DIAL: the scale under a fixed needle, like the glass of an old receiver.
//!
//! The needle stands in the middle; the scale moves under it as the
//! listening frequency moves, one step to [`CELLS_PER_STEP`] cells, so a
//! still dial is regular. Under the scale, the stations whose names RDS gave
//! where they were heard, and on a band the channels by the names its source
//! gives them. A click on the scale listens there. Where three rows do not
//! fit, one row that steps.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{mhz, put, readings, step};
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};

/// Cells one step takes on the scale.
pub const CELLS_PER_STEP: u16 = 5;
/// Steps between two labels.
const LABEL_EVERY: i64 = 5;
/// The screen width from which the dial has three rows.
const FULL_FROM: u16 = 120;

pub struct ListenDialPanel;

/// The decimals a label needs to tell `spacing` Hz apart, at least one.
fn decimals(spacing: u64) -> usize {
    let mut d = 1;
    while d < 6 && !spacing.is_multiple_of(10u64.pow(6 - d as u32)) {
        d += 1;
    }
    d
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

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("_DIAL").stale_when(Staleness::NotStreaming)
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
        let mid = area.x + area.width / 2;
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
            let first = (hz / s - (area.width as i64 / 16)) * s;
            let mut f = first;
            while x + 8 < area.right() {
                let text = if f == hz {
                    format!("[{} {}]", mhz(f as u64), name_at(f).unwrap_or(""))
                } else {
                    mhz(f as u64)
                };
                let style = if f == hz {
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
        let steps_each_side = (area.width / 2 / CELLS_PER_STEP) as i64 + 1;
        let base = hz.div_euclid(s) * s;
        let col = |f: i64| mid as i64 + (f - hz) * CELLS_PER_STEP as i64 / s;
        let digits = decimals((LABEL_EVERY * s) as u64);
        for k in -steps_each_side..=steps_each_side {
            let f = base + k * s;
            let c = col(f);
            if c < area.x as i64 || c >= area.right() as i64 {
                continue;
            }
            let major = f.rem_euclid(LABEL_EVERY * s) == 0;
            put(
                buf,
                area,
                c as u16,
                ticks_y,
                if major { "│" } else { "╵" },
                if major { value } else { label },
            );
            if major {
                let text = format!("{:.*}", digits, f as f64 / 1e6);
                let at = (c - text.len() as i64 / 2).max(area.x as i64) as u16;
                put(buf, area, at, labels_y, &text, value);
            }
        }
        put(
            buf,
            area,
            mid,
            labels_y,
            "▼",
            Style::default().fg(theme.status_crit),
        );
        // The band's channels by their names, where a name fits and RDS
        // has not named the frequency already.
        if let Some(band) = state.ui.listen_band.filter(|b| b.names_on_dial) {
            let lo = hz - steps_each_side * s;
            let hi = hz + steps_each_side * s;
            let mut free_from = area.x as i64;
            for ch in band.channels() {
                let (f, Some(name)) = (ch.hz as i64, ch.name.as_deref()) else {
                    continue;
                };
                if f < lo || f > hi || r.names.iter().any(|n| n.hz as i64 == f) {
                    continue;
                }
                let short = name.split(' ').next().unwrap_or(name);
                let at = col(f) - short.chars().count() as i64 / 2;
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
            let c = col(n.hz as i64);
            if c < area.x as i64 || c >= area.right() as i64 {
                continue;
            }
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
    }
}

#[cfg(test)]
mod tests {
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

    /// A station's name is centred under its station on the dial, not
    /// hung off to its right.
    #[test]
    fn a_stations_name_is_centred_under_it() {
        let m = super::super::sample::listening();
        let rows = crate::ui::fixture::draw(ListenDialPanel, 140, 5, &m);
        let col = |row: &str, pat: &str| row.find(pat).map(|b| row[..b].chars().count());
        let needle = rows.iter().find_map(|r| col(r, "▼")).expect("needle");
        let tick = rows.iter().find_map(|r| col(r, "┃")).expect("lit tick");
        let name = rows.iter().find_map(|r| col(r, "DANKO")).expect("name");
        assert_eq!(tick, needle, "{}", rows.join("\n"));
        assert_eq!(name + "DANKO".len() / 2, needle, "{}", rows.join("\n"));
    }

    #[test]
    fn a_label_has_the_decimals_its_spacing_needs() {
        assert_eq!(decimals(500_000), 1);
        assert_eq!(decimals(1_000_000), 1);
        assert_eq!(decimals(62_500), 4);
        assert_eq!(decimals(125_000), 3);
    }
}

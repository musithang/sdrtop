// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! DIAL: the scale under a fixed needle, like the glass of an old receiver.
//!
//! The needle stands in the middle; the scale moves under it as the
//! listening frequency moves, one step to [`CELLS_PER_STEP`] cells, so a
//! still dial is regular. Under the scale, the stations whose names RDS gave
//! where they were heard: never a name from a list. A click on the scale
//! listens there. Where three rows do not fit, one row that steps.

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
            put(
                buf,
                area,
                c as u16,
                names_y,
                &format!("▲ {}", n.ps.trim()),
                style,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_has_the_decimals_its_spacing_needs() {
        assert_eq!(decimals(500_000), 1);
        assert_eq!(decimals(1_000_000), 1);
        assert_eq!(decimals(62_500), 4);
        assert_eq!(decimals(125_000), 3);
    }
}

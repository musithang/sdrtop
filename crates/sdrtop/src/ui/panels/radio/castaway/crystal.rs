// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! CRYSTAL: how far off the radio's own frequency is, worked out with the
//! place, since the crystal and the motion shift a call alike. Under it the
//! same by the hour: a crystal moves as it warms.

use ratatui::{layout::Rect, Frame};

use super::{at, big, night, not_yet, Inks};
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::widgets::dots::Dots;

pub struct CastawayCrystalPanel;

impl Panel for CastawayCrystalPanel {
    fn name(&self) -> &'static str {
        "castaway_crystal"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 8)
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        super::rows(column)
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        Some(if screen >= super::WIDE { 40 } else { 0 })
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::WIDE
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        super::chrome("Crystal")
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let buf = f.buffer_mut();
        let inks = Inks::of(theme);
        let night = night(state);
        let Some(c) = night.crystal.value() else {
            let why = "the crystal and the motion shift a call alike. It comes with the place.";
            not_yet(buf, inner, "not yet", why, &inks);
            return;
        };
        let area = super::place::lowered(inner, 9);
        let x = big(buf, area, 1, 0, &format!("{:+.2}", c.ppm), inks.hi);
        at(buf, area, x, 2, "ppm", inks.quiet);
        let way = if c.ppm < 0.0 { "low" } else { "high" };
        let hz = format!("reads {:.0} Hz too {way}", c.hz.abs());
        at(buf, area, 1, 4, &hz, inks.value);
        at(buf, area, 1, 5, "solved with the place", inks.quiet);
        let all = c.hours.iter().map(|h| h.ppm);
        let low = all.clone().fold(f64::MAX, f64::min);
        let high = all.fold(f64::MIN, f64::max);
        if c.hours.len() < 3 {
            return;
        }
        let moved = format!("moved {:.2} ppm so far", high - low);
        at(buf, area, 1, 6, &moved, inks.quiet);
        // The hours in what is left at the right, each a dash.
        let plot = Rect {
            x: area.x + 27,
            y: area.y + 4,
            width: area.width.saturating_sub(29),
            height: area.height.saturating_sub(5).min(4),
        };
        if plot.width < 8 || plot.height < 2 {
            return;
        }
        let mut dots = Dots::parted(plot.width.into(), plot.height.into());
        let (w, h) = (dots.width() as f64, dots.height() as f64);
        let shown = c.hours.len().min(dots.width() / 2);
        let wide = (w / shown as f64).min(4.0);
        // Not under a tenth, so that a steady crystal looks steady.
        let over = (high - low).max(0.1);
        let middle = (high + low) / 2.0;
        for (k, hour) in c.hours[c.hours.len() - shown..].iter().enumerate() {
            let y = ((0.5 - (hour.ppm - middle) / over) * (h - 1.0)).round();
            let last = k + 1 == shown;
            let ink = if last {
                theme.value_hi
            } else {
                theme.border_accent
            };
            for i in 0..(wide as i64 - 1).max(1) {
                let x = (k as f64 * wide) as i64 + i;
                dots.set(x, y as i64, 1 + u8::from(last), ink);
            }
        }
        dots.render(buf, plot);
        let below = plot.bottom() - area.y;
        at(buf, area, plot.x - area.x, below, "by the hour", inks.quiet);
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn the_crystal_comes_with_the_place_and_not_before() {
        let (m, _clock) = sample::after(3.0);
        let text = draw(CastawayCrystalPanel, 48, 12, &m).join("\n");
        assert!(
            text.contains("Hz too high") && text.contains("by the hour"),
            "{text}"
        );
        let (m, _clock) = sample::after(0.08);
        let text = draw(CastawayCrystalPanel, 48, 12, &m).join("\n");
        assert!(text.contains("not yet") && !text.contains("ppm"), "{text}");
    }
}

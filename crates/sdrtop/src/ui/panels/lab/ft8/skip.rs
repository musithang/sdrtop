// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SNR against distance: each station of the hour at its best decode, a
//! half-block pixel in the Band view's SNR colour, distance across on the reach's log scale and SNR (sdrtop's,
//! in 2500 Hz) up from -24 to +6 dB. The skip zone shows as the empty
//! stretch on the left, the band's reach as where the dots stop. No curve
//! is fitted: a fit would assert a model the dots do not carry.

use std::collections::BTreeMap;

use ratatui::{layout::Rect, style::Style, Frame};

use super::reach::km_frac;
use super::{placed, say, snr_colour, Pixels, Placed, SNR_RANGE};
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::ft8::put;
use crate::ui::picture::Ink;

pub struct Ft8SkipPanel;

/// Each station's best decode: its distance and SNR.
pub fn bests(pts: &[Placed]) -> Vec<(f64, f64)> {
    let mut best: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    for p in pts {
        let e = best.entry(&p.call).or_insert((p.km, f64::MIN));
        if p.snr > e.1 {
            *e = (p.km, p.snr);
        }
    }
    best.into_values().collect()
}

impl Panel for Ft8SkipPanel {
    fn name(&self) -> &'static str {
        "ft8_skip"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (30, 6)
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("SNR against distance").stale_when(Staleness::NotStreaming)
    }

    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let buf = f.buffer_mut();
        let Some((pts, _)) = placed(state) else {
            say(
                buf,
                area,
                "no position: set it under Options › Station",
                theme,
            );
            return;
        };
        let best = bests(&pts);
        if best.is_empty() {
            say(buf, area, "no station placed yet", theme);
            return;
        }
        if area.height < 4 || area.width < 20 {
            say(buf, area, "too small", theme);
            return;
        }
        let label = Style::default().fg(theme.label);
        let rows = area.height - 2;
        let x0 = area.x + 6;
        let cols = area.width.saturating_sub(7).max(1);
        let mut px = Pixels::new(cols, rows);
        for (d, snr) in &best {
            let x = (km_frac(*d) * f64::from(cols - 1)).round() as u16;
            let k =
                (SNR_RANGE.1 - snr.clamp(SNR_RANGE.0, SNR_RANGE.1)) / (SNR_RANGE.1 - SNR_RANGE.0);
            let y = (k * f64::from(px.height() - 1)).round() as u16;
            px.set(x, y, *snr);
        }
        // In pixels each station at its own place, the weaker first.
        let mut stations = best.clone();
        stations.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (lo, hi) = SNR_RANGE;
        // The scale's ends are level with the middle of their labels' rows.
        let edge = (hi - lo) / f64::from(rows.max(2) - 1) / 2.0;
        let draw = |ink: &mut dyn Ink| {
            for &(km, snr) in &stations {
                let x = km_frac(km) * f64::from(cols - 1);
                ink.mark((x, snr.clamp(lo, hi)), snr_colour(theme, snr.round()));
            }
        };
        let plot = Rect::new(x0, area.y, cols, rows);
        let (across, up) = ([-0.5, f64::from(cols) - 0.5], [lo - edge, hi + edge]);
        let canvas = state.canvas();
        if !canvas.is_some_and(|c| c.plot(buf, plot, across, up, draw)) {
            px.draw(buf, area, x0, area.y, &|v| snr_colour(theme, v));
        }
        put(buf, area, area.x + 1, area.y, "  +6", label);
        put(buf, area, area.x + 1, area.y + rows / 2, "  -9", label);
        put(buf, area, area.x + 1, area.y + rows - 1, " -24", label);
        for (d, text) in [(100.0, "100"), (1_000.0, "1 000"), (10_000.0, "10 000 km")] {
            let c = (km_frac(d) * f64::from(cols - 1)).round() as u16;
            let c = c.min(cols.saturating_sub(text.len() as u16));
            put(buf, area, x0 + c, area.y + rows, text, label);
        }
        put(
            buf,
            area,
            x0,
            area.y + rows + 1,
            &format!("{} stations, each its best · SNR dB (sdrtop)", best.len()),
            Style::default().fg(theme.border_dim),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::SdrMetrics;
    use crate::ui::fixture::draw;
    use std::sync::Arc;

    #[test]
    fn a_station_is_its_best_decode() {
        let p = |call: &str, km: f64, snr: f64| Placed {
            unix: 0.0,
            km,
            bearing: 0.0,
            snr,
            call: Arc::from(call),
        };
        let mut b = bests(&[
            p("A", 900.0, -20.0),
            p("A", 950.0, -7.0),
            p("B", 4000.0, -15.0),
        ]);
        b.sort_by(|a, c| a.0.total_cmp(&c.0));
        assert_eq!(b, vec![(950.0, -7.0), (4000.0, -15.0)]);
    }

    #[test]
    fn every_station_is_a_dot_and_is_counted() {
        let m = SdrMetrics::fixture().streaming().ft8_hour();
        let (pts, _) = placed(&m).unwrap();
        let n = bests(&pts).len();
        let lines = draw(Ft8SkipPanel, 64, 14, &m);
        let cells = lines
            .iter()
            .flat_map(|l| l.chars())
            .filter(|c| *c == '▀' || *c == '▄')
            .count();
        assert!(cells > 0 && cells <= n, "{cells} cells, {n} stations");
        assert!(lines
            .join("\n")
            .contains(&format!("{n} stations, each its best")));
    }

    #[test]
    fn in_pixels_only_the_stations_are_a_picture() {
        let m = SdrMetrics::fixture().streaming().ft8_hour();
        let (pixels, places) = crate::ui::fixture::on_canvas(Ft8SkipPanel, 64, 14, &m);
        assert_eq!(places.len(), 1);
        for (y, line) in draw(Ft8SkipPanel, 64, 14, &m).iter().enumerate() {
            for (x, c) in line.chars().enumerate() {
                let at = (x as u16, y as u16);
                if !places[0].contains(at.into()) {
                    assert_eq!(pixels[at].symbol(), c.to_string(), "{x},{y}: {line}");
                }
            }
        }
    }
}

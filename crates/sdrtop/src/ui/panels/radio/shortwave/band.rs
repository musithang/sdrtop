// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! BAND: the watched shortwave band's spectrum, from the band worker, its
//! waterfall under it, a pane of glass over the station listened to, and
//! the band's kilohertz every 50 along the foot.

use ratatui::{layout::Rect, style::Style, Frame};

use crate::engine::view::shortwave::khz_edges;
use crate::engine::view::Clock;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::put;
use crate::ui::panels::radio::watch::band::{plot, GUTTER};

pub struct SwBandPanel;

/// The kilohertz between the foot's labels.
const SCALE_KHZ: u32 = 50;

impl Panel for SwBandPanel {
    fn name(&self) -> &'static str {
        "sw_band"
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 4)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('b')
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_BAND").stale_when(Staleness::NotStreaming);
        match state.ui.shortwave_band {
            Some(b) => {
                let (lo, hi) = khz_edges(b);
                chrome.suffix(format!(" · {} · {lo}-{hi} kHz · live under it", b.title))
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
        let label = Style::default().fg(theme.label);
        let buf = f.buffer_mut();
        let Some((band, (lo_hz, hi_hz))) = state
            .ui
            .shortwave_band
            .and_then(|b| b.edges().map(|e| (b, e)))
        else {
            put(buf, area, area.x + 1, area.y, "No band is watched.", label);
            return;
        };
        if area.width <= GUTTER || area.height < 2 {
            return;
        }
        // The kilohertz along the foot, every 50, placed as the spectrum
        // is drawn: from the band's edges, a half channel past its carriers.
        let cw = area.width - GUTTER;
        let x0 = area.x + GUTTER;
        let foot = area.bottom() - 1;
        let (lo, hi) = khz_edges(band);
        let mut khz = lo.div_ceil(SCALE_KHZ) * SCALE_KHZ;
        while khz <= hi {
            let words = khz.to_string();
            let w = words.len() as u16;
            let at = (f64::from(khz) * 1e3 - lo_hz) / (hi_hz - lo_hz);
            let cx = x0 + (at * f64::from(cw)) as u16;
            let x = cx.saturating_sub(w / 2).min(area.right().saturating_sub(w));
            put(buf, area, x, foot, &words, label);
            khz += SCALE_KHZ;
        }
        let watch = crate::engine::view::watch::watch(state, Clock::now()).readings;
        let plot_area = Rect::new(area.x, area.y, area.width, area.height - 1);
        let Some(s) = watch.spectrum.value() else {
            let why = watch.spectrum.absent().unwrap_or("not measured yet");
            put(
                buf,
                area,
                x0 + 1,
                area.y + plot_area.height / 2,
                why,
                Style::default().fg(theme.status_warn),
            );
            return;
        };
        let glass = state.listen.tuning.map(|t| {
            let half = t.bandwidth_hz / 2.0;
            (t.hz as f64 - half, t.hz as f64 + half)
        });
        plot(buf, plot_area, s, glass, state.canvas(), theme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::shortwave::sample::{tuned, ui};
    use crate::ui::View;

    #[test]
    fn the_kilohertz_scale_every_fifty() {
        let m = tuned();
        let l = draw_view(SwBandPanel, 113, 20, &View::new(&m, &ui(191, 41)));
        assert!(
            l[0].contains("BAND╶ · 41 m · 7200-7450 kHz · live under it"),
            "{}",
            l[0]
        );
        let foot = &l[18];
        let mut at = 0;
        for khz in ["7200", "7250", "7300", "7350", "7400", "7450"] {
            let i = foot[at..]
                .find(khz)
                .unwrap_or_else(|| panic!("{khz}: {foot}"));
            at += i + 4;
        }
        let t = l.join("\n");
        assert!(
            t.contains('┤') && t.contains('█') && t.contains(" 0 s"),
            "{t}"
        );
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (10, 3), (40, 4), (113, 6), (200, 30)] {
            draw_view(SwBandPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }
}

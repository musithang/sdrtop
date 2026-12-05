// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! BANDS: a tile per broadcasting band where the listener is, the count of
//! broadcasts the schedule has on it now as a bar, and what was heard there
//! when it was last watched. The band watched stands on the glass.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{ago, readings};
use crate::engine::view::shortwave::{BandTile, Shortwave};
use crate::ui::panel::{Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::put;

pub struct SwBandsPanel;

/// The fewest columns a tile is drawn in; narrower, the bands are one line.
const TILE_MIN: u16 = 13;
/// A bar in eighths.
const EIGHTHS: [&str; 8] = ["▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];

/// Whether the bands stand as tiles in `inner` columns.
fn tiled(inner: u16, n: usize) -> bool {
    n > 0 && inner / n as u16 >= TILE_MIN
}

/// A band's low edge in MHz, as short as it reads: `3.95`, `5.9`, `7.2`.
fn mhz(khz: u32) -> String {
    let s = format!("{:.3}", f64::from(khz) / 1e3);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `cells` of bar, `frac` of them lit, in eighths.
fn bar(frac: f64, cells: usize) -> String {
    let eighths = (frac.clamp(0.0, 1.0) * cells as f64 * 8.0).round() as usize;
    let mut out = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        out.push_str(EIGHTHS[eighths % 8 - 1]);
    }
    if out.is_empty() && frac > 0.0 {
        out.push_str(EIGHTHS[0]);
    }
    out
}

/// Where each band stands in `area`, as columns from x for w: tiles of
/// equal width, the last taking what is left, or on one line its cell.
fn columns(area: Rect, r: &Shortwave) -> Vec<(u16, u16)> {
    let n = r.bands.len();
    if n == 0 {
        return Vec::new();
    }
    if tiled(area.width, n) {
        let tw = area.width / n as u16;
        return (0..n)
            .map(|i| {
                let x = area.x + i as u16 * tw;
                let w = if i + 1 == n { area.right() - x } else { tw };
                (x, w)
            })
            .collect();
    }
    let cells: Vec<String> = r.bands.iter().map(one_line_cell).collect();
    let used: usize = cells.iter().map(|c| c.chars().count()).sum();
    let gap = ((area.width as usize).saturating_sub(used + 1) / n).clamp(1, 4) as u16;
    let mut x = area.x + 1;
    cells
        .iter()
        .map(|c| {
            let w = c.chars().count() as u16;
            let at = (x, w);
            x += w + gap;
            at
        })
        .collect()
}

/// A band on the one line: `41m 29`.
fn one_line_cell(t: &BandTile) -> String {
    format!("{}m {}", t.metres, t.scheduled)
}

/// What a tile says of the band's last watch: `11 heard` for the band
/// watched, `19 · 6 min` for one watched before, `·` for one never watched.
fn visit_words(t: &BandTile) -> String {
    match t.visit.value() {
        Some(v) if t.current => format!("{} heard", v.heard),
        Some(v) => format!("{} · {}", v.heard, ago(v.ago_s)),
        None => "·".to_string(),
    }
}

/// What marks a tile's allocation: `tropics` where it is allocated only
/// inside the Tropical Zone, and without a position its Regions, `R13`.
fn marks(t: &BandTile, placed: bool) -> String {
    let mut out = Vec::new();
    if !placed {
        let regions: String = t.regions.iter().map(u8::to_string).collect();
        out.push(format!("R{regions}"));
        if t.tropical_band {
            out.push("tropics".to_string());
        }
    } else if t.allocation.value().is_some_and(|a| a.tropics_only) {
        out.push("tropics".to_string());
    }
    out.join(" ")
}

/// The visits in a line: the band watched first, then the others, the
/// latest first.
fn visits_line(r: &Shortwave) -> String {
    let mut visited: Vec<&BandTile> = r
        .bands
        .iter()
        .filter(|t| t.visit.value().is_some())
        .collect();
    visited.sort_by(|a, b| {
        b.current.cmp(&a.current).then_with(|| {
            let s = |t: &BandTile| t.visit.value().map_or(f64::MAX, |v| v.ago_s);
            s(a).total_cmp(&s(b))
        })
    });
    let mut parts = vec!["on the schedule now, by band".to_string()];
    for t in visited {
        let v = t.visit.value().expect("filtered");
        parts.push(if t.current {
            format!("{} m: {} heard", t.metres, v.heard)
        } else {
            format!("{} m: {} heard {} ago", t.metres, v.heard, ago(v.ago_s))
        });
    }
    parts.join(" · ")
}

impl Panel for SwBandsPanel {
    fn name(&self) -> &'static str {
        "sw_bands"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 4)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn supports_acquisition(&self, _acquisition: crate::hardware::AcquisitionKind) -> bool {
        true
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        area: Rect,
        _bond: crate::ui::panel::Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let g = readings(state);
        let r = &g.readings;
        let rows = if tiled(area.width, r.bands.len()) {
            3
        } else {
            1
        };
        if row < area.y || row >= area.y + rows {
            return None;
        }
        let i = columns(area, r)
            .iter()
            .position(|&(x, w)| column >= x && column < x + w)?;
        crate::signal::listen::bands::band(&r.bands[i].id).map(|b| Target::Band(b.id))
    }

    fn preferred_height(&self, width: u16, state: &crate::ui::View<'_>) -> u16 {
        let n = readings(state).readings.bands.len();
        if tiled(width.saturating_sub(2), n) {
            5
        } else {
            4
        }
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("BANDS").stale_when(Staleness::Never);
        match readings(state).readings.place.value() {
            Some(p) => chrome.suffix(format!(
                " · Region {} · on the schedule now, and what was heard",
                p.region
            )),
            None => chrome.suffix(" · every region's · set your position to see yours"),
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
        let accent = Style::default().fg(theme.border_accent);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let n = r.bands.len();
        if n == 0 || area.height == 0 {
            return;
        }
        let placed = r.place.value().is_some();
        let most = r
            .bands
            .iter()
            .map(|t| t.scheduled)
            .max()
            .unwrap_or(0)
            .max(1);
        let at = columns(area, r);
        if !tiled(area.width, n) {
            // One line: each band's count, and the visits under it.
            for (t, (x, _)) in r.bands.iter().zip(&at) {
                let style = if t.current { lead } else { value };
                put(buf, area, *x, area.y, &one_line_cell(t), style);
            }
            if area.height > 1 {
                let line = crate::ui::panels::radio::listen::hero::fit(
                    &visits_line(r),
                    area.width.saturating_sub(2) as usize,
                );
                put(buf, area, area.x + 1, area.y + 1, &line, label);
            }
            return;
        }
        for (i, (t, &(x, w))) in r.bands.iter().zip(&at).enumerate() {
            let inner = w.saturating_sub(1);
            if t.current {
                for y in area.y..area.bottom().min(area.y + 3) {
                    for cx in x..x + inner {
                        buf[(cx, y)].set_bg(theme.passband());
                    }
                }
            }
            let title = if t.current { lead } else { value };
            let nx = put(buf, area, x + 1, area.y, &format!("{} m", t.metres), title);
            // Where the band is allocated here, its own low edge.
            let lo = t
                .allocation
                .value()
                .filter(|a| !a.tropics_only)
                .map_or(t.lo_khz, |a| a.lo_khz);
            put(buf, area, nx + 1, area.y, &mhz(lo), label);
            let count = t.scheduled.to_string();
            let cells = (inner as usize).saturating_sub(count.len() + 3);
            put(
                buf,
                area,
                x + 1,
                area.y + 1,
                &bar(t.scheduled as f64 / most as f64, cells),
                accent,
            );
            put(
                buf,
                area,
                (x + inner).saturating_sub(count.len() as u16 + 1),
                area.y + 1,
                &count,
                value,
            );
            let words = visit_words(t);
            let vx = put(
                buf,
                area,
                x + 1,
                area.y + 2,
                &words,
                if t.visit.value().is_some() {
                    value
                } else {
                    dim
                },
            );
            let mark = marks(t, placed);
            if !mark.is_empty() {
                let mx = (x + inner).saturating_sub(mark.chars().count() as u16 + 1);
                if mx > vx {
                    put(buf, area, mx, area.y + 2, &mark, dim);
                }
            }
            if i + 1 < n {
                for y in area.y..area.bottom().min(area.y + 3) {
                    put(buf, area, x + w - 1, y, "│", dim);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw_buffer_view, draw_view};
    use crate::ui::panels::radio::shortwave::sample::{nowhere, tuned, ui};
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        draw_view(SwBandsPanel, w, h, &View::new(m, &ui(w, 41)))
    }

    #[test]
    fn a_tile_per_band_of_the_region() {
        let l = lines(&tuned(), 191, 5);
        assert!(
            l[0].contains("BANDS╶ · Region 1 · on the schedule now, and what was heard"),
            "{}",
            l[0]
        );
        for name in ["75 m 3.95", "49 m 5.9", "41 m 7.2", "11 m 25.67"] {
            assert!(l[1].contains(name), "{name}: {}", l[1]);
        }
        assert!(l[1].contains("120 m"), "{}", l[1]);
        assert!(l[3].contains("tropics"), "{}", l[3]);
        assert!(l[2].contains('█'), "{}", l[2]);
    }

    #[test]
    fn the_current_band_is_on_the_glass() {
        let m = tuned();
        let l = lines(&m, 191, 5);
        let x = l[1]
            .find("41 m")
            .map(|i| l[1][..i].chars().count())
            .unwrap() as u16;
        let buf = draw_buffer_view(SwBandsPanel, 191, 5, &View::new(&m, &ui(191, 41)));
        let theme = crate::Theme::sdr();
        assert_eq!(buf[(x + 2, 2)].bg, theme.passband());
        let y = l[1]
            .find("49 m")
            .map(|i| l[1][..i].chars().count())
            .unwrap() as u16;
        assert_ne!(buf[(y + 2, 2)].bg, theme.passband());
    }

    #[test]
    fn a_visit_says_how_long_ago() {
        let l = lines(&tuned(), 191, 5);
        assert!(l[3].contains("19 · 6 min"), "{}", l[3]);
        assert!(l[3].contains("27 · 14 min"), "{}", l[3]);
        assert!(l[3].contains("11 heard"), "{}", l[3]);
    }

    #[test]
    fn narrow_it_is_one_line() {
        let l = lines(&tuned(), 100, 4);
        assert!(l[1].contains("41m ") && l[1].contains("49m "), "{}", l[1]);
        assert!(
            l[2].contains(
                "on the schedule now, by band · 41 m: 11 heard · 49 m: 19 heard 6 min ago"
            ),
            "{}",
            l[2]
        );
    }

    #[test]
    fn with_no_place_every_band_with_its_regions() {
        let l = lines(&nowhere(), 191, 5);
        assert!(
            l[0].contains("· every region's · set your position to see yours"),
            "{}",
            l[0]
        );
        let t = l.join("\n");
        assert!(t.contains("R13"), "{t}");
        assert!(t.contains("90 m"), "{t}");
    }
}

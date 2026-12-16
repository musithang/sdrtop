// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! BANDS: a tile per amateur band with an SSB phone segment, its sideband,
//! and the voices heard there and how long ago. The band listened to stands
//! on the glass; one the radio cannot tune is dimmed and says so. While the
//! bands are scanned, each tile says how far the scan has come.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{ago, readings};
use crate::engine::view::ham::{Ham, HamTile};
use crate::ui::panel::{Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;

pub struct HamBandsPanel;

/// The fewest columns a tile is drawn in the full form.
const FULL_MIN: u16 = 16;
/// The fewest columns a tile is drawn in at all; narrower, the bands are
/// one line.
const TILE_MIN: u16 = 10;

/// How the tiles stand in `width` columns for `n` bands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Full,
    Short,
    Line,
}

fn form(width: u16, n: usize) -> Form {
    if n == 0 {
        return Form::Line;
    }
    match width / n as u16 {
        w if w >= FULL_MIN => Form::Full,
        w if w >= TILE_MIN => Form::Short,
        _ => Form::Line,
    }
}

/// A band on the one line: `20m 10`, `160m ·`.
fn one_line_cell(t: &HamTile) -> String {
    let count = match t.visit.value() {
        Some(v) => v.voices.to_string(),
        None => "·".to_string(),
    };
    format!("{} {count}", t.title.replace(' ', ""))
}

/// Where each band stands in `area`: tiles of equal width, the last taking
/// what is left, or on one line its cell.
fn columns(area: Rect, r: &Ham) -> Vec<(u16, u16)> {
    let n = r.bands.len();
    if n == 0 {
        return Vec::new();
    }
    if form(area.width, n) != Form::Line {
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

/// What a tile says under its name, and whether it is said dim: the voices
/// now on the band listened to, the voices and how long ago where it was
/// visited, `·` where never, and where the radio cannot tune it, why.
/// A scan puts its own words first.
fn words(t: &HamTile, short: bool) -> (String, bool) {
    if let Some(why) = t.tunable.absent() {
        return (
            if short {
                "can't tune".to_string()
            } else {
                why.to_string()
            },
            true,
        );
    }
    let voices = |n: usize| {
        if n == 1 {
            "1 voice".to_string()
        } else {
            format!("{n} voices")
        }
    };
    if let Some(s) = &t.scan {
        if s.now {
            return ("listening…".to_string(), false);
        }
        if let Some(n) = s.voices {
            return (
                if short {
                    format!("{n} scan")
                } else {
                    format!("{:<10}scan", voices(n))
                },
                false,
            );
        }
    }
    match t.visit.value() {
        Some(v) if t.current => (
            if short {
                format!("{} now", v.voices)
            } else {
                format!("{} now", voices(v.voices))
            },
            false,
        ),
        Some(v) if short => (format!("{}, {}", v.voices, ago(v.ago_s)), false),
        Some(v) => (format!("{} · {}", v.voices, ago(v.ago_s)), false),
        None => ("·".to_string(), true),
    }
}

/// The suffix while the bands are scanned: which band, how far, and how to
/// stop.
fn scan_words(r: &Ham) -> Option<String> {
    let scanned: Vec<&HamTile> = r.bands.iter().filter(|t| t.scan.is_some()).collect();
    let (at, now) = scanned
        .iter()
        .enumerate()
        .find(|(_, t)| t.scan.as_ref().is_some_and(|s| s.now))?;
    Some(format!(
        " · scanning 6 s a band: {}, {} of {} · Esc stops",
        now.title,
        at + 1,
        scanned.len()
    ))
}

impl Panel for HamBandsPanel {
    fn name(&self) -> &'static str {
        "ham_bands"
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 3)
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
        let rows = if form(area.width, r.bands.len()) == Form::Line {
            1
        } else {
            2
        };
        if row < area.y || row >= area.y + rows {
            return None;
        }
        let i = columns(area, r)
            .iter()
            .position(|&(x, w)| column >= x && column < x + w)?;
        r.bands[i].tunable.value()?;
        crate::signal::listen::bands::band(&r.bands[i].id).map(|b| Target::Band(b.id))
    }

    fn preferred_height(&self, width: u16, state: &crate::ui::View<'_>) -> u16 {
        let n = readings(state).readings.bands.len();
        if form(width.saturating_sub(2), n) == Form::Line {
            3
        } else {
            4
        }
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("BANDS").stale_when(Staleness::Never);
        let g = readings(state);
        if let Some(s) = scan_words(&g.readings) {
            return chrome.suffix(s);
        }
        match g.readings.place.value() {
            Some(p) => chrome.suffix(format!(
                " · IARU Region {} · the voices heard, and when",
                p.region
            )),
            None => chrome.suffix(" · every region's edges · set your position for your band plan"),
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
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let n = r.bands.len();
        if n == 0 || area.height == 0 {
            return;
        }
        let placed = r.place.value().is_some();
        let at = columns(area, r);
        let shape = form(area.width, n);
        if shape == Form::Line {
            for (t, (x, _)) in r.bands.iter().zip(&at) {
                let style = if t.current {
                    lead.bg(theme.passband())
                } else if t.tunable.value().is_none() {
                    dim
                } else {
                    value
                };
                put(buf, area, *x, area.y, &one_line_cell(t), style);
            }
            return;
        }
        let short = shape == Form::Short;
        for (i, (t, &(x, w))) in r.bands.iter().zip(&at).enumerate() {
            let inner = w.saturating_sub(1);
            let tunable = t.tunable.value().is_some();
            if t.current {
                for y in area.y..area.bottom().min(area.y + 2) {
                    for cx in x..x + inner {
                        buf[(cx, y)].set_bg(theme.passband());
                    }
                }
            }
            let title = match (t.current, tunable) {
                (true, _) => lead,
                (false, true) => value,
                (false, false) => dim,
            };
            let nx = put(buf, area, x + 1, area.y, &t.title, title);
            // The sideband: beside the name in the short form, at the
            // tile's right in the full; with no position, none is said,
            // as the plan that sets it is not known.
            if placed {
                let sb = &t.sideband;
                let sx = if short {
                    nx + 1
                } else {
                    (x + inner).saturating_sub(sb.len() as u16 + 1)
                };
                put(buf, area, sx, area.y, sb, if tunable { label } else { dim });
            }
            let (said, faint) = words(t, short);
            let room = inner.saturating_sub(1) as usize;
            put(
                buf,
                area,
                x + 1,
                area.y + 1,
                &fit(&said, room),
                if faint { dim } else { value },
            );
            if i + 1 < n {
                for y in area.y..area.bottom().min(area.y + 2) {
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
    use crate::ui::panels::radio::ham::sample::{nowhere, twenty, ui};
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        draw_view(HamBandsPanel, w, h, &View::new(m, &ui(w, 41)))
    }

    #[test]
    fn a_tile_per_band_with_its_sideband() {
        let l = lines(&twenty(), 191, 4);
        assert!(
            l[0].contains("BANDS╶ · IARU Region 1 · the voices heard, and when"),
            "{}",
            l[0]
        );
        for name in [
            "160 m", "80 m", "60 m", "40 m", "20 m", "10 m", "2 m", "70 cm",
        ] {
            assert!(l[1].contains(name), "{name}: {}", l[1]);
        }
        assert!(l[1].contains("160 m      LSB"), "{}", l[1]);
        assert!(l[1].contains("20 m       USB"), "{}", l[1]);
        assert!(l[2].contains("9 · 41 min"), "{}", l[2]);
        assert!(l[2].contains("14 · 8 min"), "{}", l[2]);
    }

    #[test]
    fn the_band_listened_to_says_voices_now() {
        let m = twenty();
        let l = lines(&m, 191, 4);
        assert!(l[2].contains("10 voices now"), "{}", l[2]);
        let x = l[1]
            .find("20 m")
            .map(|i| l[1][..i].chars().count())
            .unwrap() as u16;
        let buf = draw_buffer_view(HamBandsPanel, 191, 4, &View::new(&m, &ui(191, 41)));
        let theme = crate::Theme::sdr();
        assert_eq!(buf[(x + 2, 2)].bg, theme.passband());
        let y = l[1]
            .find("40 m")
            .map(|i| l[1][..i].chars().count())
            .unwrap() as u16;
        assert_ne!(buf[(y + 2, 2)].bg, theme.passband());
    }

    #[test]
    fn a_band_beyond_the_radio_is_dim_not_quiet() {
        let m = twenty();
        let l = lines(&m, 191, 4);
        assert!(l[2].contains("not on Airspy HF"), "{}", l[2]);
        let x = l[2]
            .find("not on")
            .map(|i| l[2][..i].chars().count())
            .unwrap() as u16;
        let buf = draw_buffer_view(HamBandsPanel, 191, 4, &View::new(&m, &ui(191, 41)));
        assert_eq!(buf[(x, 2)].fg, crate::Theme::sdr().stale);
        // A band never visited is quiet, not dim for want of reach.
        assert!(l[2].contains("│ ·"), "{}", l[2]);
    }

    #[test]
    fn narrow_tiles_take_the_short_form() {
        let l = lines(&twenty(), 130, 4);
        assert!(l[1].contains("160 m LSB"), "{}", l[1]);
        assert!(l[2].contains("9, 41 min"), "{}", l[2]);
        assert!(l[2].contains("10 now"), "{}", l[2]);
        assert!(l[2].contains("can't tune"), "{}", l[2]);
        let l = lines(&twenty(), 100, 3);
        assert!(
            l[1].contains("20m 10") && l[1].contains("160m ·"),
            "{}",
            l[1]
        );
    }

    #[test]
    fn the_scan_says_where_it_is() {
        let mut m = twenty();
        let tunable: Vec<&'static str> = crate::signal::listen::bands::ssb()
            .filter(|b| crate::engine::command::ssb_reach(&m, b).is_ok())
            .map(|b| b.id)
            .collect();
        let at = tunable.iter().position(|id| *id == "ssb_15").unwrap();
        m.watch.scan = Some(crate::state::watch::Scan {
            bands: tunable.clone(),
            at,
            since: std::time::Instant::now(),
            from: (Some("ssb_20"), None),
        });
        let l = lines(&m, 191, 4);
        assert!(
            l[0].contains(&format!(
                "scanning 6 s a band: 15 m, {} of {} · Esc stops",
                at + 1,
                tunable.len()
            )),
            "{}",
            l[0]
        );
        assert!(l[2].contains("listening…"), "{}", l[2]);
        assert!(l[2].contains("9 voices  scan"), "{}", l[2]);
    }

    #[test]
    fn with_no_place_every_regions_edges() {
        let l = lines(&nowhere(), 191, 4);
        assert!(
            l[0].contains("· every region's edges · set your position for your band plan"),
            "{}",
            l[0]
        );
        assert!(!l[1].contains("LSB"), "{}", l[1]);
    }
}

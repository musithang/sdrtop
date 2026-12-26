// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The reach: where the band is open to, and how that is changing.
//!
//! Time across (the last hour, or as much of it as this session has
//! heard), distance up on World's logarithmic scale from 100 to 20 000 km,
//! a half-block pixel where decodes fell, coloured by the strongest of them
//! on the Band view's one SNR key ([`super::snr_colour`]): an opening reads
//! as a cloud climbing and the skip zone as the empty band beneath it. A decode is
//! placed only by a locator its station sent; the rest are counted in the
//! title, never placed (POLICY.md, rule 2). Without your position there are
//! no distances, and the plot says where to set it; the rows below it still
//! hold.
//!
//! Below the plot, on the same time axis: decodes a cycle, even cycles above
//! the rule and odd hanging below it, a column never read (its cycles all
//! cut or skipped) marked `×` on the rule rather than drawn as quiet; the noise under the band
//! ([`crate::signal::ft8::floor`]), relative and within one setting, a cycle
//! past the radio's hold marked `×` and a change of setting `┊`; and the
//! farthest station of each quarter hour, by name. A band change and the sun
//! crossing the horizon at your station are dated marks across the plot.

use ratatui::{
    layout::Rect,
    style::{Color, Style},
    Frame,
};

use super::{hanging, placed, say, snr_colour, window, Pixels, Placed, SNR_RANGE};
use crate::state::ft8::{CycleMark, CycleOutcome};
use crate::state::SdrMetrics;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::ft8::{km, put};
use crate::ui::picture::{Canvas, Ink};

pub struct Ft8ReachPanel;

/// World's distance scale.
pub const KM_RANGE: (f64, f64) = (100.0, 20_000.0);

/// The distances ruled across the plot, km, and their labels.
const DISTANCES: [(f64, &str); 6] = [
    (20_000.0, "20 000"),
    (10_000.0, "10 000"),
    (3_000.0, " 3 000"),
    (1_000.0, " 1 000"),
    (300.0, "   300"),
    (100.0, "   100"),
];

/// The label column, and the room on the right for the units.
const LEFT: u16 = 9;
const RIGHT: u16 = 13;

/// Rows under the plot: the axis, activity (3), the floor (3), the farthest.
const AXIS: u16 = 1;
const ACTIVITY: u16 = 3;
const FLOOR: u16 = 3;
const FARTHEST: u16 = 1;

/// The least the plot keeps before the rows under it give way.
const MIN_PLOT: u16 = 4;

const EIGHTHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// Where `km` sits on the scale, 0 at 100 km and 1 at 20 000.
pub fn km_frac(km: f64) -> f64 {
    let (lo, hi) = (KM_RANGE.0.log10(), KM_RANGE.1.log10());
    ((km.clamp(KM_RANGE.0, KM_RANGE.1)).log10() - lo) / (hi - lo)
}

/// Which rows under the plot fit `h` inner rows: (activity, floor).
pub fn rows_under(h: u16) -> (bool, bool) {
    let all = AXIS + ACTIVITY + FLOOR + FARTHEST;
    if h >= MIN_PLOT + all {
        (true, true)
    } else if h >= MIN_PLOT + AXIS + ACTIVITY + FARTHEST {
        (true, false)
    } else {
        (false, false)
    }
}

impl Panel for Ft8ReachPanel {
    fn name(&self) -> &'static str {
        "ft8_reach"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (LEFT + RIGHT + 40, MIN_PLOT + AXIS + FARTHEST + 2)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let mut chrome = PanelChrome::new("Reach").stale_when(Staleness::NotStreaming);
        if let Some((pts, unplaced)) = placed(state) {
            chrome.suffix = Some(format!(
                "  the last hour: {} placed · {unplaced} without a locator",
                pts.len()
            ));
        }
        chrome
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
        let Some((t0, t1)) = window(state) else {
            say(buf, area, "waiting for the first cycle", theme);
            return;
        };
        let cols = area.width.saturating_sub(LEFT + RIGHT + 1);
        if cols < 20 {
            say(buf, area, "too narrow for the reach", theme);
            return;
        }
        let (with_activity, with_floor) = rows_under(area.height);
        let under = AXIS
            + FARTHEST
            + if with_activity { ACTIVITY } else { 0 }
            + if with_floor { FLOOR } else { 0 };
        let rows = area.height.saturating_sub(under).max(1);
        let plot = Rect::new(area.x, area.y, area.width, rows);
        let x0 = area.x + 1 + LEFT;
        let span = (t1 - t0).max(15.0);
        let col_of = |unix: f64| -> u16 { (((unix - t0) / span) * f64::from(cols)) as u16 };
        let hour: Vec<&CycleMark> = state.ft8.cycle_hour.iter().collect();

        let placed = placed(state);
        let mut pictured = false;
        match &placed {
            Some((pts, _)) => {
                draw_plot(buf, plot, x0, cols, pts, t0, span, theme);
                let within = Rect::new(x0, plot.y, cols, rows);
                let dated = dated(&hour, state, t0, t1, theme);
                pictured = state
                    .canvas()
                    .is_some_and(|c| picture(buf, within, pts, &dated, (t0, span), c, theme));
            }
            None => say(
                buf,
                plot,
                "no position: set it under Options › Station; the rows below still hold",
                theme,
            ),
        }
        if !pictured {
            let dated = dated(&hour, state, t0, t1, theme);
            marks(buf, plot, x0, cols, &dated, &col_of);
        }
        let mut y = area.y + rows;
        axis(buf, area, y, x0, cols, t0, t1, &col_of, theme);
        y += AXIS;
        if with_activity {
            activity(buf, area, y, x0, cols, &hour, &col_of, theme);
            y += ACTIVITY;
        }
        if with_floor {
            floor(
                buf,
                area,
                y,
                x0,
                cols,
                &hour,
                &col_of,
                state.canvas(),
                theme,
            );
            y += FLOOR;
        }
        if let Some((pts, _)) = &placed {
            farthest(buf, area, y, x0, pts, t0, t1, theme);
        }
    }
}

/// The plot: the distance lines, then a pixel where decodes fell, coloured
/// by the strongest; the colour's key in the right margin.
#[allow(clippy::too_many_arguments)]
fn draw_plot(
    buf: &mut ratatui::buffer::Buffer,
    plot: Rect,
    x0: u16,
    cols: u16,
    pts: &[Placed],
    t0: f64,
    span: f64,
    t: &crate::Theme,
) {
    let rows = plot.height;
    let row_of = |km: f64| ((1.0 - km_frac(km)) * f64::from(rows - 1)).round() as u16;
    let mut labelled = Vec::new();
    for (d, text) in DISTANCES {
        let r = row_of(d);
        if labelled.contains(&r) {
            continue;
        }
        labelled.push(r);
        put(
            buf,
            plot,
            plot.x + 1,
            plot.y + r,
            text,
            Style::default().fg(t.label),
        );
        for c in 0..cols {
            put(
                buf,
                plot,
                x0 + c,
                plot.y + r,
                "┈",
                Style::default().fg(t.border_dim),
            );
        }
    }
    let mut px = Pixels::new(cols, rows);
    for p in pts {
        let x = ((p.unix - t0) / span * f64::from(cols)) as u16;
        let y = ((1.0 - km_frac(p.km)) * f64::from(px.height() - 1)).round() as u16;
        px.set(x, y, p.snr);
    }
    px.draw(buf, plot, x0, plot.y, &|v| snr_colour(t, v));
    let xr = x0 + cols + 1;
    let label = Style::default().fg(t.label);
    put(buf, plot, xr, plot.y, "km", label);
    if rows >= 5 {
        put(buf, plot, xr, plot.y + 2, "colour: SNR", label);
        for i in 0..11u16 {
            let v = SNR_RANGE.0 + (SNR_RANGE.1 - SNR_RANGE.0) * f64::from(i) / 10.0;
            put(
                buf,
                plot,
                xr + i,
                plot.y + 3,
                "█",
                Style::default().fg(snr_colour(t, v)),
            );
        }
        put(buf, plot, xr, plot.y + 4, "-24     +6", label);
    }
}

/// The plot in pixels over its own cells: each decode at its second and its
/// distance, the weaker first. `false` where it stays in characters.
fn picture(
    buf: &mut ratatui::buffer::Buffer,
    plot: Rect,
    pts: &[Placed],
    dated: &[(f64, Color)],
    (t0, span): (f64, f64),
    canvas: &Canvas,
    t: &crate::Theme,
) -> bool {
    let rows = f64::from(plot.height);
    // A distance is level with the middle of its label's row.
    let y = |km: f64| (1.0 - km_frac(km)) * (rows - 1.0) + 0.5;
    let mut weaker_first: Vec<&Placed> = pts.iter().collect();
    weaker_first.sort_by(|a, b| a.snr.total_cmp(&b.snr));
    canvas.plot(buf, plot, [0.0, span], [rows, 0.0], |ink| {
        for (d, _) in DISTANCES {
            let dash = span / f64::from(plot.width);
            for k in 0..plot.width {
                let x = f64::from(k) * dash;
                ink.line((x, y(d)), (x + dash / 2.0, y(d)), t.border_dim);
            }
        }
        for &(at, colour) in dated {
            ink.line((at - t0, 0.0), (at - t0, rows), colour);
        }
        for p in &weaker_first {
            ink.mark((p.unix - t0, y(p.km)), snr_colour(t, p.snr.round()));
        }
    })
}

/// What is marked across the plot: a change of band, and the sun crossing the
/// horizon at your station.
fn dated(
    hour: &[&CycleMark],
    m: &SdrMetrics,
    t0: f64,
    t1: f64,
    t: &crate::Theme,
) -> Vec<(f64, Color)> {
    let mut out = Vec::new();
    for w in hour.windows(2) {
        if w[0].dial_hz != w[1].dial_hz {
            out.push((w[1].start_unix, t.border_default));
        }
    }
    if let Some(home) = m.home.position() {
        out.extend(
            sun_crossings(home, t0, t1)
                .into_iter()
                .map(|at| (at, t.map_greyline)),
        );
    }
    out
}

/// The dated marks in characters, only over empty cells.
fn marks(
    buf: &mut ratatui::buffer::Buffer,
    plot: Rect,
    x0: u16,
    cols: u16,
    dated: &[(f64, Color)],
    col_of: &dyn Fn(f64) -> u16,
) {
    for (c, colour) in dated.iter().map(|&(at, colour)| (col_of(at), colour)) {
        if c >= cols {
            continue;
        }
        for r in 0..plot.height {
            let cell = &buf[(x0 + c, plot.y + r)];
            if cell.symbol() == " " || cell.symbol() == "┈" {
                put(
                    buf,
                    plot,
                    x0 + c,
                    plot.y + r,
                    "┊",
                    Style::default().fg(colour),
                );
            }
        }
    }
}

/// When the sun crossed the horizon at `home` between `t0` and `t1`, to the
/// minute.
pub fn sun_crossings(home: (f64, f64), t0: f64, t1: f64) -> Vec<f64> {
    let alt = |u: f64| crate::geo::sun::altitude_deg(crate::geo::sun::subsolar(u), home);
    let mut out = Vec::new();
    let mut prev = alt(t0);
    let mut u = t0 + 60.0;
    while u <= t1 {
        let a = alt(u);
        if (prev > 0.0) != (a > 0.0) {
            out.push(u);
        }
        prev = a;
        u += 60.0;
    }
    out
}

fn hhmm(unix: f64) -> String {
    let s = unix.rem_euclid(86_400.0) as u64;
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

/// Time across, every ten minutes, and the sun's crossings named.
#[allow(clippy::too_many_arguments)]
fn axis(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    y: u16,
    x0: u16,
    cols: u16,
    t0: f64,
    t1: f64,
    col_of: &dyn Fn(f64) -> u16,
    t: &crate::Theme,
) {
    let mut tt = (t0 / 600.0).ceil() * 600.0;
    while tt <= t1 {
        let c = col_of(tt);
        if c + 5 <= cols {
            put(
                buf,
                area,
                x0 + c,
                y,
                &hhmm(tt),
                Style::default().fg(t.label),
            );
        }
        tt += 600.0;
    }
}

/// Decodes a cycle, even above the rule and odd hanging below it.
#[allow(clippy::too_many_arguments)]
fn activity(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    y: u16,
    x0: u16,
    cols: u16,
    hour: &[&CycleMark],
    col_of: &dyn Fn(f64) -> u16,
    t: &crate::Theme,
) {
    let n = usize::from(cols);
    let (mut even, mut odd) = (vec![0usize; n], vec![0usize; n]);
    // A column whose cycles were all cut or skipped was never read: it is
    // marked on the rule, not drawn as a quiet one (POLICY.md, rule 2).
    let (mut seen, mut read, mut cut) = (vec![false; n], vec![false; n], vec![false; n]);
    for c in hour {
        let col = usize::from(col_of(c.start_unix));
        if col < n {
            seen[col] = true;
            read[col] |= c.outcome == CycleOutcome::Decoded;
            cut[col] |= c.outcome == CycleOutcome::Cut;
            let side = if c.odd() { &mut odd } else { &mut even };
            side[col] = side[col].max(c.decodes);
        }
    }
    let top = even.iter().chain(&odd).copied().max().unwrap_or(0).max(1) as f64;
    let label = Style::default().fg(t.label);
    put(buf, area, area.x + 1, y, " even", label);
    put(
        buf,
        area,
        area.x + 1,
        y + 1,
        "decodes",
        Style::default().fg(t.border_dim),
    );
    put(buf, area, area.x + 1, y + 2, "  odd", label);
    for c in 0..n {
        let x = x0 + c as u16;
        let e = ((even[c] as f64 / top) * 8.0).round() as usize;
        put(buf, area, x, y, EIGHTHS[e], Style::default().fg(t.value));
        if seen[c] && !read[c] {
            // The stream broke in it (critical, as the load's sparkline
            // marks a cut) or the decoder had no room for it (warning).
            let ink = if cut[c] { t.status_crit } else { t.status_warn };
            put(buf, area, x, y + 1, "×", Style::default().fg(ink));
        } else {
            put(buf, area, x, y + 1, "─", Style::default().fg(t.border_dim));
        }
        // Odd hangs from the rule.
        let o = ((odd[c] as f64 / top) * 8.0).round() as usize;
        if let Some(glyph) = hanging(o) {
            put(buf, area, x, y + 2, glyph, Style::default().fg(t.value));
        }
    }
    put(buf, area, x0 + cols + 1, y, &format!("max {top:.0}"), label);
}

/// The noise under the band, a column's median, held and changed marked.
#[allow(clippy::too_many_arguments)]
fn floor(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    y: u16,
    x0: u16,
    cols: u16,
    hour: &[&CycleMark],
    col_of: &dyn Fn(f64) -> u16,
    canvas: Option<&Canvas>,
    t: &crate::Theme,
) {
    let n = usize::from(cols);
    let mut per: Vec<Vec<f64>> = vec![Vec::new(); n];
    let mut held = vec![false; n];
    let mut changed = vec![false; n];
    for w in hour.windows(2) {
        if w[0].segment != w[1].segment {
            let c = usize::from(col_of(w[1].start_unix));
            if c < n {
                changed[c] = true;
            }
        }
    }
    for c in hour {
        let col = usize::from(col_of(c.start_unix));
        if col >= n {
            continue;
        }
        if c.held {
            held[col] = true;
        } else if let Some(v) = c.floor_db_hz {
            per[col].push(f64::from(v));
        }
    }
    let med: Vec<Option<f64>> = per
        .into_iter()
        .map(|mut v| {
            v.sort_by(f64::total_cmp);
            (!v.is_empty()).then(|| v[v.len() / 2])
        })
        .collect();
    let label = Style::default().fg(t.label);
    let dim = Style::default().fg(t.border_dim);
    put(buf, area, area.x + 1, y, " floor", label);
    let known: Vec<f64> = med.iter().flatten().copied().collect();
    if known.is_empty() {
        put(
            buf,
            area,
            x0,
            y + 1,
            "no floor read: held, changed, or the band never paused",
            label,
        );
        return;
    }
    let lo = known.iter().copied().fold(f64::MAX, f64::min);
    let hi = known.iter().copied().fold(f64::MIN, f64::max).max(lo + 1.0);
    put(buf, area, area.x + 1, y + 1, &format!("{hi:6.1}"), dim);
    put(buf, area, area.x + 1, y + 2, &format!("{lo:6.1}"), dim);
    let mut px = Pixels::new(cols, 3);
    for (c, v) in med.iter().enumerate() {
        if let Some(v) = v {
            let fy = (((hi - v) / (hi - lo)) * f64::from(px.height() - 1)).round() as u16;
            px.set(c as u16, fy, *v);
        }
    }
    // In pixels a line through the medians, broken where there is none and
    // where the setting changed.
    let strip = Rect::new(x0, y, cols, 3);
    let edge = (hi - lo) / 10.0;
    let draw = |ink: &mut dyn Ink| {
        for c in (0..n).filter(|&c| changed[c]) {
            ink.line((c as f64, lo - edge), (c as f64, hi + edge), t.border_dim);
        }
        for (c, v) in med.iter().enumerate() {
            let Some(v) = *v else { continue };
            ink.dot((c as f64, v), t.value);
            let before = c.checked_sub(1).filter(|_| !changed[c]);
            if let Some(b) = before.and_then(|b| med[b]) {
                ink.line((c as f64 - 1.0, b), (c as f64, v), t.value);
            }
        }
    };
    let (across, up) = ([-0.5, n as f64 - 0.5], [lo - edge, hi + edge]);
    let pictured = canvas.is_some_and(|c| c.plot(buf, strip, across, up, draw));
    if !pictured {
        px.draw(buf, area, x0, y, &|_| t.value);
    }
    for c in 0..n {
        let x = x0 + c as u16;
        if held[c] {
            put(buf, area, x, y, "×", Style::default().fg(t.status_warn));
        } else if changed[c] && !pictured {
            for r in 0..3 {
                put(buf, area, x, y + r, "┊", dim);
            }
        }
    }
    if let Some(canvas) = canvas.filter(|_| pictured) {
        canvas.labelled(buf, strip);
    }
    let segments = hour.last().map_or(0, |c| c.segment) - hour.first().map_or(0, |c| c.segment) + 1;
    put(buf, area, x0 + cols + 1, y, "dBFS/Hz", label);
    put(buf, area, x0 + cols + 1, y + 1, "relative,", dim);
    let within = if segments == 1 {
        "one setting".to_string()
    } else {
        format!("{segments} settings")
    };
    put(buf, area, x0 + cols + 1, y + 2, &within, dim);
}

/// The farthest station of each quarter hour, as far as the row has room.
#[allow(clippy::too_many_arguments)]
fn farthest(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    y: u16,
    x0: u16,
    pts: &[Placed],
    t0: f64,
    t1: f64,
    t: &crate::Theme,
) {
    put(
        buf,
        area,
        area.x + 1,
        y,
        "farthest",
        Style::default().fg(t.label),
    );
    let mut x = x0;
    let mut b = (t0 / 900.0).floor() * 900.0;
    while b < t1 {
        let best = pts
            .iter()
            .filter(|p| p.unix >= b && p.unix < b + 900.0)
            .max_by(|a, c| a.km.total_cmp(&c.km));
        let text = match best {
            Some(p) => format!("{}  {} km {}", hhmm(b), km(p.km), p.call),
            None => format!("{}  none placed", hhmm(b)),
        };
        if x + text.chars().count() as u16 > area.right() {
            break;
        }
        x = put(buf, area, x, y, &text, Style::default().fg(t.value)) + 4;
        b += 900.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw;

    /// Cells holding a pixel or two.
    fn pixel_cells(lines: &[String]) -> usize {
        lines
            .iter()
            .flat_map(|l| l.chars())
            .filter(|c| *c == '▀' || *c == '▄')
            .count()
    }

    #[test]
    fn the_scale_is_worlds_log_scale() {
        assert_eq!(km_frac(100.0), 0.0);
        assert_eq!(km_frac(20_000.0), 1.0);
        assert!((km_frac(1_000.0) - 1.0 / (200f64).log10()).abs() < 1e-12);
        assert_eq!(km_frac(10.0), 0.0);
    }

    #[test]
    fn the_rows_under_the_plot_give_way_from_the_floor() {
        assert_eq!(rows_under(20), (true, true));
        assert_eq!(rows_under(9), (true, false));
        assert_eq!(rows_under(6), (false, false));
    }

    /// Every placed decode is a dot, unless two land on the same dot; the
    /// title counts the ones without a locator.
    #[test]
    fn every_placed_decode_is_a_dot() {
        let m = SdrMetrics::fixture().streaming().ft8_hour();
        let (pts, unplaced) = placed(&m).unwrap();
        assert!(pts.len() > 100, "{}", pts.len());
        let lines = draw(Ft8ReachPanel, 191, 26, &m);
        assert!(
            lines[0].contains(&format!("{} placed · {unplaced} without", pts.len())),
            "{}",
            lines[0]
        );
        // Pixels in the plot: at least one, never more cells than decodes.
        let plot = &lines[1..14];
        let cells = pixel_cells(plot);
        assert!(cells > 0 && cells <= pts.len(), "{cells} of {}", pts.len());
        let all = lines.join("\n");
        assert!(all.contains("farthest"), "{all}");
        assert!(
            all.contains("dBFS/Hz") && all.contains("one setting"),
            "{all}"
        );
        assert!(
            all.contains('×'),
            "the fixture holds one cycle in twenty: {all}"
        );
    }

    #[test]
    fn without_a_position_it_says_so_and_keeps_the_rows_below() {
        let mut m = SdrMetrics::fixture().streaming().ft8_hour();
        m.home.latitude = None;
        m.home.longitude = None;
        let all = draw(Ft8ReachPanel, 191, 26, &m).join("\n");
        assert!(all.contains("no position"), "{all}");
        assert!(all.contains("decodes") && all.contains("floor"), "{all}");
        assert!(!all.contains("farthest"), "{all}");
    }

    #[test]
    fn before_any_cycle_it_waits() {
        let all = draw(Ft8ReachPanel, 191, 26, &SdrMetrics::fixture()).join("\n");
        assert!(all.contains("waiting for the first cycle"), "{all}");
    }

    /// A short session is drawn as short: the axis starts at its first
    /// cycle, not an hour back.
    #[test]
    fn a_short_session_keeps_its_own_start() {
        let mut m = SdrMetrics::fixture().streaming().ft8_hour();
        let hour = std::sync::Arc::make_mut(&mut m.ft8.cycle_hour);
        hour.drain(..200);
        let (t0, t1) = window(&m).unwrap();
        assert_eq!(t1 - t0, 40.0 * 15.0);
    }

    #[test]
    fn the_sun_is_found_crossing_the_horizon() {
        // Budapest, 2026-11-08: the sun set about 15:19 UTC.
        let day = 1_794_096_000.0;
        let set = sun_crossings((47.497, 19.04), day + 14.0 * 3600.0, day + 16.0 * 3600.0);
        assert_eq!(set.len(), 1);
        let hm = (set[0] - day) / 60.0;
        assert!((hm - (15.0 * 60.0 + 19.0)).abs() < 10.0, "{hm}");
    }

    /// A column whose cycles were all cut is marked on the activity rule in
    /// critical ink, one only skipped in warning ink; a column with a
    /// decoded cycle keeps its rule.
    #[test]
    fn a_column_never_read_is_marked_not_drawn_quiet() {
        let mut m = SdrMetrics::fixture().streaming().ft8_hour();
        let theme = crate::Theme::sdr();
        let hour = std::sync::Arc::make_mut(&mut m.ft8.cycle_hour);
        let n = hour.len();
        // Ten minutes cut, then ten skipped, in the middle of the hour.
        for (k, c) in hour.iter_mut().enumerate() {
            if (n / 3..n / 3 + 40).contains(&k) {
                c.outcome = CycleOutcome::Cut;
                c.decodes = 0;
            } else if (n / 3 + 40..n / 3 + 80).contains(&k) {
                c.outcome = CycleOutcome::Skipped;
                c.decodes = 0;
            }
        }
        let buf = crate::ui::fixture::draw_buffer(Ft8ReachPanel, 191, 26, &m);
        let row = |y: u16| {
            (0..191u16)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        };
        let y = (0..26u16)
            .find(|&y| row(y).contains("decodes"))
            .expect("the activity rule");
        let marks: Vec<_> = (0..191u16)
            .filter(|&x| buf[(x, y)].symbol() == "×")
            .map(|x| buf[(x, y)].fg)
            .collect();
        assert!(marks.contains(&theme.status_crit), "{}", row(y));
        assert!(marks.contains(&theme.status_warn), "{}", row(y));
        assert!(row(y).contains('─'), "{}", row(y));
        // Without them, no column is marked.
        let clean = SdrMetrics::fixture().streaming().ft8_hour();
        let buf = crate::ui::fixture::draw_buffer(Ft8ReachPanel, 191, 26, &clean);
        let row = |y: u16| {
            (0..191u16)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        };
        assert!(!row(y).contains('×'), "{}", row(y));
    }

    /// The two plots are pictures; the scales, the activity between them and
    /// the crosses of what was held are characters.
    #[test]
    fn in_pixels_the_scales_and_the_crosses_stay() {
        let m = SdrMetrics::fixture().streaming().ft8_hour();
        let (pixels, places) = crate::ui::fixture::on_canvas(Ft8ReachPanel, 191, 26, &m);
        assert_eq!(places.len(), 2, "{places:?}");
        let row = |y: u16| -> String { (0..191).map(|x| pixels[(x, y)].symbol()).collect() };
        let lines: Vec<String> = (0..26).map(row).collect();
        for at in places.iter().flat_map(|p| p.positions()) {
            let left = pixels[at].symbol();
            assert!(!["▀", "▄", "┈", "┊"].contains(&left), "{at}: {left}");
        }
        let drawn = draw(Ft8ReachPanel, 191, 26, &m);
        for (y, (is, was)) in lines.iter().zip(&drawn).enumerate() {
            let inside = |x: usize| {
                places
                    .iter()
                    .any(|p| p.contains((x as u16, y as u16).into()))
            };
            for (x, (a, b)) in is.chars().zip(was.chars()).enumerate() {
                assert!(a == b || inside(x) && b != '×', "{x},{y}: {b} became {a}");
            }
        }
    }
}

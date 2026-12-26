// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The bar chart: an LO-centred slice of the spectrum drawn in block characters,
//! with a marker row above it and a frequency axis below.
//!
//! Not a ratatui `Canvas` - the whole point of this plot is that the carrier, its
//! mirror and the DC spike are *the same three columns* in the marker row, the
//! bars and the axis, and colouring a column consistently across all three is
//! what makes the mirror symmetry legible. Block cells give that column identity;
//! a braille canvas would put two peaks in one cell.
//!
//! A picture in pixels can have both: it goes over the bars, finer than they
//! are, with the carrier's column and its mirror's still a column wide.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
};

use super::tint::Tint;
use crate::ui::picture::{ground, Canvas, Ink};

/// The dBFS window: the floor 10 dB under its bottom, the strongest bin 5 dB
/// under its top, both on 10 dB lines, never above full scale. A fixed
/// 0 to -120 dBFS left the top half of the chart empty on every real capture.
fn y_range(bins: &[f32], floor: f32) -> (f32, f32) {
    let max = bins.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let top = (((max + 5.0) / 10.0).ceil() * 10.0).min(0.0);
    let bottom = ((floor - 10.0) / 10.0).floor() * 10.0;
    (bottom.min(top - 20.0), top)
}

/// Partial-cell block ramp: index 0 = empty, 8 = full cell.
const BLOCKS: [char; 9] = [
    ' ', '\u{2581}', '\u{2582}', '\u{2583}', '\u{2584}', '\u{2585}', '\u{2586}', '\u{2587}',
    '\u{2588}',
];

/// Gutter width holding the dBFS tick labels ("−120").
pub(super) const GUTTER: usize = 4;

/// The LO-centred frequency window the chart spans, and the three frequencies
/// that get their own colour in it.
pub(super) struct Window {
    pub left_hz: f64,
    pub right_hz: f64,
    /// The frame's centre: where its bins are counted from.
    pub center_hz: f64,
    /// The LO: what the mirror reflects about, and what the axis names.
    pub lo_hz: f64,
    pub carrier_hz: f64,
    pub image_hz: f64,
}

impl Window {
    /// The window wide enough to hold both the carrier and its mirror, with a
    /// floor on the span so a carrier sitting on the LO still gets a readable
    /// slice rather than collapsing to nothing.
    /// Centred on the LO, `lo_offset_hz` from the frame's centre; the carrier
    /// is `carrier_offset_hz` from the centre and its mirror as far the other
    /// side of the LO.
    pub(super) fn new(
        center_hz: f64,
        lo_offset_hz: f64,
        carrier_offset_hz: f64,
        rate: f64,
    ) -> Self {
        let lo_hz = center_hz + lo_offset_hz;
        let carrier_hz = center_hz + carrier_offset_hz;
        let off = (carrier_hz - lo_hz).abs().max(rate * 0.04);
        let span = (off * 1.5).min(rate / 2.0).max(1.0);
        Self {
            left_hz: lo_hz - span,
            right_hz: lo_hz + span,
            center_hz,
            lo_hz,
            carrier_hz,
            image_hz: 2.0 * lo_hz - carrier_hz,
        }
    }

    fn width_hz(&self) -> f64 {
        (self.right_hz - self.left_hz).max(1.0)
    }

    /// Which display column a frequency lands in, or `None` outside the window.
    fn col_of(&self, fhz: f64, chart_w: usize) -> Option<usize> {
        if fhz < self.left_hz || fhz >= self.right_hz {
            return None;
        }
        Some((((fhz - self.left_hz) / self.width_hz()) * chart_w as f64) as usize)
            .map(|c| c.min(chart_w - 1))
    }
}

/// What the chart marks beyond the bars: where the carrier's level is
/// carried across to its mirror, and what the gap is called. `None` draws the
/// spectrum and the LO alone, for a carrier that has no image to show.
pub(super) struct Gap {
    pub carrier_dbfs: f32,
    pub image_dbfs: f32,
    /// `30 dB`, `≥17 dB` or `5 dB?`.
    pub label: String,
}

/// What the bars show, for a terminal that draws it in pixels over them.
pub(super) struct Bars<'a> {
    bins: &'a [f32],
    bin_hz: f64,
    win: &'a Window,
    gap: Option<&'a Gap>,
    /// The scale's foot and its top, dBFS.
    scale: (f32, f32),
    /// The columns the bars take, and the rows, the first of them under the
    /// marker row.
    pub size: (usize, usize),
    carrier_col: Option<usize>,
    image_col: Option<usize>,
    /// Where the gap's figure is written: its column and its row.
    label: Option<(usize, usize)>,
}

impl Bars<'_> {
    /// Over the bars at `area`.
    pub(super) fn picture(&self, buf: &mut Buffer, area: Rect, canvas: &Canvas, tint: &Tint) {
        let (Some((cell, _)), Some(paper)) = (canvas.plots(area, buf.area), canvas.paper()) else {
            return;
        };
        let cell = usize::from(cell);
        let heights = self.levels(self.size.0 * cell);
        let (bottom, top) = self.scale;
        let x = [0.0, heights.len() as f64 - 1.0];
        let y = [f64::from(bottom), f64::from(top)];
        let pictured = canvas.plot(buf, area, x, y, |ink: &mut dyn Ink| {
            ground(ink, &heights, bottom, paper, |i| {
                if Some(i / cell) == self.carrier_col {
                    tint.carrier
                } else if Some(i / cell) == self.image_col {
                    tint.image
                } else {
                    tint.base
                }
            });
            // The carrier's level at its mirror, and the way down to it.
            if let (Some(g), Some(m)) = (self.gap, self.image_col) {
                let (carrier, image) = (f64::from(g.carrier_dbfs), f64::from(g.image_dbfs));
                let place = |cells: usize| (cells * cell) as f64;
                let middle = place(m) + cell as f64 / 2.0;
                let left = place(m.saturating_sub(1));
                ink.line((left, carrier), (place(m + 2), carrier), tint.carrier);
                ink.line((middle, carrier), (middle, image), tint.label);
            }
        });
        if !pictured {
            return;
        }
        if let (Some(g), Some((col, row))) = (self.gap, self.label) {
            let (x, y) = (area.x + col as u16, area.y + row as u16);
            let room = usize::from(area.right().saturating_sub(x));
            buf.set_stringn(x, y, &g.label, room, Style::default().fg(tint.label));
        }
        canvas.labelled(buf, area);
    }

    /// The level at each of `n` places across the window: the strongest bin
    /// there, or between two bins the line from one to the other.
    fn levels(&self, n: usize) -> Vec<f32> {
        let all = self.bins.len();
        // The bin, and what part of the way to the next, a place is at.
        let bin = |place: f64| {
            let hz = self.win.left_hz + place / n as f64 * self.win.width_hz();
            (hz - self.win.center_hz) / self.bin_hz + all as f64 / 2.0
        };
        (0..n)
            .map(|i| {
                let (from, to) = (bin(i as f64), bin(i as f64 + 1.0));
                let within = |b: f64| (b.ceil().max(0.0) as usize).min(all);
                let there = self.bins.get(within(from)..within(to)).unwrap_or(&[]);
                if !there.is_empty() {
                    return there.iter().copied().fold(self.scale.0, f32::max);
                }
                let middle = (from + to) / 2.0;
                if middle < 0.0 || middle > all as f64 - 1.0 {
                    return self.scale.0;
                }
                let (a, b) = (middle.floor() as usize, middle.ceil() as usize);
                let share = (middle - middle.floor()) as f32;
                (self.bins[a] + (self.bins[b] - self.bins[a]) * share).max(self.scale.0)
            })
            .collect()
    }
}

/// Render the marker row, the bar rows and the frequency-axis row into `out`.
/// Draws nothing when the area is too small to be read.
///
/// Returns the bars, for a picture over them.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw<'a>(
    out: &mut Vec<Line<'static>>,
    bins: &'a [f32],
    rate: f64,
    floor: f32,
    win: &'a Window,
    gap: Option<&'a Gap>,
    chart_w: usize,
    chart_h: usize,
    tint: &Tint,
) -> Option<Bars<'a>> {
    if chart_w < 8 || chart_h < 3 {
        return None;
    }
    let n = bins.len();
    let bin_hz = rate / n as f64;
    let (bottom, top) = y_range(bins, floor);
    // Aggregate bins into columns (peak per column), single O(n) pass.
    let mut col_level = vec![bottom; chart_w];
    for (i, &v) in bins.iter().enumerate() {
        let bf = win.center_hz + (i as f64 - n as f64 / 2.0) * bin_hz;
        if let Some(c) = win.col_of(bf, chart_w) {
            col_level[c] = col_level[c].max(v);
        }
    }
    let carrier_col = gap.and(win.col_of(win.carrier_hz, chart_w));
    let image_col = gap.and(win.col_of(win.image_hz, chart_w));
    let lo_col = win.col_of(win.lo_hz, chart_w);
    let rows = chart_h as f32;
    // Rows down from the top, fractional, for a level.
    let depth = |db: f32| ((top - db) / (top - bottom)).clamp(0.0, 1.0) * rows;

    // The marker row: the LO always, the carrier and its mirror when there is
    // an image to show.
    let mut cells = vec![(' ', tint.rule); chart_w];
    if let Some(c) = lo_col {
        cells[c] = ('\u{250a}', tint.rule);
    }
    if let Some(c) = carrier_col {
        cells[c] = ('\u{25bc}', tint.carrier);
    }
    if let Some(c) = image_col {
        cells[c] = ('\u{25bd}', tint.image);
    }
    let mut marks = with_gutter(String::new(), &cells, tint);
    // Above the chart the gutter carries no rule.
    marks.spans[0] = Span::raw(" ".repeat(GUTTER + 1));
    out.push(marks);

    // The bars.
    let mut grid = vec![vec![(' ', tint.base); chart_w]; chart_h];
    for (c, &level) in col_level.iter().enumerate() {
        let h = rows - depth(level);
        let col = if Some(c) == carrier_col {
            tint.carrier
        } else if Some(c) == image_col {
            tint.image
        } else {
            tint.base
        };
        for (r, row) in grid.iter_mut().enumerate() {
            let cell = h - (chart_h - 1 - r) as f32;
            if cell > 0.05 {
                row[c] = (BLOCKS[(cell * 8.0).round().clamp(1.0, 8.0) as usize], col);
            }
        }
    }
    // The carrier's level carried across to its mirror, and the gap between
    // the two drawn on the mirror's column with its size beside it: the image
    // rejection where it is, not two numbers to subtract.
    let mut label = None;
    if let (Some(g), Some(m)) = (gap, image_col) {
        let from = (depth(g.carrier_dbfs) as usize).min(chart_h - 1);
        let to = (depth(g.image_dbfs) as usize).min(chart_h - 1);
        let reach = m.saturating_sub(1)..=(m + 1).min(chart_w - 1);
        grid[from][reach].fill(('\u{254c}', tint.carrier));
        for row in grid.iter_mut().take(to).skip(from + 1) {
            row[m] = ('\u{2506}', tint.label);
        }
        let len = g.label.chars().count();
        let at = if m + 2 + len <= chart_w {
            m + 2
        } else {
            m.saturating_sub(len + 1)
        };
        let mid = (from + to.max(from)) / 2;
        label = Some((at, mid));
        for (k, ch) in g.label.chars().enumerate() {
            if let Some(cell) = grid[mid].get_mut(at + k) {
                *cell = (ch, tint.label);
            }
        }
    }
    // dBFS every 10 dB where the rows allow, else every 20.
    let step = if rows / ((top - bottom) / 10.0) >= 2.0 {
        10.0
    } else {
        20.0
    };
    let mut ticks = vec![String::new(); chart_h];
    let mut db = top;
    while db >= bottom {
        let r = (depth(db).round() as usize).min(chart_h - 1);
        if ticks[r].is_empty() {
            ticks[r] = format!("{:>width$}", db as i32, width = GUTTER);
        }
        db -= step;
    }
    for (row, tick) in grid.iter().zip(ticks) {
        out.push(with_gutter(tick, row, tint));
    }

    // Frequency axis row.
    let mut axis: Vec<char> = vec![' '; chart_w];
    let write = |buf: &mut Vec<char>, at: usize, s: &str| {
        for (k, ch) in s.chars().enumerate() {
            if at + k < buf.len() {
                buf[at + k] = ch;
            }
        }
    };
    let lo_lbl = format!("LO {}", fmt_mhz2(win.lo_hz));
    write(&mut axis, 0, &fmt_mhz2(win.left_hz));
    let cen = chart_w.saturating_sub(lo_lbl.chars().count()) / 2;
    write(&mut axis, cen, &lo_lbl);
    let r_lbl = fmt_mhz2(win.right_hz);
    write(
        &mut axis,
        chart_w.saturating_sub(r_lbl.chars().count()),
        &r_lbl,
    );
    out.push(Line::from(vec![
        Span::raw(" ".repeat(GUTTER + 1)),
        Span::styled(
            axis.into_iter().collect::<String>(),
            Style::default().fg(tint.rule),
        ),
    ]));
    out.push(Line::raw(""));
    Some(Bars {
        bins,
        bin_hz,
        win,
        gap,
        scale: (bottom, top),
        size: (chart_w, chart_h),
        carrier_col,
        image_col,
        label,
    })
}

/// One chart row: its tick in the gutter (or the bare rule) and its cells as
/// styled runs.
fn with_gutter(tick: String, cells: &[(char, Color)], tint: &Tint) -> Line<'static> {
    let gutter = if tick.is_empty() {
        format!("{:>GUTTER$}\u{2502}", "")
    } else {
        format!("{tick}\u{2524}")
    };
    let mut spans = vec![Span::styled(gutter, Style::default().fg(tint.rule))];
    let mut run = String::new();
    let mut cur: Option<Color> = None;
    for &(ch, col) in cells {
        if cur != Some(col) {
            if let Some(c) = cur {
                spans.push(Span::styled(
                    std::mem::take(&mut run),
                    Style::default().fg(c),
                ));
            }
            cur = Some(col);
        }
        run.push(ch);
    }
    if let Some(c) = cur {
        spans.push(Span::styled(run, Style::default().fg(c)));
    }
    Line::from(spans)
}

fn fmt_mhz2(hz: f64) -> String {
    format!("{:.2}M", hz / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chart spans the floor to the strongest bin, on 10 dB lines.
    #[test]
    fn the_y_range_follows_the_capture() {
        let mut b = vec![-84.0; 64];
        b[32] = -39.0;
        assert_eq!(y_range(&b, -84.2), (-100.0, -30.0));
        // Never above full scale.
        b[32] = 0.0;
        assert_eq!(y_range(&b, -84.2).1, 0.0);
    }

    #[test]
    fn window_holds_both_carrier_and_its_mirror() {
        // A carrier 200 kHz above a 100 MHz LO: the window must contain both it and
        // the mirror 200 kHz below, or the plot's whole point is off screen.
        let w = Window::new(100e6, 0.0, 200e3, 2e6);
        assert!(w.left_hz <= w.image_hz, "mirror is off the left edge");
        assert!(w.right_hz > w.carrier_hz, "carrier is off the right edge");
        assert_eq!(w.carrier_hz, 100.2e6);
        assert_eq!(w.image_hz, 99.8e6);
    }

    #[test]
    fn window_stays_readable_for_a_carrier_on_the_lo() {
        // Zero offset would collapse the span to nothing; the rate-derived floor
        // keeps a slice to look at.
        let w = Window::new(100e6, 0.0, 0.0, 2e6);
        assert!(w.right_hz - w.left_hz > 0.0);
        assert_eq!(w.carrier_hz, w.image_hz, "on the LO the two coincide");
    }

    #[test]
    fn window_never_exceeds_the_captured_span() {
        // Half the sample rate either side is all there is; a huge offset must clamp
        // rather than plot frequencies that were never captured.
        let rate = 2e6;
        let w = Window::new(100e6, 0.0, 5e6, rate);
        assert!(w.right_hz - w.center_hz <= rate / 2.0 + 1.0);
        assert!(w.center_hz - w.left_hz <= rate / 2.0 + 1.0);
    }

    #[test]
    fn columns_span_the_window_left_to_right() {
        let w = Window::new(100e6, 0.0, 200e3, 2e6);
        assert_eq!(
            w.col_of(w.left_hz, 40),
            Some(0),
            "left edge is the first column"
        );
        assert_eq!(
            w.col_of(w.right_hz, 40),
            None,
            "the right edge is exclusive"
        );
        let last = w.col_of(w.right_hz - 1.0, 40).unwrap();
        assert_eq!(last, 39, "just inside the right edge is the last column");
        // The LO sits at the middle of an LO-centred window.
        assert_eq!(w.col_of(w.center_hz, 40), Some(20));
    }

    /// Finer than the bins, the bars are the line from bin to bin; coarser,
    /// the strongest bin in each place. A lone peak is never lost.
    #[test]
    fn the_picture_keeps_every_peak() {
        let mut bins = vec![-100.0; 256];
        bins[154] = -40.0;
        let win = Window::new(100e6, 0.0, 1e6, 10e6);
        for n in [40, 392, 3000] {
            let bars = Bars {
                bins: &bins,
                bin_hz: 10e6 / 256.0,
                win: &win,
                gap: None,
                scale: (-110.0, -30.0),
                size: (56, 10),
                carrier_col: None,
                image_col: None,
                label: None,
            };
            let levels = bars.levels(n);
            assert_eq!(levels.len(), n);
            let at = (0..n)
                .max_by(|&a, &b| levels[a].total_cmp(&levels[b]))
                .unwrap();
            assert!(levels[at] > -45.0, "{n}: {}", levels[at]);
            // Bin 154 is 26 bins above the centre of a 3 MHz window.
            let want = (0.5 + 26.0 * 10e6 / 256.0 / 3e6) * n as f64;
            assert!((at as f64 - want).abs() <= 1.0, "{n}: {at} for {want}");
        }
    }

    /// The window is centred on the LO, and the mirror sits as far the other
    /// side of it as the carrier: with the LO 5 kHz up, a carrier 20 kHz up is
    /// 15 kHz above the LO and mirrors 15 kHz below it, 10 kHz under the
    /// centre.
    #[test]
    fn the_window_turns_about_the_lo() {
        let w = Window::new(100e6, 5e3, 20e3, 768e3);
        assert_eq!(w.lo_hz, 100.005e6);
        assert_eq!(w.carrier_hz, 100.020e6);
        assert_eq!(w.image_hz, 99.990e6);
        assert_eq!(
            (w.right_hz - w.lo_hz, w.lo_hz - w.left_hz),
            (w.lo_hz - w.left_hz, w.right_hz - w.lo_hz),
            "symmetric about the LO"
        );
    }
}

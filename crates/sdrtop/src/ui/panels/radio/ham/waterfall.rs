// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! WATERFALL: the whole voice segment as the band worker measured it, and
//! under it a loupe on the listened frequency.
//!
//! The top row is the band plan: the phone segment in the accent, its marks
//! named. Under it a `▾` over each voice heard. Then the overview, newest at
//! the top, two lines of time to a row in half blocks, a bracket round the
//! listened passband, and the kilohertz along its foot. A rule names the
//! loupe, and the loupe draws the listened frequency a few kilohertz either
//! side the same way, wider.
//!
//! A cell is the strongest bin it covers, over that bin's floor, coloured
//! from the floor to 30 dB over it: a voice a fortieth of a cell wide still
//! shows. A line is the power mean of the history's rows in its time.
//!
//! Where the terminal draws pictures both waterfalls are one: a pixel does as
//! a cell does, there are four lines to a row, and the bracket is a hair on
//! each side of the passband.

use std::hash::{DefaultHasher, Hash, Hasher};

use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

use super::{readings, whole_khz};
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::state::watch::BandHistory;
use crate::state::WaterfallPalette;
use crate::ui::panel::{Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;
use crate::ui::picture::{picture_of, rgb, Canvas, Rows as Layout, Scale, STEPS};

pub struct HamWaterfallPanel;

/// The time gutter at the left, columns.
const GUTTER: u16 = 6;
/// A line's time in the overview and in the loupe, seconds.
const OVERVIEW_LINE_S: f64 = 0.5;
const LOUPE_LINE_S: f64 = 0.25;
/// The top of the colours, dB over the floor.
#[cfg(test)]
const CONTRAST_TOP_DB: f32 = 30.0;

/// The rows of the panel's parts in an inner area `h` rows tall: the plan
/// strip, the voices, the overview, its scale, the rule, the loupe and its
/// scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rows {
    strip: u16,
    voices: u16,
    overview: (u16, u16),
    scale: u16,
    rule: u16,
    loupe: (u16, u16),
    loupe_scale: u16,
}

impl Rows {
    fn of(area: Rect) -> Option<Self> {
        let rest = area.height.checked_sub(5)?;
        if rest < 2 {
            return None;
        }
        let over = (rest * 2 / 5).max(1);
        let loupe = rest - over;
        let y = area.y;
        Some(Rows {
            strip: y,
            voices: y + 1,
            overview: (y + 2, over),
            scale: y + 2 + over,
            rule: y + 3 + over,
            loupe: (y + 4 + over, loupe),
            loupe_scale: y + 4 + over + loupe,
        })
    }
}

/// A span of frequencies drawn across `cells` columns from `x0`.
#[derive(Clone, Copy, Debug)]
struct Axis {
    lo_hz: f64,
    hi_hz: f64,
    x0: u16,
    cells: u16,
}

impl Axis {
    fn hz_per_cell(&self) -> f64 {
        (self.hi_hz - self.lo_hz) / f64::from(self.cells.max(1))
    }

    /// The column `hz` falls in, if any.
    fn column(&self, hz: f64) -> Option<u16> {
        if hz < self.lo_hz || hz >= self.hi_hz {
            return None;
        }
        Some(self.x0 + ((hz - self.lo_hz) / self.hz_per_cell()) as u16)
    }

    /// The frequency at the middle of column `x`.
    fn hz_at(&self, x: u16) -> f64 {
        self.lo_hz + (f64::from(x - self.x0) + 0.5) * self.hz_per_cell()
    }
}

/// What the panel draws from: the history, where its bins lie, and the
/// floor under each.
struct Source<'a> {
    history: &'a BandHistory,
    first_hz: f64,
    bin_hz: f64,
    floor: &'a [f32],
    /// How far over the floor the top colour is reached, dB.
    top_db: f32,
    /// The stream's clock at the newest row, seconds.
    now_s: f64,
}

impl Source<'_> {
    fn bins(&self) -> usize {
        self.history.rows.back().map_or(0, Vec::len)
    }

    /// The span the bins cover, Hz, edge to edge.
    fn span(&self) -> (f64, f64) {
        let lo = self.first_hz - self.bin_hz / 2.0;
        (lo, lo + self.bins() as f64 * self.bin_hz)
    }

    /// The bins a cell from `lo` to `hi` covers; the nearest one where the
    /// cell is narrower than a bin, none outside the bins.
    fn bins_of(&self, lo: f64, hi: f64) -> std::ops::Range<usize> {
        let n = self.bins() as f64;
        let at = |hz: f64| (hz - self.first_hz) / self.bin_hz + 0.5;
        let (a, b) = (at(lo).floor(), at(hi).ceil());
        if b <= 0.0 || a >= n {
            return 0..0;
        }
        let (a, b) = (
            a.max(0.0) as usize,
            (b.min(n) as usize).max(a.max(0.0) as usize + 1),
        );
        a..b.min(self.bins())
    }

    /// The history's rows in a line `line_s` long.
    fn rows_in(&self, line_s: f64) -> usize {
        ((line_s / self.history.row_s.max(1e-3)).round() as usize).max(1)
    }

    /// Each line `line_s` long, newest first, `lines` of them: per bin, the
    /// power mean of the rows in its time, dB.
    fn lines(&self, line_s: f64, lines: usize) -> Vec<Vec<f32>> {
        let per = self.rows_in(line_s);
        let rows: Vec<&Vec<f32>> = self.history.rows.iter().rev().collect();
        rows.chunks(per)
            .take(lines)
            .map(|chunk| {
                let n = chunk.len() as f32;
                (0..self.bins())
                    .map(|k| {
                        let p: f32 = chunk.iter().map(|r| 10f32.powf(r[k] / 10.0)).sum();
                        10.0 * (p / n).log10()
                    })
                    .collect()
            })
            .collect()
    }

    /// The strongest of a line's bins from `lo` to `hi`, dB over each one's
    /// floor; None where no bin is.
    fn cell(&self, line: &[f32], lo: f64, hi: f64) -> Option<f32> {
        self.strongest(line, self.bins_of(lo, hi))
    }

    /// The strongest of a line's `bins`, dB over each one's floor.
    fn strongest(&self, line: &[f32], bins: std::ops::Range<usize>) -> Option<f32> {
        bins.map(|k| line[k] - self.floor.get(k).copied().unwrap_or_else(|| quiet(line)))
            .reduce(f32::max)
    }
}

/// Where the darkest colour sits, dB over the floor: the noise as the
/// cells draw it, a standard deviation over its median. A cell is the
/// strongest of its bins, and a bin a few looks long, so plain noise
/// draws several dB over the floor and scatters about it; starting the
/// colours at the floor painted it all the same blue a weak voice was.
/// Both are read from the lowest quarter of the cells, which voices only
/// ever push up, so a band a fifth full of them lifts it by a third of a
/// deviation; with too few cells to tell, the floor.
fn noise_top(mut values: Vec<f32>) -> f32 {
    values.retain(|v| v.is_finite());
    if values.len() < 16 {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
    // A normal's 5th and 25th percentiles lie 1.645 and 0.674 deviations
    // under its median.
    let (low, quarter) = (at(0.05), at(0.25));
    let deviation = (quarter - low) / 0.971;
    quarter + 1.674 * deviation
}

/// A line's quiet, where no floor was measured: the level a fifth of its
/// bins are under.
fn quiet(line: &[f32]) -> f32 {
    let mut v: Vec<f32> = line.iter().copied().filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return -120.0;
    }
    let k = v.len() / 5;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

/// The overview's span: the segment and the beacon around it, as watched.
fn overview_axis(state: &crate::ui::View<'_>, area: Rect) -> Option<Axis> {
    let band = state.watch.band?;
    let span = crate::signal::watch::worker::ssb_watched(band, state.home.position())?;
    Some(Axis {
        lo_hz: span.lo_hz,
        hi_hz: span.hi_hz,
        x0: area.x + GUTTER,
        cells: area.width.saturating_sub(GUTTER),
    })
}

/// The loupe's span: the listened frequency, `reach` either side.
fn loupe_axis(state: &crate::ui::View<'_>, area: Rect) -> Option<Axis> {
    let t = state.listen.tuning?;
    let reach = f64::from(state.ui.ham_loupe_hz.max(1_000));
    Some(Axis {
        lo_hz: t.hz as f64 - reach,
        hi_hz: t.hz as f64 + reach,
        x0: area.x + GUTTER,
        cells: area.width.saturating_sub(GUTTER),
    })
}

/// The listened passband, Hz: above the carrier in USB, under it in LSB.
fn passband(state: &crate::ui::View<'_>) -> Option<(f64, f64)> {
    let t = state.listen.tuning?;
    let c = t.hz as f64;
    Some(match t.mode {
        crate::signal::listen::ListenMode::Lsb => (c - t.bandwidth_hz, c),
        _ => (c, c + t.bandwidth_hz),
    })
}

/// A step for the scale's labels: the smallest of the usual ones that
/// leaves `room` columns a label.
fn scale_step(axis: &Axis, room: f64) -> f64 {
    let per = axis.hz_per_cell();
    [
        1_000.0, 2_000.0, 5_000.0, 10_000.0, 25_000.0, 50_000.0, 100_000.0, 250_000.0,
    ]
    .into_iter()
    .find(|s| s / per >= room)
    .unwrap_or(500_000.0)
}

/// The scale along `axis` at row `y`: whole kHz, the round ones in full,
/// the others by their last three figures where they are close.
fn scale(buf: &mut Buffer, area: Rect, axis: &Axis, y: u16, short: bool, style: Style) {
    let step = scale_step(axis, if short { 6.0 } else { 9.0 });
    let mut hz = (axis.lo_hz / step).ceil() * step;
    // Where the last label ended: one that would touch it is left out.
    let mut free = axis.x0;
    while hz <= axis.hi_hz {
        let k = (hz / 1e3).round() as u64;
        let full = !short || k.is_multiple_of(5);
        let words = if full {
            k.to_string()
        } else {
            format!("{:03}", k % 1000)
        };
        let w = words.len() as u16;
        let cx = axis.x0 + ((hz - axis.lo_hz) / axis.hz_per_cell()) as u16;
        let x = cx
            .saturating_sub(w / 2)
            .max(axis.x0)
            .min(area.right().saturating_sub(w));
        if x >= free {
            free = put(buf, area, x, y, &words, style) + 1;
        }
        hz += step;
    }
}

/// The waterfall over `axis` from row `y`, `rows` rows of two lines each,
/// newest at the top, the time at its left, and the passband's bracket:
/// round it in the overview (`inside` false), on its edges in the loupe.
#[allow(clippy::too_many_arguments)]
fn falls(
    buf: &mut Buffer,
    area: Rect,
    src: &Source<'_>,
    axis: &Axis,
    (y, rows): (u16, u16),
    line_s: f64,
    band: Option<(f64, f64)>,
    inside: bool,
    canvas: Option<&Canvas>,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let pictured = canvas.and_then(|c| pictured(buf, src, axis, (y, rows), line_s, band, c, theme));
    if pictured.is_none() {
        in_characters(buf, area, src, axis, (y, rows), line_s, band, inside, theme);
    }
    if rows > 0 {
        put(buf, area, area.x, y, "0 s", label);
    }
    if rows > 1 {
        let lines = pictured.unwrap_or(Layout::HALVES).over(rows);
        let age = (lines - 1) as f64 * line_s;
        put(
            buf,
            area,
            area.x,
            y + rows - 1,
            &format!("-{age:.0} s"),
            label,
        );
    }
}

/// The waterfall as a picture over the cells the radio's window holds, as far
/// down as there are lines, and how they lie; `None` where the terminal draws
/// none.
#[allow(clippy::too_many_arguments)]
fn pictured(
    buf: &mut Buffer,
    src: &Source<'_>,
    axis: &Axis,
    (y, rows): (u16, u16),
    line_s: f64,
    band: Option<(f64, f64)>,
    canvas: &Canvas,
    theme: &crate::Theme,
) -> Option<Layout> {
    let whole = Rect::new(axis.x0, y, axis.cells, rows);
    let (_, high) = canvas.offers(whole, buf.area)?;
    let layout = Layout::pixels(high);
    let hz = axis.hz_per_cell();
    let edge = |k: u16| axis.lo_hz + f64::from(k) * hz;
    let (have_lo, have_hi) = src.span();
    let held = |k: &u16| edge(*k) + hz > have_lo && edge(*k) < have_hi;
    let from = (0..axis.cells).find(held)?;
    let to = (0..axis.cells).rfind(held)? + 1;
    let lines = src.history.rows.len().div_ceil(src.rows_in(line_s));
    let area = Rect {
        x: axis.x0 + from,
        y,
        width: to - from,
        height: rows.min(layout.cells(lines.min(layout.over(rows))) as u16),
    };
    let (lo, span) = (edge(from), f64::from(to - from) * hz);

    // The rows only come in at the front, as the stream's clock moves on.
    let mut version = DefaultHasher::new();
    src.history.rows.len().hash(&mut version);
    let edges = band.map_or([f64::NAN; 2], |(a, b)| [a, b]);
    for n in [
        src.now_s,
        lo,
        span,
        f64::from(src.top_db),
        edges[0],
        edges[1],
    ] {
        n.to_bits().hash(&mut version);
    }
    let scale = |base: f32| Scale {
        db_min: base,
        db_max: base + src.top_db,
        palette: WaterfallPalette::Classic,
        theme,
    };
    let mut colours = scale(0.0).colours();
    colours.push(rgb(theme.border_accent).unwrap_or([255; 3]));
    colours.hash(&mut version);

    let drawn = canvas.take(buf, area, version.finish(), |wide, high| {
        let per = span / wide as f64;
        let bins: Vec<_> = (0..wide)
            .map(|x| {
                let lo = lo + x as f64 * per;
                src.bins_of(lo, lo + per)
            })
            .collect();
        let values: Vec<Vec<f32>> = src
            .lines(line_s, high.div_ceil(layout.row()))
            .iter()
            .map(|line| {
                let of = |r: &std::ops::Range<usize>| src.strongest(line, r.clone());
                bins.iter()
                    .map(|r| of(r).unwrap_or(f32::NEG_INFINITY))
                    .collect()
            })
            .collect();
        // Where the noise stands as these pixels draw it: each is the
        // strongest of fewer bins than a cell is.
        let scale = scale(noise_top(values.iter().flatten().copied().collect()));
        // The pixel before the passband and the one after it.
        let column = |hz: f64| ((hz - lo) / per).floor();
        let bracket: Vec<usize> = [column(edges[0]) - 1.0, column(edges[1])]
            .into_iter()
            .filter(|x| (0.0..wide as f64).contains(x))
            .map(|x| x as usize)
            .collect();
        let rows = values.iter().map(|line| {
            let mut steps: Vec<u8> = line.iter().map(|&v| scale.step(v)).collect();
            for &x in &bracket {
                steps[x] = STEPS as u8;
            }
            steps
        });
        picture_of((wide, high), layout, colours, rows)
    });
    if !drawn {
        return None;
    }
    // Outside what the radio's window holds.
    let dim = Style::default().fg(theme.stale);
    for x in (0..from).chain(to..axis.cells) {
        for y in y..y + rows {
            put(buf, whole, axis.x0 + x, y, "░", dim);
        }
    }
    Some(layout)
}

/// The waterfall in half blocks, and the bracket on it.
#[allow(clippy::too_many_arguments)]
fn in_characters(
    buf: &mut Buffer,
    area: Rect,
    src: &Source<'_>,
    axis: &Axis,
    (y, rows): (u16, u16),
    line_s: f64,
    band: Option<(f64, f64)>,
    inside: bool,
    theme: &crate::Theme,
) {
    let dim = Style::default().fg(theme.stale);
    let depth = ColorDepth::detect();
    let lines = src.lines(line_s, rows as usize * 2);
    let (have_lo, have_hi) = src.span();
    // Every cell's value first, so the colours can start where the noise,
    // as these cells draw it, stands.
    let cells: Vec<Vec<Option<f32>>> = lines
        .iter()
        .map(|l| {
            (0..axis.cells)
                .map(|k| {
                    let lo = axis.lo_hz + f64::from(k) * axis.hz_per_cell();
                    src.cell(l, lo, lo + axis.hz_per_cell())
                })
                .collect()
        })
        .collect();
    let base = noise_top(cells.iter().flatten().flatten().copied().collect());
    let colour = |over: f32| magnitude_to_color_themed(over, base, base + src.top_db, depth, theme);
    for r in 0..rows {
        let ry = y + r;
        let (newer, older) = (cells.get(2 * r as usize), cells.get(2 * r as usize + 1));
        for k in 0..axis.cells {
            let x = axis.x0 + k;
            let lo = axis.lo_hz + f64::from(k) * axis.hz_per_cell();
            let hi = lo + axis.hz_per_cell();
            if hi <= have_lo || lo >= have_hi {
                // Outside what the radio's window holds.
                put(buf, area, x, ry, "░", dim);
                continue;
            }
            let top = newer.and_then(|l| l[k as usize]);
            let bottom = older.and_then(|l| l[k as usize]);
            if let Some(t) = top {
                let mut style = Style::default().fg(colour(t));
                if let Some(b) = bottom {
                    style = style.bg(colour(b));
                }
                put(buf, area, x, ry, "▀", style);
            }
        }
        if let Some((a, b)) = band {
            let (left, right) = if inside {
                (axis.column(a), axis.column(b - 1.0))
            } else {
                (
                    axis.column(a).and_then(|c| c.checked_sub(1)),
                    axis.column(b - 1.0).map(|c| c + 1),
                )
            };
            let (lc, rc) = if inside {
                ("▏", "▕")
            } else {
                ("▕", "▏")
            };
            for (at, c) in [(left, lc), (right, rc)] {
                if let Some(cx) = at.filter(|&cx| cx >= axis.x0 && cx < axis.x0 + axis.cells) {
                    buf[(cx, ry)].set_symbol(c).set_fg(theme.border_accent);
                }
            }
        }
    }
}

impl Panel for HamWaterfallPanel {
    fn name(&self) -> &'static str {
        "ham_waterfall"
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 8)
    }

    fn reads_spectrum(&self) -> bool {
        false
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
        let rows = Rows::of(area)?;
        let axis = if row >= rows.overview.0 && row < rows.overview.0 + rows.overview.1 {
            overview_axis(state, area)?
        } else if row >= rows.loupe.0 && row < rows.loupe.0 + rows.loupe.1 {
            loupe_axis(state, area)?
        } else {
            return None;
        };
        (column >= axis.x0 && column < axis.x0 + axis.cells)
            .then(|| Target::Frequency(axis.hz_at(column)))
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("WATERFALL").stale_when(Staleness::NotStreaming);
        match state.ui.ham_band.or(state.watch.band) {
            Some(b) => chrome.suffix(format!(
                " · {} · the whole segment, and ±{} kHz around you",
                b.title,
                state.ui.ham_loupe_hz / 1000
            )),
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
        let value = Style::default().fg(theme.value);
        let lead = Style::default().fg(theme.value_hi);
        let dim = Style::default().fg(theme.stale);
        let accent = Style::default().fg(theme.border_accent);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let say = |buf: &mut Buffer, why: &str| {
            let text = fit(why, area.width.saturating_sub(2) as usize);
            let x = area.x + area.width.saturating_sub(text.chars().count() as u16) / 2;
            put(buf, area, x, area.y + area.height / 2, &text, value);
        };
        if let Some(why) = r.band.absent() {
            say(buf, why);
            return;
        }
        let (Some(rows), Some(over)) = (Rows::of(area), overview_axis(state, area)) else {
            return;
        };
        let src = match (state.watch.history.as_ref(), state.watch.grid) {
            (Some(h), Some((first_hz, bin_hz))) if !h.rows.is_empty() => Source {
                history: h,
                first_hz,
                bin_hz,
                floor: &state.watch.floor,
                top_db: state.ui.ham_contrast_db,
                now_s: state.watch.now_s,
            },
            _ => {
                say(buf, "not measured yet");
                return;
            }
        };
        // The band plan: the whole span dim, the phone segment in the
        // accent, each mark named where it has room.
        match r.segment.value() {
            Some(seg) if !seg.every_region => {
                for k in 0..over.cells {
                    let hz = over.hz_at(over.x0 + k);
                    let on = (seg.lo_hz as f64..=seg.hi_hz as f64).contains(&hz);
                    put(
                        buf,
                        area,
                        over.x0 + k,
                        rows.strip,
                        "▔",
                        if on { accent } else { dim },
                    );
                }
                // The segment's words, where no mark needs their room.
                let words = format!(" {} ", seg.words);
                if let Some(x) = over.column(seg.lo_hz as f64 + 15.0 * over.hz_per_cell()) {
                    let end = x + words.chars().count() as u16 + 1;
                    let clear = seg.marks.iter().all(|m| {
                        over.column(m.hz as f64).is_none_or(|mx| {
                            let mend = mx + m.name.chars().count() as u16 + 1;
                            mend <= x || mx >= end
                        })
                    });
                    if clear {
                        put(buf, area, x, rows.strip, &words, label);
                    }
                }
                let mut free = over.x0;
                for m in &seg.marks {
                    let Some(x) = over.column(m.hz as f64) else {
                        continue;
                    };
                    if x < free {
                        continue;
                    }
                    free = put(buf, area, x, rows.strip, &format!("▼{}", m.name), value) + 1;
                }
            }
            Some(_) => {
                put(
                    buf,
                    area,
                    over.x0,
                    rows.strip,
                    &fit(
                        "the band plan needs your position: its segments differ by region",
                        over.cells as usize,
                    ),
                    label,
                );
            }
            None => {}
        }
        // A mark over each voice heard.
        for s in r.voices.iter().filter(|s| s.kind == "voice") {
            if let Some(x) = over.column(s.carrier_hz) {
                put(
                    buf,
                    area,
                    x,
                    rows.voices,
                    "▾",
                    if s.listened { lead } else { value },
                );
            }
        }
        let band = passband(state);
        falls(
            buf,
            area,
            &src,
            &over,
            rows.overview,
            OVERVIEW_LINE_S,
            band,
            false,
            state.canvas(),
            theme,
        );
        scale(buf, area, &over, rows.scale, false, label);
        let Some(loupe) = loupe_axis(state, area) else {
            return;
        };
        let zoom = (over.hi_hz - over.lo_hz) / (loupe.hi_hz - loupe.lo_hz);
        let words = format!(
            " below: {}-{}, {:.0} times wider ",
            whole_khz(loupe.lo_hz.max(0.0) as u64),
            whole_khz(loupe.hi_hz as u64),
            zoom
        );
        let w = words.chars().count() as u16;
        let rule_x = over.x0 + over.cells.saturating_sub(w) / 2;
        put(
            buf,
            area,
            over.x0,
            rows.rule,
            &"─".repeat(over.cells as usize),
            dim,
        );
        put(buf, area, rule_x, rows.rule, &words, label);
        falls(
            buf,
            area,
            &src,
            &loupe,
            rows.loupe,
            LOUPE_LINE_S,
            band,
            true,
            state.canvas(),
            theme,
        );
        scale(buf, area, &loupe, rows.loupe_scale, true, label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The colours start over the noise as it is drawn**: plain noise
    /// spread 2 dB about +4 dB starts them about one spread up; a band
    /// with one cell in five a +15 dB voice moves that by under a dB, and
    /// one with two in five by under 2 dB.
    #[test]
    fn the_colours_start_over_the_noise_as_drawn() {
        // A normal spread by its quantiles, deterministic.
        let noise: Vec<f32> = (1..400)
            .map(|k| {
                let p = k as f64 / 400.0;
                let z = (p / (1.0 - p)).ln() / 1.702;
                4.0 + 2.0 * z as f32
            })
            .collect();
        let quiet = noise_top(noise.clone());
        assert!((quiet - 6.0).abs() < 0.5, "{quiet}");
        let with = |of_five: usize| {
            let cells: Vec<f32> = noise
                .iter()
                .enumerate()
                .map(|(k, &v)| if k % 5 < of_five { 15.0 } else { v })
                .collect();
            noise_top(cells) - quiet
        };
        assert!(with(1) < 1.0, "{}", with(1));
        assert!(with(2) < 2.0, "{}", with(2));
        assert_eq!(noise_top(vec![3.0; 8]), 0.0, "too few cells: the floor");
    }
    use crate::ui::fixture::{draw_buffer_view, draw_view, on_canvas_with};
    use crate::ui::panels::radio::ham::sample::{nowhere, twenty, ui, FLOOR_DBFS};
    use crate::ui::View;

    const W: u16 = 133;
    const H: u16 = 22;

    fn lines(m: &crate::state::SdrMetrics) -> Vec<String> {
        draw_view(HamWaterfallPanel, W, H, &View::new(m, &ui(191, 41)))
    }

    /// The inner area the fixture draws into.
    fn inner() -> Rect {
        Rect::new(1, 1, W - 2, H - 2)
    }

    #[test]
    fn the_plan_strip_names_the_marks() {
        let l = lines(&twenty());
        assert!(
            l[0].contains("WATERFALL╶ · 20 m · the whole segment, and ±5 kHz around you"),
            "{}",
            l[0]
        );
        for m in ["▼beacons", "▼DXped", "▼SSTV", "▼QRP", "▼emergency"] {
            assert!(l[1].contains(m), "{m}: {}", l[1]);
        }
        assert!(l[1].contains('▔'), "{}", l[1]);
        assert_eq!(l[2].matches('▾').count(), 10, "{}", l[2]);
        let l = lines(&nowhere());
        assert!(
            l[1].contains("the band plan needs your position"),
            "{}",
            l[1]
        );
    }

    #[test]
    fn the_bracket_is_the_passband() {
        let m = twenty();
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let rows = Rows::of(inner()).unwrap();
        let loupe = loupe_axis(&v, inner()).unwrap();
        let buf = draw_buffer_view(HamWaterfallPanel, W, H, &v);
        let y = rows.loupe.0;
        let (a, b) = (
            loupe.column(14_240_000.0).unwrap(),
            loupe.column(14_242_699.0).unwrap(),
        );
        assert_eq!(buf[(a, y)].symbol(), "▏");
        assert_eq!(buf[(b, y)].symbol(), "▕");
        let over = overview_axis(&v, inner()).unwrap();
        let c = over.column(14_240_000.0).unwrap();
        let y = rows.overview.0;
        assert_eq!(buf[(c - 1, y)].symbol(), "▕");
    }

    #[test]
    fn the_loupe_says_how_much_wider() {
        let l = lines(&twenty());
        let rows = Rows::of(inner()).unwrap();
        let rule = &l[rows.rule as usize];
        // 14 099.5 to 14 350 kHz over 14 235 to 14 245: 25 times.
        assert!(
            rule.contains("below: 14 235-14 245, 25 times wider"),
            "{rule}"
        );
        let scale = &l[rows.loupe_scale as usize];
        assert!(scale.contains("14240") && scale.contains("238"), "{scale}");
        let scale = &l[rows.scale as usize];
        assert!(
            scale.contains("14150") && scale.contains("14300"),
            "{scale}"
        );
    }

    #[test]
    fn half_blocks_carry_two_lines() {
        let m = twenty();
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let rows = Rows::of(inner()).unwrap();
        let over = overview_axis(&v, inner()).unwrap();
        let buf = draw_buffer_view(HamWaterfallPanel, W, H, &v);
        let y = rows.overview.0 + 1;
        let x = over.column(14_141_000.0).unwrap();
        let cell = &buf[(x, y)];
        assert_eq!(cell.symbol(), "▀");
        assert_ne!(
            cell.bg,
            ratatui::style::Color::Reset,
            "the older line is the cell's ground"
        );
        let l = lines(&m);
        assert!(l[rows.overview.0 as usize].contains("0 s"));
        let last = rows.overview.0 + rows.overview.1 - 1;
        let age = (f64::from(rows.overview.1) * 2.0 - 1.0) * OVERVIEW_LINE_S;
        assert!(
            l[last as usize].contains(&format!("-{age:.0} s")),
            "{}",
            l[last as usize]
        );
    }

    /// A quiet cell draws the palette's darkest colour: the colours start
    /// over the noise, and run `CONTRAST_TOP_DB` from there.
    #[test]
    fn contrast_runs_floor_to_thirty_db() {
        let m = twenty();
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let theme = crate::Theme::sdr();
        let depth = ColorDepth::detect();
        let rows = Rows::of(inner()).unwrap();
        let loupe = loupe_axis(&v, inner()).unwrap();
        let buf = draw_buffer_view(HamWaterfallPanel, W, H, &v);
        let y = rows.loupe.0;
        // Off every signal, a line at its floor; the carrier at 14 100 is
        // out of the loupe, so take the quiet under the listened voice.
        let quiet = loupe.column(14_236_000.0).unwrap();
        let src = Source {
            history: m.watch.history.as_ref().unwrap(),
            first_hz: m.watch.grid.unwrap().0,
            bin_hz: m.watch.grid.unwrap().1,
            floor: &m.watch.floor,
            top_db: CONTRAST_TOP_DB,
            now_s: 0.0,
        };
        let newest = &src.lines(LOUPE_LINE_S, 1)[0];
        let lo = loupe.lo_hz + f64::from(quiet - loupe.x0) * loupe.hz_per_cell();
        let over = src.cell(newest, lo, lo + loupe.hz_per_cell()).unwrap();
        assert!(over < 3.0, "{over}");
        assert_eq!(
            buf[(quiet, y)].fg,
            magnitude_to_color_themed(-1.0, 0.0, CONTRAST_TOP_DB, depth, &theme)
        );
        assert_eq!(
            magnitude_to_color_themed(30.0, 0.0, CONTRAST_TOP_DB, depth, &theme),
            magnitude_to_color_themed(45.0, 0.0, CONTRAST_TOP_DB, depth, &theme),
            "30 dB over the floor is the top"
        );
        assert_ne!(
            magnitude_to_color_themed(0.0, 0.0, CONTRAST_TOP_DB, depth, &theme),
            magnitude_to_color_themed(30.0, 0.0, CONTRAST_TOP_DB, depth, &theme)
        );
    }

    #[test]
    fn outside_the_window_is_marked() {
        let mut m = twenty();
        // The radio holds only from 14 150 kHz up.
        let skip = 1_011;
        if let Some(h) = m.watch.history.as_mut() {
            let rows: std::collections::VecDeque<Vec<f32>> =
                h.rows.iter().map(|r| r[skip..].to_vec()).collect();
            h.rows = std::sync::Arc::new(rows);
        }
        m.watch.grid = Some((14_099_500.0 + skip as f64 * 50.0, 50.0));
        m.watch.floor = std::sync::Arc::new(vec![FLOOR_DBFS; 5_011 - skip]);
        let l = lines(&m);
        let rows = Rows::of(inner()).unwrap();
        let first = &l[rows.overview.0 as usize];
        assert!(first.contains('░'), "{first}");
        assert!(first.contains('▀'), "{first}");
        let l = lines(&twenty());
        assert!(!l[rows.overview.0 as usize].contains('░'));
    }

    /// Both waterfalls are pictures, four lines to a row, and the foot's
    /// time says how far back that goes.
    #[test]
    fn where_the_terminal_draws_pictures_both_waterfalls_are_one() {
        let m = twenty();
        let (buf, places) = on_canvas_with(HamWaterfallPanel, W, H, &m, &ui(191, 41));
        let rows = Rows::of(inner()).unwrap();
        let wide = W - 2 - GUTTER;
        let of = |(y, h)| Rect::new(1 + GUTTER, y, wide, h);
        assert_eq!(places, [of(rows.overview), of(rows.loupe)]);
        assert!(buf.content.iter().all(|c| c.symbol() != "▀"));
        let line = |y: u16| -> String { (0..W).map(|x| buf[(x, y)].symbol()).collect() };
        let lines = Layout::pixels(17).over(rows.overview.1);
        let age = (lines - 1) as f64 * OVERVIEW_LINE_S;
        let foot = line(rows.overview.0 + rows.overview.1 - 1);
        assert!(foot.contains(&format!("-{age:.0} s")), "{foot}");
    }

    /// The picture covers what the radio's window holds, and no more.
    #[test]
    fn outside_the_window_there_is_no_picture() {
        let mut m = twenty();
        let skip = 1_011;
        let h = m.watch.history.as_mut().unwrap();
        h.rows = std::sync::Arc::new(h.rows.iter().map(|r| r[skip..].to_vec()).collect());
        m.watch.grid = Some((14_099_500.0 + skip as f64 * 50.0, 50.0));
        m.watch.floor = std::sync::Arc::new(vec![FLOOR_DBFS; 5_011 - skip]);
        let (buf, places) = on_canvas_with(HamWaterfallPanel, W, H, &m, &ui(191, 41));
        let over = places[0];
        assert!(over.x > 1 + GUTTER && over.right() == W - 1, "{over:?}");
        assert_eq!(buf[(over.x - 1, over.y)].symbol(), "░");
        assert_ne!(buf[(over.x, over.y)].symbol(), "░");
    }

    #[test]
    fn a_click_is_the_frequency_under_it() {
        let m = twenty();
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let rows = Rows::of(inner()).unwrap();
        let loupe = loupe_axis(&v, inner()).unwrap();
        let x = loupe.column(14_241_000.0).unwrap();
        match HamWaterfallPanel.hit(
            inner(),
            crate::ui::panel::Bond::None,
            x,
            rows.loupe.0,
            &v,
            false,
        ) {
            Some(Target::Frequency(hz)) => assert!((hz - 14_241_000.0).abs() < 100.0, "{hz}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            HamWaterfallPanel.hit(
                inner(),
                crate::ui::panel::Bond::None,
                x,
                rows.rule,
                &v,
                false
            ),
            None
        );
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = twenty();
        for (w, h) in [(1, 1), (10, 3), (40, 8), (133, 6), (200, 30)] {
            draw_view(HamWaterfallPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }
}

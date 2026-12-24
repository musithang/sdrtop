// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! BAND: the watched band's spectrum, channel by channel, and its
//! waterfall under it.
//!
//! The spectrum is the band worker's own, a bin about a kilohertz wide,
//! not the display's: it reads the same at any radio rate. Under it the
//! band as it was measured, a row each level, newest at the top, so it runs
//! live as the band does. The channels are
//! numbered along the foot, the listened one in the lead colour and a
//! skipped one dim, and a pane of glass stands over the listened channel.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

use ratatui::{layout::Rect, style::Style, Frame};

use super::readings;
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::state::WaterfallPalette;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::put;
use crate::ui::picture::{Canvas, Picture, Rows, Scale};
use crate::ui::widgets::charts::braille_profile_in;

pub struct WatchBandPanel;

/// The gutter for the dBFS scale.
pub(crate) const GUTTER: u16 = 6;
/// The spectrum's window, dB: from a little under the band's quiet bins up.
const WINDOW_DB: f32 = 50.0;
/// The body rows under which BAND gives way: ACTIVITY's 19 and BAND's
/// fewest useful 4, a row of trace over the numbers in its frame.
pub(super) const BODY_FROM: u16 = 23;

impl Panel for WatchBandPanel {
    fn name(&self) -> &'static str {
        "watch_band"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 4)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('b')
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        (column < BODY_FROM).then_some(0)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_BAND").stale_when(Staleness::NotStreaming);
        match state.watch.band.and_then(|b| b.edges()) {
            Some((lo, hi)) => chrome.suffix(format!(
                " · {:.3}-{:.3} MHz · live under it",
                lo / 1e6,
                hi / 1e6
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
        let lead = Style::default().fg(theme.value_hi);
        let dim = Style::default().fg(theme.stale);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let Some(band) = state.watch.band else {
            put(buf, area, area.x + 1, area.y, "No band is watched.", label);
            return;
        };
        let Some((lo_hz, hi_hz)) = band.edges() else {
            return;
        };
        let cw = area.width.saturating_sub(GUTTER);
        let x0 = area.x + GUTTER;
        let colx = |hz: f64| x0 + (((hz - lo_hz) / (hi_hz - lo_hz)) * f64::from(cw)) as u16;
        let foot = area.bottom().saturating_sub(1);
        // The channel numbers along the foot.
        let listened = r.listened.value().copied();
        for c in &r.channels {
            let cx = colx(c.hz as f64);
            let words = c.number.to_string();
            let style = if Some(c.number as usize - 1) == listened {
                lead
            } else if c.skipped || r.outside_window {
                dim
            } else {
                label
            };
            let half = words.chars().count() as u16 / 2;
            put(buf, area, cx.saturating_sub(half), foot, &words, style);
        }
        let plot_h = area.height.saturating_sub(1);
        if plot_h == 0 {
            return;
        }
        let s = match r.spectrum.value() {
            Some(s) => s,
            None => {
                let why = r.spectrum.absent().unwrap_or("not measured yet");
                let words = format!("{} is {why}", band.title);
                let words = if why.starts_with("outside") {
                    words
                } else {
                    why.to_string()
                };
                put(
                    buf,
                    area,
                    x0 + 1,
                    area.y + plot_h / 2,
                    &words,
                    Style::default().fg(theme.status_warn),
                );
                return;
            }
        };
        // The glass over the listened channel, under the trace.
        let glass = listened.and_then(|l| r.channels.get(l)).map(|l| {
            let half = band.bandwidth_hz / 2.0;
            (l.hz as f64 - half, l.hz as f64 + half)
        });
        plot(
            buf,
            Rect::new(area.x, area.y, area.width, plot_h),
            s,
            glass,
            state.canvas(),
            theme,
        );
    }
}

/// A band's spectrum over its waterfall in `area`, the dBFS scale in its
/// gutter, and a pane of glass from `glass.0` to `glass.1` Hz when one is
/// given: the band watch's drawing, shared by every screen that watches a
/// band.
pub(crate) fn plot(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    s: &crate::engine::view::watch::BandSpectrum,
    glass: Option<(f64, f64)>,
    canvas: Option<&Canvas>,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let plot_h = area.height;
    if plot_h == 0 || area.width <= GUTTER {
        return;
    }
    let (lo_hz, hi_hz) = (s.lo_hz, s.hi_hz);
    let cw = area.width.saturating_sub(GUTTER);
    let x0 = area.x + GUTTER;
    let colx = |hz: f64| x0 + (((hz - lo_hz) / (hi_hz - lo_hz)) * f64::from(cw)).max(0.0) as u16;
    let spec_h = (plot_h * 5 / 9).max(3).min(plot_h);
    let wf_h = plot_h - spec_h;
    if let Some((from, to)) = glass {
        let (a, b) = (colx(from), colx(to));
        for x in a..=b.min(area.right().saturating_sub(1)) {
            for y in area.y..area.y + plot_h {
                buf[(x, y)].set_bg(theme.passband());
            }
        }
    }
    // The window: from a little under the quiet bins, as they stood over
    // the last few seconds, to the whole dB. The newest level alone swings
    // on a busy band, and cut to tens it moved the scale 10 dB at a time.
    let quiet = steady_quiet(s).unwrap_or(-100.0);
    let lo = (quiet - 8.0).round();
    let hi = lo + WINDOW_DB;
    // Two braille dots to a cell, so twice the columns.
    let columns = resample(&s.dbfs, cw as usize * 2);
    let trace = braille_profile_in(&columns, cw as usize, spec_h as usize, lo, hi);
    let accent = Style::default().fg(theme.border_accent);
    for (i, line) in trace.iter().enumerate() {
        put(buf, area, x0, area.y + i as u16, line, accent);
    }
    // The scale on rows of its own: the middle needs three, a row of
    // trace has no room for one.
    let marks: &[(u16, f32)] = match spec_h {
        1 => &[],
        2 => &[(0, hi), (1, lo)],
        _ => &[(0, hi), (1, lo + WINDOW_DB / 2.0), (2, lo)],
    };
    for &(i, db) in marks {
        let y = area.y + (i * (spec_h - 1)) / (marks.len() as u16 - 1);
        put(buf, area, area.x, y, &format!("{:>4.0}┤", db), label);
    }
    // The band as it was measured, a row each level, newest at the top: in
    // pixels where the terminal draws them, in whole characters elsewhere.
    if wf_h > 0 && !s.history.is_empty() {
        let falls = Rect::new(x0, area.y + spec_h, cw, wf_h);
        let scale = Scale {
            db_min: lo,
            db_max: hi,
            palette: WaterfallPalette::Classic,
            theme,
        };
        let pictured = canvas.and_then(|c| pictured(buf, falls, &s.history, &scale, c));
        let depth = ColorDepth::detect();
        let in_characters = if pictured.is_some() { 0 } else { wf_h as usize };
        for (row, slice) in s.history.iter().rev().take(in_characters).enumerate() {
            let y = area.y + spec_h + row as u16;
            for (k, v) in resample(slice, cw as usize).iter().enumerate() {
                let colour = magnitude_to_color_themed(*v, lo, hi, depth, theme);
                put(
                    buf,
                    area,
                    x0 + k as u16,
                    y,
                    "█",
                    Style::default().fg(colour),
                );
            }
        }
        if wf_h == 1 {
            put(buf, area, area.x, area.y + spec_h, " now", label);
        } else {
            put(buf, area, area.x, area.y + spec_h, " 0 s", label);
            let layout = pictured.unwrap_or(Rows::WHOLE);
            let ago = layout.at(usize::from(wf_h - 1)) as f64 * s.row_s;
            put(
                buf,
                area,
                area.x,
                area.y + spec_h + wf_h - 1,
                &ago_words(ago),
                label,
            );
        }
    }
}

/// The rows the scale's floor is read over: the last ten seconds at a row
/// a tenth.
const STEADY_ROWS: usize = 100;

/// A row's quiet: the level a fifth of its bins are under.
fn quiet_of(row: &[f32]) -> Option<f32> {
    let mut v: Vec<f32> = row.iter().copied().filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return None;
    }
    let k = v.len() / 5;
    Some(*v.select_nth_unstable_by(k, f32::total_cmp).1)
}

/// The band's quiet over its last rows, the median of each row's; the
/// newest level's alone while there is no history.
fn steady_quiet(s: &crate::engine::view::watch::BandSpectrum) -> Option<f32> {
    let mut each: Vec<f32> = s
        .history
        .iter()
        .rev()
        .take(STEADY_ROWS)
        .filter_map(|r| quiet_of(r))
        .collect();
    if each.is_empty() {
        return quiet_of(&s.dbfs);
    }
    let k = each.len() / 2;
    Some(*each.select_nth_unstable_by(k, f32::total_cmp).1)
}

/// How long ago the bottom row was, in the gutter: `-0.4 s`, `-12 s`,
/// `-1 m`.
fn ago_words(s: f64) -> String {
    if s < 9.95 {
        format!("-{s:.1} s")
    } else if s < 59.5 {
        format!("-{s:.0} s")
    } else {
        format!("-{:.0} m", s / 60.0)
    }
}

/// The waterfall as a picture, as far down `area` as there is history, and
/// how its rows lie; `None` where the terminal draws none.
fn pictured(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    history: &VecDeque<Vec<f32>>,
    scale: &Scale<'_>,
    canvas: &Canvas,
) -> Option<Rows> {
    let (_, high) = canvas.offers(area, buf.area)?;
    let layout = Rows::pixels(high);
    let rows = history.len().min(layout.over(area.height));
    let area = Rect {
        height: area.height.min(layout.cells(rows) as u16),
        ..area
    };
    let newest_first = || history.iter().rev().take(rows);
    let colours = scale.colours();
    let mut version = DefaultHasher::new();
    colours.hash(&mut version);
    for level in [scale.db_min, scale.db_max]
        .iter()
        .chain(newest_first().flatten())
    {
        level.to_bits().hash(&mut version);
    }
    canvas
        .take(buf, area, version.finish(), |wide, high| {
            let mut picture = Picture::new(wide, high, colours)?;
            for (i, row) in newest_first().enumerate() {
                let steps: Vec<u8> = resample(row, wide)
                    .into_iter()
                    .map(|v| scale.step(v))
                    .collect();
                for y in i * layout.row()..((i + 1) * layout.row()).min(high) {
                    picture.line_mut(y)?.copy_from_slice(&steps);
                }
            }
            Some(picture)
        })
        .then_some(layout)
}

/// `values` onto `n` columns, each the strongest of the bins it covers.
fn resample(values: &[f32], n: usize) -> Vec<f32> {
    if values.is_empty() || n == 0 {
        return vec![f32::NEG_INFINITY; n];
    }
    (0..n)
        .map(|k| {
            let a = k * values.len() / n;
            let b = ((k + 1) * values.len() / n).max(a + 1).min(values.len());
            values[a..b]
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw, draw_buffer, on_canvas};
    use crate::ui::panels::radio::watch::sample::watching;
    use std::sync::Arc;

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    /// Watching, with a carrier on ch 3 in the spectrum and the last
    /// minute's rows, the newest hot on ch 3.
    fn with_spectrum() -> crate::state::SdrMetrics {
        let mut m = watching();
        let mut row = vec![-110.0f32; 205];
        // ch 3 sits 31.25 kHz up a 200 kHz band of 205 bins.
        for v in &mut row[30..36] {
            *v = -75.0;
        }
        if let Some((_, l)) = m.watch.levels.as_mut() {
            l.spectrum_dbfs = row.clone();
        }
        let mut history: VecDeque<Vec<f32>> = (0..119).map(|_| vec![-110.0f32; 205]).collect();
        history.push_back(row);
        m.watch.history = Some(crate::state::watch::BandHistory {
            row_s: 0.1,
            rows: Arc::new(history),
        });
        m
    }

    /// A row on the screen is a row as it was measured, the newest at the
    /// top, so the waterfall runs as the band does.
    #[test]
    fn the_waterfall_runs_a_row_each_level() {
        let mut m = with_spectrum();
        let mut rows: VecDeque<Vec<f32>> = (0..20).map(|_| vec![-110.0f32; 205]).collect();
        // Now on ch 3, and three levels ago up the band.
        for v in &mut rows[19][30..36] {
            *v = -75.0;
        }
        for v in &mut rows[16][150..156] {
            *v = -75.0;
        }
        m.watch.history = Some(crate::state::watch::BandHistory {
            row_s: 0.1,
            rows: Arc::new(rows),
        });
        // Twelve inner rows: six of trace, five of waterfall, the numbers.
        let lines = draw(WatchBandPanel, 191, 14, &m);
        let buf = draw_buffer(WatchBandPanel, 191, 14, &m);
        let t = text(&lines);
        let (top, wf_h) = (7u16, 5u16);
        let x0 = 1 + GUTTER;
        let cw = 189 - GUTTER;
        let col = |bin: u16| x0 + bin * cw / 205;
        let quiet = buf[(col(80), top)].fg;
        let hot = |bin: u16, y: u16| buf[(col(bin), y)].fg != quiet;
        assert!(hot(32, top) && !hot(152, top), "{t}");
        assert!(!hot(32, top + 1) && !hot(152, top + 1), "{t}");
        assert!(hot(152, top + 3) && !hot(32, top + 3), "{t}");
        assert!(lines[top as usize].starts_with("│ 0 s"), "{t}");
        assert!(
            lines[(top + wf_h - 1) as usize].starts_with("│-0.4 s"),
            "{t}"
        );
    }

    #[test]
    fn the_band_numbers_its_channels_and_lights_the_listened_one() {
        let m = with_spectrum();
        let lines = draw(WatchBandPanel, 191, 10, &m);
        let foot = &lines[8];
        let mut at = 0;
        for n in 1..=16 {
            let found = foot[at..].find(&n.to_string()).map(|i| i + at);
            assert!(found.is_some(), "{n}: {foot}");
            at = found.unwrap() + 1;
        }
        let col = |s: &str, from: usize| {
            foot[..foot[from..].find(s).unwrap() + from].chars().count() as u16
        };
        let buf = draw_buffer(WatchBandPanel, 191, 10, &m);
        let theme = crate::Theme::sdr();
        let three = col("3", foot.find("2").unwrap() + 1);
        assert_eq!(buf[(three, 8)].fg, theme.value_hi);
        let sixteen = col("16", 0);
        assert_eq!(buf[(sixteen, 8)].fg, theme.stale);
        assert!(
            lines[0].contains("BAND╶ · 446.000-446.200 MHz · live under it"),
            "{}",
            lines[0]
        );
    }

    #[test]
    fn the_band_runs_its_waterfall_under_the_spectrum() {
        let lines = draw(WatchBandPanel, 191, 10, &with_spectrum());
        let t = text(&lines);
        assert!(t.contains(" 0 s"), "{t}");
        assert!(t.contains("-0.3 s"), "{t}");
        assert!(lines.iter().any(|l| l.contains('█')), "{t}");
        assert!(lines.iter().any(|l| l.contains('┤')), "{t}");
    }

    #[test]
    fn the_trace_stands_over_its_channel_and_spans_the_band() {
        let m = with_spectrum();
        let lines = draw(WatchBandPanel, 191, 10, &m);
        let foot: Vec<char> = lines[8].chars().collect();
        let two = foot.iter().position(|&c| c == '2').unwrap();
        let three = two + 1 + foot[two + 1..].iter().position(|&c| c == '3').unwrap();
        // The carrier's top: the first trace row with any dot raised.
        let top: Vec<char> = lines[1].chars().collect();
        let peak = top
            .iter()
            .position(|&c| ('\u{2801}'..='\u{28ff}').contains(&c))
            .expect("the carrier reaches the top row");
        assert!(peak.abs_diff(three) <= 2, "peak {peak}, label {three}");
        // The quiet floor runs to the band's top edge, not half way.
        let floor: Vec<char> = lines[3].chars().collect();
        let last = floor
            .iter()
            .rposition(|&c| ('\u{2801}'..='\u{28ff}').contains(&c))
            .unwrap();
        assert!(last + 4 >= floor.len() - 1, "floor ends at {last}");
    }

    /// Four levels to a cell of the picture, the newest at its top, and the
    /// foot's time says how far back it goes.
    #[test]
    fn where_the_terminal_draws_pictures_the_waterfall_is_one() {
        let m = with_spectrum();
        let (buf, places) = on_canvas(WatchBandPanel, 191, 14, &m);
        let falls = Rect::new(1 + GUTTER, 7, 189 - GUTTER, 5);
        assert_eq!(places, [falls]);
        let line = |y: u16| -> String { (0..191).map(|x| buf[(x, y)].symbol()).collect() };
        assert!(!(7..12).any(|y| line(y).contains('█')), "{}", line(7));
        assert!(line(7).starts_with("│ 0 s"), "{}", line(7));
        // The foot's cell starts 68 pixels down, 17 rows of a tenth.
        assert!(line(11).starts_with("│-1.7 s"), "{}", line(11));
    }

    #[test]
    fn a_picture_of_the_band_ends_where_its_history_does() {
        let mut m = with_spectrum();
        for (rows, cells) in [(1, 1), (4, 1), (5, 2), (600, 5)] {
            let h = m.watch.history.as_mut().unwrap();
            h.rows = Arc::new((0..rows).map(|_| vec![-110.0f32; 205]).collect());
            let (_, places) = on_canvas(WatchBandPanel, 191, 14, &m);
            assert_eq!(places[0].height, cells, "{rows} rows");
        }
    }

    #[test]
    fn a_one_row_waterfall_says_it_is_now() {
        // Five inner rows: three of trace, one of waterfall, the numbers.
        let lines = draw(WatchBandPanel, 191, 7, &with_spectrum());
        let t = text(&lines);
        assert!(lines[4].starts_with("│ now"), "{t}");
        assert!(!t.contains(" 0 s"), "{t}");
    }

    #[test]
    fn any_height_draws_without_a_panic() {
        let m = with_spectrum();
        for h in 1..8 {
            draw(WatchBandPanel, 191, h, &m);
        }
    }

    #[test]
    fn short_screens_lose_the_band_first() {
        assert_eq!(WatchBandPanel.column_height(22), Some(0));
        assert_eq!(WatchBandPanel.column_height(23), None);
    }

    #[test]
    fn a_short_band_still_draws_its_trace_and_a_scale_that_reads() {
        let m = with_spectrum();
        // Four rows: one of trace over the numbers.
        let four = draw(WatchBandPanel, 191, 4, &m);
        assert!(
            four[1].contains('⣿') || four[1].contains('⣶'),
            "{}",
            text(&four)
        );
        assert!(four[2].contains("16"), "{}", text(&four));
        // Five: two of trace, the top and the bottom of the window.
        let five = draw(WatchBandPanel, 191, 5, &m);
        // The quiet at -110, the window from 8 dB under it.
        assert!(five[1].contains("-68┤"), "{}", text(&five));
        assert!(five[2].contains("-118┤"), "{}", text(&five));
    }

    /// **The scale holds while the band's floor flutters.** On a busy band
    /// the quiet bins swing a dB or two from one level to the next; with the
    /// window taken from the newest level alone and cut to 10 dB, a swing
    /// across a boundary moved the whole scale 10 dB and recoloured every
    /// middling station from top to bottom, level after level.
    #[test]
    fn the_scale_holds_while_the_floor_flutters() {
        let row = |quiet: f32| {
            let mut r = vec![quiet; 205];
            for v in &mut r[30..36] {
                *v = -60.0;
            }
            r
        };
        let bottom = |newest: f32| {
            let mut m = watching();
            let mut history: VecDeque<Vec<f32>> = (0..99)
                .map(|i| row(if i % 2 == 0 { -91.5 } else { -92.5 }))
                .collect();
            history.push_back(row(newest));
            if let Some((_, l)) = m.watch.levels.as_mut() {
                l.spectrum_dbfs = row(newest);
            }
            m.watch.history = Some(crate::state::watch::BandHistory {
                row_s: 0.1,
                rows: Arc::new(history),
            });
            let five = draw(WatchBandPanel, 191, 5, &m);
            let label = five[2].trim_start_matches('│').trim_start();
            label[..label.find('┤').expect("a scale")]
                .trim()
                .parse::<f32>()
                .expect("a number")
        };
        let (a, b) = (bottom(-91.5), bottom(-92.5));
        assert!((a - b).abs() <= 1.0, "the scale moved from {a} to {b}");
    }

    #[test]
    fn outside_the_window_it_says_so() {
        let mut m = with_spectrum();
        m.radio.frequency = 433_920_000;
        if let Some((_, l)) = m.watch.levels.as_mut() {
            l.channels = vec![None; 16];
        }
        let t = text(&draw(WatchBandPanel, 191, 10, &m));
        assert!(
            t.contains("outside the radio's window (433.920 MHz)"),
            "{t}"
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SEVEN CHANNELS: a column for each, from its card down through its
//! spectrum to its waterfall, so what a card says stands over what it was
//! read from. A click anywhere in a column listens there.
//!
//! The waterfall is newest at the top, two lines of time to a row. A line
//! covers a fixed stretch of the stream, not the newest so many seconds, so
//! an hour of it moves down a line at a time and does not shimmer. A line
//! nothing was measured in stays black.
//!
//! Where the terminal draws pictures each channel's waterfall is one, with
//! four lines to a row over the same time.

use std::hash::{DefaultHasher, Hash, Hasher};

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::alerts;
use super::{heat, ink, outside, readings, span_words, TOP_DB};
use crate::engine::view::noaa::{Likely, Noaa, NoaaChannel, MINUTES};
use crate::palette::ColorDepth;
use crate::state::WaterfallPalette;
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::{mhz, put};
use crate::ui::picture::{picture_of, Canvas, Rows, Scale, STEPS};
use crate::ui::widgets::{bigdigits, charts::braille_profile_in};

pub struct NoaaChannelsPanel;

/// The columns at the left for the scales and the time.
const GUTTER: u16 = 7;
/// The card's rows with its hour drawn, the row under it left empty, and the
/// spectrum's.
const TALL_CARD: u16 = 7;
const SPECTRUM: u16 = 3;
/// The card's rows where there is no room for either.
const SHORT_CARD: u16 = 5;
/// A change under this is the level's own wander, dB.
const STEADY_DB: f64 = 2.0;

/// Where the columns stand.
#[derive(Clone, Copy)]
struct Columns {
    x0: u16,
    /// One column's cells, the gap after it included.
    pitch: u16,
    tall: bool,
}

impl Columns {
    fn of(area: Rect) -> Option<Self> {
        let pitch = area.width.checked_sub(GUTTER)? / 7;
        (pitch >= 4 && area.height >= SHORT_CARD).then_some(Columns {
            x0: area.x + GUTTER,
            pitch,
            tall: pitch >= 16 && area.height >= TALL_CARD + 1 + SPECTRUM + 6,
        })
    }

    fn x(&self, i: usize) -> u16 {
        self.x0 + i as u16 * self.pitch
    }

    /// The cells a column draws in, its gap left out.
    fn width(&self) -> u16 {
        self.pitch - 1
    }

    fn at(&self, column: u16) -> Option<usize> {
        let i = (column.checked_sub(self.x0)? / self.pitch) as usize;
        (i < 7).then_some(i)
    }
}

/// The part of `row` that cell `k` of `n` covers in channel `i`, averaged.
fn cell(row: &[f32], i: usize, k: usize, n: usize) -> f32 {
    let of = 7 * n;
    let at = i * n + k;
    let a = at * row.len() / of;
    let b = ((at + 1) * row.len() / of).max(a + 1).min(row.len());
    let Some(bins) = row.get(a..b).filter(|b| !b.is_empty()) else {
        return f32::NEG_INFINITY;
    };
    bins.iter().sum::<f32>() / bins.len() as f32
}

/// A row's floor: the level a fifth of its bins are under, there being quiet
/// between the channels however busy they are.
fn floor(row: &[f32]) -> f32 {
    let mut v: Vec<f32> = row.iter().copied().filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return f32::NEG_INFINITY;
    }
    let k = v.len() / 5;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

/// `n` lines of `line_s` seconds each, newest first, from rows that ended at
/// the times given, newest first: each the mean of the rows in it, dB over
/// its floor; None where there are none.
fn lines<'a>(
    rows: impl Iterator<Item = (f64, &'a [f32])>,
    line_s: f64,
    n: usize,
) -> Vec<Option<Vec<f32>>> {
    let mut sums: Vec<Option<(Vec<f32>, u32)>> = vec![None; n];
    let mut newest = None;
    for (at_s, row) in rows {
        let line = (at_s / line_s).floor() as i64;
        let back = (*newest.get_or_insert(line) - line).max(0) as usize;
        if back >= n {
            break;
        }
        match &mut sums[back] {
            // Another rate's row has other bins and cannot be added in.
            Some((sum, k)) if sum.len() == row.len() => {
                sum.iter_mut().zip(row).for_each(|(s, v)| *s += v);
                *k += 1;
            }
            Some(_) => {}
            slot => *slot = Some((row.to_vec(), 1)),
        }
    }
    sums.into_iter()
        .map(|s| {
            let (mut row, k) = s?;
            row.iter_mut().for_each(|v| *v /= k as f32);
            let quiet = floor(&row);
            row.iter_mut().for_each(|v| *v -= quiet);
            Some(row)
        })
        .collect()
}

/// The waterfall's lines over the last `span_s`: from the levels as they
/// came while those reach that far, else from the seconds kept.
fn fall(state: &crate::ui::View<'_>, r: &Noaa, span_s: f64, n: usize) -> Vec<Option<Vec<f32>>> {
    let line_s = span_s / n.max(1) as f64;
    match &state.watch.history {
        Some(h) if span_s <= crate::state::watch::HISTORY_S => lines(
            h.rows
                .iter()
                .rev()
                .enumerate()
                .map(|(k, row)| (r.now_s - k as f64 * h.row_s, row.as_slice())),
            line_s,
            n,
        ),
        _ => lines(
            r.seconds
                .iter()
                .rev()
                .map(|s| (s.at_s, s.spectrum_dbfs.as_slice())),
            line_s,
            n,
        ),
    }
}

/// The channels' waterfalls as pictures, one in each of `places`, as far down
/// as anything was measured. `false` where the terminal draws none.
fn pictured(
    buf: &mut Buffer,
    places: &[Rect],
    falls: &[Option<Vec<f32>>],
    layout: Rows,
    canvas: &Canvas,
    theme: &crate::Theme,
) -> bool {
    let Some(last) = falls.iter().rposition(Option::is_some) else {
        return false;
    };
    let scale = Scale {
        db_min: 0.0,
        db_max: TOP_DB,
        palette: WaterfallPalette::Classic,
        theme,
    };
    let mut colours = scale.colours();
    // Where nothing was measured.
    let nothing = STEPS as u8;
    colours.push([0; 3]);
    let mut version = DefaultHasher::new();
    colours.hash(&mut version);
    for line in falls {
        line.is_some().hash(&mut version);
        for v in line.iter().flatten() {
            v.to_bits().hash(&mut version);
        }
    }
    let version = version.finish();
    let filled = layout.cells(last + 1) as u16;
    let mut all = true;
    for (i, place) in places.iter().enumerate() {
        let area = Rect {
            height: place.height.min(filled),
            ..*place
        };
        all &= canvas.take(buf, area, version, |wide, high| {
            let rows = (0..high.div_ceil(layout.row())).map(|k| {
                let line = falls.get(k).and_then(Option::as_ref);
                line.map_or_else(
                    || vec![nothing; wide],
                    |l| (0..wide).map(|x| scale.step(cell(l, i, x, wide))).collect(),
                )
            });
            picture_of((wide, high), layout, colours.clone(), rows)
        });
    }
    all
}

/// How the level moved, as the card says it: nothing until there are ten
/// minutes to say it over.
fn change(c: &NoaaChannel, label: Style, theme: &crate::Theme) -> Option<(String, Style)> {
    let db = *c.change_db.value()?;
    Some(if db.abs() < STEADY_DB {
        ("steady".to_string(), label)
    } else if db > 0.0 {
        (
            format!("↗ +{db:.0} dB"),
            Style::default().fg(theme.status_ok),
        )
    } else {
        (
            format!("↘ -{:.0} dB", -db),
            Style::default().fg(theme.status_warn),
        )
    })
}

/// The call sign and the place, as a card with room says them.
fn both(l: &Likely) -> String {
    format!("{}  {}", l.call, l.site)
}

/// One channel's card at `at`, `r.width` columns of it.
#[allow(clippy::too_many_arguments)]
fn card(
    buf: &mut Buffer,
    area: Rect,
    at: Rect,
    c: &NoaaChannel,
    listened: bool,
    (tall, calls): (bool, bool),
    theme: &crate::Theme,
    depth: ColorDepth,
) {
    let value = Style::default().fg(theme.value);
    // The quiet ink is too quiet on the listened card's ground.
    let label = if listened {
        value
    } else {
        Style::default().fg(theme.label)
    };
    let lead = Style::default()
        .fg(theme.value_hi)
        .add_modifier(Modifier::BOLD);
    if listened {
        for y in at.top()..at.bottom() {
            for x in at.left()..at.right() {
                buf[(x, y)].set_bg(theme.passband());
            }
        }
    }
    let room = |x: u16| at.right().saturating_sub(x) as usize;
    let number = format!(" {} ", c.number);
    let x = put(
        buf,
        area,
        at.x,
        at.y,
        &number,
        if listened {
            lead.add_modifier(Modifier::REVERSED)
        } else {
            label
        },
    ) + 1;
    put(
        buf,
        area,
        x,
        at.y,
        &fit(&mhz(c.hz), room(x)),
        if listened { lead } else { value },
    );
    // The level, the big number; its unit and its change beside it.
    let side = at.x + 9;
    let say = |buf: &mut Buffer, row: u16, text: &str, style: Style| {
        put(buf, area, side, at.y + row, &fit(text, room(side)), style);
    };
    match c.level_db.value() {
        None => {
            let why = if c.level_db.absent() == Some("not measured yet") {
                "not yet"
            } else {
                "not held"
            };
            put(
                buf,
                area,
                at.x + 1,
                at.y + 2,
                &fit(why, room(at.x + 1)),
                label,
            );
        }
        Some(&db) if db < 0.0 => {
            let dash = bigdigits::glyph('-')[1];
            put(
                buf,
                area,
                at.x + 5,
                at.y + 2,
                dash,
                Style::default().fg(theme.stale),
            );
            say(buf, 2, if tall { "in the noise" } else { "none" }, label);
        }
        Some(&db) => {
            let style = Style::default().fg(ink(db, theme, depth));
            for (k, d) in format!("{:2.0}", db.min(99.0)).chars().enumerate() {
                for (row, line) in bigdigits::glyph(d).iter().enumerate() {
                    let x = at.x + 1 + 4 * k as u16;
                    put(buf, area, x, at.y + 1 + row as u16, line, style);
                }
            }
            say(buf, 1, "dB", label);
            if let Some((words, style)) = change(c, label, theme) {
                // A narrow card keeps the arrow and the figure.
                let words = if tall {
                    words
                } else {
                    words
                        .replace("steady", "→")
                        .replace(' ', "")
                        .replace("dB", "")
                };
                say(buf, 3, &words, style);
            }
        }
    }
    if let Some(l) = c.likely.value() {
        let x = at.x + 1;
        let style = if listened { lead } else { value };
        let words = if calls { both(l) } else { l.site.to_string() };
        put(buf, area, x, at.y + 4, &fit(&words, room(x)), style);
    }
    if tall {
        let cells = at.width.saturating_sub(2) as usize;
        let hour: Vec<f32> = (0..cells * 2)
            .map(|k| {
                c.minutes_db
                    .get(k * MINUTES / (cells * 2))
                    .copied()
                    .flatten()
                    // The least dot for a minute in the noise: it was
                    // measured, where an empty column was not.
                    .map_or(f32::NEG_INFINITY, |db| (db as f32).max(TOP_DB / 8.0))
            })
            .collect();
        let style = c
            .level_db
            .value()
            .map_or(label, |&db| Style::default().fg(ink(db, theme, depth)));
        for (row, line) in braille_profile_in(&hour, cells, 2, 0.0, TOP_DB)
            .iter()
            .enumerate()
        {
            put(buf, area, at.x + 1, at.y + 5 + row as u16, line, style);
        }
    }
}

impl Panel for NoaaChannelsPanel {
    fn name(&self) -> &'static str {
        "noaa_channels"
    }

    fn min_size(&self) -> (u16, u16) {
        (80, 8)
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
        _bond: Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let (area, line) = alerts::with_line(area, state);
        if line.is_some_and(|l| row >= l.y) {
            let r = readings(state).readings;
            return r.alerts.first()?.on.first().map(|c| Target::Alert(c.id));
        }
        Columns::of(area)?.at(column).map(Target::WatchChannel)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("SEVEN CHANNELS")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(
                " · dB over the noise · waterfall {}",
                span_words(state.ui.noaa_span_s)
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
        let depth = ColorDepth::detect();
        let r = readings(state).readings;
        let buf = f.buffer_mut();
        let (area, line) = alerts::with_line(area, state);
        if let Some(line) = line {
            alerts::line(buf, line, &r, state, theme);
        }
        let Some(cols) = Columns::of(area).filter(|_| !r.channels.is_empty()) else {
            put(buf, area, area.x + 1, area.y, "Nothing is measured.", label);
            return;
        };
        let w = cols.width();
        let listened = r.listened.value().copied();
        let gutter = |buf: &mut Buffer, y: u16, words: &str| {
            let words = format!("{words:>width$}", width = GUTTER as usize - 2);
            put(buf, area, area.x, y, &words, label);
        };
        let card_h = if cols.tall { TALL_CARD } else { SHORT_CARD };
        // The call signs on every card or on none, so the row reads alike.
        let calls = r
            .channels
            .iter()
            .filter_map(|c| c.likely.value())
            .all(|l| both(l).chars().count() < w as usize);
        for (i, c) in r.channels.iter().enumerate() {
            let at = Rect::new(cols.x(i), area.y, w, card_h);
            let on = listened == Some(c.number);
            card(buf, area, at, c, on, (cols.tall, calls), theme, depth);
        }
        if cols.tall {
            gutter(buf, area.y + 5, "hour");
        }
        let mut y = area.y + card_h;
        if outside(&r) {
            let words = format!(
                "The seven channels are {}. [O] tunes back.",
                r.channels[0].level_db.absent().unwrap_or("not held")
            );
            let warn = Style::default().fg(theme.status_warn);
            put(buf, area, cols.x0 + 1, y + 1, &words, warn);
            return;
        }
        if cols.tall {
            y += 1;
            // The last whole second's: a level every tenth of one trembles.
            if let Some(s) = r.seconds.back() {
                let quiet = floor(&s.spectrum_dbfs);
                for i in 0..r.channels.len() {
                    let n = w as usize * 2;
                    let trace: Vec<f32> = (0..n)
                        .map(|k| cell(&s.spectrum_dbfs, i, k, n) - quiet)
                        .collect();
                    let rows =
                        braille_profile_in(&trace, w as usize, SPECTRUM as usize, 0.0, TOP_DB);
                    for (k, line) in rows.iter().enumerate() {
                        let up = (f64::from(SPECTRUM) - k as f64 - 0.5) / f64::from(SPECTRUM);
                        let style = Style::default().fg(ink(up * f64::from(TOP_DB), theme, depth));
                        put(buf, area, cols.x(i), y + k as u16, line, style);
                    }
                }
            }
            gutter(buf, y, &format!("+{TOP_DB:.0}"));
            gutter(buf, y + SPECTRUM - 1, "0");
            y += SPECTRUM;
        }
        // The waterfall, to the foot.
        let rows = area.bottom().saturating_sub(y);
        let span_s = f64::from(state.ui.noaa_span_s);
        let whole = Rect::new(cols.x0, y, cols.x(6) + w - cols.x0, rows);
        let canvas = state.canvas();
        let cell_size = canvas.and_then(|c| c.offers(whole, buf.area));
        let layout = cell_size.map_or(Rows::HALVES, |(_, high)| Rows::pixels(high));
        let falls = fall(state, &r, span_s, layout.over(rows));
        let places: Vec<Rect> = (0..r.channels.len())
            .map(|i| Rect::new(cols.x(i), y, w, rows))
            .collect();
        let pictured = canvas
            .filter(|_| cell_size.is_some())
            .is_some_and(|c| pictured(buf, &places, &falls, layout, c, theme));
        for row in 0..if pictured { 0 } else { rows } {
            let (newer, older) = (
                falls.get(2 * row as usize).and_then(Option::as_ref),
                falls.get(2 * row as usize + 1).and_then(Option::as_ref),
            );
            for i in 0..r.channels.len() {
                for k in 0..w {
                    let colour =
                        |line: &Vec<f32>| heat(cell(line, i, k as usize, w as usize), theme, depth);
                    let (sym, style) = match (newer.map(colour), older.map(colour)) {
                        (Some(a), Some(b)) => ("▀", Style::default().fg(a).bg(b)),
                        (Some(a), None) => ("▀", Style::default().fg(a)),
                        (None, Some(b)) => ("▄", Style::default().fg(b)),
                        (None, None) => continue,
                    };
                    put(buf, area, cols.x(i) + k, y + row, sym, style);
                }
            }
        }
        // When: the top, the middle and the foot, or fewer in a low one.
        let ago = |row: u16| {
            let s = span_s * f64::from(row) / f64::from(rows.max(1));
            if s < 90.0 {
                format!("{s:.0} s")
            } else {
                format!("{:.0} m", s / 60.0)
            }
        };
        if rows > 0 {
            gutter(buf, y, "now");
        }
        if rows >= 6 {
            gutter(buf, y + rows / 2, &ago(rows / 2));
        }
        if rows >= 3 {
            gutter(buf, y + rows - 1, &ago(rows - 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::{tuned, ui};
    use super::*;
    use crate::ui::fixture::{draw_view, on_canvas_with};
    use crate::ui::View;

    fn screen(m: &crate::state::SdrMetrics, w: u16, h: u16) -> String {
        draw_view(NoaaChannelsPanel, w, h, &View::new(m, &ui(w, 41))).join("\n")
    }

    #[test]
    fn each_card_says_its_channel_its_change_and_its_likely_transmitter() {
        let t = screen(&tuned(), 191, 25);
        for word in [
            "162.400",
            "162.550",
            "WXJ75  Springfield",
            "KZZ65  Bloomington",
        ] {
            assert!(t.contains(word), "{word}:\n{t}");
        }
        // Channel 7 rose and channel 2 sank, by the sample.
        assert_eq!((t.matches("↗ +").count(), t.matches("↘ -").count()), (1, 1));
        assert_eq!(t.matches("steady").count(), 5, "{t}");
    }

    #[test]
    fn no_change_is_told_before_ten_minutes_are_measured() {
        let mut m = tuned();
        let hour = std::sync::Arc::make_mut(&mut m.watch.hour);
        hour.drain(..hour.len() - 200);
        let t = screen(&m, 191, 25);
        assert!(!t.contains("steady") && !t.contains('↗'), "{t}");
    }

    #[test]
    fn a_channel_with_nothing_on_it_is_in_the_noise_not_nought() {
        let mut m = tuned();
        for s in std::sync::Arc::make_mut(&mut m.watch.hour) {
            std::sync::Arc::make_mut(s).snr_db[1] = Some(-9.0);
        }
        assert!(screen(&m, 191, 25).contains("in the noise"));
    }

    #[test]
    fn a_radio_off_the_band_is_told_the_way_back() {
        let mut m = tuned();
        for s in std::sync::Arc::make_mut(&mut m.watch.hour) {
            std::sync::Arc::make_mut(s).snr_db = vec![None; 7];
        }
        let t = screen(&m, 191, 25);
        assert!(
            t.contains("outside the radio's window") && t.contains("[O]"),
            "{t}"
        );
    }

    /// A line is a fixed stretch of the stream: a second more of it changes
    /// the newest line and leaves every older one as it was.
    #[test]
    fn an_older_line_does_not_change_as_time_goes_on() {
        let rows: Vec<(f64, Vec<f32>)> = (1..=95)
            .map(|s| (s as f64, vec![0.0, s as f32, 0.0, 0.0, 0.0]))
            .collect();
        let of = |last: usize| {
            lines(
                rows[..last].iter().rev().map(|(t, r)| (*t, r.as_slice())),
                10.0,
                5,
            )
        };
        assert_eq!(of(94)[1..], of(95)[1..]);
        assert_ne!(of(94)[0], of(95)[0]);
    }

    #[test]
    fn a_line_nothing_was_measured_in_is_none() {
        let row = [0.0f32; 7];
        let l = lines([(100.0, &row[..]), (71.0, &row[..])].into_iter(), 10.0, 4);
        assert_eq!(
            l.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, false, true]
        );
    }

    /// A picture to a channel, all as tall, the gaps between them left.
    #[test]
    fn where_the_terminal_draws_pictures_each_channel_has_one() {
        let (buf, places) = on_canvas_with(NoaaChannelsPanel, 191, 25, &tuned(), &ui(191, 41));
        assert_eq!(places.len(), 7);
        for pair in places.windows(2) {
            assert_eq!(pair[0].right() + 1, pair[1].x);
            assert_eq!((pair[0].y, pair[0].height), (pair[1].y, pair[1].height));
        }
        assert_eq!(places[0].bottom(), 24);
        // The cards over them have the same blocks in their figures.
        let mut under = places.iter().flat_map(|p| p.positions());
        assert!(under.all(|at| buf[at].symbol() != "▀"));
    }

    /// Every span has something measured in each of its lines, as thin as a
    /// picture has them on a tall screen.
    #[test]
    fn a_picture_has_no_gaps_the_measurement_has_not() {
        let m = tuned();
        for span in crate::ui::panels::radio::noaa::SPANS_S {
            let mut ui = ui(191, 80);
            ui.noaa_span_s = span;
            let v = View::new(&m, &ui);
            let r = readings(&v).readings;
            let falls = fall(&v, &r, f64::from(span), Rows::pixels(17).over(50));
            let last = falls.iter().rposition(Option::is_some).unwrap();
            let gaps = falls[..last].iter().filter(|l| l.is_none()).count();
            assert_eq!(gaps, 0, "{span} s");
        }
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (30, 4), (36, 7), (98, 9), (120, 20), (250, 60)] {
            screen(&m, w, h);
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! ACTIVITY: every channel of the watched band against time.
//!
//! A row per channel, the oldest time on the left and now on the right: a
//! cell is lit when an over overlapped its slice of time, as warm as the
//! over was strong, solid where the listener heard it and shaded where it
//! was only seen (locked elsewhere, or two at once). A skipped channel stays
//! on the board, dim, and says so; nothing is hidden.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::readings;
use crate::engine::view::watch::{ChannelReading, Watch};
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::put;

pub struct WatchActivityPanel;

/// The inner width under which the code column goes.
const CODE_FROM: u16 = 90;
/// The level a cell's colour runs to, dB over the channel's noise.
const CELL_TOP_DB: f32 = 40.0;
/// The panel's height in a column: 16 rows, the axis and the frame.
const HEIGHT: u16 = 19;

/// How far back ACTIVITY reaches, seconds.
pub fn span_s(ui: &crate::ui::UiState) -> u32 {
    ui.watch_span_s.max(60)
}

/// `now`, `12 s`, `4 min`, `2 h`.
fn ago_text(s: f64) -> String {
    match s {
        s if s < 1.0 => "now".to_string(),
        s if s < 60.0 => format!("{s:.0} s"),
        s if s < 3600.0 => format!("{:.0} min", (s / 60.0).floor()),
        s => format!("{:.0} h", (s / 3600.0).floor()),
    }
}

/// The columns of the board in an inner area.
struct Board {
    /// The code column's width, 0 when it is gone.
    code_w: u16,
    tl_x: u16,
    tl_w: u16,
    /// Whether the heading row is drawn.
    top: u16,
    /// The time axis's row: only under a full board, since a channel
    /// left off would be hidden and the axis only explains the others.
    axis_y: Option<u16>,
    /// The channel rows drawn: all of them, or one fewer than fit, the
    /// last row then naming the rest.
    shown: usize,
}

impl Board {
    fn of(area: Rect, channels: usize) -> Self {
        let narrow = area.width < CODE_FROM;
        let code_w = if narrow { 0 } else { 9 };
        let tail = if narrow { 14 } else { 22 };
        let tl_x = area.x + 4 + code_w;
        let tl_w = area.width.saturating_sub(4 + code_w + tail).max(1);
        let top = u16::from(area.height >= 18);
        let room = usize::from(area.height.saturating_sub(top));
        let full = room > channels;
        let axis_y = full.then(|| area.bottom().saturating_sub(1));
        let shown = if room >= channels {
            channels
        } else {
            room.saturating_sub(1)
        };
        Self {
            code_w,
            tl_x,
            tl_w,
            top,
            axis_y,
            shown,
        }
    }

    /// The channel on screen row `y`, if any.
    fn channel_at(&self, area: Rect, y: u16, channels: usize) -> Option<usize> {
        let i = y.checked_sub(area.y + self.top)? as usize;
        let end = self.axis_y.unwrap_or(area.bottom());
        (i < channels.min(self.shown) && y < end).then_some(i)
    }
}

impl Panel for WatchActivityPanel {
    fn name(&self) -> &'static str {
        "watch_activity"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, HEIGHT)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('v')
    }

    fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("↑ ↓", "Pick a channel"),
            ("Enter", "Listen there, locked"),
            ("X", "Skip it"),
            ("Z", "5, 15, 60 min"),
        ]
    }

    /// Its 19 rows, or the whole column where BAND gives way: a row left
    /// over would stand empty under it.
    fn column_height(&self, column: u16) -> Option<u16> {
        Some(if column < super::band::BODY_FROM {
            column
        } else {
            HEIGHT
        })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("ACTI_VITY")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(" · the last {} min", span_s(&state.ui) / 60))
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        area: Rect,
        _bond: Bond,
        _column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let n = state.watch.band?.channels().len();
        Board::of(area, n)
            .channel_at(area, row, n)
            .map(Target::WatchChannel)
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
        let faint = Style::default().fg(theme.border_dim);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        if r.band.value().is_none() {
            put(buf, area, area.x + 1, area.y, "No band is watched.", value);
            return;
        }
        let b = Board::of(area, r.channels.len());
        let span = span_s(&state.ui) as f64;
        let per = span / b.tl_w as f64;
        let ay = b.axis_y.unwrap_or(area.bottom());
        let tail_x = b.tl_x + b.tl_w + 2;
        if let Some(ay) = b.axis_y {
            axis(buf, area, &b, span, ay, theme);
        }
        let heading = if b.top == 1 { Some(area.y) } else { b.axis_y };
        if let Some(hy) = heading {
            put(buf, area, tail_x, hy, "last", label);
            if b.code_w > 0 {
                put(buf, area, tail_x + 9, hy, "calls", label);
            }
        }
        if b.top == 1 {
            put(buf, area, area.x + 1, area.y, "ch", label);
            if b.code_w > 0 {
                put(buf, area, area.x + 4, area.y, "code", label);
            }
            // The whole legend where the timeline holds it, the key alone
            // where it does not: never into the column beside it.
            let room = usize::from(b.tl_w) + 1;
            let legend = [
                "every channel, every transmission: █ heard  ▒ seen, not heard",
                "█ heard  ▒ seen, not heard",
            ]
            .into_iter()
            .find(|l| l.chars().count() <= room);
            if let Some(legend) = legend {
                put(buf, area, b.tl_x, area.y, legend, dim);
            }
        }
        let live = r
            .listened
            .value()
            .copied()
            .filter(|l| r.channels.get(*l).is_some_and(|c| c.open));
        let depth = ColorDepth::detect();
        for (i, c) in r.channels.iter().enumerate() {
            let y = area.y + b.top + i as u16;
            if y >= ay || i >= b.shown {
                break;
            }
            let picked = state.ui.watch_row == Some(i);
            let gone = r.outside_window || c.skipped;
            let number = if gone {
                dim
            } else if live == Some(i) {
                lead
            } else {
                value
            };
            let number = if picked {
                number.add_modifier(Modifier::REVERSED)
            } else {
                number
            };
            put(buf, area, area.x, y, if picked { "▸" } else { " " }, lead);
            put(
                buf,
                area,
                area.x + 1,
                y,
                &format!("{:>2}", c.number),
                number,
            );
            if b.code_w > 0 {
                code(buf, area, area.x + 4, y, c, live == Some(i), theme);
            }
            for k in 0..b.tl_w {
                if k % 2 == 0 {
                    put(buf, area, b.tl_x + k, y, "·", faint);
                }
            }
            for call in r.calls.iter().filter(|call| call.channel == c.number) {
                for o in &call.spans {
                    let col = |ago: f64| b.tl_w as i64 - 1 - (ago / per).floor() as i64;
                    // Whole pairs of the dot grid, a dot and the gap after
                    // it, so a bar never ends half way into a pair: off by
                    // one column at most, half a dot's time.
                    let from = (col(o.began_ago_s).max(0)) & !1;
                    let to = (col(o.ended_ago_s.unwrap_or(0.0)) | 1).min(b.tl_w as i64 - 1);
                    let style = if c.skipped {
                        dim
                    } else {
                        Style::default().fg(magnitude_to_color_themed(
                            o.peak_db as f32,
                            0.0,
                            CELL_TOP_DB,
                            depth,
                            theme,
                        ))
                    };
                    let glyph = if o.heard { "█" } else { "▒" };
                    for k in from..=to {
                        put(buf, area, b.tl_x + k as u16, y, glyph, style);
                    }
                }
            }
            if live == Some(i) {
                put(buf, area, b.tl_x + b.tl_w, y, "◂", lead);
            }
            match c.last_heard_s.value() {
                Some(&s) => {
                    let style = if gone {
                        dim
                    } else if live == Some(i) {
                        lead
                    } else {
                        value
                    };
                    put(buf, area, tail_x, y, &ago_text(s), style);
                }
                None => {
                    put(buf, area, tail_x, y, "—", dim);
                }
            }
            if b.code_w > 0 && c.calls > 0 {
                put(buf, area, tail_x + 9, y, &format!("{:>3}", c.calls), label);
            }
        }
        // The rest, named: a channel left off without a word reads as quiet.
        let n = r.channels.len();
        if b.shown < n && area.height > b.top {
            let words = format!(" ▾ ch {}-{n} need a taller window", b.shown + 1);
            put(
                buf,
                area,
                area.x,
                area.y + b.top + b.shown as u16,
                &words,
                dim,
            );
        }
        if r.outside_window {
            outside(buf, area, &b, r, state, theme);
        }
    }
}

/// The time axis along the last row: the span's start on the left, a tick
/// each five minutes (each minute on the shortest span), `now` on the right.
fn axis(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    b: &Board,
    span: f64,
    ay: u16,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let dim = Style::default().fg(theme.stale);
    let per = span / b.tl_w as f64;
    for k in 0..b.tl_w {
        put(buf, area, b.tl_x + k, ay, "─", dim);
    }
    let minutes = (span / 60.0) as u32;
    let every = if minutes > 5 { 5 } else { 1 };
    for m in (0..=minutes).step_by(every as usize) {
        let back = (f64::from(m) * 60.0 / per) as u16;
        let Some(col) = (b.tl_x + b.tl_w - 1).checked_sub(back) else {
            break;
        };
        if col < b.tl_x {
            break;
        }
        put(buf, area, col, ay, "┴", label);
        let words = if m == 0 {
            "now".to_string()
        } else {
            format!("-{m} min")
        };
        let len = words.chars().count() as u16;
        let lx = if m == 0 {
            col + 1 - len
        } else {
            col.saturating_sub(len / 2)
        };
        if lx >= b.tl_x {
            put(buf, area, lx, ay, &words, label);
        }
    }
    put(buf, area, b.tl_x, ay, &format!("-{minutes} min"), label);
}

/// The code column: the last code heard on the channel, or `skipped`.
fn code(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    x: u16,
    y: u16,
    c: &ChannelReading,
    live: bool,
    theme: &crate::Theme,
) {
    if c.skipped {
        put(buf, area, x, y, "skipped", Style::default().fg(theme.stale));
        return;
    }
    let style = Style::default().fg(if live { theme.value } else { theme.label });
    if let Some(code) = c.code.value() {
        let words = match code.number {
            Some(n) => format!("code {n}"),
            None => format!("{:.1}", code.hz),
        };
        put(buf, area, x, y, &words, style);
    }
}

/// Over the board, when the radio has left the band: why every row is dim.
fn outside(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    b: &Board,
    r: &Watch,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let title = r.band.value().map_or("the band", String::as_str);
    let words = format!(
        " {title} is outside the radio's window ({:.3} MHz) ",
        state.radio.frequency as f64 / 1e6
    );
    let y = area.y + b.top + (r.channels.len() as u16 / 2).min(area.height / 2);
    let x = b.tl_x + b.tl_w.saturating_sub(words.chars().count() as u16) / 2;
    put(
        buf,
        area,
        x,
        y,
        &words,
        Style::default().fg(theme.status_warn),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw, draw_buffer};
    use crate::ui::panels::radio::watch::sample::{traffic, watching, watching_with};

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    /// The inner row of channel `n` (from 1), at a height with no heading.
    fn row(lines: &[String], n: usize) -> &str {
        &lines[n]
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = crate::ui::panels::radio::watch::sample::watching();
        for w in [1u16, 10, 40, 60, 100, 191] {
            for h in 1..10 {
                crate::ui::fixture::draw(WatchActivityPanel, w, h, &m);
            }
        }
    }

    #[test]
    fn every_channel_has_its_row() {
        for w in [100u16, 120, 152, 191] {
            let lines = draw(WatchActivityPanel, w, 19, &watching());
            for n in 1..=16 {
                let r = row(&lines, n);
                let number: String = r.chars().skip(2).take(2).collect();
                assert!(
                    number.trim() == n.to_string(),
                    "{w}: row {n}: {r}\n{}",
                    text(&lines)
                );
            }
        }
    }

    #[test]
    fn a_row_short_the_axis_goes_before_a_channel() {
        let m = watching();
        let lines = draw(WatchActivityPanel, 152, 18, &m);
        let r = row(&lines, 16);
        assert!(r.contains("16 skipped"), "{}", text(&lines));
        assert!(!text(&lines).contains("-15 min"), "{}", text(&lines));
        let mut view = crate::ui::View::of(&m);
        view.ui.to_mut().screen_cols = 152;
        let area = Rect::new(1, 1, 150, 16);
        let hit = WatchActivityPanel.hit(area, Bond::None, 0, 16, &view, false);
        assert!(matches!(hit, Some(Target::WatchChannel(15))), "{hit:?}");
    }

    #[test]
    fn the_bars_keep_to_the_dot_grid() {
        let lines = draw(WatchActivityPanel, 191, 19, &watching());
        // The timeline begins 13 columns into the inner area, past the frame.
        let tl_x = 1 + 13;
        for n in 1..=16 {
            let cells: Vec<char> = row(&lines, n).chars().skip(tl_x).take(154).collect();
            let mut k = 0;
            while k < cells.len() {
                if matches!(cells[k], '█' | '▒') {
                    let start = k;
                    while k < cells.len() && matches!(cells[k], '█' | '▒') {
                        k += 1;
                    }
                    assert!(
                        start % 2 == 0 && (k - start) % 2 == 0,
                        "ch {n}: bar at {start}..{k}\n{}",
                        row(&lines, n)
                    );
                } else {
                    k += 1;
                }
            }
        }
    }

    #[test]
    fn the_legend_stops_short_of_the_last_column() {
        let lines = draw(WatchActivityPanel, 78, 20, &watching());
        assert!(lines[1].contains("█ heard"), "{}", lines[1]);
        assert!(lines[1].contains(" last "), "{}", lines[1]);
        let wide = draw(WatchActivityPanel, 191, 20, &watching());
        assert!(
            wide[1].contains("every channel, every transmission"),
            "{}",
            wide[1]
        );
    }

    #[test]
    fn with_no_room_for_the_band_it_takes_the_whole_column() {
        assert_eq!(WatchActivityPanel.column_height(20), Some(20));
        assert_eq!(WatchActivityPanel.column_height(40), Some(HEIGHT));
    }

    #[test]
    fn channels_that_do_not_fit_are_named_not_dropped() {
        let m = watching();
        let lines = draw(WatchActivityPanel, 80, 11, &m);
        for n in 1..=8 {
            let number: String = row(&lines, n).chars().skip(2).take(2).collect();
            assert_eq!(number.trim(), n.to_string(), "{}", text(&lines));
        }
        assert!(row(&lines, 9).contains("ch 9-16"), "{}", text(&lines));
        let view = crate::ui::View::of(&m);
        let area = Rect::new(1, 1, 78, 9);
        assert_eq!(
            WatchActivityPanel.hit(area, Bond::None, 0, 9, &view, false),
            None
        );
        assert!(matches!(
            WatchActivityPanel.hit(area, Bond::None, 0, 8, &view, false),
            Some(Target::WatchChannel(7))
        ));
    }

    #[test]
    fn a_heard_over_is_solid_and_a_missed_one_is_shaded() {
        let lines = draw(WatchActivityPanel, 191, 19, &watching());
        assert!(row(&lines, 3).contains('█'), "{}", text(&lines));
        assert!(!row(&lines, 3).contains('▒'), "{}", text(&lines));
        assert!(row(&lines, 12).contains('▒'), "{}", text(&lines));
        assert!(!row(&lines, 12).contains('█'), "{}", text(&lines));
    }

    #[test]
    fn the_live_row_carries_the_mark() {
        let lines = draw(WatchActivityPanel, 191, 19, &watching());
        assert!(row(&lines, 3).contains('◂'), "{}", text(&lines));
        assert_eq!(lines.iter().filter(|l| l.contains('◂')).count(), 1);
    }

    #[test]
    fn a_skipped_channel_is_dim_and_says_so() {
        let m = watching();
        let lines = draw(WatchActivityPanel, 191, 19, &m);
        assert!(row(&lines, 16).contains("skipped"), "{}", text(&lines));
        let buf = draw_buffer(WatchActivityPanel, 191, 19, &m);
        let theme = crate::Theme::sdr();
        assert_eq!(buf[(3, 16)].fg, theme.stale);
    }

    #[test]
    fn outside_the_window_every_row_says_so() {
        let mut m = watching();
        m.radio.frequency = 433_920_000;
        if let Some((_, l)) = m.watch.levels.as_mut() {
            l.channels = vec![None; 16];
        }
        let lines = draw(WatchActivityPanel, 191, 19, &m);
        assert!(
            text(&lines).contains("outside the radio's window (433.920 MHz)"),
            "{}",
            text(&lines)
        );
        let buf = draw_buffer(WatchActivityPanel, 191, 19, &m);
        let theme = crate::Theme::sdr();
        for n in 1..=16u16 {
            assert_eq!(buf[(3, n)].fg, theme.stale, "row {n}");
        }
    }

    #[test]
    fn the_axis_reads_minus_fifteen_to_now() {
        let lines = draw(WatchActivityPanel, 191, 19, &watching());
        let axis = &lines[17];
        assert!(axis.contains("-15 min"), "{axis}");
        assert!(axis.contains("-10 min"), "{axis}");
        assert!(axis.contains("-5 min"), "{axis}");
        assert!(axis.contains("now"), "{axis}");
        assert!(
            lines[0].contains("ACTIVITY╶ · the last 15 min"),
            "{}",
            lines[0]
        );
    }

    #[test]
    fn narrow_the_code_column_goes() {
        let wide = draw(WatchActivityPanel, 191, 19, &watching());
        assert!(row(&wide, 3).contains("code 8"), "{}", text(&wide));
        let narrow = draw(WatchActivityPanel, 90, 19, &watching());
        assert!(!text(&narrow).contains("code 8"), "{}", text(&narrow));
    }

    #[test]
    fn the_cells_take_the_waterfall_palette() {
        let m = watching();
        let lines = draw(WatchActivityPanel, 191, 19, &m);
        let x = row(&lines, 3).chars().position(|c| c == '█').unwrap() as u16;
        let buf = draw_buffer(WatchActivityPanel, 191, 19, &m);
        let theme = crate::Theme::sdr();
        assert_ne!(buf[(x, 3)].fg, theme.value);
        assert_ne!(buf[(x, 3)].fg, theme.stale);
    }

    #[test]
    fn the_span_follows_the_screen() {
        let m = watching_with(&traffic(), 2);
        let mut view = crate::ui::View::of(&m);
        view.ui.to_mut().watch_span_s = 300;
        let lines = crate::ui::fixture::draw_view(WatchActivityPanel, 191, 19, &view);
        assert!(lines[0].contains("the last 5 min"), "{}", lines[0]);
        assert!(lines[17].contains("-5 min"), "{}", lines[17]);
    }
}

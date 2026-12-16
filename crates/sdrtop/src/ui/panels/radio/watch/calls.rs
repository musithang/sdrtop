// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! CALLS: the conversations heard on the watched band.
//!
//! A row per conversation (overs on one channel under half a minute
//! apart), the latest to begin first: when it began, the channel, the code
//! where the listener measured one, how many overs and how long, its peak
//! as one bar, and whether it is on now, was missed, or is skipped. The foot
//! names the busiest channel and the silent ones.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{clock_of, mmss, ranges, readings};
use crate::engine::view::watch::CallReading;
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::put;

pub struct WatchCallsPanel;

/// The calls as the rows list them: by when they began, the latest first,
/// as the heading says.
fn ordered(calls: &[CallReading]) -> Vec<&CallReading> {
    let mut v: Vec<&CallReading> = calls.iter().collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.began_unix_ms));
    v
}

/// The side column's width.
pub const WIDTH: u16 = 52;
/// The body width under which the column is given up.
const NARROW_BODY: u16 = 120;
/// The level a peak's bar and colour run to, dB.
const PEAK_TOP_DB: f64 = 40.0;
/// An eighth to eight eighths of a cell, filled from the bottom.
const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The rows the conversations take in an inner area: under the heading,
/// over a blank and the two lines of the foot.
fn rows(area: Rect) -> usize {
    area.height.saturating_sub(4) as usize
}

impl Panel for WatchCallsPanel {
    fn name(&self) -> &'static str {
        "watch_calls"
    }

    fn min_size(&self) -> (u16, u16) {
        (44, 8)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('c')
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body < NARROW_BODY { 0 } else { WIDTH })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let g = readings(state);
        let r = &g.readings;
        let chrome = PanelChrome::deck("_CALLS").stale_when(Staleness::Never);
        match r.since_unix_ms {
            Some(since) => chrome.suffix(format!(
                " · {} since {}",
                r.calls.len(),
                &clock_of(since)[..5]
            )),
            None => chrome,
        }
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
        let g = readings(state);
        let i = row.checked_sub(area.y + 1)? as usize;
        if i >= rows(area) {
            return None;
        }
        ordered(&g.readings.calls)
            .get(i)
            .map(|c| Target::WatchChannel(c.channel as usize - 1))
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
        let warn = Style::default().fg(theme.status_warn);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let x = area.x + 1;
        if r.band.value().is_none() {
            put(buf, area, x, area.y, "No band is watched.", value);
            return;
        }
        if r.calls.is_empty() {
            let since = r
                .since_unix_ms
                .map_or_else(|| "the watch began".to_string(), clock_of);
            put(
                buf,
                area,
                x,
                area.y,
                &format!("nothing heard since {since}"),
                label,
            );
            return;
        }
        put(
            buf,
            area,
            x,
            area.y,
            "began     ch  code      overs   long",
            label,
        );
        let depth = ColorDepth::detect();
        for (i, c) in ordered(&r.calls).into_iter().take(rows(area)).enumerate() {
            let y = area.y + 1 + i as u16;
            let style = if c.live && c.heard {
                lead
            } else if c.heard {
                value
            } else {
                label
            };
            put(buf, area, x, y, &clock_of(c.began_unix_ms), style);
            put(buf, area, x + 10, y, &format!("{:>2}", c.channel), style);
            match c.code.value() {
                Some(code) => {
                    let words = match code.number {
                        Some(n) => format!("code {n}"),
                        None => format!("{:.1} Hz", code.hz),
                    };
                    put(buf, area, x + 14, y, &words, style);
                }
                None => {
                    put(buf, area, x + 14, y, "—", dim);
                }
            }
            put(buf, area, x + 25, y, &format!("{:>5}", c.overs), style);
            put(
                buf,
                area,
                x + 32,
                y,
                &format!("{:>5}", mmss(c.length_s)),
                style,
            );
            let eighths = ((c.peak_db / PEAK_TOP_DB).clamp(0.0, 1.0) * 8.0).round() as usize;
            let bar = BLOCKS[eighths.clamp(1, 8) - 1].to_string();
            let colour =
                magnitude_to_color_themed(c.peak_db as f32, 0.0, PEAK_TOP_DB as f32, depth, theme);
            put(buf, area, x + 39, y, &bar, Style::default().fg(colour));
            let (words, st) = status(c);
            let st = match st {
                Status::Now => lead,
                Status::Skipped => dim,
                Status::Missed => warn,
                Status::Heard => value,
            };
            put(buf, area, x + 41, y, words, st);
        }
        // The band's session in two lines at the foot.
        let foot = area.bottom().saturating_sub(2);
        let mut busy = vec![0u32; r.channels.len()];
        for c in &r.calls {
            if let Some(n) = busy.get_mut(c.channel as usize - 1) {
                *n += 1;
            }
        }
        if let Some((i, n)) = busy
            .iter()
            .enumerate()
            .max_by_key(|(i, n)| (**n, std::cmp::Reverse(*i)))
        {
            put(
                buf,
                area,
                x,
                foot,
                &format!(
                    "busiest  ch {}, {n} call{}",
                    i + 1,
                    if *n == 1 { "" } else { "s" }
                ),
                value,
            );
        }
        let silent: Vec<u8> = busy
            .iter()
            .enumerate()
            .filter(|(_, n)| **n == 0)
            .map(|(i, _)| i as u8 + 1)
            .collect();
        let words = if silent.is_empty() {
            "silent   none".to_string()
        } else {
            format!("silent   ch {}", ranges(&silent))
        };
        let room = area.width.saturating_sub(2) as usize;
        put(
            buf,
            area,
            x,
            foot + 1,
            &crate::ui::panels::radio::listen::hero::fit(&words, room),
            label,
        );
    }
}

/// What a conversation's last column says.
enum Status {
    Now,
    Skipped,
    Missed,
    Heard,
}

fn status(c: &CallReading) -> (&'static str, Status) {
    if c.live && c.heard {
        ("◂ now", Status::Now)
    } else if c.skipped {
        ("skipped", Status::Skipped)
    } else if !c.heard {
        ("missed", Status::Missed)
    } else {
        ("", Status::Heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw, draw_buffer};
    use crate::ui::panels::radio::watch::sample::{watching, watching_with};

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = crate::ui::panels::radio::watch::sample::watching();
        for w in [1u16, 10, 40, 60, 100, 191] {
            for h in 1..10 {
                crate::ui::fixture::draw(WatchCallsPanel, w, h, &m);
            }
        }
    }

    #[test]
    fn a_row_is_a_conversation_newest_first() {
        let m = watching();
        let lines = draw(WatchCallsPanel, 52, 19, &m);
        assert!(
            lines[1].contains("began") && lines[1].contains("overs"),
            "{}",
            text(&lines)
        );
        // In the order the heading reads: the latest to begin on top.
        let began: Vec<String> = lines[2..13]
            .iter()
            .map(|l| l.chars().skip(2).take(8).collect())
            .collect();
        let mut sorted = began.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(began, sorted, "{}", text(&lines));
        assert!(
            lines[2].contains("12") && lines[2].contains("—"),
            "{}",
            text(&lines)
        );
        assert!(
            lines[3].contains(" 3 ") && lines[3].contains("code 8") && lines[3].contains("◂ now"),
            "{}",
            text(&lines)
        );
        // A click takes the row it is on.
        let view = crate::ui::View::of(&m);
        let inner = Rect::new(1, 1, 50, 17);
        assert_eq!(
            WatchCallsPanel.hit(inner, Bond::None, 5, 2, &view, false),
            Some(Target::WatchChannel(11))
        );
        assert!(lines[0].contains("CALLS╶ · 10 since"), "{}", lines[0]);
    }

    #[test]
    fn missed_and_skipped_say_so() {
        let m = watching();
        let lines = draw(WatchCallsPanel, 52, 19, &m);
        let y = lines
            .iter()
            .position(|l| l.contains("missed"))
            .expect("a missed call");
        assert!(lines[y].contains("12"), "{}", text(&lines));
        let x = lines[y].chars().collect::<Vec<_>>();
        let at = x.iter().collect::<String>().find("missed").unwrap();
        let col = lines[y][..at].chars().count() as u16;
        let buf = draw_buffer(WatchCallsPanel, 52, 19, &m);
        assert_eq!(buf[(col, y as u16)].fg, crate::Theme::sdr().status_warn);
        assert!(text(&lines).contains("skipped"), "{}", text(&lines));
    }

    #[test]
    fn the_foot_names_the_busiest_and_the_silent() {
        let lines = draw(WatchCallsPanel, 52, 19, &watching());
        assert!(
            lines[16].contains("busiest  ch 3, 3 calls"),
            "{}",
            text(&lines)
        );
        assert!(
            lines[17].contains("silent   ch 2, 4-6, 8, 10, 11, 13-15"),
            "{}",
            text(&lines)
        );
    }

    #[test]
    fn nothing_heard_says_since_when() {
        let lines = draw(WatchCallsPanel, 52, 19, &watching_with(&[], 0));
        assert!(
            text(&lines).contains("nothing heard since "),
            "{}",
            text(&lines)
        );
    }

    #[test]
    fn it_gives_its_column_up_on_a_narrow_body() {
        assert_eq!(WatchCallsPanel.column_width(110), Some(0));
        assert_eq!(WatchCallsPanel.column_width(187), Some(WIDTH));
    }
}

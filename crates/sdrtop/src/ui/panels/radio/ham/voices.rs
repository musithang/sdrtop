// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! VOICES: every signal in the voice segment, by frequency. A voice has its
//! level as a bar and in dB over the band's floor, how long it has been on
//! the air, when it was last heard, `new` when it began in the last minute,
//! and the band plan's mark it sits on. A carrier or a steady signal is
//! listed dim, as not a voice. The row listened to stands on the glass.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{ago, khz, readings, BEACONS_FROM, VOICES_FROM};
use crate::engine::view::ham::SignalRow;
use crate::ui::panel::{Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;

pub struct HamVoicesPanel;

/// The bar's cells, and the dB over the floor that fills them.
const BAR: usize = 7;
const BAR_TOP_DB: f64 = 30.0;
/// The inner width from which a row has room for the band plan's mark.
const MARK_FROM: u16 = 54;
/// A bar in eighths.
const EIGHTHS: [&str; 8] = ["▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
/// What the foot says a voice is.
const VOICE_IS: &str = "voice-shaped: bursts 0.3-2.8 kHz off a quiet carrier";
/// Last heard as `now` this recently, seconds.
const NOW_S: f64 = 1.0;

/// `frac` of `BAR` cells, in eighths.
fn bar(frac: f64) -> String {
    let eighths = (frac.clamp(0.0, 1.0) * BAR as f64 * 8.0).round() as usize;
    let mut out = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        out.push_str(EIGHTHS[eighths % 8 - 1]);
    }
    out
}

/// What a signal that is not a voice is said to be.
fn not_voice(kind: &str) -> &'static str {
    match kind {
        "carrier" => "carrier",
        _ => "steady, data",
    }
}

/// The rows the list shows in `rows` lines: all of them, or a window that
/// keeps the listened one in sight.
fn window(signals: &[SignalRow], rows: usize) -> std::ops::Range<usize> {
    if signals.len() <= rows {
        return 0..signals.len();
    }
    let at = signals.iter().position(|s| s.listened).unwrap_or(0);
    let start = at.saturating_sub(rows / 2).min(signals.len() - rows);
    start..start + rows
}

/// The lines between the heading and the foot in `area`.
fn list_rows(area: Rect) -> u16 {
    area.height.saturating_sub(2)
}

impl Panel for HamVoicesPanel {
    fn name(&self) -> &'static str {
        "ham_voices"
    }

    fn min_size(&self) -> (u16, u16) {
        (46, 6)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('v')
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= VOICES_FROM
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= BEACONS_FROM.0 { 58 } else { 48 })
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
        if column < area.x || column >= area.right() || row <= area.y {
            return None;
        }
        let g = readings(state);
        let v = &g.readings.voices;
        let shown = window(v, list_rows(area) as usize);
        let i = shown.start + usize::from(row - area.y - 1);
        if i >= shown.end {
            return None;
        }
        Some(Target::Frequency(v[i].carrier_hz))
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_VOICES").stale_when(Staleness::NotStreaming);
        let g = readings(state);
        if g.readings.band.value().is_none() {
            return chrome;
        }
        let voices = g.readings.voices.iter().filter(|s| s.kind == "voice");
        let heard = voices.clone().count();
        let new = voices.filter(|s| s.new).count();
        chrome.suffix(format!(" · {heard} heard · {new} new"))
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
        if area.height < 3 {
            return;
        }
        if let Some(why) = r.band.absent() {
            put(
                buf,
                area,
                area.x + 1,
                area.y + 1,
                &fit(why, area.width as usize - 2),
                value,
            );
            return;
        }
        let x = area.x + 1;
        let marks = area.width >= MARK_FROM;
        put(
            buf,
            area,
            x,
            area.y,
            "kHz        level         on air  last",
            label,
        );
        let foot = area.bottom() - 1;
        put(
            buf,
            area,
            x,
            foot,
            &fit(VOICE_IS, area.width.saturating_sub(2) as usize),
            label,
        );
        if r.voices.is_empty() {
            let why = g
                .testimony
                .absent
                .clone()
                .unwrap_or_else(|| "nothing heard in the segment yet".to_string());
            put(
                buf,
                area,
                x,
                area.y + 1,
                &fit(&why, area.width as usize - 2),
                dim,
            );
            return;
        }
        let shown = window(&r.voices, list_rows(area) as usize);
        for (k, s) in r.voices[shown].iter().enumerate() {
            let y = area.y + 1 + k as u16;
            if s.listened {
                for cx in area.x..area.right() {
                    buf[(cx, y)].set_bg(theme.passband());
                }
            }
            let freq = if s.listened { lead } else { value };
            put(buf, area, x, y, &khz(s.carrier_hz), freq);
            if s.kind != "voice" {
                put(buf, area, x + 11, y, not_voice(&s.kind), dim);
                put(buf, area, x + 25, y, "not a voice", dim);
            } else {
                put(buf, area, x + 11, y, &bar(s.snr_db / BAR_TOP_DB), accent);
                put(buf, area, x + 20, y, &format!("{:+.0}", s.snr_db), value);
                put(buf, area, x + 25, y, &ago(s.on_air_s), value);
                let last = if s.last_ago_s < NOW_S {
                    "now".to_string()
                } else {
                    ago(s.last_ago_s)
                };
                put(buf, area, x + 33, y, &last, value);
                if marks {
                    if let Some(m) = &s.mark {
                        put(buf, area, x + 39, y, m, label);
                    }
                }
                if s.new {
                    let nx = area.right().saturating_sub(if marks { 8 } else { 6 });
                    put(buf, area, nx, y, "new", accent);
                }
            }
            if s.listened {
                put(buf, area, area.right() - 2, y, "◂", lead);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw_buffer_view, draw_view};
    use crate::ui::panels::radio::ham::sample::{twenty, ui};
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        draw_view(HamVoicesPanel, w, h, &View::new(m, &ui(191, 41)))
    }

    fn row<'a>(l: &'a [String], has: &str) -> &'a str {
        l.iter()
            .find(|r| r.contains(has))
            .unwrap_or_else(|| panic!("no row with {has}:\n{}", l.join("\n")))
    }

    #[test]
    fn by_frequency_with_level_and_age() {
        let l = lines(&twenty(), 58, 18);
        assert!(l[0].contains("VOICES╶ · 10 heard · 2 new"), "{}", l[0]);
        assert!(
            l[1].contains("kHz        level         on air  last"),
            "{}",
            l[1]
        );
        let r = row(&l, "14 155.0");
        assert!(r.contains("█████▏   +22  31 min  4 s"), "{r}");
        let r = row(&l, "14 195.0");
        assert!(r.contains("███████  +30  44 min  now   DXped"), "{r}");
        let r = row(&l, "14 285.0");
        assert!(r.contains("38 s  QRP"), "{r}");
        // By frequency, lowest first.
        let at = |k: &str| l.iter().position(|r| r.contains(k)).unwrap();
        assert!(at("14 100.0") < at("14 140.0") && at("14 285.0") < at("14 313.0"));
        assert!(row(&l, "voice-shaped").contains("bursts 0.3-2.8 kHz off a quiet carrier"));
    }

    #[test]
    fn new_and_not_a_voice() {
        let m = twenty();
        let l = lines(&m, 58, 18);
        assert!(row(&l, "14 178.0").contains("new"));
        assert!(row(&l, "14 270.0").contains("new"));
        assert!(!row(&l, "14 140.0").contains("new"));
        let c = row(&l, "14 100.0");
        assert!(c.contains("carrier") && c.contains("not a voice"), "{c}");
        let s = row(&l, "14 230.0");
        assert!(
            s.contains("steady, data") && s.contains("not a voice"),
            "{s}"
        );
        let y = l.iter().position(|r| r.contains("14 230.0")).unwrap() as u16;
        let buf = draw_buffer_view(HamVoicesPanel, 58, 18, &View::new(&m, &ui(191, 41)));
        assert_eq!(buf[(14, y)].fg, crate::Theme::sdr().stale);
    }

    #[test]
    fn the_listened_row_on_the_glass() {
        let m = twenty();
        let l = lines(&m, 58, 18);
        let r = row(&l, "14 240.0");
        assert!(r.trim_end_matches('│').trim_end().ends_with('◂'), "{r}");
        let y = l.iter().position(|r| r.contains("14 240.0")).unwrap() as u16;
        let buf = draw_buffer_view(HamVoicesPanel, 58, 18, &View::new(&m, &ui(191, 41)));
        let theme = crate::Theme::sdr();
        assert_eq!(buf[(5, y)].bg, theme.passband());
        assert_ne!(buf[(5, y - 1)].bg, theme.passband());
        // A click on the row listens there.
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        assert_eq!(
            HamVoicesPanel.hit(
                Rect::new(1, 1, 56, 16),
                crate::ui::panel::Bond::None,
                5,
                y,
                &v,
                false
            ),
            Some(Target::Frequency(14_240_000.0))
        );
    }

    #[test]
    fn a_short_list_keeps_the_listened_row_in_sight() {
        let l = lines(&twenty(), 48, 7);
        assert!(l.iter().any(|r| r.contains("14 240.0")), "{}", l.join("\n"));
        assert!(!l.join("\n").contains("DXped"), "no room for marks");
    }
}

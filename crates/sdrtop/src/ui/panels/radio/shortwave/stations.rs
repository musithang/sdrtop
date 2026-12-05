// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! STATIONS: the band's frequencies that are heard or on the schedule, by
//! frequency. A heard carrier has its level as a bar and its margin; what
//! the schedule has there follows, the broadcast aimed at the listener
//! first (marked `◆`), then the nearest. Heard and not scheduled says so in
//! the warning colour; scheduled and not heard is dim. The row listened to
//! stands on the glass.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{broadcast_line, km, readings, BAND_FROM};
use crate::engine::view::shortwave::{Shortwave, StationRow};
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;

pub struct SwStationsPanel;

/// The level bar's cells, and its top, dB over the floor.
const BAR: usize = 5;
const BAR_TOP_DB: f64 = 40.0;
const EIGHTHS: [&str; 8] = ["▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
/// Where the schedule's text starts, from the row's left.
const TEXT_AT: u16 = 17;
/// The distance column, at the right.
const DISTANCE_W: u16 = 9;

/// A level as a bar of eighths.
fn bar(db: f64) -> String {
    let eighths = ((db / BAR_TOP_DB).clamp(0.0, 1.0) * (BAR * 8) as f64).round() as usize;
    let mut out = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        out.push_str(EIGHTHS[eighths % 8 - 1]);
    }
    out
}

/// The rows a window of `room` shows, keeping the listened one in it.
fn window(rows: &[StationRow], room: usize) -> std::ops::Range<usize> {
    if rows.len() <= room {
        return 0..rows.len();
    }
    let listened = rows.iter().position(|r| r.listened).unwrap_or(0);
    let start = listened.saturating_sub(room / 2).min(rows.len() - room);
    start..start + room
}

/// The rows STATIONS shows in `area`, and whether its foot is drawn.
fn shown(area: Rect, r: &Shortwave) -> (std::ops::Range<usize>, bool) {
    let placed = r.place.value().is_some();
    let foot = placed && r.stations.iter().any(|s| s.aimed) && area.height >= 4;
    let room = area.height.saturating_sub(1 + u16::from(foot)) as usize;
    (window(&r.stations, room), foot)
}

impl Panel for SwStationsPanel {
    fn name(&self) -> &'static str {
        "sw_stations"
    }

    fn min_size(&self) -> (u16, u16) {
        (50, 4)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('t')
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body < BAND_FROM {
            body
        } else {
            (body * 41 / 100).clamp(64, 78)
        })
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
        let g = readings(state);
        let r = &g.readings;
        r.band.value()?;
        if column < area.x || column >= area.right() || row <= area.y {
            return None;
        }
        let (rows, _) = shown(area, r);
        let i = rows.start + (row - area.y - 1) as usize;
        (i < rows.end).then(|| Target::Station(r.stations[i].khz))
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("S_TATIONS").stale_when(Staleness::NotStreaming);
        let g = readings(state);
        let r = &g.readings;
        if r.band.value().is_none() {
            return chrome;
        }
        let heard = r
            .stations
            .iter()
            .filter(|s| s.heard.value().is_some())
            .count();
        let scheduled: usize = r.stations.iter().map(|s| s.scheduled.len()).sum();
        chrome.suffix(format!(" · {heard} heard · {scheduled} on the schedule"))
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
        let ok = Style::default().fg(theme.status_ok);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        if let Some(why) = r.band.absent() {
            put(buf, area, area.x + 1, area.y, why, label);
            return;
        }
        if area.height < 2 || area.width < 30 {
            return;
        }
        let placed = r.place.value().is_some();
        let right = area.right();
        let (x, y) = (area.x, area.y);
        put(
            buf,
            area,
            x + 1,
            y,
            "kHz   heard      on the schedule now",
            label,
        );
        if placed {
            put(
                buf,
                area,
                right.saturating_sub(DISTANCE_W + 1),
                y,
                " from you",
                label,
            );
        }
        let (rows, foot) = shown(area, r);
        let text_end = if placed {
            right.saturating_sub(DISTANCE_W + 2)
        } else {
            right.saturating_sub(2)
        };
        for (k, row) in r.stations[rows].iter().enumerate() {
            let ry = y + 1 + k as u16;
            if row.listened {
                for cx in x..right {
                    buf[(cx, ry)].set_bg(theme.passband());
                }
                put(buf, area, right - 1, ry, "◂", lead);
            }
            put(
                buf,
                area,
                x,
                ry,
                &format!("{:>5}", row.khz),
                if row.listened { lead } else { value },
            );
            if let Some(db) = row.heard.value() {
                put(buf, area, x + 6, ry, &bar(*db), ok);
                put(buf, area, x + 12, ry, &format!("{db:+.0}"), value);
            }
            if row.aimed && placed {
                put(buf, area, x + 15, ry, "◆", lead);
            }
            let tx = x + TEXT_AT;
            let room = text_end.saturating_sub(tx) as usize;
            match row.scheduled.first() {
                None => {
                    put(buf, area, tx, ry, &fit("not on the schedule", room), warn);
                }
                Some(s) => {
                    let more = row.scheduled.len() - 1;
                    let more = if more > 0 {
                        format!("  +{more}")
                    } else {
                        String::new()
                    };
                    let words = fit(&broadcast_line(s, false), room.saturating_sub(more.len()));
                    let style = if row.heard.value().is_some() {
                        value
                    } else {
                        dim
                    };
                    let mx = put(buf, area, tx, ry, &words, style);
                    put(buf, area, mx, ry, &more, label);
                    if placed {
                        if let Some(p) = s.site.value().and_then(|site| site.path.value()) {
                            let d = km(p.km);
                            let dx = right.saturating_sub(d.chars().count() as u16 + 2);
                            put(buf, area, dx, ry, &d, label);
                        }
                    }
                }
            }
        }
        if foot {
            put(
                buf,
                area,
                x + 1,
                area.bottom() - 1,
                "◆ aimed at where you are",
                dim,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw_buffer_view, draw_view};
    use crate::ui::panels::radio::shortwave::sample::{nowhere, tuned, ui};
    use crate::ui::View;

    const W: u16 = 78;
    const H: u16 = 34;

    fn lines(m: &crate::state::SdrMetrics) -> Vec<String> {
        draw_view(SwStationsPanel, W, H, &View::new(m, &ui(191, 41)))
    }

    fn at(l: &[String], khz: &str) -> usize {
        l.iter()
            .position(|r| r.get(..8).is_some_and(|s| s.contains(khz)))
            .unwrap_or_else(|| panic!("no row {khz}:\n{}", l.join("\n")))
    }

    #[test]
    fn a_row_per_frequency() {
        let l = lines(&tuned());
        assert!(l[0].contains("STATIONS╶ · 11 heard · "), "{}", l[0]);
        assert!(l[0].contains(" on the schedule"), "{}", l[0]);
        assert!(
            l[1].contains("kHz   heard      on the schedule now"),
            "{}",
            l[1]
        );
        assert!(l[1].contains("from you"), "{}", l[1]);
        let (a, b, c) = (at(&l, "7205"), at(&l, "7210"), at(&l, "7215"));
        assert!(a < b && b < c);
        assert!(
            l[a].contains("+28") && l[a].contains("Radio Romania Int."),
            "{}",
            l[a]
        );
        assert!(l[a].contains("+1"), "another broadcast on it: {}", l[a]);
        assert!(l[a].contains("km"), "{}", l[a]);
    }

    #[test]
    fn heard_bright_scheduled_dim_unscheduled_warn() {
        let m = tuned();
        let l = lines(&m);
        let buf = draw_buffer_view(SwStationsPanel, W, H, &View::new(&m, &ui(191, 41)));
        let theme = crate::Theme::sdr();
        let ink = |row: usize, word: &str| {
            let x = l[row]
                .find(word)
                .map(|i| l[row][..i].chars().count())
                .unwrap();
            buf[(x as u16, row as u16)].fg
        };
        let warn = at(&l, "7300");
        assert!(l[warn].contains("not on the schedule"), "{}", l[warn]);
        assert_eq!(ink(warn, "not on"), theme.status_warn);
        let dim = at(&l, "7210");
        assert_eq!(ink(dim, "Voice of Korea"), theme.stale);
        let bright = at(&l, "7245");
        assert_eq!(ink(bright, "China Radio"), theme.value);
    }

    #[test]
    fn aimed_has_the_diamond() {
        let l = lines(&tuned());
        assert!(l[at(&l, "7215")].contains('◆'), "{}", l[at(&l, "7215")]);
        assert!(!l[at(&l, "7205")].contains('◆'), "{}", l[at(&l, "7205")]);
        assert!(l.join("\n").contains("◆ aimed at where you are"));
        let l = lines(&nowhere());
        assert!(!l.join("\n").contains('◆'));
        assert!(!l[1].contains("from you"), "{}", l[1]);
    }

    #[test]
    fn the_listened_row_on_the_glass() {
        let m = tuned();
        let l = lines(&m);
        let row = at(&l, "7205");
        assert!(l[row].ends_with("◂│"), "{}", l[row]);
        let buf = draw_buffer_view(SwStationsPanel, W, H, &View::new(&m, &ui(191, 41)));
        assert_eq!(buf[(3, row as u16)].bg, crate::Theme::sdr().passband());
    }
}

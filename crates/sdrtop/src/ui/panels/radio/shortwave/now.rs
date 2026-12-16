// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOW: the station listened to. The frequency is the big number; beside
//! it, on rows of their own, what was heard (the carrier over the band's
//! floor, and its last minute) and what the schedule says (the broadcast,
//! where it is sent from, how far, and whether the path is dark), never
//! one passed off as the other. At the right, AM or SYNC, the width, the
//! volume, the squelch and where the sound goes.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{broadcast_line, compass_word, hhmm, km, readings};
use crate::engine::view::shortwave::{NowCard, Scheduled};
use crate::engine::view::Reading;
use crate::ui::panel::{Panel, PanelChrome, Staleness, Tag, Target};
use crate::ui::panels::radio::listen::hero::{fit, sink_line, slider};
use crate::ui::panels::radio::listen::put;
use crate::ui::widgets::bigdigits;

pub struct SwNowPanel;

/// The inner width from which the controls stand at the right.
const CONTROLS_FROM: u16 = 118;
/// The controls' block, columns.
const CONTROLS_W: u16 = 52;
/// The labels' column, columns.
const LABEL_W: u16 = 10;
/// The fading line's cells, and its top, dB over the floor.
const SPARK: usize = 30;
const SPARK_TOP_DB: f64 = 40.0;
const SPARKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
use super::WIDTHS_HZ as WIDTHS;

/// Where the controls' chips stand in `area`, when it is wide enough for
/// them: AM and SYNC on the first row, the widths on the third.
struct Controls {
    left: u16,
    am: Rect,
    sync: Rect,
    widths: [(Rect, f64); 3],
}

impl Controls {
    fn of(area: Rect) -> Option<Self> {
        if area.width < CONTROLS_FROM {
            return None;
        }
        let rb = area.right() - CONTROLS_W;
        let chip = |x: u16, row: u16, w: u16| Rect::new(x, area.y + row, w, 1);
        Some(Controls {
            left: rb,
            am: chip(rb, 0, 2),
            sync: chip(rb + 5, 0, 4),
            // After `width` and three spaces, a chip every four columns.
            widths: [
                (chip(rb + 8, 2, 1), WIDTHS[0]),
                (chip(rb + 12, 2, 1), WIDTHS[1]),
                (chip(rb + 16, 2, 1), WIDTHS[2]),
            ],
        })
    }
}

/// The last minute as a line of `SPARK` cells, each the mean of its share.
fn sparkline(minute: &[f64]) -> String {
    if minute.is_empty() {
        return String::new();
    }
    let n = SPARK.min(minute.len());
    (0..n)
        .map(|k| {
            let (a, b) = (
                k * minute.len() / n,
                ((k + 1) * minute.len() / n).max(k * minute.len() / n + 1),
            );
            let mean = minute[a..b].iter().sum::<f64>() / (b - a) as f64;
            let i = ((mean / SPARK_TOP_DB).clamp(0.0, 1.0) * 7.0).round() as usize;
            SPARKS[i]
        })
        .collect()
}

/// Hours and minutes: `1:50`.
fn hm(s: f64) -> String {
    let m = (s.max(0.0) / 60.0).round() as u64;
    format!("{}:{:02}", m / 60, m % 60)
}

/// The broadcast's site and the path to it, as two lines.
fn site_lines(s: &Scheduled) -> (String, String) {
    match s.site.value() {
        None => (
            s.site.absent().unwrap_or("no site").to_string(),
            String::new(),
        ),
        Some(site) => {
            let path = match site.path.value() {
                Some(p) => {
                    let light = if p.dark {
                        "in darkness"
                    } else if p.midpoint_sun_deg > 0.0 {
                        "in daylight"
                    } else {
                        "in twilight"
                    };
                    format!(
                        "{} {} ({:.0}°) · the path is {light}",
                        km(p.km),
                        compass_word(&p.compass),
                        p.bearing_deg
                    )
                }
                None => "how far: set your position under Options › Station".to_string(),
            };
            (format!("{}, {}", site.name, site.country), path)
        }
    }
}

/// The frequency as the digits draw it: whole kilohertz, or a tenth.
fn khz_text(khz: f64) -> String {
    if (khz - khz.round()).abs() < 0.05 {
        format!("{khz:.0}")
    } else {
        format!("{khz:.1}")
    }
}

/// Which sideband sync AM leans on, when it leans: a neighbour on the
/// other has it heard at a third or less of the mix.
fn side_heard(upper_share: Option<f64>) -> &'static str {
    match upper_share {
        Some(s) if s < 1.0 / 3.0 => ", lower side",
        Some(s) if s > 2.0 / 3.0 => ", upper side",
        _ => "",
    }
}

/// `AM`, or `SYNC` for sync AM.
fn mode_words(n: &NowCard) -> &'static str {
    if n.mode == "SAM" {
        "SYNC"
    } else {
        "AM"
    }
}

impl Panel for SwNowPanel {
    fn name(&self) -> &'static str {
        "sw_now"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 9)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('n')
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
        readings(state).readings.now.value()?;
        let c = Controls::of(area)?;
        let at = ratatui::layout::Position { x: column, y: row };
        if c.am.contains(at) {
            return Some(Target::Sync(false));
        }
        if c.sync.contains(at) {
            return Some(Target::Sync(true));
        }
        c.widths
            .iter()
            .find(|(r, _)| r.contains(at))
            .map(|(_, w)| Target::Width(*w as u32))
    }

    fn preferred_height(&self, _width: u16, _state: &crate::ui::View<'_>) -> u16 {
        9
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_NOW")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.muted, Tag::Muted)
            .tag_if(
                crate::ui::panels::radio::listen::denoising(state),
                Tag::Denoised,
            );
        let g = readings(state);
        match (state.ui.shortwave_band, g.readings.now.value()) {
            (Some(b), Some(n)) => chrome.suffix(format!(" · {} · {}", b.title, mode_words(n))),
            (Some(b), None) => chrome.suffix(format!(" · {}", b.title)),
            _ => chrome,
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
        let ok = Style::default().fg(theme.status_ok);
        let g = readings(state);
        let buf = f.buffer_mut();
        let n = match &g.readings.now {
            Reading::Value(n) => n,
            Reading::Absent(why) => {
                let x = area.x + area.width.saturating_sub(why.chars().count() as u16) / 2;
                put(buf, area, x, area.y + area.height / 2, why, value);
                return;
            }
        };
        let (x, y) = (area.x + 1, area.y);
        // The frequency, the big number.
        let digits = khz_text(n.khz);
        let mut gx = x;
        let big = lead.add_modifier(Modifier::BOLD);
        for ch in digits.chars() {
            for (i, line) in bigdigits::glyph5(ch).iter().enumerate() {
                put(buf, area, gx, y + i as u16, line, big);
            }
            gx += if ch == '.' {
                3
            } else {
                bigdigits::GLYPH5_W as u16 + 1
            };
        }
        put(buf, area, gx + 1, y + 4, "kHz", label);
        let lx = gx + 7;
        let tx = lx + LABEL_W;
        let controls = Controls::of(area);
        let edge = controls
            .as_ref()
            .map_or(area.right(), |c| c.left.saturating_sub(2));
        let line = |buf: &mut ratatui::buffer::Buffer, row: u16, text: &str, style: Style| {
            let room = edge.saturating_sub(tx) as usize;
            put(buf, area, tx, y + row, &fit(text, room), style);
        };
        // What was heard.
        put(buf, area, lx, y, "heard", label);
        match &n.heard {
            Reading::Value(db) => {
                let vx = put(buf, area, tx, y, &format!("{db:+.0} dB"), lead);
                let room = edge.saturating_sub(vx + 1) as usize;
                put(
                    buf,
                    area,
                    vx + 1,
                    y,
                    &fit("over the band's floor", room),
                    label,
                );
            }
            Reading::Absent(why) => line(buf, 0, why, dim),
        }
        let spark = sparkline(&n.minute);
        if !spark.is_empty() {
            let sx = put(buf, area, tx, y + 1, &spark, ok);
            let room = edge.saturating_sub(sx + 1) as usize;
            put(
                buf,
                area,
                sx + 1,
                y + 1,
                &fit("the last minute", room),
                label,
            );
        }
        // What the schedule says.
        put(buf, area, lx, y + 2, "schedule", label);
        match n.scheduled.first() {
            None => line(buf, 2, "nothing on the schedule here", dim),
            Some(s) => {
                line(buf, 2, &broadcast_line(s, true), value);
                line(
                    buf,
                    3,
                    &format!(
                        "{}-{} UTC, {} left",
                        hhmm(s.start_utc_min),
                        hhmm(s.end_utc_min),
                        hm(s.left_s)
                    ),
                    label,
                );
                put(buf, area, lx, y + 4, "sent from", label);
                let (site, path) = site_lines(s);
                line(buf, 4, &site, value);
                line(buf, 5, &path, label);
                if let Some(also) = n.scheduled.get(1) {
                    put(buf, area, lx, y + 6, "also on", label);
                    let more = n.scheduled.len() - 2;
                    let words = if more > 0 {
                        format!("{}  +{more} more", broadcast_line(also, true))
                    } else {
                        broadcast_line(also, true)
                    };
                    line(buf, 6, &words, value);
                }
            }
        }
        let Some(c) = controls else {
            return;
        };
        let rb = c.left;
        // The controls: AM or SYNC, the width, the volume, the squelch.
        let chip = |on: bool| if on { lead.bg(theme.passband()) } else { dim };
        let sync = n.mode == "SAM";
        put(buf, area, c.am.x, c.am.y, "AM", chip(!sync));
        let cx = put(buf, area, c.sync.x, c.sync.y, "SYNC", chip(sync));
        if sync {
            let (words, style) = match n.sync.value() {
                Some(l) if l.locked => (
                    format!(
                        "locked, {:+.0} Hz{}",
                        l.offset_hz,
                        side_heard(l.upper_share)
                    ),
                    ok,
                ),
                Some(_) => ("not locked: the envelope".to_string(), dim),
                None => (n.sync.absent().unwrap_or("").to_string(), dim),
            };
            put(buf, area, cx + 2, y, &words, style);
        }
        put(buf, area, rb, y + 2, "width", label);
        let mut wx = rb;
        for (at, w) in c.widths {
            let on = (n.width_hz - w).abs() < 1.0;
            wx = put(buf, area, at.x, at.y, &format!("{:.0}", w / 1e3), chip(on));
        }
        put(buf, area, wx + 1, y + 2, "kHz", label);
        let vx = put(buf, area, rb, y + 4, "VOL", label) + 2;
        slider(
            buf,
            area,
            vx,
            y + 4,
            f64::from(state.listen.volume),
            ok,
            theme,
        );
        let qx = put(buf, area, rb, y + 5, "SQL", label) + 2;
        let squelch = match state.listen.squelch {
            crate::signal::listen::SquelchKind::Off => "off".to_string(),
            crate::signal::listen::SquelchKind::Snr { open_db } => format!("{open_db:+.0} dB"),
            crate::signal::listen::SquelchKind::Tone { .. } => "tone".to_string(),
        };
        put(buf, area, qx, y + 5, &squelch, value);
        let listen = crate::ui::panels::radio::listen::readings(state).readings;
        let (sink, style) = sink_line(&listen, true, theme);
        let sx = put(buf, area, qx + 9, y + 5, "→ ", label);
        let room = area.right().saturating_sub(sx) as usize;
        put(buf, area, sx, y + 5, &fit(&sink, room), style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::shortwave::sample::{nowhere, tuned, ui};
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics) -> Vec<String> {
        draw_view(SwNowPanel, 151, 9, &View::new(m, &ui(191, 41)))
    }

    fn row<'a>(l: &'a [String], has: &str) -> &'a str {
        l.iter()
            .find(|r| r.contains(has))
            .unwrap_or_else(|| panic!("no row with {has}:\n{}", l.join("\n")))
    }

    #[test]
    fn the_frequency_is_the_big_number() {
        let l = lines(&tuned());
        assert!(l[0].contains("NOW╶ · 41 m · AM"), "{}", l[0]);
        assert!(l[1].starts_with("│ ▀▀▀█ ▄▀▀▄ ▄▀▀▄ █▀▀▀"), "{}", l[1]);
        assert!(l[5].contains("kHz"), "{}", l[5]);
    }

    #[test]
    fn heard_and_schedule_on_rows_of_their_own() {
        let l = lines(&tuned());
        let heard = row(&l, "heard");
        assert!(heard.contains("+28 dB over the band's floor"), "{heard}");
        let spark: std::collections::BTreeSet<char> = row(&l, "the last minute")
            .chars()
            .filter(|c| ('▁'..='█').contains(c))
            .collect();
        assert!(spark.len() >= 3, "it fades: {spark:?}");
        let s = row(&l, "schedule");
        assert!(
            s.contains("Radio Romania Int. · Romanian · to South Europe"),
            "{s}"
        );
        assert!(row(&l, "UTC,").contains("19:00-21:00 UTC, 1:50 left"));
    }

    #[test]
    fn sent_from_says_how_far_and_dark() {
        let l = lines(&tuned());
        assert!(row(&l, "sent from").contains("Galbeni, Romania"));
        let path = row(&l, "km east (");
        assert!(path.contains("the path is in darkness"), "{path}");
        let l = lines(&nowhere());
        assert!(row(&l, "how far").contains("set your position under Options › Station"));
    }

    #[test]
    fn also_on_names_the_second() {
        let l = lines(&tuned());
        let also = row(&l, "also on");
        assert!(
            also.contains("China Radio Int. · Portuguese · to South Africa"),
            "{also}"
        );
    }

    #[test]
    fn sync_shows_its_lock() {
        let mut m = tuned();
        let mut heard = crate::ui::panels::radio::listen::sample::listening()
            .listen
            .heard
            .expect("heard");
        heard.sync = Some(crate::signal::listen::SyncLock {
            locked: true,
            offset_hz: 3.2,
            upper_share: Some(0.5),
        });
        m.listen.heard = Some(heard.clone());
        if let Some(t) = m.listen.tuning.as_mut() {
            t.mode = crate::signal::listen::ListenMode::Sam;
        }
        let l = lines(&m);
        assert!(l[0].contains("NOW╶ · 41 m · SYNC"), "{}", l[0]);
        assert!(l[1].contains("SYNC  locked, +3 Hz"), "{}", l.join("\n"));
        assert!(!l[1].contains("side"), "{}", l[1]);
        // A neighbour on the upper side: the lower is what is heard.
        heard.sync = Some(crate::signal::listen::SyncLock {
            locked: true,
            offset_hz: 3.2,
            upper_share: Some(0.2),
        });
        m.listen.heard = Some(heard);
        let l = lines(&m);
        assert!(
            l[1].contains("SYNC  locked, +3 Hz, lower side"),
            "{}",
            l.join("\n")
        );
    }

    #[test]
    fn nothing_scheduled_says_so() {
        let mut m = tuned();
        if let Some(t) = m.listen.tuning.as_mut() {
            t.hz = 7_300_000;
        }
        let l = lines(&m);
        assert!(row(&l, "schedule").contains("nothing on the schedule here"));
        assert!(row(&l, "heard").contains("+13 dB"));
    }

    #[test]
    fn the_controls_stand_at_the_right() {
        let l = lines(&tuned());
        assert!(row(&l, "width").contains("9   6   4 kHz"));
        assert!(row(&l, "VOL").contains('▮'));
        assert!(row(&l, "SQL").contains("off"));
    }
}

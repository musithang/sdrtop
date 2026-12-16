// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOW: who is heard. The frequency is the big number; beside it its role
//! and the airport, how long it has talked and how loud, and whether the
//! listener follows. Playing back, the over's place in the walk back, how
//! far it has played, and what live did meanwhile, in the warning colour.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{level_glyph, mmss, readings, span_s, span_words, watched, TALL_FROM};
use crate::engine::view::airband::{Airband, DeskLine};
use crate::signal::watch::{FollowMode, REPLY_HOLD_S};
use crate::ui::panel::Target;
use crate::ui::panel::{Panel, PanelChrome, Staleness, Tag};
use crate::ui::panels::radio::listen::hero::{fit, sink_line, slider};
use crate::ui::panels::radio::listen::put;
use crate::ui::panels::radio::watch::{clock_of, ordinal};
use crate::ui::widgets::bigdigits;

pub struct AirNowPanel;

/// The inner width from which the listened lane's strip is drawn.
const STRIP_FROM: u16 = 150;
/// The strip's cells, and where it stands after the text column.
const STRIP: u16 = 30;
const STRIP_AFTER: u16 = 62;
/// The inner width from which the right block has its sliders.
const FULL_RIGHT_FROM: u16 = 110;
/// The level bar's cells, and the level it runs to, dB.
const BAR: usize = 12;
const BAR_TOP_DB: f64 = 48.0;
/// The playback's progress bar, cells.
const PROGRESS: usize = 24;
/// An eighth to eight eighths of a cell, filled from the left.
const EIGHTHS: [char; 8] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

/// `frac` of `cells` filled, to the eighth.
fn bar(frac: f64, cells: usize) -> String {
    let eighths = (frac.clamp(0.0, 1.0) * cells as f64 * 8.0).round() as usize;
    let mut s = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        s.push(EIGHTHS[eighths % 8 - 1]);
    }
    s
}

/// The desk's line for a frequency.
fn line_of(r: &Airband, hz: u64) -> Option<&DeskLine> {
    r.desk
        .iter()
        .find(|l| l.channel.value().is_some_and(|c| c.hz == hz))
}

/// The status line: following or locked, and what is never followed.
fn status(r: &Airband) -> String {
    let mut parts = vec![match (r.follow, r.hold_left_s) {
        (FollowMode::Lock, _) => match r.listening.value().and_then(|l| l.kind.value()) {
            Some(k) => format!("locked on {k}"),
            None => "locked".to_string(),
        },
        (FollowMode::Follow, Some(left)) => {
            format!("following · holding {left:.0} s for the reply")
        }
        (FollowMode::Follow, None) => {
            format!("following · holds for the reply {REPLY_HOLD_S:.0} s")
        }
    }];
    let mut loops: Vec<&str> = r
        .desk
        .iter()
        .filter(|l| super::broadcast(l))
        .map(|l| l.kind.as_str())
        .collect();
    loops.dedup();
    if !loops.is_empty() && r.follow == FollowMode::Follow {
        parts.push(format!("{} not followed", loops.join(", ")));
    }
    parts.join(" · ")
}

impl Panel for AirNowPanel {
    fn name(&self) -> &'static str {
        "air_now"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 6)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('n')
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_NOW")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.muted, Tag::Muted)
            .tag_if(
                crate::ui::panels::radio::listen::denoising(state),
                Tag::Denoised,
            );
        let r = readings(state).readings;
        if r.desk.is_empty() {
            return match r.airport.value() {
                Some(a) => chrome.suffix(format!(" · {}", a.ident)),
                None => chrome,
            };
        }
        let watched = r.desk.iter().filter(|l| watched(l)).count();
        let ident = r.airport.value().map_or("", |a| a.ident.as_str());
        let own = r.own_mhz.map_or_else(String::new, |mhz| {
            format!(" · own frequency {}", super::mhz(mhz))
        });
        chrome.suffix(format!(
            " · {ident}{own} · {watched} of {} frequencies watched",
            r.desk.len()
        ))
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
        _state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        if row != area.y {
            return None;
        }
        let rb = chips_x(area);
        let follow = rb..rb + 8;
        let lock = rb + 9..rb + 15;
        if follow.contains(&column) {
            Some(Target::Follow(FollowMode::Follow))
        } else if lock.contains(&column) {
            Some(Target::Follow(FollowMode::Lock))
        } else {
            None
        }
    }

    fn preferred_height(&self, _width: u16, state: &crate::ui::View<'_>) -> u16 {
        if state.ui.screen_rows >= TALL_FROM {
            8
        } else {
            6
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
        let warn = Style::default().fg(theme.status_warn);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let middle = |buf: &mut ratatui::buffer::Buffer, why: &str| {
            let x = area.x + area.width.saturating_sub(why.chars().count() as u16) / 2;
            put(buf, area, x, area.y + area.height / 2, why, value);
        };
        if let Some(why) = &g.testimony.absent {
            middle(buf, why);
            return;
        }
        let playing = r.playback.value();
        let Some(hz) = playing
            .map(|p| p.hz)
            .or_else(|| r.listening.value().map(|l| l.hz))
        else {
            middle(buf, "nothing is listened to");
            return;
        };
        let (x, y) = (area.x + 2, area.y);
        // The frequency, the big number: five rows on a tall screen.
        let tall = state.ui.screen_rows >= TALL_FROM && area.height >= 5;
        let big = lead.add_modifier(Modifier::BOLD);
        let mut gx = x;
        for ch in format!("{:.3}", hz as f64 / 1e6).chars() {
            if tall {
                for (i, row) in bigdigits::glyph5(ch).iter().enumerate() {
                    put(buf, area, gx, y + i as u16, row, big);
                }
                gx += if ch == '.' {
                    3
                } else {
                    bigdigits::GLYPH5_W as u16 + 1
                };
            } else {
                for (i, row) in bigdigits::glyph(ch).iter().enumerate() {
                    put(buf, area, gx, y + i as u16, row, big);
                }
                gx += bigdigits::GLYPH_W as u16 + 1;
            }
        }
        let tx = gx + 3;
        let full_right = area.width >= FULL_RIGHT_FROM;
        let rb = chips_x(area);
        let edge = rb.saturating_sub(2);
        let text =
            |buf: &mut ratatui::buffer::Buffer, x: u16, row: u16, words: &str, style: Style| {
                if row < area.height {
                    let room = edge.saturating_sub(x) as usize;
                    put(buf, area, x, y + row, &fit(words, room), style)
                } else {
                    x
                }
            };
        // Its role, and the airport.
        let line = line_of(r, hz);
        if let Some(l) = line {
            let role = if super::own(l) {
                big.fg(theme.status_warn)
            } else {
                big
            };
            let kx = text(buf, tx, 0, &l.kind, role);
            text(buf, kx + 2, 0, &l.description, value);
        }
        if let Some(a) = r.airport.value() {
            let far = r
                .airports
                .value()
                .and_then(|near| near.iter().find(|n| n.watched))
                .map(|n| format!(", {:.0} km {}", n.km, compass(n.bearing_deg)))
                .unwrap_or_default();
            text(buf, tx, 1, &format!("{} · {}{far}", a.ident, a.name), label);
        }
        if let Some(p) = playing {
            let over = r.overs.iter().find(|o| o.id == p.id);
            let when =
                over.map_or_else(String::new, |o| format!("{}, ", clock_of(o.began_unix_ms)));
            let px = text(buf, tx, 2, "▶ PLAYBACK", big.fg(theme.status_warn));
            text(
                buf,
                px + 2,
                2,
                &format!(
                    "{when}{} long, the {} back of {}",
                    mmss(p.length_s),
                    ordinal(p.back as u32),
                    r.overs.len()
                ),
                value,
            );
            let frac = if p.length_s > 0.0 {
                p.played_s / p.length_s
            } else {
                1.0
            };
            let at = ((frac.clamp(0.0, 1.0) * PROGRESS as f64) as usize).min(PROGRESS - 1);
            let progress = format!(
                "▕{}●{}▏ {} / {}",
                "━".repeat(at),
                "─".repeat(PROGRESS - 1 - at),
                mmss(p.played_s),
                mmss(p.length_s)
            );
            text(buf, tx, 3, &progress, value);
            let live = r
                .listening
                .value()
                .and_then(|l| l.kind.value().cloned())
                .unwrap_or_else(|| "live".to_string());
            let meanwhile = if p.missed_s >= 0.5 {
                format!(
                    "live goes on underneath: {live} spoke {} meanwhile",
                    mmss(p.missed_s)
                )
            } else {
                "live goes on underneath".to_string()
            };
            text(buf, tx, 4, &meanwhile, warn);
        } else {
            let talking = r
                .listening
                .value()
                .and_then(|l| l.talking_for_s.value().copied());
            match talking {
                Some(s) => {
                    let lx = text(buf, tx, 2, &format!("talking {}", mmss(s)), lead);
                    let snr = line.and_then(|l| l.snr_db.value().copied());
                    if let Some(db) = snr {
                        let bx = text(
                            buf,
                            lx + 2,
                            2,
                            &format!("{:<BAR$}", bar(db / BAR_TOP_DB, BAR)),
                            ok,
                        );
                        text(
                            buf,
                            bx + 2,
                            2,
                            &format!("{db:+.0} dB over the floor"),
                            label,
                        );
                    }
                }
                None => {
                    let words = match line.and_then(|l| l.last_heard_s.value()) {
                        Some(s) => format!("quiet for {}", mmss(*s)),
                        None => "quiet, nothing heard on it this session".to_string(),
                    };
                    text(buf, tx, 2, &words, dim);
                }
            }
            text(buf, tx, 3, &status(r), label);
        }
        // The listened lane's last two minutes, where there is room.
        if area.width >= STRIP_FROM && !tall_short(area) {
            strip(buf, area, tx + STRIP_AFTER, r, (hz, span_s(state)), theme);
        }
        right_block(buf, area, rb, full_right, r, state, theme);
    }
}

/// Where the right block, FOLLOW and LOCK first, begins.
fn chips_x(area: Rect) -> u16 {
    let full = area.width >= FULL_RIGHT_FROM;
    area.right().saturating_sub(if full { 28 } else { 18 })
}

/// Whether the panel is too short for the strip's three rows.
fn tall_short(area: Rect) -> bool {
    area.height < 4
}

/// A bearing as a point of the compass: `SE`.
fn compass(deg: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    POINTS[((deg.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// The listened lane's span: thirty cells across it, each as tall as the
/// strongest over in it, a dot where it was quiet.
fn strip(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    sx: u16,
    r: &Airband,
    (hz, span): (u64, f64),
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let ok = Style::default().fg(theme.status_ok);
    let faint = Style::default().fg(theme.border_dim);
    let Some(l) = line_of(r, hz) else {
        return;
    };
    let ident = r.airport.value().map_or("", |a| a.ident.as_str());
    put(
        buf,
        area,
        sx,
        area.y,
        &format!("{}, the last {}", l.kind, span_words(span)),
        label,
    );
    let per = span / f64::from(STRIP);
    for k in 0..STRIP {
        let (old, new) = (span - f64::from(k) * per, span - f64::from(k + 1) * per);
        let peak = r
            .overs
            .iter()
            .filter(|o| o.desk == ident && o.hz == hz)
            .filter(|o| o.began_ago_s >= new && o.ended_ago_s.unwrap_or(0.0) <= old)
            .map(|o| o.peak_db)
            .fold(None, |m: Option<f64>, p| Some(m.map_or(p, |m| m.max(p))));
        match peak {
            Some(db) => put(
                buf,
                area,
                sx + k,
                area.y + 2,
                &level_glyph(db).to_string(),
                ok,
            ),
            None => put(buf, area, sx + k, area.y + 2, "·", faint),
        };
    }
    put(
        buf,
        area,
        sx,
        area.y + 3,
        &format!("-{}", span_words(span)),
        label,
    );
    put(buf, area, sx + STRIP - 3, area.y + 3, "now", label);
}

/// The right block: FOLLOW or LOCK, the squelch, the volume, the mode and
/// where the sound goes.
fn right_block(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    rb: u16,
    full: bool,
    r: &Airband,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let lead = Style::default().fg(theme.value_hi);
    let y = area.y;
    let mut cx = rb;
    for (mode, name) in [
        (FollowMode::Follow, " FOLLOW "),
        (FollowMode::Lock, " LOCK "),
    ] {
        let style = if mode == r.follow {
            lead.add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            label
        };
        cx = put(buf, area, cx, y, name, style) + 1;
    }
    if !full || area.height < 5 {
        return;
    }
    let listen = crate::ui::panels::radio::listen::readings(state).readings;
    let sx = put(buf, area, rb, y + 2, "SQL ", label);
    let (frac, words) = match state.listen.squelch {
        crate::signal::listen::SquelchKind::Off => (0.0, "off".to_string()),
        crate::signal::listen::SquelchKind::Snr { open_db } => {
            (open_db / 60.0, format!("{open_db:+.0} dB"))
        }
        crate::signal::listen::SquelchKind::Tone { .. } => (0.0, "tone".to_string()),
    };
    let sx = slider(buf, area, sx, y + 2, frac, value, theme);
    put(buf, area, sx + 1, y + 2, &words, value);
    let vx = put(buf, area, rb, y + 3, "VOL ", label);
    let vx = slider(
        buf,
        area,
        vx,
        y + 3,
        f64::from(state.listen.volume),
        value,
        theme,
    );
    put(
        buf,
        area,
        vx + 1,
        y + 3,
        &format!("{:.0}%", state.listen.volume * 100.0),
        value,
    );
    let (sink, style) = sink_line(&listen, true, theme);
    let mx = put(buf, area, rb, y + 4, "AM · ", label);
    let room = area.right().saturating_sub(mx) as usize;
    put(buf, area, mx, y + 4, &fit(&sink, room), style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::airband::sample::*;
    use crate::ui::View;

    fn row<'a>(l: &'a [String], has: &str) -> &'a str {
        l.iter()
            .find(|r| r.contains(has))
            .unwrap_or_else(|| panic!("no row with {has}:\n{}", l.join("\n")))
    }

    fn lines(m: &crate::state::SdrMetrics) -> Vec<String> {
        draw_view(AirNowPanel, 191, 8, &View::new(m, &ui(191, 41)))
    }

    #[test]
    fn the_frequency_is_the_big_number_and_who_talks() {
        let l = lines(&tuned());
        assert!(
            l[0].contains("NOW╶ · LOWW · 7 of 10 frequencies watched"),
            "{}",
            l[0]
        );
        assert!(l[1].starts_with("│   ▄█   ▄█  ▄▀▀▄"), "{}", l[1]);
        assert!(row(&l, "TWR  WIEN TWR").contains("TWR  WIEN TWR"));
        let place = row(&l, "LOWW · Vienna International Airport, ");
        assert!(place.contains(" km SE"), "{place}");
        let talk = row(&l, "talking 0:04");
        assert!(talk.contains("+30 dB over the floor"), "{talk}");
        assert!(row(&l, "following · ").contains("ATIS not followed"));
    }

    #[test]
    fn the_strip_is_the_listened_lane() {
        let l = lines(&tuned());
        assert!(row(&l, "TWR, the last 2 min").contains("FOLLOW"));
        assert!(row(&l, "-2 min").contains("now"));
    }

    #[test]
    fn quiet_says_for_how_long() {
        let mut t = traffic();
        t.pop();
        let l = lines(&tuned_with(&t));
        assert!(
            row(&l, "quiet for").contains("quiet for 0:49"),
            "{}",
            l.join("\n")
        );
    }

    #[test]
    fn playback_shows_its_place_and_what_live_did() {
        let l = lines(&replaying());
        let head = row(&l, "▶ PLAYBACK");
        assert!(head.contains("0:03 long, the "), "{head}");
        assert!(head.contains(" back of 11"), "{head}");
        assert!(row(&l, "0:01 / 0:03").contains('●'));
        assert!(row(&l, "meanwhile").contains("TWR spoke 0:03 meanwhile"));
        assert!(row(&l, "GND  WIEN GND").contains("GND"));
    }

    #[test]
    fn the_controls_stand_at_the_right() {
        let l = lines(&tuned());
        assert!(l[1].contains(" FOLLOW ") && l[1].contains(" LOCK "));
        assert!(row(&l, "SQL").contains("off"));
        assert!(row(&l, "VOL").contains("65%"));
    }

    #[test]
    fn a_short_screen_draws_three_row_digits() {
        let m = tuned();
        let l = draw_view(AirNowPanel, 100, 6, &View::new(&m, &ui(100, 30)));
        assert!(l[1].contains("█   █  █▀█"), "{}", l.join("\n"));
        assert!(row(&l, "talking 0:04").contains("talking"));
    }

    #[test]
    fn nothing_watched_says_how_to_start() {
        let m = crate::state::SdrMetrics::fixture();
        let l = draw_view(AirNowPanel, 120, 8, &View::new(&m, &ui(120, 41)));
        assert!(row(&l, "airport").contains("send the airport command"));
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (10, 3), (60, 6), (100, 6), (250, 8)] {
            draw_view(AirNowPanel, w, h, &View::new(&m, &ui(w, 41)));
        }
    }

    #[test]
    fn an_own_frequency_is_said_in_the_title_and_the_role() {
        let m = with_own();
        let l = lines(&m);
        assert!(
            l[0].contains("· LOWW · own frequency 122.975 ·"),
            "{}",
            l[0]
        );
        assert!(
            l[1].contains("CUSTOM  your own frequency, not on LOWW's list"),
            "{}",
            l[1]
        );
    }
}

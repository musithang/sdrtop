// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOAA WEATHER RADIO: the channel listened to. The frequency is the big
//! number; beside it the transmitter it likely is and which way to turn the
//! aerial, how strong it is, the counties it serves and the hour's range; at
//! the right the sound and the radio's gain. A warning in force takes all of
//! it but the last two (see `warning`).

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{in_force, ink, now_ms, readings, shown, warning, whole, TOP_DB};
use crate::engine::view::noaa::{Likely, NoaaChannel};
use crate::palette::ColorDepth;
use crate::ui::panel::{FrameTone, Panel, PanelChrome, Staleness, Tag};
use crate::ui::panels::radio::listen::hero::{fit, radio_column, sink_line, slider};
use crate::ui::panels::radio::listen::{mhz, put};
use crate::ui::widgets::bigdigits;

pub struct NoaaNowPanel;

/// The screen the full face needs, and the panel's rows with it and without,
/// its frame in both.
const FULL: (u16, u16) = (150, 38);
const FULL_ROWS: u16 = 9;
const SHORT_ROWS: u16 = 6;
/// The sound's column and the radio's.
const SOUND_W: u16 = 26;
const RADIO_W: u16 = 26;
/// The labels' column.
const LABEL_W: u16 = 9;

/// A bearing as an arrow and a compass point.
fn way(deg: f64) -> (char, &'static str) {
    const ARROWS: [char; 8] = ['↑', '↗', '→', '↘', '↓', '↙', '←', '↖'];
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    (
        ARROWS[(deg / 45.0).round() as usize % 8],
        POINTS[(deg / 22.5).round() as usize % 16],
    )
}

/// As many whole counties as `room` columns hold.
fn counties(l: &Likely, room: usize) -> String {
    whole(&l.counties, room, "counties")
}

/// The hour's range, and over how long when it is not an hour yet.
fn range(c: &NoaaChannel) -> Option<(String, String)> {
    let known = c.minutes_db.iter().flatten();
    let lo = known.clone().copied().reduce(f64::min)?;
    let hi = known.copied().reduce(f64::max)?;
    let first = c.minutes_db.iter().position(Option::is_some)?;
    let minutes = c.minutes_db.len() - first;
    let over = if first == 0 {
        "hour".to_string()
    } else {
        format!("{minutes} min")
    };
    let hold = |db: f64| db.max(0.0).round();
    let (lo, hi) = (hold(lo), hold(hi));
    Some((
        over,
        if lo == hi {
            format!("{hi:.0} dB all along")
        } else {
            format!("between {lo:.0} and {hi:.0} dB")
        },
    ))
}

/// The level as a bar of `cells`, coloured along the scale the waterfall
/// has.
fn bar(buf: &mut Buffer, area: Rect, x: u16, y: u16, cells: u16, db: f64, theme: &crate::Theme) {
    let depth = ColorDepth::detect();
    let top = f64::from(TOP_DB);
    let lit = ((db / top).clamp(0.0, 1.0) * f64::from(cells)).round() as u16;
    for k in 0..cells {
        let (sym, style) = if k < lit {
            let at = (f64::from(k) + 0.5) / f64::from(cells) * top;
            ("█", Style::default().fg(ink(at, theme, depth)))
        } else {
            ("·", Style::default().fg(theme.stale))
        };
        put(buf, area, x + k, y, sym, style);
    }
}

impl Panel for NoaaNowPanel {
    fn name(&self) -> &'static str {
        "noaa_now"
    }

    fn min_size(&self) -> (u16, u16) {
        (80, SHORT_ROWS)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn preferred_height(&self, width: u16, state: &crate::ui::View<'_>) -> u16 {
        if width >= FULL.0 && state.ui.screen_rows >= FULL.1 {
            FULL_ROWS
        } else {
            SHORT_ROWS
        }
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let r = readings(state).readings;
        let force = in_force(&r, now_ms());
        if let Some(a) = shown(&force, state.ui.noaa_put_by_ms) {
            return PanelChrome::deck("WARNING")
                .tone(FrameTone::Alarm)
                .stale_when(Staleness::NotStreaming)
                .tag_if(state.listen.muted, Tag::Muted)
                .suffix(warning::suffix(a, force.len() - 1));
        }
        let chrome = PanelChrome::deck("NOAA WEATHER RADIO")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.muted, Tag::Muted);
        match r.listened.value() {
            Some(n) => chrome.suffix(format!(
                " · channel {n} of 7{}",
                if r.strongest.value() == Some(n) {
                    " · the strongest here"
                } else {
                    ""
                }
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
        let lead = Style::default()
            .fg(theme.value_hi)
            .add_modifier(Modifier::BOLD);
        let r = readings(state).readings;
        let buf = f.buffer_mut();
        let full = area.height >= FULL_ROWS - 2 && area.width + 2 >= FULL.0;
        let now = now_ms();
        let force = in_force(&r, now);
        let warned =
            shown(&force, state.ui.noaa_put_by_ms).and_then(|a| a.header.value().map(|h| (a, h)));
        // The time a warning still holds, or the frequency listened to, on
        // one of the seven or not.
        let (number, unit, style) = if let Some((_, h)) = warned {
            let (number, unit) = warning::left(h, now);
            let crit = Style::default().fg(theme.status_crit);
            (number, unit, crit.add_modifier(Modifier::BOLD))
        } else if let Some(t) = state.listen.tuning {
            (mhz(t.hz), "MHz", lead)
        } else {
            let words = "Nothing is listened to. 1 to 7 picks a channel.";
            put(buf, area, area.x + 2, area.y + 1, words, value);
            return;
        };
        let top = area.y + u16::from(full);
        let mut x = area.x + 2;
        for ch in number.chars() {
            if full {
                for (i, line) in bigdigits::glyph5(ch).iter().enumerate() {
                    put(buf, area, x, top + i as u16, line, style);
                }
                x += match ch {
                    '.' => 2,
                    ':' => 3,
                    _ => 5,
                };
            } else {
                for (i, line) in bigdigits::glyph(ch).iter().enumerate() {
                    put(buf, area, x, top + i as u16, line, style);
                }
                x += 4;
            }
        }
        put(
            buf,
            area,
            x + 1,
            top + if full { 4 } else { 2 },
            unit,
            label,
        );
        // Everything else stands where the frequency leaves it, whatever the
        // number is.
        let tx = area.x + if full { 42 } else { 38 };

        // The sound and the radio, each behind a rule of its own.
        let dim = Style::default().fg(theme.border_dim);
        let columns = if full { SOUND_W + RADIO_W } else { 22 };
        let sx = area.right().saturating_sub(columns);
        if sx > tx + 20 {
            for y in area.top()..area.bottom() {
                put(buf, area, sx - 3, y, "│", dim);
                if full {
                    put(buf, area, sx + SOUND_W - 3, y, "│", dim);
                }
            }
            sound(buf, area, (sx, top), full, state, theme);
            if full {
                let at = Rect::new(area.x, top, area.width, area.bottom() - top);
                radio_column(buf, at, sx + SOUND_W, state, theme);
            }
        }
        let edge = if sx > tx + 20 { sx - 5 } else { area.right() };
        let room = |x: u16| edge.saturating_sub(x) as usize;

        if let Some(warned) = warned {
            let at = Rect {
                width: edge.saturating_sub(area.x),
                ..area
            };
            warning::face(buf, at, (tx, top), full, warned, now, theme);
            return;
        }

        let Some(c) = r
            .listened
            .value()
            .and_then(|n| r.channels.get(usize::from(*n) - 1))
        else {
            let why = r.listened.absent().unwrap_or("nothing measured");
            put(buf, area, tx, top, &fit(why, room(tx)), value);
            put(
                buf,
                area,
                tx,
                top + 1,
                &fit("1 to 7 picks a channel", room(tx)),
                label,
            );
            return;
        };

        // Which transmitter, said as the list's word and no more.
        match c.likely.value() {
            Some(l) => {
                let name = format!("{}  {}, {}", l.call, l.site, l.state);
                let nx = put(buf, area, tx, top, &fit(&name, room(tx)), lead) + 3;
                let (arrow, point) = way(l.bearing_deg);
                let aim = format!("{arrow} {:.0}° {point}", l.bearing_deg);
                let accent = Style::default().fg(theme.border_accent);
                let ax = put(buf, area, tx, top + 1, &aim, accent) + 3;
                if full {
                    let words = format!("{:.0} W", l.watts);
                    let nx = put(buf, area, nx, top, &fit(&words, room(nx)), value) + 3;
                    let words = format!(
                        "likely: the nearest on NOAA's list of {}",
                        r.listing_fetched
                    );
                    put(buf, area, nx, top, &fit(&words, room(nx)), label);
                    let words = format!("{:.0} km, aim the aerial there", l.km);
                    put(buf, area, ax, top + 1, &fit(&words, room(ax)), value);
                    put(buf, area, tx, top + 4, "serves", label);
                    let cx = tx + LABEL_W;
                    put(buf, area, cx, top + 4, &counties(l, room(cx)), value);
                } else {
                    let words = format!("{:.0} km", l.km);
                    put(buf, area, ax, top + 1, &fit(&words, room(ax)), value);
                    let words = "likely: nearest on NOAA's list";
                    put(buf, area, tx, top + 3, &fit(words, room(tx)), label);
                }
            }
            None => {
                let why = c.likely.absent().unwrap_or("not known");
                put(buf, area, tx, top, "Which transmitter?", lead);
                let words = if state.home.position().is_none() {
                    "set your position under Options › Station"
                } else {
                    why
                };
                put(buf, area, tx, top + 1, &fit(words, room(tx)), label);
            }
        }

        // How strong.
        let y = top + 2;
        put(buf, area, tx, y, "SNR", label);
        let bx = tx + if full { LABEL_W } else { 5 };
        match c.level_db.value() {
            Some(&db) => {
                let figure = if db < 0.0 {
                    "in the noise".to_string()
                } else {
                    format!("+{db:.1} dB")
                };
                let cells = (room(bx) as u16).saturating_sub(15).min(60);
                bar(buf, area, bx, y, cells, db, theme);
                put(buf, area, bx + cells + 2, y, &figure, lead);
                if full {
                    for db in [0u16, 15, 30, 45] {
                        let words = db.to_string();
                        let at = (u32::from(cells) * u32::from(db) / TOP_DB as u32) as u16;
                        let at = at.saturating_sub(words.len() as u16 * u16::from(db > 0));
                        put(buf, area, bx + at, y + 1, &words, label);
                    }
                    put(buf, area, bx + cells + 2, y + 1, "over the noise", label);
                }
            }
            None => {
                let why = c.level_db.absent().unwrap_or("not measured yet");
                put(buf, area, bx, y, &fit(why, room(bx)), label);
            }
        }
        if full {
            if let Some((over, words)) = range(c) {
                put(buf, area, tx, top + 5, &over, label);
                put(buf, area, tx + LABEL_W, top + 5, &words, value);
            }
        }
    }
}

/// The sound: the squelch, the volume, where it goes and how it is heard.
fn sound(
    buf: &mut Buffer,
    area: Rect,
    (x, y): (u16, u16),
    full: bool,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    use crate::signal::listen::SquelchKind;
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let room = if full { SOUND_W - 5 } else { 21 } as usize;
    let vx = put(buf, area, x, y, "SQL ", label);
    let squelch = match state.listen.squelch {
        SquelchKind::Off => "off".to_string(),
        SquelchKind::Snr { open_db } => format!("{open_db:+.0} dB"),
        SquelchKind::Tone { hz } => format!("tone {hz:.1} Hz"),
    };
    put(buf, area, vx, y, &squelch, value);
    let vx = put(buf, area, x, y + 1, "VOL ", label);
    if state.listen.muted {
        let warn = Style::default().fg(theme.status_warn);
        put(buf, area, vx, y + 1, "muted", warn);
    } else {
        let level = f64::from(state.listen.volume);
        let vx = slider(buf, area, vx, y + 1, level, value, theme) + 1;
        put(
            buf,
            area,
            vx,
            y + 1,
            &format!("{:.0}%", level * 100.0),
            value,
        );
    }
    let listen = crate::ui::panels::radio::listen::readings(state).readings;
    let (to, style) = sink_line(&listen, !full, theme);
    put(buf, area, x, y + 2, &fit(&format!("→ {to}"), room), style);
    let t = state.listen.tuning;
    let heard = t.map_or(String::new(), |t| {
        format!("NFM {:.0} kHz", t.bandwidth_hz / 1e3)
    });
    put(buf, area, x, y + 3, &heard, label);
}

#[cfg(test)]
mod tests {
    use super::super::sample::{tuned, ui};
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::View;

    fn screen(m: &crate::state::SdrMetrics, w: u16, h: u16) -> String {
        draw_view(NoaaNowPanel, w, h, &View::new(m, &ui(w, 41))).join("\n")
    }

    #[test]
    fn the_transmitter_is_likely_and_the_list_is_dated() {
        let t = screen(&tuned(), 191, 9);
        assert!(t.contains("channel 4 of 7 · the strongest here"), "{t}");
        assert!(
            t.contains("WXJ71  Peoria, IL") && t.contains("1000 W"),
            "{t}"
        );
        let dated = format!(
            "likely: the nearest on NOAA's list of {}",
            monas::sked::noaa::fetched()
        );
        assert!(t.contains(&dated), "{t}");
        assert!(t.contains("↖ 315° NW") && t.contains("20 km"), "{t}");
        assert!(t.contains("Fulton") && t.contains("Woodford"), "{t}");
        assert!(t.contains("+41.0 dB") && t.contains("57 min"), "{t}");
    }

    #[test]
    fn with_no_position_it_asks_for_one_and_names_nobody() {
        let mut m = tuned();
        m.home.latitude = None;
        for (w, h) in [(191, 9), (100, 6)] {
            let t = screen(&m, w, h);
            assert!(
                t.contains("set your position") && !t.contains("WXJ71"),
                "{t}"
            );
        }
    }

    #[test]
    fn a_county_is_never_cut_short() {
        let m = tuned();
        let r = crate::engine::view::noaa::noaa(&m, crate::engine::view::Clock::now()).readings;
        let l = r.channels[0].likely.value().unwrap();
        for room in 12..120 {
            let words = counties(l, room);
            assert!(words.chars().count() <= room, "{room}: {words}");
            let named = words.split("  +").next().unwrap();
            if !named.ends_with("counties") {
                assert!(
                    named.split(" · ").all(|n| l.counties.contains(&n)),
                    "{words}"
                );
            }
        }
    }

    #[test]
    fn a_bearing_is_an_arrow_and_a_point() {
        assert_eq!(way(0.0), ('↑', "N"));
        assert_eq!(way(95.0), ('→', "E"));
        assert_eq!(way(315.0), ('↖', "NW"));
        assert_eq!(way(359.9), ('↑', "N"));
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (30, 3), (60, 6), (98, 6), (150, 9), (250, 12)] {
            screen(&m, w, h);
        }
    }
}

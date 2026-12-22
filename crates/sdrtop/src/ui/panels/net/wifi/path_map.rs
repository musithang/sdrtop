// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! `NetWifiPathMapPanel` - how far the path is from the picture that was
//! kept, tone by tone, a second a line and the newest on top.
//!
//! Two seconds share a row, as the two halves of its cells. A tone stronger
//! than in the picture and one weaker have a colour each, full at 2 dB; one
//! within 2 sigma of no difference stays dark. **A second with no beacon is
//! hatched**, and so is a tone lost in noise: dark would say it had not
//! changed.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    Frame,
};

use super::path::{between, mhz_axis, path_silence, GUTTER};
use super::{plate, put};
use crate::state::paths::{PathSecond, Picture, PICTURE_S};
use crate::state::SdrMetrics;
use crate::ui::panel::{FeedSpan, Panel, PanelChrome, Staleness};
use crate::ui::widgets::charts::lerp_color;

pub struct NetWifiPathMapPanel;

/// The difference that has the full colour, in dB.
const FULL_DB: f64 = 2.0;

/// A difference's colour; within 2 sigma of none, none.
fn shade(db: f64, sigma: f64, theme: &crate::Theme) -> Color {
    if db.abs() < 2.0 * sigma {
        return theme.diff_none;
    }
    let full = if db > 0.0 {
        theme.diff_more
    } else {
        theme.diff_less
    };
    lerp_color(theme.diff_none, full, (db.abs() / FULL_DB).min(1.0).sqrt())
}

/// One second's colour at column `x` of `width`; `half` alternates the
/// hatch from one second to the next.
fn colour(s: &PathSecond, x: u16, width: u16, half: usize, theme: &crate::Theme) -> Color {
    let tones = s.since.as_ref().map(|s| &s.tones);
    match tones.and_then(|t| between(t, usize::from(x), usize::from(width))) {
        Some((db, sigma)) => shade(db, sigma, theme),
        None if (usize::from(x) + half).is_multiple_of(2) => theme.border_dim,
        None => theme.diff_none,
    }
}

fn draw(buf: &mut Buffer, area: Rect, state: &SdrMetrics, theme: &crate::Theme) {
    if area.width <= GUTTER + 2 || area.height < 3 {
        return;
    }
    let label = Style::default().fg(theme.label);
    if let Some(s) = path_silence(state) {
        plate(buf, area, &s, theme);
        return;
    }
    let (rows, width, x0) = (area.height - 2, area.width - GUTTER, area.x + GUTTER);
    mhz_axis(buf, area, x0, width, area.bottom() - 2, theme);
    key(buf, area, x0, theme);
    let p = &state.net.wifi.paths;
    let from = match p.picture {
        Some(Picture::Kept { at, .. }) => at,
        taking => {
            let done = match taking {
                Some(Picture::Taking { seconds, .. }) => seconds,
                _ => 0,
            };
            let said = if done < PICTURE_S {
                format!("keeping a picture to hold it against: {done} s of {PICTURE_S}")
            } else {
                "keeping a picture to hold it against: too few beacons yet".to_string()
            };
            put(buf, x0 + 2, area.y + rows / 2, &said, label, area);
            return;
        }
    };
    // The seconds held against this picture, the newest first.
    let mut held = p.seconds.iter().rev().take_while(|s| s.at >= from);
    for r in 0..rows {
        let (Some(upper), lower) = (held.next(), held.next()) else {
            break;
        };
        let ago = 2 * r;
        if r == 0 {
            put(buf, area.x, area.y, "   now", label, area);
        } else if ago.is_multiple_of(10) {
            let ago = format!("-{ago}");
            put(buf, area.x, area.y + r, &format!("{ago:>4} s"), label, area);
        }
        for x in 0..width {
            let cell = &mut buf[(x0 + x, area.y + r)];
            cell.set_char('\u{2580}');
            cell.set_fg(colour(upper, x, width, 0, theme));
            if let Some(lower) = lower {
                cell.set_bg(colour(lower, x, width, 1, theme));
            }
        }
    }
}

/// What the colours say, on the last row.
fn key(buf: &mut Buffer, area: Rect, x0: u16, theme: &crate::Theme) {
    let y = area.bottom() - 1;
    let label = Style::default().fg(theme.label);
    let mut x = put(buf, x0, y, "weaker ", label, area);
    for db in [-2.0, -1.0, -0.4, 0.0, 0.4, 1.0, 2.0] {
        let ink = Style::default().fg(shade(db, 0.01, theme));
        x = put(buf, x, y, "\u{2588}\u{2588}", ink, area);
    }
    let said = " stronger, full at 2 dB; dark: within 2 \u{3c3}; hatched: not measured";
    put(buf, x, y, said, label, area);
}

impl Panel for NetWifiPathMapPanel {
    fn name(&self) -> &'static str {
        "net_wifi_path_map"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 8)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Against the kept picture")
            .stale_when(Staleness::NotStreaming)
            .tag_if(true, state.net.mode.into())
            .counts_from_feed(FeedSpan::Session)
            .suffix(" \u{b7} a second a line, newest on top".to_string())
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        draw(f.buffer_mut(), inner, state, theme);
    }
}

#[cfg(test)]
mod tests {
    use super::super::path::on_paths;
    use super::*;
    use crate::signal::net::paths::sample;
    use crate::ui::fixture::{draw as drawn, draw_buffer};

    /// The colours of a row's upper and lower halves, inside the frame.
    fn halves(b: &Buffer, row: u16) -> (Vec<Color>, Vec<Color>) {
        let xs = 1 + GUTTER..b.area.width - 1;
        let of = |x| (b[(x, 1 + row)].fg, b[(x, 1 + row)].bg);
        xs.map(of).unzip()
    }

    fn lit(half: &[Color], theme: &crate::Theme) -> usize {
        half.iter().filter(|c| **c != theme.diff_none).count()
    }

    /// The path steps in the last second alone: the top half of the top row
    /// is lit both ways, and the one under it is dark, within its noise.
    #[test]
    fn the_newest_second_is_on_top_and_what_noise_allows_is_dark() {
        let theme = crate::Theme::sdr();
        let p = sample(20, |s| if s < 19.0 { 0.3 } else { 2.5 }, |_| true);
        let b = draw_buffer(NetWifiPathMapPanel, 100, 16, &on_paths(p));
        let (now, before) = halves(&b, 0);
        assert!(lit(&now, &theme) > 60, "{}", lit(&now, &theme));
        assert!(lit(&before, &theme) < 15, "{}", lit(&before, &theme));
        // Orange has more red than blue, and blue the other way.
        let red = |c: &&Color| matches!(c, Color::Rgb(r, _, b) if r > b);
        let more = now.iter().filter(red).count();
        assert!(more > 15 && more < 85, "{more} stronger");
    }

    #[test]
    fn a_missed_second_is_hatched_and_not_dark() {
        let theme = crate::Theme::sdr();
        let p = sample(20, |_| 0.3, |s| !(18.0..19.0).contains(&s));
        let b = draw_buffer(NetWifiPathMapPanel, 100, 16, &on_paths(p));
        let (_, missed) = halves(&b, 0);
        let hatch = missed.iter().filter(|c| **c == theme.border_dim).count();
        assert_eq!(hatch, missed.len() / 2, "every other column");
    }

    #[test]
    fn only_what_is_held_against_the_picture_is_drawn() {
        let m = on_paths(sample(3, |_| 0.3, |_| true));
        let l = drawn(NetWifiPathMapPanel, 100, 16, &m).join("\n");
        assert!(
            l.contains("keeping a picture") && l.contains("3 s of 5"),
            "{l}"
        );
        // Kept at 5 s: seven seconds since, four rows.
        let m = on_paths(sample(12, |_| 0.3, |_| true));
        let l = drawn(NetWifiPathMapPanel, 100, 16, &m);
        let rows = l.iter().filter(|r| r.contains('\u{2580}')).count();
        assert_eq!(rows, 4, "{l:#?}");
    }

    #[test]
    fn each_silence_has_its_plate() {
        let said = |m: &SdrMetrics| drawn(NetWifiPathMapPanel, 100, 16, m).join("\n");
        let gone = on_paths(sample(30, |_| 0.3, |s| s < 15.0));
        let l = said(&gone);
        assert!(
            l.contains("ROUTER NOT READ") && l.contains("too weak to read."),
            "{l}"
        );
        let empty = |listened_s| {
            on_paths(crate::state::paths::Paths {
                listened_s,
                ..Default::default()
            })
        };
        assert!(said(&empty(3.0)).contains("LISTENING"));
        let l = said(&empty(12.0));
        assert!(l.contains("NO 802.11b BEACON"), "{l}");
        assert!(
            l.contains("beacons in OFDM is not read yet."),
            "whole:\n{l}"
        );
        let mut m = on_paths(sample(12, |_| 0.3, |_| true));
        m.net.mode = crate::state::NetMode::Survey;
        assert!(said(&m).contains("NOT LOCKED ON A CHANNEL"));
    }
}

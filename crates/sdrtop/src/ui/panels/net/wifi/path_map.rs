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
use crate::ui::panel::{FeedSpan, Panel, PanelChrome, Staleness};
use crate::ui::picture::{Canvas, Rows};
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
    // In steps too fine to see, so that a picture has colours enough.
    let k = (db.abs() / FULL_DB).min(1.0).sqrt();
    lerp_color(theme.diff_none, full, (k * 48.0).round() / 48.0)
}

/// One second's colour at column `x` of `width`; `half` alternates the
/// hatch from one second to the next.
fn colour(s: &PathSecond, x: u16, width: u16, half: usize, theme: &crate::Theme) -> Color {
    hatched(s, x, width, usize::from(x) + half, theme)
}

/// The same with where the hatch stands given: lit where `hatch` is even.
fn hatched(s: &PathSecond, x: u16, width: u16, hatch: usize, theme: &crate::Theme) -> Color {
    let tones = s.since.as_ref().map(|s| &s.tones);
    match tones.and_then(|t| between(t, usize::from(x), usize::from(width))) {
        Some((db, sigma)) => shade(db, sigma, theme),
        None if hatch.is_multiple_of(2) => theme.border_dim,
        None => theme.diff_none,
    }
}

fn draw(buf: &mut Buffer, area: Rect, state: &crate::ui::View<'_>, theme: &crate::Theme) {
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
    let held = p
        .seconds
        .iter()
        .rev()
        .take_while(|s| s.at >= from)
        .map(|s| &**s);
    let held: Vec<&PathSecond> = held.collect();
    let plot = Rect::new(x0, area.y, width, rows);
    let grain = state.canvas().and_then(|c| Some((c, c.grain(plot)?)));
    let layout = grain.map_or(Rows::HALVES, |(_, (_, dot))| {
        Rows::pixels((dot * 4.0) as u16)
    });
    let shown = held.len().min(layout.over(rows));
    for ago in (0..shown).step_by(10) {
        // The cell the second begins in.
        let r = (ago * layout.row() / layout.cell()) as u16;
        let said = match ago {
            0 => "   now".to_string(),
            _ => format!("{:>4} s", format!("-{ago}")),
        };
        put(buf, area.x, area.y + r, &said, label, area);
    }
    if let Some((canvas, (dot, _))) = grain {
        let across = (f64::from(width) * 2.0 * dot) as u16;
        picture(buf, plot, &held[..shown], (layout, across), canvas, theme);
        return;
    }
    for (r, pair) in (0..rows).zip(held.chunks(2)) {
        for x in 0..width {
            let cell = &mut buf[(x0 + x, area.y + r)];
            cell.set_char('\u{2580}');
            cell.set_fg(colour(pair[0], x, width, 0, theme));
            if let Some(lower) = pair.get(1) {
                cell.set_bg(colour(lower, x, width, 1, theme));
            }
        }
    }
}

/// The seconds in pixels, a value to each one across.
fn picture(
    buf: &mut Buffer,
    plot: Rect,
    held: &[&PathSecond],
    (layout, across): (Rows, u16),
    canvas: &Canvas,
    theme: &crate::Theme,
) {
    let down = usize::from(plot.height) * layout.cell();
    let thick = layout.row();
    let (x, y) = ([0.0, f64::from(across) - 1.0], [down as f64 - 1.0, 0.0]);
    canvas.plot(buf, plot, x, y, |ink| {
        for (i, second) in held.iter().enumerate() {
            let top = i * thick;
            let (top, bottom) = (top as f64, (top + thick - 1).min(down - 1) as f64);
            // The hatch is as wide as a second is thick.
            let of = |x: u16| {
                let hatch = usize::from(x) / thick + i;
                hatched(second, x, across, hatch, theme)
            };
            let mut from = 0;
            for x in 1..=across {
                if x == across || of(x) != of(from) {
                    let ends = (f64::from(from), f64::from(x - 1));
                    ink.block((ends.0, top), (ends.1, bottom), of(from));
                    from = x;
                }
            }
        }
    });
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
    use crate::state::SdrMetrics;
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

    /// In pixels a second is a quarter of a row, and the labels say so.
    #[test]
    fn in_pixels_the_seconds_are_labelled_where_they_are() {
        let m = on_paths(sample(
            60,
            |s| if s < 40.0 { 0.3 } else { 2.5 },
            |s| s < 50.0 || s > 53.0,
        ));
        let (pixels, places) = crate::ui::fixture::on_canvas(NetWifiPathMapPanel, 100, 16, &m);
        assert_eq!(places.len(), 1);
        let row = |y: u16| -> String { (0..100).map(|x| pixels[(x, y)].symbol()).collect() };
        assert!(row(1).contains("now"), "{}", row(1));
        // Ten seconds of four pixels each: 40, in the third row of 17.
        assert!(row(3).contains("-10 s"), "{}", row(3));
        assert!(row(5).contains("-20 s"), "{}", row(5));
        assert!((0..16).all(|y| !row(y).contains('\u{2580}')));
        assert!(row(14).contains("stronger"), "{}", row(14));
    }
}

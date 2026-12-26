// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! `NetWifiPathPanel` - the way from one router to the antenna, tone by
//! tone: how strong each of 42 tones arrived over the last second against
//! their mean, with its 1 sigma behind the line.
//!
//! **It is the whole way**, both radios' filters in it, and not the room
//! alone: what moves in it is told by the panels beside it. A second with no
//! beacon has no line, never the last one's.
//!
//! What the three panels of the view share is here: the megahertz axis, a
//! value between two tones, and why there is no path.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{channel_silence, locked, put, Silence};
use crate::engine::view::wifi::{no_path, router_words, NoPath};
use crate::signal::wifi::dsss::path::{tone_hz, TONES};
use crate::state::paths::Level;
use crate::state::SdrMetrics;
use crate::ui::panel::{FeedSpan, Panel, PanelChrome, Staleness};
use crate::ui::picture::{faded, Canvas};
use crate::ui::widgets::dots::Dots;

pub struct NetWifiPathPanel;

/// Under this many columns the card has no column of its own, and stands on
/// top in two lines and its strip.
pub(super) const CARD_FROM: u16 = 130;

/// From this many rows a narrow screen has room for all three panels.
pub(super) const TALL: u16 = 38;

/// The columns the scale takes at the left of every plot here.
pub(super) const GUTTER: u16 = 7;

/// The plot's scale in dB, bottom and top: a filter's edge and an echo's
/// deepest fade are in it.
const SCALE: (f64, f64) = (-24.0, 6.0);

/// The plot's edges either side of the centre, in MHz: the tones' own.
const EDGE_MHZ: f64 = 7.0;

/// Why there is no path on screen, with the key that helps.
pub(super) fn path_silence(state: &SdrMetrics) -> Option<Silence> {
    if let Some(s) = channel_silence(state, "Paths") {
        return Some(s);
    }
    let none = no_path(state)?;
    let step = vec![("\u{2190} \u{2192}", true), (" step the channel.", false)];
    let (head, keys) = match none {
        NoPath::Listening => ("LISTENING", vec![("A few seconds.", false)]),
        NoPath::Silent(_) => (
            "ROUTER NOT READ",
            vec![("n", true), (" follows the next one.", false)],
        ),
        _ => ("NO 802.11b BEACON", step),
    };
    Some(Silence {
        head,
        why: format!("{}.", none.why()),
        keys,
        line: "no path is measured",
        card: head,
    })
}

/// What stands between two tones at column `at` of `width`: a straight line
/// from one to the other, and nothing where either has no value.
pub(super) fn between(
    tones: &[Option<Level>; TONES],
    at: usize,
    width: usize,
) -> Option<(f64, f64)> {
    let mhz = EDGE_MHZ * (2.0 * at as f64 / (width.max(2) - 1) as f64 - 1.0);
    let place = |i: usize| tone_hz(i) / 1e6;
    let i = (0..TONES - 1).rev().find(|&i| place(i) <= mhz + 1e-9)?;
    let (a, b) = (tones[i]?, tones[i + 1]?);
    let k = ((mhz - place(i)) / (place(i + 1) - place(i))).clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| f64::from(a) + f64::from(b - a) * k;
    Some((mix(a.0, b.0), mix(a.1, b.1)))
}

/// Megahertz from the channel's centre, under a plot at `x0` `width` wide.
pub(super) fn mhz_axis(
    buf: &mut Buffer,
    area: Rect,
    x0: u16,
    width: u16,
    y: u16,
    theme: &crate::Theme,
) {
    let step = if width > 100 { 1 } else { 2 };
    for mhz in (-6..=6).step_by(step) {
        let (text, back) = match mhz {
            0 => ("0 MHz".to_string(), 0.0),
            _ => (format!("{mhz:+}"), 1.0),
        };
        let share = (f64::from(mhz) + EDGE_MHZ) / (2.0 * EDGE_MHZ);
        let x = f64::from(x0) + share * f64::from(width.saturating_sub(1)) - back;
        let label = Style::default().fg(theme.label);
        put(buf, x.round() as u16, y, &text, label, area);
    }
}

fn draw(buf: &mut Buffer, area: Rect, state: &crate::ui::View<'_>, theme: &crate::Theme) {
    if area.width <= GUTTER + 2 || area.height < 2 {
        return;
    }
    let label = Style::default().fg(theme.label);
    let dim = Style::default().fg(theme.border_dim);
    let (lo, hi) = SCALE;
    let rows = area.height - 1;
    let width = area.width - GUTTER;
    let row = |db: f64| (hi - db) / (hi - lo) * (f64::from(rows) * 4.0 - 1.0);
    for db in [0, -10, -20] {
        let y = area.y + (row(f64::from(db)) / 4.0) as u16;
        put(buf, area.x, y, &format!("{db:>3} dB"), label, area);
        for x in (0..width).step_by(4) {
            put(buf, area.x + GUTTER + x, y, "\u{b7}", dim, area);
        }
    }
    let x0 = area.x + GUTTER;
    mhz_axis(buf, area, x0, width, area.bottom() - 1, theme);
    if path_silence(state).is_some() {
        return;
    }
    let Some(levels) = &state.net.wifi.paths.levels else {
        let y = area.y + rows / 2;
        put(buf, x0 + 2, y, "no beacon in the last second", label, area);
        return;
    };
    let plot = Rect::new(x0, area.y, width, rows);
    if state
        .canvas()
        .is_some_and(|c| picture(buf, plot, levels, c, theme))
    {
        return;
    }
    let mut dots = Dots::parted(usize::from(width), usize::from(rows));
    let across = dots.width();
    let mut line = Vec::with_capacity(across);
    let mut pieces = Vec::new();
    for x in 0..across {
        let Some((db, sigma)) = between(levels, x, across) else {
            pieces.push(std::mem::take(&mut line));
            continue;
        };
        for y in row(db + sigma).round() as i64..=row(db - sigma).round() as i64 {
            dots.set(x as i64, y, 1, theme.label);
        }
        line.push((x as f64, row(db)));
    }
    pieces.push(line);
    for piece in pieces.into_iter().filter(|p| !p.is_empty()) {
        dots.curve(piece, None, 3, theme.net_wifi);
    }
    dots.render(buf, plot);
}

/// The same in pixels: the band of 1 sigma, the rules and the line, a value to
/// each pixel across.
fn picture(
    buf: &mut Buffer,
    plot: Rect,
    levels: &[Option<Level>; TONES],
    canvas: &Canvas,
    theme: &crate::Theme,
) -> bool {
    let (Some((grain, _)), Some(paper)) = (canvas.grain(plot), canvas.paper()) else {
        return false;
    };
    let across = (f64::from(plot.width) * 2.0 * grain) as usize;
    let x = [0.0, across as f64 - 1.0];
    canvas.plot(buf, plot, x, [SCALE.0, SCALE.1], |ink| {
        // What is off the scale is left out, not drawn along its edge.
        let on = |&(db, _): &(f64, f64)| (SCALE.0..=SCALE.1).contains(&db);
        let at = |x: usize| {
            let level = between(levels, x, across).filter(on);
            level.map(|(db, sigma)| (x as f64, db, sigma))
        };
        for (x, db, sigma) in (0..across).filter_map(at) {
            ink.block((x, db - sigma), (x, db + sigma), faded(theme.label, paper));
        }
        for db in [0.0, -10.0, -20.0] {
            for x in (0..across).step_by(12) {
                let x = x as f64;
                ink.line((x, db), (x + 2.0, db), theme.border_dim);
            }
        }
        for x in 1..across {
            if let (Some((x0, a, _)), Some((x1, b, _))) = (at(x - 1), at(x)) {
                ink.line((x0, a), (x1, b), theme.net_wifi);
            }
        }
    })
}

impl Panel for NetWifiPathPanel {
    fn name(&self) -> &'static str {
        "net_wifi_path"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 6)
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        Some(if column >= 24 { column * 2 / 5 } else { 6 })
    }

    /// On a screen both narrow and short the map has the rows: how far each
    /// tone is from the picture says more there than where it stands.
    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= CARD_FROM || screen.height >= TALL
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Path")
            .stale_when(Staleness::NotStreaming)
            .tag_if(true, state.net.mode.into())
            .counts_from_feed(FeedSpan::Session)
            .shows_addresses()
            .suffix(whose(state))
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

/// Whose path it is, as the address mode shows a router, which of how many,
/// and where. Empty with nobody followed.
pub(super) fn whose(state: &SdrMetrics) -> String {
    let p = &state.net.wifi.paths;
    let (Some(n), Some(ch)) = (p.network(), locked(state)) else {
        return String::new();
    };
    let at = p.networks.iter().position(|o| o.bssid == n.bssid);
    format!(
        " \u{b7} {} \u{b7} {} of {} \u{b7} channel {ch}",
        router_words(state, n),
        at.map_or(1, |i| i + 1),
        p.networks.len(),
    )
}

pub(super) fn bold(color: ratatui::style::Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

/// The Paths view on channel 11, streaming, `paths` what its worker left.
#[cfg(test)]
pub(super) fn on_paths(paths: crate::state::paths::Paths) -> SdrMetrics {
    let mut m = SdrMetrics::fixture().streaming();
    m.show_view("wifi_room", "wifi_paths");
    m.radio.frequency = 2_462_000_000;
    m.radio.config_sample_rate = 20e6;
    m.net.wifi.ran = true;
    m.net.wifi.channel = Some(11);
    m.net.mode = crate::state::NetMode::Lock;
    for n in &paths.networks {
        m.net.address_book.number(n.bssid);
    }
    m.net.wifi.paths = paths;
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::net::paths::sample;
    use crate::ui::fixture::draw as drawn;

    fn text(m: &SdrMetrics) -> String {
        drawn(NetWifiPathPanel, 100, 12, m).join("\n")
    }

    fn dots(s: &str) -> usize {
        s.chars()
            .filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))
            .count()
    }

    #[test]
    fn the_response_is_drawn_with_whose_it_is() {
        let l = text(&on_paths(sample(12, |_| 0.3, |_| true)));
        assert!(
            l.contains("Workbench \u{b7} 1 of 2 \u{b7} channel 11"),
            "{l}"
        );
        assert!(l.contains("0 dB") && l.contains("0 MHz"), "{l}");
        assert!(dots(&l) > 80, "a line from edge to edge:\n{l}");
    }

    /// The router fell silent: no line, though the last one was good.
    #[test]
    fn a_second_with_no_beacon_has_no_line() {
        let l = text(&on_paths(sample(20, |_| 0.3, |s| s < 17.0)));
        assert!(l.contains("no beacon in the last second"), "{l}");
        assert_eq!(dots(&l), 0, "{l}");
    }

    /// A straight line between two tones, exact on one, nothing beside a
    /// tone with no value.
    #[test]
    fn between_two_tones_is_a_straight_line() {
        let mut t = [Some((0.0f32, 0.1f32)); TONES];
        t[1] = Some((3.0, 0.1));
        assert_eq!(between(&t, 0, 43).unwrap().0, 0.0);
        // Tones lie a third of a megahertz apart, over 14: 43 columns put
        // one on each, the centre's own missing.
        assert!((between(&t, 1, 43).unwrap().0 - 3.0).abs() < 1e-6);
        assert!((between(&t, 1, 85).unwrap().0 - 1.5).abs() < 1e-6);
        t[1] = None;
        assert_eq!(between(&t, 1, 85), None);
    }

    fn screen(m: &SdrMetrics, w: u16, h: u16) -> String {
        let none = std::collections::HashMap::new();
        let (mut engine, _) = crate::app::App::build_ui("wifi_paths", &none, None, true);
        engine.set_preset("wifi_paths");
        let theme = crate::Theme::sdr();
        let size = ratatui::backend::TestBackend::new(w, h);
        let mut t = ratatui::Terminal::new(size).unwrap();
        t.draw(|f| engine.draw(f, &crate::ui::View::of(m), &theme))
            .unwrap();
        let b = t.backend().buffer();
        let row = |y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>();
        (0..h).map(row).collect::<Vec<_>>().join("\n")
    }

    /// Every size shows the figure and what it is of, the difference, the
    /// strip's and the map's axes, and the log the keys answer in.
    #[test]
    fn nothing_is_cut_at_the_three_sizes() {
        let m = on_paths(sample(40, |_| 0.3, |_| true));
        for (w, h) in [(191, 41), (152, 32), (100, 30)] {
            let l = screen(&m, w, h);
            for said in [
                "Workbench \u{b7} 1 of 2 \u{b7} channel 11",
                "STEADY NOW",
                "\u{d7} noise over the last 5 s",
                "noise alone",
                "-40 s",
                "Against the kept picture",
                "0 MHz",
                "hatched: not measured",
                "tone SNR",
                "49 of 49 due in 5 s",
                "LOG",
            ] {
                assert!(l.contains(said), "{w} x {h}, no '{said}':\n{l}");
            }
            let map = l.lines().filter(|r| r.contains("\u{2580}\u{2580}")).count();
            assert!(map >= 4, "{w} x {h}: {map} rows of map:\n{l}");
            assert_eq!(l.contains(" Path "), w >= CARD_FROM, "{w} x {h}:\n{l}");
            assert_eq!(l.contains("k anew"), w >= CARD_FROM, "{w} x {h}:\n{l}");
        }
    }

    #[test]
    fn a_masked_name_is_nowhere_on_screen() {
        let mut m = on_paths(sample(40, |_| 0.3, |_| true));
        for (w, h) in [(191, 41), (100, 30)] {
            m.net.address_display = crate::state::AddressDisplay::Full;
            assert!(screen(&m, w, h).contains("Workbench"));
            m.net.address_display = crate::state::AddressDisplay::Masked;
            let l = screen(&m, w, h);
            for told in ["Workbench", "02:00:00", "00:01"] {
                assert!(!l.contains(told), "'{told}' on screen:\n{l}");
            }
            assert!(l.contains("name, 9 chars"), "{l}");
        }
    }

    /// The line is a picture and the scale beside and under it is not.
    #[test]
    fn in_pixels_the_scale_stays() {
        let m = on_paths(sample(12, |_| 0.3, |_| true));
        let (pixels, places) = crate::ui::fixture::on_canvas(NetWifiPathPanel, 100, 12, &m);
        assert_eq!(places.len(), 1);
        let l: String = pixels.content.iter().map(|c| c.symbol()).collect();
        assert_eq!(dots(&l), 0, "{l}");
        for words in ["0 dB", "0 MHz", "1 of 2 \u{b7} channel 11"] {
            assert!(l.contains(words), "{words}: {l}");
        }
        let silent = on_paths(sample(20, |_| 0.3, |s| s < 17.0));
        let (_, places) = crate::ui::fixture::on_canvas(NetWifiPathPanel, 100, 12, &silent);
        assert!(places.is_empty(), "no beacon, no picture");
    }
}

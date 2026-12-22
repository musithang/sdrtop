// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Paths view's card: how much the path is changing now, over the last
//! minute, and how far it is from the picture that was kept.
//!
//! **The figure is about now and the difference about since**: a path that
//! changed once and stayed is steady now and far from the picture, and the
//! card says the two apart. Now is in units of what noise alone would give,
//! so 1 is a path that stays, whatever the router's strength.
//!
//! On a wide screen it is a column ([`NetWifiPathCardPanel`]); on a narrow
//! one two lines and the strip, on top ([`NetWifiPathLinePanel`]).

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    Frame,
};

use super::path::{bold, path_silence, whose, CARD_FROM, GUTTER, TALL};
use super::put;
use crate::engine::view::wifi::no_figure;
use crate::state::paths::{PathSecond, Paths, Picture, CHANGING_OVER, WINDOW_S};
use crate::state::SdrMetrics;
use crate::ui::panel::{FeedSpan, Panel, PanelChrome, Staleness};
use crate::ui::widgets::bigdigits;

pub struct NetWifiPathCardPanel;
pub struct NetWifiPathLinePanel;

/// The card's columns, its frame included.
const CARD_WIDTH: u16 = 46;

/// Where a field's value stands, after its label.
const VALUE_AT: u16 = 17;

/// The rows the card's figures need: the big one, the strip at its lowest,
/// and the two blocks of three under their heads.
const FIGURES: u16 = 3 + 4 + 4 + 4;

/// The strip's span, a column a second or more, and its log scale.
const STRIP_S: f64 = 60.0;
const STRIP: (f64, f64) = (0.7, 14.0);

fn over(v: f64) -> String {
    format!("{v:.1}")
}

/// `text` in lines of at most `width`, broken between words.
fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + word.chars().count() <= width => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// What the figure says of now, and its ink. Of now only: a path that
/// changed once and stayed is steady, and the map shows how far it is.
fn said(s: &PathSecond, theme: &crate::Theme) -> Option<(&'static str, Color)> {
    s.changing().map(|changing| match changing {
        true => ("CHANGING NOW", theme.status_warn),
        false => ("STEADY NOW", theme.status_ok),
    })
}

/// What stands where the figure would.
fn head(p: &Paths) -> &'static str {
    if (p.seconds.len() as f64) < WINDOW_S {
        "MEASURING"
    } else {
        "NOT MEASURED"
    }
}

/// The figure over the last minute, a second at a time, on a log scale:
/// a second with no figure is left empty.
fn strip(buf: &mut Buffer, area: Rect, p: &Paths, theme: &crate::Theme) {
    if area.height < 3 || area.width <= GUTTER + 4 {
        return;
    }
    let label = Style::default().fg(theme.label);
    let dim = Style::default().fg(theme.border_dim);
    let (rows, width, x0) = (area.height - 1, area.width - GUTTER, area.x + GUTTER);
    let (lo, hi) = (STRIP.0.ln(), STRIP.1.ln());
    let eighths = |v: f64| ((v.ln() - lo) / (hi - lo)).clamp(0.0, 1.0) * f64::from(rows) * 8.0;
    let marks: &[f64] = if rows >= 5 {
        &[1.0, 3.0, 10.0]
    } else {
        &[1.0, 10.0]
    };
    for &v in marks {
        let y = area.y + rows - 1 - ((eighths(v) / 8.0) as u16).min(rows - 1);
        put(buf, area.x, y, &format!("{v:>4.0} \u{d7}"), label, area);
        for x in (0..width).step_by(2) {
            put(buf, x0 + x, y, "\u{b7}", dim, area);
        }
    }
    let foot = area.bottom() - 1;
    let times: &[u16] = if width > 70 {
        &[60, 50, 40, 30, 20, 10]
    } else {
        &[60, 40, 20]
    };
    for &ago in times {
        let x = (STRIP_S - f64::from(ago)) / STRIP_S * f64::from(width);
        put(buf, x0 + x as u16, foot, &format!("-{ago} s"), label, area);
    }
    put(buf, area.right() - 3, foot, "now", label, area);
    for x in 0..width {
        let ago = STRIP_S * (1.0 - (f64::from(x) + 0.5) / f64::from(width));
        let back = ago as usize;
        let second = p.seconds.len().checked_sub(1 + back);
        let Some(second) = second.map(|i| &p.seconds[i]) else {
            continue;
        };
        let Some(v) = second.over_noise else {
            continue;
        };
        let ink = said(second, theme).map_or(theme.value, |(_, ink)| ink);
        // One eighth at the least: a figure under the scale is a figure.
        let tall = (eighths(v).round() as u16).max(1);
        for r in 0..rows {
            let here = tall.saturating_sub(8 * r).min(8);
            if here == 0 {
                break;
            }
            let c = [
                '\u{2581}', '\u{2582}', '\u{2583}', '\u{2584}', '\u{2585}', '\u{2586}', '\u{2587}',
                '\u{2588}',
            ][usize::from(here) - 1];
            let ink = Style::default().fg(ink);
            put(
                buf,
                x0 + x,
                area.y + rows - 1 - r,
                &c.to_string(),
                ink,
                area,
            );
        }
    }
}

fn field(buf: &mut Buffer, area: Rect, y: u16, name: &str, said: &str, theme: &crate::Theme) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    put(buf, area.x + 1, y, name, label, area);
    put(buf, area.x + VALUE_AT, y, said, value, area);
}

/// How long ago the picture was kept, or how far along it is.
fn kept(p: &Paths) -> String {
    match p.picture {
        Some(Picture::Kept { at, .. }) => {
            let now = p.seconds.back().map_or(at, |s| s.at + 1);
            format!("{} s ago", now.saturating_sub(at))
        }
        Some(Picture::Taking { seconds, .. }) => format!("being kept, {seconds} s"),
        None => "none".to_string(),
    }
}

/// The last second's difference and noise, in dB of the picture's power.
fn since(last: Option<&PathSecond>) -> Option<(String, String)> {
    let s = last?.since.as_ref()?;
    let db = |v: f64| format!("{v:.0} dB");
    Some((db(s.change_db), db(s.noise_db)))
}

fn beacons(p: &Paths) -> String {
    let Some(n) = p.network() else {
        return "\u{2013}".to_string();
    };
    match n.due() {
        Some(due) => format!("{} of {due:.0} due in {WINDOW_S:.0} s", n.beacons),
        None => format!("{} in {WINDOW_S:.0} s", n.beacons),
    }
}

fn card(buf: &mut Buffer, area: Rect, state: &SdrMetrics, theme: &crate::Theme) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    if let Some(s) = path_silence(state) {
        put(
            buf,
            area.x + 1,
            area.y,
            s.card,
            bold(theme.status_warn),
            area,
        );
        put(buf, area.x + 1, area.y + 1, &s.keys_text(), label, area);
        return;
    }
    let p = &state.net.wifi.paths;
    let last = p.seconds.back().map(|s| s.as_ref());
    let mut y = area.y;
    let now = last.and_then(|s| s.over_noise.zip(said(s, theme)));
    match now {
        Some((v, (word, ink))) => {
            let digits = over(v);
            let mut end = area.x;
            for r in 0..3 {
                let row: Vec<&str> = digits.chars().map(|c| bigdigits::glyph(c)[r]).collect();
                let at = y + r as u16;
                end = put(buf, area.x + 1, at, &row.join(" "), bold(theme.value), area);
            }
            put(buf, end + 2, y, word, bold(ink), area);
            let over = format!("\u{d7} noise over the last {WINDOW_S:.0} s");
            put(buf, end + 2, y + 1, &over, value, area);
            let steady = format!("steady up to {CHANGING_OVER}");
            put(buf, end + 2, y + 2, &steady, label, area);
        }
        None => {
            put(buf, area.x + 1, y, head(p), bold(theme.value), area);
            let room = usize::from(area.width.saturating_sub(2));
            for (i, l) in wrapped(&no_figure(p), room).iter().take(2).enumerate() {
                put(buf, area.x + 1, y + 1 + i as u16, l, label, area);
            }
        }
    }
    // What a short screen gives up, in order: the closing words, the empty
    // rows between the blocks, the strip's height. Never a figure.
    let spare = area.height.saturating_sub(FIGURES);
    let gaps = spare.min(3);
    let words = spare >= 6;
    let tall = 4 + (spare - gaps - if words { 3 } else { 0 }).min(4);
    y += 3 + u16::from(gaps > 0);
    let at = Rect::new(area.x, y, area.width, tall).intersection(area);
    strip(buf, at, p, theme);
    y += tall + u16::from(gaps > 1);

    put(
        buf,
        area.x + 1,
        y,
        "SINCE THE KEPT PICTURE",
        bold(theme.label),
        area,
    );
    let (change, noise) = since(last).unwrap_or(("\u{2013}".into(), "\u{2013}".into()));
    let change = match since(last) {
        Some(_) => format!("{change} of its power"),
        None => change,
    };
    field(buf, area, y + 1, "difference", &change, theme);
    field(buf, area, y + 2, "noise alone", &noise, theme);
    let kept = kept(p);
    field(buf, area, y + 3, "kept", &kept, theme);
    let x = area.x + VALUE_AT + kept.chars().count() as u16 + 2;
    let x = put(buf, x, y + 3, "k", bold(theme.value_hi), area);
    put(buf, x, y + 3, " anew", label, area);
    y += 4 + u16::from(gaps > 2);

    put(buf, area.x + 1, y, "THIS PATH", bold(theme.label), area);
    field(buf, area, y + 1, "beacons", &beacons(p), theme);
    let snr = last.and_then(|s| s.tone_snr_db);
    let snr = snr.map_or("\u{2013}".to_string(), |v| format!("{v:.0} dB"));
    field(buf, area, y + 2, "tone SNR", &snr, theme);
    field(buf, area, y + 3, "tells apart", "echoes over 70 ns", theme);
    if !words {
        return;
    }
    y += 5;
    for l in [
        "The whole way from router to antenna,",
        "with both radios' filters in it.",
    ] {
        put(buf, area.x + 1, y, l, label, area);
        y += 1;
    }
}

fn lines(buf: &mut Buffer, area: Rect, state: &SdrMetrics, theme: &crate::Theme) {
    let label = Style::default().fg(theme.label);
    if let Some(s) = path_silence(state) {
        put(
            buf,
            area.x + 1,
            area.y,
            s.card,
            bold(theme.status_warn),
            area,
        );
        return;
    }
    let p = &state.net.wifi.paths;
    let last = p.seconds.back().map(|s| s.as_ref());
    let now = last.and_then(|s| s.over_noise.zip(said(s, theme)));
    match now {
        Some((v, (word, ink))) => {
            let x = put(buf, area.x + 1, area.y, word, bold(ink), area);
            let figure = format!("{} \u{d7} noise", over(v));
            let x = put(buf, x + 2, area.y, &figure, bold(theme.value), area);
            let rest = format!(" over the last {WINDOW_S:.0} s, steady up to {CHANGING_OVER}");
            put(buf, x, area.y, &rest, label, area);
        }
        None => {
            let x = put(buf, area.x + 1, area.y, head(p), bold(theme.value), area);
            put(buf, x + 2, area.y, &no_figure(p), label, area);
        }
    }
    let since = match since(last) {
        Some((change, noise)) => {
            format!("since the kept picture {change}, noise alone {noise}")
        }
        None => format!("picture {}", kept(p)),
    };
    let snr = last.and_then(|s| s.tone_snr_db);
    let snr = snr.map_or(String::new(), |v| format!(" \u{b7} tone SNR {v:.0} dB"));
    let second = format!("{since} \u{b7} {}{snr}", beacons(p));
    put(buf, area.x + 1, area.y + 1, &second, label, area);
    let below = Rect {
        y: area.y + 2,
        height: area.height.saturating_sub(2),
        ..area
    };
    strip(buf, below, p, theme);
}

fn chrome(state: &SdrMetrics) -> PanelChrome {
    PanelChrome::new("Change")
        .stale_when(Staleness::NotStreaming)
        .tag_if(true, state.net.mode.into())
        .counts_from_feed(FeedSpan::Session)
}

impl Panel for NetWifiPathCardPanel {
    fn name(&self) -> &'static str {
        "net_wifi_path_card"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (CARD_WIDTH, FIGURES + 2)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= CARD_FROM { CARD_WIDTH } else { 0 })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        chrome(state)
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        card(f.buffer_mut(), inner, state, theme);
    }
}

impl Panel for NetWifiPathLinePanel {
    fn name(&self) -> &'static str {
        "net_wifi_path_line"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 7)
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width < CARD_FROM
    }

    /// A row less on a short screen, where the map under it has few.
    fn preferred_height(&self, _width: u16, state: &crate::ui::View<'_>) -> u16 {
        if state.ui.screen_rows >= TALL {
            8
        } else {
            7
        }
    }

    /// It names the router: on a short screen the Path panel, which names
    /// it too, is not drawn.
    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        chrome(state).shows_addresses().suffix(whose(state))
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        lines(f.buffer_mut(), inner, state, theme);
    }
}

#[cfg(test)]
mod tests {
    use super::super::path::on_paths;
    use super::*;
    use crate::signal::net::paths::sample;
    use crate::ui::fixture::{draw, draw_buffer};

    fn card_of(m: &SdrMetrics) -> String {
        draw(NetWifiPathCardPanel, CARD_WIDTH, 32, m).join("\n")
    }

    fn line_of(m: &SdrMetrics) -> String {
        draw(NetWifiPathLinePanel, 100, 8, m).join("\n")
    }

    /// Everything the card says, whole at its one width.
    #[test]
    fn the_card_says_now_and_since_apart() {
        let m = on_paths(sample(47, |_| 0.3, |_| true));
        let l = card_of(&m);
        for said in [
            "STEADY NOW",
            "\u{d7} noise over the last 5 s",
            "steady up to 1.35",
            "SINCE THE KEPT PICTURE",
            "dB of its power",
            "42 s ago  k anew",
            "49 of 49 due in 5 s",
            "tone SNR",
            "echoes over 70 ns",
            "The whole way from router to antenna,",
            "with both radios' filters in it.",
        ] {
            assert!(l.contains(said), "no '{said}':\n{l}");
        }
        assert!(l.contains('\u{2586}') || l.contains('\u{2587}'), "{l}");
        // A short screen's card keeps every figure and gives up the words.
        let l = draw(NetWifiPathCardPanel, CARD_WIDTH, FIGURES + 2, &m).join("\n");
        for said in [
            "STEADY NOW",
            "steady up to",
            "difference",
            "k anew",
            "over 70 ns",
        ] {
            assert!(l.contains(said), "no '{said}':\n{l}");
        }
        assert!(!l.contains("The whole way"), "{l}");
        let l = line_of(&m);
        for said in ["STEADY NOW", "\u{d7} noise", "noise alone", "tone SNR"] {
            assert!(l.contains(said), "no '{said}':\n{l}");
        }
    }

    /// A router just gone has no figure: the last one does not stand.
    #[test]
    fn a_router_just_gone_leaves_no_figure() {
        let m = on_paths(sample(24, |_| 0.3, |s| s < 18.0));
        for l in [card_of(&m), line_of(&m)] {
            assert!(l.contains("NOT MEASURED"), "{l}");
            assert!(
                l.contains("0 beacons read of 49 due in the last 5 s"),
                "{l}"
            );
            assert!(!l.contains("CHANGING") && !l.contains("STEADY"), "{l}");
        }
        let m = on_paths(sample(2, |_| 0.3, |_| true));
        assert!(card_of(&m).contains("MEASURING"));
        assert!(card_of(&m).contains("being kept, 2 s"));
    }

    /// The strip is tall where the path changed and empty where there was no
    /// figure.
    #[test]
    fn the_strip_is_empty_where_nothing_was_measured() {
        let turn = |s: f64| if s > 40.0 { 4.0 * s } else { 0.3 };
        let m = on_paths(sample(60, turn, |s| !(20.0..30.0).contains(&s)));
        let l = draw(NetWifiPathLinePanel, 60 + GUTTER + 2, 10, &m);
        let row = |r: usize| {
            l[r].chars()
                .skip(1 + usize::from(GUTTER))
                .collect::<Vec<_>>()
        };
        let floor = row(7);
        assert!(
            floor[25..29].iter().all(|c| " \u{b7}".contains(*c)),
            "{l:#?}"
        );
        assert!(!" \u{b7}".contains(floor[15]) && !" \u{b7}".contains(floor[36]));
        assert_eq!(floor[55], '\u{2588}', "{l:#?}");
        assert!(row(4)[36] == ' ' || row(4)[36] == '\u{b7}', "{l:#?}");
        assert!(!" \u{b7}".contains(row(4)[55]), "{l:#?}");
    }

    /// The word follows the figure back to steady, and the strip keeps what
    /// each second was: stepped once and stayed is steady now.
    #[test]
    fn the_word_is_of_now_and_the_strip_of_each_second() {
        let theme = crate::Theme::sdr();
        let walked = |s: f64| {
            if (10.0..20.0).contains(&s) {
                4.0 * s
            } else {
                1.0
            }
        };
        let l = card_of(&on_paths(sample(20, walked, |_| true)));
        assert!(l.contains("CHANGING NOW") && !l.contains("STEADY"), "{l}");
        let m = on_paths(sample(40, walked, |_| true));
        for l in [card_of(&m), line_of(&m)] {
            assert!(l.contains("STEADY NOW") && !l.contains("CHANGING"), "{l}");
        }
        let b = draw_buffer(NetWifiPathLinePanel, 60 + GUTTER + 2, 10, &m);
        let ink = |ago: u16| b[(1 + GUTTER + 60 - ago, 7)].fg;
        assert_eq!(ink(2), theme.status_ok);
        assert_eq!(ink(24), theme.status_warn);
    }

    #[test]
    fn words_wrap_between_themselves() {
        assert_eq!(wrapped("one two three", 7), ["one two", "three"]);
    }
}

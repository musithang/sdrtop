// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The top panel while a warning holds: how long it still does as the big
//! number, what it is and where it is for, and the message to play.
//!
//! **The time is the message's.** The weather may outlast it, and another
//! message may take its place, so nothing here says the danger is over.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};

use super::alerts::{at_words, name};
use super::whole;
use crate::engine::view::noaa::{Alert, AlertHeader, AlertPlace};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;
use crate::ui::panels::radio::watch::mmss;

/// The time left as the big number, and its unit.
pub(super) fn left(h: &AlertHeader, now: i64) -> (String, &'static str) {
    let s = h
        .holds_until_unix_ms
        .value()
        .map_or(0, |&t| (t - now).max(0) / 1000);
    if s < 3600 {
        (format!("{}:{:02}", s / 60, s % 60), "left")
    } else {
        (format!("{}:{:02}", s / 3600, s % 3600 / 60), "h left")
    }
}

/// A place by its name, or by its number where the list has none.
fn place(p: &AlertPlace) -> String {
    let part = p.part.value().map_or(String::new(), |p| format!("{p} "));
    match (p.county.value(), p.state.value()) {
        (Some(county), _) => format!("{part}{county}"),
        (None, Some(state)) if p.code.ends_with("000") => format!("{part}all of {state}"),
        _ => format!("area {}", p.code),
    }
}

/// The title's words after the panel's name.
pub(super) fn suffix(a: &Alert, more: usize) -> String {
    let on =
        a.on.first()
            .map_or(String::new(), |c| format!(" · channel {}", c.number));
    let from = a
        .header
        .value()
        .map_or(String::new(), |h| format!(" · from {}", h.sender));
    let more = match more {
        0 => String::new(),
        n => format!(" · {n} more in force"),
    };
    format!("{on}{from}{more}")
}

/// Everything right of the big number, from `(x, y)` to `area`'s right edge.
pub(super) fn face(
    buf: &mut Buffer,
    area: Rect,
    (x, y): (u16, u16),
    full: bool,
    (a, h): (&Alert, &AlertHeader),
    now: i64,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let key = Style::default().fg(theme.border_accent);
    let crit = Style::default().fg(theme.status_crit);
    let bold = |s: Style| s.add_modifier(Modifier::BOLD);
    let room = |x: u16| usize::from(area.right().saturating_sub(x));

    let chip = format!(" {} ", name(a).to_uppercase());
    let after = put(
        buf,
        area,
        x,
        y,
        &fit(&chip, room(x)),
        bold(crit).add_modifier(Modifier::REVERSED),
    );
    let names: Vec<String> = h.places.iter().map(place).collect();
    let (px, py) = if full { (after + 2, y) } else { (x, y + 1) };
    let words = whole(&names, room(px), "places");
    put(buf, area, px, py, &words, bold(value));

    // From when it was sent to when it lets go, what is left of it lit.
    if let (Some(&from), Some(&to)) = (h.issued_unix_ms.value(), h.holds_until_unix_ms.value()) {
        let by = y + 2;
        let bx = put(buf, area, x, by, &at_words(from, now), label) + 1;
        let until = at_words(to, now);
        let tail = until.chars().count() + 1;
        let cells = room(bx).saturating_sub(tail).min(60) as u16;
        let gone = (now - from) as f64 / (to - from).max(1) as f64;
        let gone = (gone.clamp(0.0, 1.0) * f64::from(cells)).round() as u16;
        for k in 0..cells {
            let (sym, style) = if k < gone {
                ("·", Style::default().fg(theme.stale))
            } else {
                ("█", crit)
            };
            put(buf, area, bx + k, by, sym, style);
        }
        put(buf, area, bx + cells + 1, by, &until, bold(value));
    }

    let Some(best) = a.on.first() else {
        return;
    };
    let mut items = vec![("[P]", format!("play it ({})", mmss(best.sound_s)))];
    if full {
        let agreed = match best.agreed.value() {
            Some(n) if *n >= 2 => format!("{n} copies of it agree"),
            Some(1) => "one copy of it read".to_string(),
            _ => "read from its copies together".to_string(),
        };
        let mut words = format!("heard on channel {}, {agreed}", best.number);
        if best.end == "lasting" {
            words.push_str(", being read out now");
        }
        if best.gap {
            words.push_str(", with a gap in it");
        }
        put(buf, area, x, y + 3, &fit(&words, room(x)), label);
        items.push(("", format!("[{}] listen there", best.number)));
        items.push(("[Bksp]", "put it aside".to_string()));
        let words = "The message holds until then; the weather may last longer. Keep a certified receiver too.";
        put(buf, area, x, y + 5, &fit(words, room(x)), label);
    } else {
        items.push(("[Bksp]", "aside".to_string()));
    }
    let ky = if full { y + 4 } else { y + 3 };
    let mut kx = x;
    for (k, words) in items {
        let (k, words) = match words.split_once("] ") {
            Some((digit, rest)) => (format!("{digit}]"), rest.to_string()),
            None => (k.to_string(), words),
        };
        if room(kx) < k.chars().count() + 1 + words.chars().count() {
            break;
        }
        kx = put(buf, area, kx, ky, &k, key) + 1;
        kx = put(buf, area, kx, ky, &words, value) + 3;
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::{alerted, ui, warned};
    use super::super::NoaaNowPanel;
    use crate::ui::fixture::draw_view;
    use crate::ui::View;

    fn screen(m: &crate::state::SdrMetrics, u: &crate::ui::UiState, h: u16) -> String {
        draw_view(NoaaNowPanel, u.screen_cols, h, &View::new(m, u)).join("\n")
    }

    #[test]
    fn a_warning_in_force_takes_the_panel_and_says_how_long_and_where() {
        let t = screen(&warned(), &ui(191, 41), 9);
        for words in [
            "TORNADO WARNING",
            "Marshall · Peoria · Tazewell · Woodford",
            "from KILX/NWS",
            "1 more in force",
            "[P] play it (1:14)",
            "[4] listen there",
            "[Bksp] put it aside",
            "2 copies of it agree",
            "left",
            "VOL",
        ] {
            assert!(t.contains(words), "{words}:\n{t}");
        }
        assert!(!t.contains("WXJ71") && !t.contains("MHz  "), "{t}");
    }

    #[test]
    fn a_small_screen_says_it_whole_too() {
        let t = screen(&warned(), &ui(100, 30), 6);
        for words in ["TORNADO WARNING", "Marshall", "[P] play it", "[Bksp]"] {
            assert!(t.contains(words), "{words}:\n{t}");
        }
    }

    /// A test, a watch and a warning whose time is up leave the channel's
    /// own face alone.
    #[test]
    fn nothing_less_than_a_warning_in_force_takes_it() {
        let t = screen(&alerted(), &ui(191, 41), 9);
        assert!(t.contains("WXJ71") && t.contains("channel 4 of 7"), "{t}");
    }

    #[test]
    fn put_aside_it_stays_so_until_a_newer_one() {
        let m = warned();
        let mut u = ui(191, 41);
        let newest = m.alerts.list()[0].id;
        u.noaa_put_by = Some(newest);
        assert!(screen(&m, &u, 9).contains("WXJ71"));
        // The host's clock went back in between: newer is newer all the same.
        let mut again = m.alerts.list()[0].clone();
        let read = again.message.as_mut().unwrap();
        read.text = read.text.replace("KILX", "KLOT");
        m.alerts
            .begin(3, 162_475_000, again.heard_s - 600.0, again.message, 2);
        assert!(screen(&m, &u, 9).contains("TORNADO WARNING"));
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! IN THE WAY: how much of what flew past was heard each way, and from how
//! high up at least half is. Never what stands there: a house, a hill and a
//! wall of the room are the same silence.

use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

use super::{at, night, not_yet, Inks, Stand};
use crate::engine::view::castaway::{against, Against, WAY_NAMES};
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawayWaysPanel(pub Stand);

/// The head and the eight ways: all of them or none, for a way left out would
/// read as one there is nothing to say of.
const ROWS: u16 = 9;

/// A cell filled from the left, by eighths.
const EIGHTHS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];

impl Panel for CastawayWaysPanel {
    fn name(&self) -> &'static str {
        match self.0 {
            Stand::Aside => "castaway_ways",
            Stand::Under => "castaway_ways_under",
        }
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 8)
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        // Under the others in a low column it has its rows before they do.
        super::rows(column)
            .filter(|_| self.0 == Stand::Aside)
            .or((22..33).contains(&column).then_some(ROWS + 2))
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        Some(if screen >= super::WIDE { 45 } else { 47 })
    }

    fn shown_on(&self, screen: Rect) -> bool {
        self.0.on(screen)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = super::chrome("In the way");
        match &state.castaway.view.against {
            Some(k) => chrome.suffix(format!(" · since {}", k.when)),
            None => chrome,
        }
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let buf = f.buffer_mut();
        let inks = Inks::of(theme);
        let night = night(state);
        let Some(ways) = night.ways.value() else {
            let why = "needs the place first. What is heard until then is kept, and placed \
                       afterwards.";
            not_yet(buf, inner, "not yet", why, &inks);
            return;
        };
        if inner.height < ROWS {
            at(
                buf,
                inner,
                1,
                0,
                "too few rows for the eight ways",
                inks.quiet,
            );
            return;
        }
        let right = inner.width.saturating_sub(1);
        if let Some(a) = against(&state.castaway) {
            changes(buf, inner, &a, theme);
            return;
        }
        at(buf, inner, 5, 0, "heard, 9 to 60° up", inks.quiet);
        at(
            buf,
            inner,
            right.saturating_sub(9),
            0,
            "half from",
            inks.quiet,
        );
        let room = inner.width.saturating_sub(21);
        for (y, way) in (1..).zip(ways) {
            at(buf, inner, 1, y, way.way, inks.strong);
            let Some(share) = way.share.value() else {
                at(buf, inner, 5, y, "nobody has flown there yet", inks.quiet);
                continue;
            };
            bar(buf, inner, (y, room), *share, theme);
            let percent = format!("{:3.0}%", share * 100.0);
            at(buf, inner, 5 + room + 1, y, &percent, inks.value);
            let (from, ink) = match way.half_from_deg.value() {
                Some(d) => (format!("{d:.0}° up"), inks.value),
                // At no height, or none three passes have crossed: not told apart.
                None => ("\u{2013}".into(), inks.quiet),
            };
            let x = right.saturating_sub(from.chars().count() as u16);
            at(buf, inner, x, y, &from, ink);
        }
        if inner.height >= 10 {
            at(
                buf,
                inner,
                1,
                9,
                "What stands there is not known.",
                inks.quiet,
            );
        }
    }
}

fn bar(buf: &mut Buffer, inner: Rect, (y, room): (u16, u16), share: f64, theme: &crate::Theme) {
    let eighths = (share * f64::from(room) * 8.0).round() as u16;
    let ink = Style::default()
        .fg(theme.border_default)
        .bg(theme.diff_none);
    for x in 0..room {
        let full = eighths.saturating_sub(x * 8).min(8);
        let ch = if full == 8 {
            '█'
        } else {
            EIGHTHS[usize::from(full)]
        };
        at(buf, inner, 5 + x, y, &ch.to_string(), ink);
    }
}

/// The share now, and what it has changed by since the kept sky: strong only
/// where it is more than a window that never moved differs by.
fn changes(buf: &mut Buffer, inner: Rect, a: &Against, theme: &crate::Theme) {
    let inks = Inks::of(theme);
    let right = inner.width.saturating_sub(1);
    if a.ways.iter().all(Option::is_none) {
        let why = "three hours of listening, now and in the sky that was kept, and passes both \
                   have.";
        not_yet(buf, inner, "not to be compared yet: it takes", why, &inks);
        return;
    }
    at(buf, inner, 5, 0, "heard, where both know", inks.quiet);
    at(buf, inner, right.saturating_sub(6), 0, "change", inks.quiet);
    let room = inner.width.saturating_sub(21);
    for (y, (way, shares)) in (1..).zip(WAY_NAMES.iter().zip(a.ways)) {
        at(buf, inner, 1, y, way, inks.strong);
        let Some((now, then)) = shares else {
            at(buf, inner, 5, y, "not both know this side", inks.quiet);
            continue;
        };
        bar(buf, inner, (y, room), now, theme);
        let percent = format!("{:3.0}%", now * 100.0);
        at(buf, inner, 5 + room + 1, y, &percent, inks.value);
        let points = match ((now - then) * 100.0).round() as i32 {
            0 => "0".into(),
            by => format!("{by:+}"),
        };
        let sure = (now - then).abs() > a.doubt;
        let ink = if sure { inks.hi } else { inks.quiet };
        let x = right.saturating_sub(points.chars().count() as u16);
        at(buf, inner, x, y, &points, ink);
    }
    if inner.height > ROWS {
        let foot = format!("Up to {:.0} points may be chance.", a.doubt * 100.0);
        at(buf, inner, 1, ROWS, &foot, inks.quiet);
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn it_shows_every_way_or_none() {
        let (m, _clock) = sample::after(3.0);
        let low = draw(CastawayWaysPanel(Stand::Under), 48, 8, &m).join("\n");
        assert!(low.contains("too few rows") && !low.contains('%'), "{low}");
        let all = draw(CastawayWaysPanel(Stand::Under), 48, 11, &m).join("\n");
        assert_eq!(all.matches('%').count(), 8, "{all}");
    }

    #[test]
    fn what_stands_there_is_never_named() {
        let (m, _clock) = sample::after(3.0);
        let lines = draw(CastawayWaysPanel(Stand::Aside), 47, 12, &m);
        let text = lines.join("\n");
        assert!(text.contains("What stands there is not known."), "{text}");
        for guess in ["house", "wall", "building", "hill"] {
            assert!(!text.contains(guess), "{text}");
        }
        // The made-up window looks south-west.
        let row = |way: &str| {
            let head = format!("│ {way} ");
            lines.iter().find(|l| l.starts_with(&head)).unwrap()
        };
        assert!(row("SW").contains("° up"), "{text}");
        assert!(!row("NE").contains("° up"), "{text}");
    }

    /// Only what is more than chance stands out, and the panel says how much
    /// chance does.
    #[test]
    fn a_change_is_weighed_against_a_window_that_never_moved() {
        use crate::state::castaway::Kept;
        let (mut m, _clock) = sample::after(3.5);
        let mut strips = m.castaway.answer.as_ref().unwrap().strips.clone().unwrap();
        for row in &mut strips {
            // The south-west was shut then, and the west a little worse.
            row[5].heard = 0;
            row[6].heard = row[6].heard.saturating_sub(row[6].there / 5);
        }
        let kept = |listened_s| {
            Some(std::sync::Arc::new(Kept {
                file: String::new(),
                when: "2026-12-30 21:14 UTC".into(),
                listened_s,
                window: Some((130.0, 20.0)),
                strips: strips.clone(),
            }))
        };
        m.castaway.view.against = kept(12_600.0);
        let theme = crate::Theme::sdr();
        let buf = crate::ui::fixture::draw_buffer(CastawayWaysPanel(Stand::Aside), 47, 12, &m);
        let ink = |row: u16| {
            let last = (1..46).rev().find(|x| buf[(*x, row)].symbol() != " ");
            buf[(last.unwrap(), row)].fg
        };
        // Under the frame and the head: N is row 2, so SW 7 and W 8.
        assert_eq!(ink(7), theme.value_hi);
        assert_eq!(ink(8), theme.label);
        let text = draw(CastawayWaysPanel(Stand::Aside), 47, 12, &m).join("\n");
        assert!(text.contains("since 2026-12-30 21:14 UTC"), "{text}");
        assert!(text.contains("Up to 35 points may be chance."), "{text}");
        let window = draw(super::super::CastawayWindowPanel(Stand::Aside), 47, 12, &m).join("\n");
        assert!(window.contains("was 130° SE"), "{window}");
        assert!(window.contains("clockwise"), "{window}");
        // An hour is not enough to say.
        m.castaway.view.against = kept(3600.0);
        let text = draw(CastawayWaysPanel(Stand::Aside), 47, 12, &m).join("\n");
        assert!(
            text.contains("three hours") && !text.contains('%'),
            "{text}"
        );
    }
}

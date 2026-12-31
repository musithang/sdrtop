// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! OVERHEAD NOW: the satellites that are up, by the orbits worked out from
//! their own calls, and the next to rise. Those not heard yet have no orbit
//! and cannot be told of, and until all are known it says so.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{at, night, not_yet, short, sky::way, Inks};
use crate::engine::view::castaway::FLEET;
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawayOverheadPanel;

impl Panel for CastawayOverheadPanel {
    fn name(&self) -> &'static str {
        "castaway_overhead"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (48, 6)
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::WIDE
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = super::chrome("Overhead now");
        match night(state).overhead.value() {
            Some(up) => chrome.suffix(format!(" {}", up.len())),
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
        let Some(up) = night.overhead.value() else {
            not_yet(
                buf,
                inner,
                "not yet",
                "not known before the place is.",
                &inks,
            );
            return;
        };
        at(
            buf,
            inner,
            1,
            0,
            "       where       up     away   heard",
            inks.quiet,
        );
        // Three rows are for the next to rise, whoever is up.
        let room = usize::from(inner.height.saturating_sub(4)).max(1);
        let mut y = 1;
        let first = super::sky::pointed_at(up, state.castaway.view.selected);
        for u in up.iter().take(room) {
            let ink = if Some(u.satellite) == first {
                inks.hi
            } else if u.heard_ago_s < 20.0 {
                Style::default().fg(theme.border_focused)
            } else {
                inks.quiet
            };
            // Longer ago than a pass takes, it was another pass.
            let heard = if u.heard_ago_s > 900.0 {
                "not yet".into()
            } else if u.heard_ago_s < 120.0 {
                format!("{:.0} s ago", u.heard_ago_s)
            } else {
                format!("{:.0} min ago", u.heard_ago_s / 60.0)
            };
            let row = format!(
                "SV {:<3} {}  {:3.0}°  {:5.0} km  {heard}",
                u.satellite,
                way(u.bearing_deg),
                u.elevation_deg,
                u.range_km,
            );
            at(buf, inner, 1, y, &row, ink);
            if Some(u.satellite) == state.castaway.view.selected {
                at(buf, inner, 0, y, "▸", inks.hi);
            }
            y += 1;
        }
        let known = night.satellites_known;
        let next = if known >= FLEET {
            "next".to_string()
        } else {
            format!("next, of the {known} it knows so far")
        };
        at(buf, inner, 1, y, &next, inks.quiet);
        let rises = night.next.value().map_or(&[][..], |v| v);
        for (i, r) in rises.iter().enumerate() {
            y += 1;
            if y >= inner.height {
                break;
            }
            let row = format!(
                "SV {:<3} {}  to {:2.0}°  in {}",
                r.satellite,
                way(r.bearing_deg),
                r.top_deg,
                short(r.in_s),
            );
            let ink = if i == 0 { inks.value } else { inks.quiet };
            at(buf, inner, 1, y, &row, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn next_says_it_knows_only_some_until_all_66() {
        let (m, _clock) = sample::after(1.0);
        let text = draw(CastawayOverheadPanel, 48, 10, &m).join("\n");
        assert!(text.contains("it knows so far"), "{text}");
        let (m, _clock) = sample::after(12.0);
        assert_eq!(
            m.castaway.answer.as_ref().unwrap().solution.orbits.len(),
            66
        );
        let text = draw(CastawayOverheadPanel, 48, 10, &m).join("\n");
        assert!(text.contains("next") && !text.contains("so far"), "{text}");
        assert!(text.contains(" in "), "{text}");
    }
}

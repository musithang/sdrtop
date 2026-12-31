// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! ITS PASSES: when the followed satellite comes again, the pass on the
//! screen, and those before it with the share of each that was heard.

use ratatui::{layout::Rect, Frame};

use super::{at, followed, long, not_yet, until, Inks};
use crate::geo::sphere::compass;
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawayPassesPanel;

impl Panel for CastawayPassesPanel {
    fn name(&self) -> &'static str {
        "castaway_passes"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (46, 6)
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        // The first to give way.
        Some(if screen >= super::WIDE { 52 } else { 0 })
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::WIDE
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        super::chrome("Its passes")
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
        let Some(s) = followed(state) else {
            not_yet(buf, inner, "none", "no satellite is followed.", &inks);
            return;
        };
        let to = |deg: f64, bearing: f64| format!("to {deg:2.0}° {:<3}", compass(bearing));
        let next = match s.next.value() {
            Some(n) => format!(
                "in {:<13} {}  for {}",
                until(n.in_s),
                to(n.highest_deg, n.highest_at_deg),
                long(n.lasts_s)
            ),
            None => s.next.absent().unwrap_or_default().to_string(),
        };
        at(buf, inner, 1, 0, "next", inks.quiet);
        at(buf, inner, 7, 0, &next, inks.value);
        if let Some(p) = s.pass.value() {
            let (name, when) = if p.sets_in_s > 0.0 {
                ("now", "up".to_string())
            } else {
                ("last", format!("{} ago", long(p.rose_ago_s)))
            };
            let line = format!(
                "{when:<16} {}  {} calls",
                to(p.highest_deg, p.highest_at_deg),
                p.calls.len()
            );
            at(buf, inner, 1, 1, name, inks.quiet);
            at(buf, inner, 7, 1, &line, inks.hi);
        }
        at(buf, inner, 1, 3, "before that", inks.quiet);
        let earlier = s.earlier.value().map_or(&[][..], Vec::as_slice);
        if earlier.is_empty() {
            at(buf, inner, 7, 4, "none since listening began", inks.quiet);
        }
        let rows = usize::from(inner.height.saturating_sub(4));
        for (y, e) in (4..).zip(earlier.iter().take(rows)) {
            let heard = if e.heard > 0.0 {
                format!("heard {:.0}%", (e.heard * 100.0).max(1.0))
            } else {
                "not heard".into()
            };
            let ago = format!("{} ago", long(e.ago_s));
            let line = format!("{ago:<16} {}  {heard}", to(e.highest_deg, e.highest_at_deg));
            at(buf, inner, 7, y, &line, inks.value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn the_next_pass_and_those_before_are_told() {
        let (m, _clock) = sample::following(4.0);
        let text = draw(CastawayPassesPanel, 52, 12, &m).join("\n");
        assert!(
            text.contains("next   in ") || text.contains("next  in "),
            "{text}"
        );
        assert!(
            text.contains(" calls") && text.contains("before that"),
            "{text}"
        );
    }
}

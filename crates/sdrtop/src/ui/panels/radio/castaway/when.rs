// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! WHEN: the time the satellites tell, and how far off this computer's clock
//! is by it. Until they have told it, why not.

use ratatui::{layout::Rect, Frame};

use super::place::lowered;
use super::{at, night, not_yet, short, wrap, Inks};
use crate::engine::view::castaway::Time;
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawayWhenPanel;

/// The screen width from which it has room in the panorama's row.
const IN_A_ROW: u16 = super::WIDE + 30;

/// Whether the panel stands on a screen this wide. Where it does not, the
/// time is told under the place.
pub(super) fn stands(state: &crate::ui::View<'_>, width: u16) -> bool {
    let row = state.ui.active_preset == super::PANORAMA;
    width >= if row { IN_A_ROW } else { super::WIDE }
}

impl Panel for CastawayWhenPanel {
    fn name(&self) -> &'static str {
        "castaway_when"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (24, 6)
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        // The first to give way.
        Some(if screen >= IN_A_ROW { 24 } else { 0 })
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::WIDE
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("When")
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
        let Some(t) = night.time.value() else {
            let why = night.time.absent().unwrap_or_default();
            return not_yet(buf, inner, "not yet", why, &inks);
        };
        let area = lowered(inner, 8);
        let (day, clock) = said(t.unix_s);
        at(buf, area, 1, 0, &format!("{clock} UTC"), inks.hi);
        at(buf, area, 1, 1, &day, inks.value);
        at(buf, area, 1, 2, &within(t.within_s), inks.strong);
        let from = format!("SV {}, {} ago", t.satellite, short(t.heard_ago_s));
        let width = usize::from(area.width.saturating_sub(2));
        let computer = wrap(&computer(t), width);
        for (y, line) in (3 + u16::from(area.height > 6)..).zip(&computer) {
            at(buf, area, 1, y, line, inks.value);
        }
        let last = 4 + u16::from(area.height > 6) + computer.len() as u16;
        at(
            buf,
            area,
            1,
            last.min(area.height.max(1) - 1),
            &from,
            inks.quiet,
        );
    }
}

/// The day and the time of day, UTC.
fn said(unix_s: f64) -> (String, String) {
    let text = crate::export::provenance::iso8601(unix_s.floor() as i64);
    let (day, clock) = text.split_once('T').unwrap_or((&text, ""));
    (day.into(), clock.trim_end_matches('Z').into())
}

/// How far off it may be, never smaller than it is known.
fn within(s: f64) -> String {
    format!("± {:.1} s", (s * 10.0 - 1e-6).ceil() / 10.0)
}

/// The time in a line.
pub(super) fn line(t: &Time) -> String {
    format!("{} UTC  {}", said(t.unix_s).1, within(t.within_s))
}

/// What this computer's own clock is worth by it.
fn computer(t: &Time) -> String {
    let off = t.computer_ahead_s;
    if off.abs() > 86_400.0 {
        let (day, clock) = said(t.unix_s + off);
        return format!("the computer says {day} {clock}: one of the two is wrong");
    }
    if off.abs() <= t.within_s {
        return "the computer agrees".into();
    }
    let way = if off > 0.0 { "ahead" } else { "behind" };
    if off.abs() < 60.0 {
        format!("computer {:.1} s {way}", off.abs())
    } else {
        format!("computer {} {way}", short(off.abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn it_says_the_time_and_how_far_off_the_computer_is() {
        let (mut m, _clock) = sample::after(2.0);
        sample::tell(&mut m, 0.4);
        let text = draw(CastawayWhenPanel, 24, 12, &m).join("\n");
        for part in [
            "21:14:07 UTC",
            "2027-01-16",
            "± 0.1 s",
            "computer 0.4 s",
            "behind",
            "SV 46, 12 s ago",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        sample::tell(&mut m, -0.05);
        let text = draw(CastawayWhenPanel, 24, 12, &m).join("\n");
        assert!(text.contains("the computer agrees"), "{text}");
    }

    #[test]
    fn a_clock_a_day_off_shows_both() {
        let (mut m, _clock) = sample::after(2.0);
        sample::tell(&mut m, 2.0 * 86_400.0);
        let text = draw(CastawayWhenPanel, 24, 12, &m).join("\n");
        for part in ["2027-01-16", "2027-01-14", "one of the two is"] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }

    #[test]
    fn nothing_is_cut_at_any_height() {
        let (mut m, _clock) = sample::after(2.0);
        sample::tell(&mut m, 0.4);
        for h in 8..16 {
            let text = draw(CastawayWhenPanel, 28, h, &m).join("\n");
            assert!(
                text.contains("behind") && text.contains("SV 46"),
                "{h}: {text}"
            );
        }
        m.castaway.telling = Default::default();
        let text = draw(CastawayWhenPanel, 28, 12, &m).join("\n");
        assert!(
            text.contains("not yet") && text.contains("heard yet"),
            "{text}"
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! IT SAYS: the followed satellite's calls, the newest first, with all that a
//! ring call says to everybody. It names either a beam and the ground under
//! that, or the satellite's own place and height. Whom it calls is not read.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{at, followed, not_yet, satellite::over, Inks};
use crate::engine::view::satellite::CallSaid;
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawaySaysPanel;

impl Panel for CastawaySaysPanel {
    fn name(&self) -> &'static str {
        "castaway_says"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (50, 6)
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        Some(if screen >= super::WIDE {
            screen - 46 - 52
        } else {
            screen - 46
        })
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::BESIDE
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        super::chrome("It says").suffix(" · to everybody")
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
        let calls = followed(state)
            .and_then(|s| Some(s.pass.value()?.calls.clone()))
            .unwrap_or_default();
        let Some(last) = calls.last() else {
            not_yet(
                buf,
                inner,
                "nothing yet",
                "no call of this pass was heard.",
                &inks,
            );
            return;
        };
        let head = "        ago   from      over               height   level";
        at(buf, inner, 1, 0, head, inks.quiet);
        let rows = usize::from(inner.height.saturating_sub(2));
        for (y, c) in (1..).zip(calls.iter().rev().take(rows)) {
            let ink = match (y, c.beam) {
                (1, _) => inks.hi,
                (_, Some(_)) => Style::default().fg(theme.value),
                _ => inks.quiet,
            };
            at(buf, inner, 1, y, &row(c), ink);
        }
        at(buf, inner, 1, inner.height - 1, &beacon(last), inks.quiet);
    }
}

/// A call in a line.
fn row(c: &CallSaid) -> String {
    let from = match c.beam {
        Some(b) => format!("beam {b:<2}"),
        None => "itself ".into(),
    };
    let height = c
        .height_km
        .map_or("     -".into(), |h| format!("{h:3.0} km"));
    let level = c.level_db.map_or("    -".into(), |l| format!("{l:2.0} dB"));
    format!(
        "{:>11}   {from}   {}   {height}   {level}",
        super::short(c.ago_s),
        over(c.latitude_deg, c.longitude_deg)
    )
}

/// What a call says of the beam's two channels.
fn beacon(c: &CallSaid) -> String {
    match (c.again_in_s, c.broadcast_slot, c.broadcast_sub_band) {
        (Some(again), Some(slot), Some(band)) => {
            format!("each beam again in {again:.2} s · broadcast: slot {slot}, sub-band {band}")
        }
        _ => "level and broadcast channel: not in this recording".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn a_call_shows_a_beam_or_a_height_never_both() {
        let (m, _clock) = sample::following(3.0);
        let lines = draw(CastawaySaysPanel, 92, 12, &m);
        let calls: Vec<&String> = lines.iter().filter(|l| l.contains(" dB")).collect();
        assert!(calls.len() >= 5, "{lines:#?}");
        for l in &calls {
            assert_ne!(l.contains("beam "), l.contains(" km"), "{l}");
        }
        assert!(calls.iter().any(|l| l.contains("beam ")));
        assert!(calls.iter().any(|l| l.contains("itself")));
        let text = lines.join("\n");
        assert!(text.contains("again in 4.32 s"), "{text}");
        assert!(text.contains("slot 1, sub-band 17"), "{text}");
    }

    #[test]
    fn what_a_recording_does_not_say_is_said_to_be_missing() {
        let (mut m, _clock) = sample::following(3.0);
        for pass in m.castaway.passes.values_mut() {
            for c in std::sync::Arc::make_mut(pass) {
                (c.level_db, c.beacon) = (None, None);
            }
        }
        let text = draw(CastawaySaysPanel, 92, 12, &m).join("\n");
        assert!(text.contains("not in this recording"), "{text}");
        assert!(!text.contains(" dB"), "{text}");
    }
}

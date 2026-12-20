// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ADS-B screen's four panels, and what they share.
//!
//! - [`sky`]: the horizon unrolled, every aircraft where to look for it.
//! - [`passes`]: a lane each, when each comes closest and how high, the
//!   forecast labelled as one.
//! - [`map`]: north up, the station in the middle, the rings and airports.
//! - [`card`]: the chosen aircraft, every field with its age.
//!
//! All four read the same readings ([`aircraft`]) and the same choice
//! (`state.adsb.view.selected`), so no two can be about different aircraft.

pub mod card;
pub mod map;
pub mod passes;
pub mod sky;

pub use card::AdsbCardPanel;
pub use map::AdsbMapPanel;
pub use passes::AdsbPassesPanel;
pub use sky::AdsbSkyPanel;

use ratatui::{layout::Rect, style::Style, text::Span, widgets::Paragraph, Frame};

use crate::engine::view::adsb::{Adsb, Aircraft, Plane};
use crate::engine::view::{Clock, Group};

/// The body width from which the card stands beside the passes.
pub(crate) const CARD_FROM: u16 = 150;
/// The body width from which the map stands beside them too.
pub(crate) const MAP_FROM: u16 = 185;

/// The engine's aircraft, as of [`clock`].
pub(crate) fn aircraft(state: &crate::ui::View<'_>) -> Group<Aircraft> {
    crate::engine::view::adsb::aircraft(state, clock())
}

/// The aircraft chosen, while it is still heard: the choice by address, so
/// it survives the list's reordering.
pub(crate) fn selected(state: &crate::ui::View<'_>) -> Option<Plane> {
    let at = state.adsb.view.selected?;
    aircraft(state)
        .readings
        .aircraft
        .into_iter()
        .find(|p| p.address() == at)
}

/// The engine's receiver summary, as of [`clock`].
pub(crate) fn receiver(state: &crate::ui::View<'_>) -> Group<Adsb> {
    crate::engine::view::adsb::adsb(state, clock())
}

/// Now, or in a test the moment its sample is of: the sun is placed by the
/// wall clock.
pub(crate) fn clock() -> Clock {
    #[cfg(test)]
    if let Some(at) = CLOCK.with(std::cell::Cell::get) {
        return Clock {
            now: std::time::Instant::now(),
            unix_ms: at,
        };
    }
    Clock::now()
}

#[cfg(test)]
thread_local! {
    /// The wall clock a test's sample is of.
    pub(crate) static CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Why nothing is shown, when it is not the sky's fault: the radio stopped,
/// or tuned where ADS-B is not read. `None` while it is listening.
pub(crate) fn not_listening(state: &crate::ui::View<'_>) -> Option<String> {
    if !state.radio.hw_streaming {
        return Some("RX is stopped.".into());
    }
    let (_, detail) = crate::engine::view::adsb::readiness(state.adsb.readiness);
    detail.map(|d| {
        let mut d = d;
        if let Some(first) = d.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        format!("{d}.")
    })
}

/// One quiet line at the top of `area`.
pub(crate) fn say(f: &mut Frame, area: Rect, text: &str, theme: &crate::Theme) {
    f.render_widget(
        Paragraph::new(Span::styled(
            format!(" {text}"),
            Style::default().fg(theme.label),
        )),
        area,
    );
}

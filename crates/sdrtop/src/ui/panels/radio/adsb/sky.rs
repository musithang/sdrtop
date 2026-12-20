// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SKY: the horizon unrolled. Across, the bearing from the station, the
//! middle facing the way `←` and `→` turned it; up, the elevation, squeezed
//! toward the zenith so the low sky, where nearly every aircraft is, has the
//! rows. Each aircraft is drawn where to look for it.
//!
//! Its height comes from the width: 17 rows on a wide screen, 13 below.

use ratatui::{layout::Rect, Frame};

use crate::ui::panel::{Panel, PanelChrome, Staleness};

pub struct AdsbSkyPanel;

impl Panel for AdsbSkyPanel {
    fn name(&self) -> &'static str {
        "adsb_sky"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 8)
    }

    fn preferred_height(&self, available_width: u16, _state: &crate::ui::View<'_>) -> u16 {
        height(available_width)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let r = super::receiver(state).readings;
        PanelChrome::new("Sky")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(" {} aircraft · {} placed", r.tracked, r.placed))
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        if let Some(why) = super::not_listening(state) {
            super::say(f, inner, &why, theme);
        }
    }
}

/// Rows from the width: 15 rows of sky and its frame on a wide screen, 11
/// below.
pub(crate) fn height(width: u16) -> u16 {
    if width >= super::CARD_FROM {
        17
    } else {
        13
    }
}

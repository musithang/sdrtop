// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! PASSES: a lane each, five minutes back to ten ahead. The bar is the
//! elevation on the SKY's scale: heard, bright; forecast, dim and labelled
//! as the forecast it is. Ordered by when each comes closest.

use ratatui::{layout::Rect, Frame};

use crate::ui::panel::{Panel, PanelChrome, Staleness};

pub struct AdsbPassesPanel;

impl Panel for AdsbPassesPanel {
    fn name(&self) -> &'static str {
        "adsb_passes"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 6)
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Passes").stale_when(Staleness::NotStreaming)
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

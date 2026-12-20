// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! MAP: north up, the station in the middle, range rings and airports as
//! landmarks; gives way first on a narrow screen.

use ratatui::{layout::Rect, Frame};

use crate::ui::panel::{Panel, PanelChrome, Staleness};

pub struct AdsbMapPanel;

impl Panel for AdsbMapPanel {
    fn name(&self) -> &'static str {
        "adsb_map"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (30, 10)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body < super::MAP_FROM { 0 } else { 53 })
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Map").stale_when(Staleness::NotStreaming)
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

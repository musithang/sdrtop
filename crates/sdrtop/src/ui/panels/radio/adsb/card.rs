// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! AIRCRAFT: the chosen aircraft, where to look and how high in large
//! digits, then every field with the age of the frame that said it.

use ratatui::{layout::Rect, Frame};

use crate::ui::panel::{Panel, PanelChrome, Staleness};

pub struct AdsbCardPanel;

impl Panel for AdsbCardPanel {
    fn name(&self) -> &'static str {
        "adsb_card"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (36, 10)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body < super::CARD_FROM { 0 } else { 48 })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::new("Aircraft").stale_when(Staleness::NotStreaming);
        match super::selected(state) {
            Some(p) => chrome.suffix(format!(" {}", p.name())),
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
        if let Some(why) = super::not_listening(state) {
            super::say(f, inner, &why, theme);
        }
    }
}

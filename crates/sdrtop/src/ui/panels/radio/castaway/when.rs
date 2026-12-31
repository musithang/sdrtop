// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! WHEN: the one question the ring channel does not answer, and that it
//! does not.

use ratatui::{layout::Rect, Frame};

use super::{not_yet, Inks};
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawayWhenPanel;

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
        Some(if screen >= super::WIDE + 30 { 24 } else { 0 })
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
        _state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let why = "the ring channel carries no time. This computer has a clock, but that is \
                   not from the satellites, so it is not shown.";
        not_yet(
            f.buffer_mut(),
            inner,
            "not from here",
            why,
            &Inks::of(theme),
        );
    }
}

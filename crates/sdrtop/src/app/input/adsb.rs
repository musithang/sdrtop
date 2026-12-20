// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ADS-B screen's keys, live whenever the sky is on screen.
//!
//! **Section-scoped and declining**, as the pager's are: on any other view
//! every one of these keys goes on to what it does there. Here `↑` `↓`
//! choose an aircraft down the screen's order rather than step the gain,
//! unless a gain stage was picked with `,` `.`, which takes them back until
//! the stage is let go. `←` `→` turn the sky by an eighth, `z` steps the
//! map's range. Nothing here tunes: the screen tuned 1090 MHz on arrival.
//!
//! **The choice is an address**, not a row: the order is the next to come
//! closest first, and it changes as they fly, so a row number would jump
//! from one aircraft to another under the user's hand.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{metrics, InputCtx};
use crate::engine::view::{adsb, Clock};
use crate::state::SdrMetrics;

/// Handle `key` if the ADS-B screen is on and it is one of its own.
/// Returns whether it was.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let mut m = metrics(ctx.state);
    if !m.ui.is_adsb_section() {
        return false;
    }
    let gain_picked = m.ui.gain_stage.is_some();
    match key.code {
        KeyCode::Up | KeyCode::Down if gain_picked => return false,
        KeyCode::Up | KeyCode::Down => {
            let order = order(&m);
            m.adsb.view.step(&order, key.code == KeyCode::Down);
        }
        KeyCode::Left | KeyCode::Right => {
            let facing = m.adsb.view.turn(key.code == KeyCode::Right);
            let compass = crate::geo::sphere::compass(f64::from(facing));
            m.push_log(format!("ADS-B: the sky faces {compass}"));
        }
        KeyCode::Char('z') => {
            let km = m.adsb.view.next_range();
            m.push_log(format!("ADS-B map: {km} km to the edge"));
        }
        _ => return false,
    }
    true
}

/// The addresses in the screen's order.
fn order(m: &SdrMetrics) -> Vec<u32> {
    adsb::aircraft(m, Clock::now())
        .readings
        .aircraft
        .iter()
        .map(|p| p.address())
        .collect()
}

/// Whether the ADS-B screen is on, for the mouse.
pub(super) fn on_adsb(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.is_adsb_section()
}

/// A click on an aircraft, wherever it is drawn: it is the chosen one.
pub(super) fn choose(state: &crate::ui::Screen, address: u32) {
    metrics(state).adsb.view.selected = Some(address);
}

#[cfg(test)]
mod tests {
    use super::super::handle_key;
    use crate::config::LayoutConfig;
    use crate::ui::{self, PanelRegistry};
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    use std::collections::HashMap;

    fn press(state: &crate::ui::Screen, code: KeyCode) {
        let mut engine =
            ui::LayoutEngine::new(LayoutConfig::default_config(), PanelRegistry::new());
        let mut footer = true;
        handle_key(
            KeyEvent::from(code),
            state,
            None,
            &mut engine,
            &mut footer,
            &HashMap::new(),
        );
    }

    fn on(section: &str) -> crate::ui::Screen {
        let m = crate::ui::panels::radio::adsb::sample::busy();
        let ui = crate::ui::UiState {
            section: section.to_string(),
            ..crate::ui::UiState::default()
        };
        crate::ui::Screen::new(std::sync::Arc::new(std::sync::Mutex::new(m)), ui)
    }

    /// On the sky the arrows choose and turn, `z` steps the range.
    #[test]
    fn the_keys_work_on_the_sky() {
        let state = on(crate::signal::adsb::SECTION);
        state.lock().adsb.view.selected = None;
        let first = super::order(&state.lock())[0];
        let second = super::order(&state.lock())[1];
        press(&state, KeyCode::Down);
        assert_eq!(state.lock().adsb.view.selected, Some(second));
        press(&state, KeyCode::Up);
        assert_eq!(state.lock().adsb.view.selected, Some(first));
        press(&state, KeyCode::Right);
        assert_eq!(state.lock().adsb.view.facing_deg, 225);
        press(&state, KeyCode::Char('z'));
        assert_eq!(state.lock().adsb.view.range_km, 250);
    }

    /// A gain stage picked takes the arrows up and down back.
    #[test]
    fn a_picked_gain_stage_keeps_the_up_and_down_arrows() {
        let state = on(crate::signal::adsb::SECTION);
        state.lock().ui.gain_stage = Some(0);
        let before = state.lock().adsb.view.selected;
        press(&state, KeyCode::Down);
        assert_eq!(state.lock().adsb.view.selected, before);
    }

    /// Anywhere else they are not the sky's.
    #[test]
    fn elsewhere_they_decline() {
        let state = on("lab");
        let before = state.lock().adsb.view.selected;
        press(&state, KeyCode::Char('z'));
        press(&state, KeyCode::Down);
        let m = state.lock();
        assert_eq!(m.adsb.view.range_km, 150);
        assert_eq!(m.adsb.view.selected, before);
    }
}

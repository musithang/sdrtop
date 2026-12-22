// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Paths view's two keys: the next router, and a new picture to hold the
//! path against. Live whenever the view is on screen, as the pager's are,
//! and claimed on no other. Both are the commands a script would send.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{metrics, InputCtx};
use crate::engine::command::{Command, Reply};
use crate::state::AddressDisplay;

/// Handle `key` if the Paths view is on screen and it is one of its own.
/// Returns whether it was.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    if !metrics(ctx.state).mode.net.wifi_paths {
        return false;
    }
    let command = match key.code {
        KeyCode::Char('n') => {
            let mut m = metrics(ctx.state);
            let Some(next) = m.net.wifi.paths.next() else {
                m.push_log("Paths: no other router beacons in 802.11b here".to_string());
                return true;
            };
            let address = AddressDisplay::Full.show_with(next, false, None, None, None);
            Command::PathRouter { address }
        }
        KeyCode::Char('k') => Command::PathPicture,
        _ => return false,
    };
    let Some(core) = ctx.core else {
        metrics(ctx.state).push_log("Paths: no radio here in observer mode".to_string());
        return true;
    };
    let line = match core.apply(command) {
        Reply::Applied { detail } => format!("Paths: {detail}"),
        Reply::Refused { reason } => format!("Paths refused: {reason}"),
    };
    metrics(ctx.state).push_log(line);
    true
}

#[cfg(test)]
mod tests {
    use super::super::{handle_key, metrics};
    use crate::engine::testing::Bench;
    use crate::signal::net::paths::sample;
    use crate::state::paths::Asked;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// `view` on screen with two routers heard, and `keys` pressed; what
    /// the worker was asked and the last line of the log.
    fn pressed(view: &str, radio: bool, masked: bool, keys: &[char]) -> (Asked, String) {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        m.show_view("wifi_room", view);
        m.radio.frequency = 2_462_000_000;
        m.net.mode = crate::state::NetMode::Lock;
        m.net.wifi.ran = true;
        m.net.wifi.channel = Some(11);
        m.net.wifi.paths = sample(12, |_| 0.3, |_| true);
        for n in m.net.wifi.paths.networks.clone() {
            m.net.address_book.number(n.bssid);
        }
        if masked {
            m.net.address_display = crate::state::AddressDisplay::Masked;
        }
        let state = Arc::new(Mutex::new(m));
        let device = Arc::new(Bench::new()) as Arc<dyn crate::hardware::SdrDevice>;
        let core = crate::engine::Engine::new(Arc::clone(&state), device);
        let ui = crate::ui::UiState {
            active_preset: view.into(),
            section: "wifi_room".into(),
            ..Default::default()
        };
        let screen = crate::ui::Screen::new(state, ui);
        let (mut layout, _) = crate::app::App::build_ui(view, &HashMap::new(), None, true);
        for &c in keys {
            handle_key(
                KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
                &screen,
                radio.then_some(&core),
                &mut layout,
                &mut true,
                &HashMap::new(),
            );
        }
        let m = metrics(&screen);
        let said = m.log.back().map(|l| l.text.to_string()).unwrap_or_default();
        (m.net.wifi.paths.asked, said)
    }

    #[test]
    fn n_steps_the_network_and_k_keeps_a_new_picture() {
        let (asked, said) = pressed("wifi_paths", true, false, &['n']);
        assert_eq!(asked.network, Some([2, 0, 0, 0, 0, 2]), "{said}");
        assert!(!asked.picture);
        assert!(said.contains("Paths: "), "{said}");
        let (asked, said) = pressed("wifi_paths", true, false, &['k']);
        assert!(asked.picture && asked.network.is_none(), "{said}");
    }

    /// The address mode holds in the log too, and the step still finds it.
    #[test]
    fn a_masked_step_names_no_address() {
        let (asked, said) = pressed("wifi_paths", true, true, &['n']);
        assert_eq!(asked.network, Some([2, 0, 0, 0, 0, 2]), "{said}");
        assert!(!said.contains("02:00") && said.contains("#2"), "{said}");
    }

    #[test]
    fn elsewhere_and_with_no_radio_nothing_is_asked() {
        let (asked, _) = pressed("wifi_airtime", true, false, &['n', 'k']);
        assert!(asked.network.is_none() && !asked.picture);
        let (asked, said) = pressed("wifi_paths", false, false, &['n']);
        assert!(asked.network.is_none(), "{said}");
        assert!(said.contains("observer"), "{said}");
    }
}

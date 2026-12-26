// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The band watch's keys, and what its mouse targets do.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{listen, metrics, InputCtx};
use crate::engine::command::{Command, Reply};
use crate::engine::view::Clock;
use crate::signal::listen::settings::SquelchSetting;
use crate::signal::watch::FollowMode;

/// The spans ACTIVITY's `z` walks, seconds: five minutes, fifteen, an hour.
const SPANS_S: [u32; 3] = [300, 900, 3600];

/// Whether the band watch is the screen on show.
pub(super) fn on_watch(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.watch_band.is_some()
}

/// Send `command` and say in the log what came of it.
pub(super) fn apply(state: &crate::ui::Screen, core: &crate::engine::Engine, command: Command) {
    let reply = core.apply(command);
    let mut m = metrics(state);
    match reply {
        Reply::Applied { detail } => m.push_log(format!("Watch: {detail}")),
        Reply::Refused { reason } => m.push_log(format!("Watch refused: {reason}")),
    }
}

/// The watched band's readings as the screen has them.
fn readings(state: &crate::ui::Screen) -> crate::engine::view::watch::Watch {
    let m = metrics(state);
    crate::engine::view::watch::watch(&m, Clock::now()).readings
}

/// Follow whoever talks, or stay locked where the listener is.
pub(super) fn set_follow(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    mode: FollowMode,
) {
    apply(state, core, Command::Follow { mode });
}

/// Listen on channel `index` (from 0) of the watched band, locked there: a
/// channel chosen by hand is one the user means to stay on.
pub(super) fn listen_on(state: &crate::ui::Screen, core: &crate::engine::Engine, index: usize) {
    let Some(hz) = metrics(state)
        .ui
        .watch_band
        .and_then(|b| b.channels().get(index).map(|c| c.hz))
    else {
        return;
    };
    set_follow(state, core, FollowMode::Lock);
    listen::listen_at(state, core, hz, None, None);
}

/// Skip channel `index`, or follow it again.
pub(super) fn toggle_skip(state: &crate::ui::Screen, core: &crate::engine::Engine, index: usize) {
    let skipped = !metrics(state).watch.skipped.contains(&index);
    apply(
        state,
        core,
        Command::Skip {
            channel: index,
            skipped,
        },
    );
}

/// Listen on the code: lock here with the tone squelch at the code the
/// listened channel carries, so only that group opens it.
pub(super) fn lock_on_code(state: &crate::ui::Screen, core: &crate::engine::Engine) {
    let r = readings(state);
    let code = r
        .listened
        .value()
        .and_then(|l| r.channels.get(*l))
        .and_then(|c| c.code.value().cloned());
    let Some(code) = code else {
        metrics(state).push_log("Watch: no code is measured on this channel");
        return;
    };
    set_follow(state, core, FollowMode::Lock);
    let hz = (f64::from(code.hz) * 10.0).round() / 10.0;
    apply(
        state,
        core,
        Command::Squelch {
            setting: SquelchSetting::Tone { hz },
        },
    );
}

/// The channel the listener is on, from 0, if it is on the band.
fn listened(state: &crate::ui::Screen) -> Option<usize> {
    readings(state).listened.value().copied()
}

/// The watch's own keys, claimed only while a band is watched on screen;
/// anything else declines to the global table.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let state = ctx.state;
    let (true, Some(core)) = (on_watch(state), ctx.core) else {
        return false;
    };
    let on_activity = ctx.engine.focused_panel_name() == Some("watch_activity");
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    match key.code {
        // Shift, so a plain `f` still types a frequency.
        KeyCode::Char('f') if shift => set_follow(state, core, FollowMode::Follow),
        KeyCode::Char('l') => set_follow(state, core, FollowMode::Lock),
        KeyCode::Left | KeyCode::Right => {
            let n = metrics(state)
                .ui
                .watch_band
                .map_or(0, |b| b.channels().len());
            let to = match (listened(state), key.code == KeyCode::Right) {
                (Some(l), true) => (l + 1).min(n.saturating_sub(1)),
                (Some(l), false) => l.saturating_sub(1),
                (None, _) => 0,
            };
            listen_on(state, core, to);
        }
        KeyCode::Up | KeyCode::Down if on_activity => {
            let n = metrics(state)
                .ui
                .watch_band
                .map_or(0, |b| b.channels().len());
            let from = metrics(state).ui.watch_row;
            let row = match from {
                // The first arrow puts the cursor on the listened row.
                None => listened(state).unwrap_or(0),
                Some(r) if key.code == KeyCode::Down => (r + 1).min(n.saturating_sub(1)),
                Some(r) => r.saturating_sub(1),
            };
            metrics(state).ui.watch_row = Some(row);
        }
        KeyCode::Enter if on_activity => {
            let row = metrics(state).ui.watch_row;
            match row {
                Some(r) => listen_on(state, core, r),
                None => return false,
            }
        }
        KeyCode::Char('x') => {
            let row = metrics(state).ui.watch_row.filter(|_| on_activity);
            match row.or_else(|| listened(state)) {
                Some(r) => toggle_skip(state, core, r),
                None => metrics(state).push_log("Watch: pick a channel to skip"),
            }
        }
        KeyCode::Char('g') => lock_on_code(state, core),
        KeyCode::Char('+' | '=' | '-' | '0') => listen::volume(state, core, key.code),
        KeyCode::Char('z') => {
            let mut m = metrics(state);
            let at = SPANS_S.iter().position(|s| *s == m.ui.watch_span_s);
            m.ui.watch_span_s = SPANS_S[at.map_or(1, |i| (i + 1) % SPANS_S.len())];
        }
        // Only while the band is out of the window; otherwise `o` is what
        // it is everywhere else.
        KeyCode::Char('o') if readings(state).outside_window => {
            let band = metrics(state).ui.watch_band;
            if let Some(b) = band {
                apply(
                    state,
                    core,
                    Command::Watch {
                        band: Some(b.id.to_string()),
                        at_hz: None,
                    },
                );
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testing::Bench;
    use crate::signal::watch::FollowMode;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const PRESET: &str = "listen_pmr446";
    const SIZE: ratatui::layout::Rect = ratatui::layout::Rect {
        x: 0,
        y: 0,
        width: 191,
        height: 41,
    };

    struct Desk {
        screen: crate::ui::Screen,
        core: crate::engine::Engine,
        layout: crate::ui::LayoutEngine,
    }

    /// The PMR446 screen with its made-up traffic, listening on ch 3.
    fn desk() -> Desk {
        let mut m = crate::ui::panels::radio::watch::sample::watching();
        m.listen.heard = Some(crate::state::listen::Heard {
            at: std::time::Instant::now(),
            level: None,
            squelch: crate::signal::listen::SquelchState::Open("open".into()),
            stereo: false,
            pilot_hz: None,
            gain_db: None,
            tone_hz: Some(88.5),
            sync: None,
            notched_hz: Vec::new(),
            blanked: None,
            peak_dbfs: None,
        });
        let state = Arc::new(Mutex::new(m));
        let bench = Arc::new(Bench::new());
        let core = crate::engine::Engine::new(
            Arc::clone(&state),
            Arc::clone(&bench) as Arc<dyn crate::hardware::SdrDevice>,
        );
        let (mut layout, _) = crate::app::App::build_ui(PRESET, &HashMap::new(), None, true);
        layout.set_preset(PRESET);
        let ui = crate::ui::UiState {
            active_preset: PRESET.into(),
            watch_band: crate::signal::listen::bands::band("pmr446"),
            ..Default::default()
        };
        Desk {
            screen: crate::ui::Screen::new(state, ui),
            core,
            layout,
        }
    }

    fn key(d: &mut Desk, key: KeyEvent) {
        let mut show_footer = true;
        let focus_keys = HashMap::new();
        super::super::handle_key(
            key,
            &d.screen,
            Some(&d.core),
            &mut d.layout,
            &mut show_footer,
            &focus_keys,
        );
    }

    fn press(d: &mut Desk, code: KeyCode) {
        key(d, KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn focus(d: &mut Desk, panel: &str) {
        d.layout.focus(panel);
        metrics(&d.screen).ui.focused_panel = Some(panel.into());
    }

    fn channel(d: &Desk) -> u64 {
        metrics(&d.screen).listen.tuning.unwrap().hz
    }

    fn follow(d: &Desk) -> FollowMode {
        metrics(&d.screen).watch.follow
    }

    fn click(d: &Desk, panel: &str, dx: u16, dy: u16, button: MouseButton) -> bool {
        let r = {
            let m = metrics(&d.screen);
            d.layout.area_of(panel, SIZE, &m.view()).unwrap()
        };
        let event = MouseEvent {
            kind: MouseEventKind::Down(button),
            column: r.x + dx,
            row: r.y + dy,
            modifiers: KeyModifiers::NONE,
        };
        super::super::handle_mouse(event, SIZE, &d.screen, Some(&d.core), &d.layout, None)
    }

    #[test]
    fn capital_f_follows_and_capital_l_locks() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('L'));
        assert_eq!(follow(&d), FollowMode::Lock);
        key(
            &mut d,
            KeyEvent::new(KeyCode::Char('F'), KeyModifiers::SHIFT),
        );
        assert_eq!(follow(&d), FollowMode::Follow);
        press(&mut d, KeyCode::Char('f'));
        assert_eq!(follow(&d), FollowMode::Follow);
        assert!(
            metrics(&d.screen).ui.input_mode == crate::ui::InputMode::FrequencyInput,
            "a plain f still types a frequency"
        );
    }

    #[test]
    fn arrows_step_the_channel_and_lock() {
        let mut d = desk();
        press(&mut d, KeyCode::Right);
        assert_eq!(channel(&d), 446_043_750);
        assert_eq!(follow(&d), FollowMode::Lock);
        press(&mut d, KeyCode::Left);
        press(&mut d, KeyCode::Left);
        assert_eq!(channel(&d), 446_018_750);
    }

    #[test]
    fn enter_on_a_row_listens_there_and_locks() {
        let mut d = desk();
        focus(&mut d, "watch_activity");
        press(&mut d, KeyCode::Down);
        assert_eq!(
            metrics(&d.screen).ui.watch_row,
            Some(2),
            "from the listened row"
        );
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Enter);
        assert_eq!(channel(&d), 446_043_750);
        assert_eq!(follow(&d), FollowMode::Lock);
    }

    #[test]
    fn capital_x_skips_the_selected_row() {
        let mut d = desk();
        focus(&mut d, "watch_activity");
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Char('X'));
        assert!(metrics(&d.screen).watch.skipped.contains(&3));
        press(&mut d, KeyCode::Char('X'));
        assert!(!metrics(&d.screen).watch.skipped.contains(&3));
    }

    #[test]
    fn capital_g_locks_with_the_tone_squelch_at_the_code() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('G'));
        assert_eq!(
            metrics(&d.screen).listen.squelch,
            crate::signal::listen::SquelchKind::Tone { hz: 88.5 }
        );
        assert_eq!(follow(&d), FollowMode::Lock);
    }

    #[test]
    fn plus_minus_and_zero_set_the_volume() {
        let mut d = desk();
        let before = metrics(&d.screen).listen.volume;
        press(&mut d, KeyCode::Char('-'));
        let after = metrics(&d.screen).listen.volume;
        assert!(after < before, "{before} -> {after}");
        press(&mut d, KeyCode::Char('0'));
        assert!(metrics(&d.screen).listen.muted);
    }

    #[test]
    fn z_cycles_five_fifteen_sixty() {
        let mut d = desk();
        let span = |d: &Desk| metrics(&d.screen).ui.watch_span_s;
        assert_eq!(span(&d), 900);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(span(&d), 3600);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(span(&d), 300);
        press(&mut d, KeyCode::Char('Z'));
        assert_eq!(span(&d), 900);
    }

    #[test]
    fn a_click_on_a_row_or_a_call_listens_there() {
        let d = desk();
        // ACTIVITY's row of ch 7, its seventh inner row.
        assert!(click(&d, "watch_activity", 10, 7, MouseButton::Left));
        assert_eq!(channel(&d), 446_081_250);
        assert_eq!(follow(&d), FollowMode::Lock);
        // CALLS' first conversation, the latest to begin: ch 12.
        assert!(click(&d, "watch_calls", 5, 2, MouseButton::Left));
        assert_eq!(channel(&d), 446_143_750);
        // And the one under it, the live one on ch 3.
        assert!(click(&d, "watch_calls", 5, 3, MouseButton::Left));
        assert_eq!(channel(&d), 446_031_250);
        // A right click on a row skips it.
        assert!(click(&d, "watch_activity", 10, 7, MouseButton::Right));
        assert!(metrics(&d.screen).watch.skipped.contains(&6));
    }

    #[test]
    fn the_chips_follow_and_lock() {
        let d = desk();
        let r = {
            let m = metrics(&d.screen);
            d.layout.area_of("watch_now", SIZE, &m.view()).unwrap()
        };
        // The right block begins 52 columns from the inner right edge.
        let rb = r.width - 1 - 52;
        assert!(click(&d, "watch_now", rb + 9 + 2, 1, MouseButton::Left));
        assert_eq!(follow(&d), FollowMode::Lock);
        assert!(click(&d, "watch_now", rb + 2, 1, MouseButton::Left));
        assert_eq!(follow(&d), FollowMode::Follow);
    }

    #[test]
    fn o_brings_the_band_back_into_the_window() {
        let mut d = desk();
        {
            let mut m = metrics(&d.screen);
            m.radio.frequency = 433_920_000;
            if let Some((_, l)) = m.watch.levels.as_mut() {
                l.channels = vec![None; 16];
            }
        }
        press(&mut d, KeyCode::Char('o'));
        assert_eq!(metrics(&d.screen).radio.frequency, 445_600_000);
    }
}

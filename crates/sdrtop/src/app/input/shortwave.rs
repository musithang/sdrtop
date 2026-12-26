// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The shortwave screen's keys, and what its mouse targets do. The arrows
//! alone drive it, since a laptop has no Page Up: left and right walk the
//! stations, up and down the bands.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{listen, metrics, InputCtx};
use crate::engine::view::shortwave::Shortwave;
use crate::signal::listen::bands::Band;
use crate::signal::listen::settings::Demodulation;
use crate::signal::listen::ListenMode;

use crate::ui::panels::radio::shortwave::{clock, WIDTHS_HZ};

/// Whether the shortwave screen is the one on show.
pub(super) fn on_shortwave(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.shortwave_band.is_some()
}

/// The screen's readings as its panels have them, by the clock they read.
fn readings(state: &crate::ui::Screen) -> Shortwave {
    let m = metrics(state);
    crate::engine::view::shortwave::shortwave(&m, clock()).readings
}

/// Listen on `khz`, keeping the mode and the width.
pub(super) fn listen_on(state: &crate::ui::Screen, core: &crate::engine::Engine, khz: u32) {
    let width = metrics(state).listen.tuning.map(|t| t.bandwidth_hz);
    listen::listen_at(state, core, u64::from(khz) * 1000, None, width);
}

/// The next station up or down from where the listener is: the row after
/// the listened one, or the first past the tuning when none is listened.
fn step_station(state: &crate::ui::Screen, core: &crate::engine::Engine, up: bool) {
    let r = readings(state);
    let hz = metrics(state).listen.tuning.map_or(0, |t| t.hz);
    let khz: Vec<u32> = r.stations.iter().map(|s| s.khz).collect();
    let to = match r.stations.iter().position(|s| s.listened) {
        Some(i) if up => khz.get(i + 1).or(khz.get(i)),
        Some(i) => khz.get(i.saturating_sub(1)),
        None if up => khz.iter().find(|k| u64::from(**k) * 1000 > hz),
        None => khz.iter().rev().find(|k| u64::from(**k) * 1000 < hz),
    };
    if let Some(&to) = to {
        listen_on(state, core, to);
    }
}

/// Watch band `id`; the frame asks the engine for it.
pub(super) fn choose_band(state: &crate::ui::Screen, id: &str) {
    let band = crate::signal::listen::bands::band(id);
    metrics(state).ui.shortwave_choice = band;
}

/// The band watched now: the one chosen, else the layout's.
fn current_band(state: &crate::ui::Screen) -> Option<&'static Band> {
    let m = metrics(state);
    m.ui.shortwave_choice.or(m.ui.shortwave_band)
}

/// The next band up or down in frequency, of those BANDS shows; the last
/// stays the last.
fn step_band(state: &crate::ui::Screen, up: bool) {
    let r = readings(state);
    let ids: Vec<&str> = r.bands.iter().map(|t| t.id.as_str()).collect();
    let Some(at) = current_band(state).and_then(|b| ids.iter().position(|id| *id == b.id)) else {
        return;
    };
    let to = if up {
        (at + 1).min(ids.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    choose_band(state, ids[to]);
}

/// Listen at the same frequency with `mode` or `width` changed.
pub(super) fn retune(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    mode: Option<Demodulation>,
    width: Option<f64>,
) {
    let Some(t) = metrics(state).listen.tuning else {
        return;
    };
    listen::listen_at(state, core, t.hz, mode, width.or(Some(t.bandwidth_hz)));
}

/// AM, or sync AM, at the same width.
pub(super) fn set_sync(state: &crate::ui::Screen, core: &crate::engine::Engine, sync: bool) {
    let mode = if sync {
        Demodulation::Sam
    } else {
        Demodulation::Am
    };
    retune(state, core, Some(mode), None);
}

/// The screen's own keys, claimed only while it is on show; anything else
/// declines to the global table.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let state = ctx.state;
    let (true, Some(core)) = (on_shortwave(state), ctx.core) else {
        return false;
    };
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    match key.code {
        KeyCode::Left | KeyCode::Right => step_station(state, core, key.code == KeyCode::Right),
        // A gain stage picked with `,` or `.` keeps the arrows, as on every
        // other screen; otherwise they walk the bands.
        KeyCode::Up | KeyCode::Down if metrics(state).ui.gain_stage.is_none() => {
            step_band(state, key.code == KeyCode::Up)
        }
        // Shift, so a plain `w` and `s` keep their meaning everywhere.
        KeyCode::Char('w') if shift => {
            let now = metrics(state).listen.tuning.map(|t| t.bandwidth_hz);
            let at = now.and_then(|w| WIDTHS_HZ.iter().position(|x| (x - w).abs() < 1.0));
            let next = WIDTHS_HZ[at.map_or(0, |i| (i + 1) % WIDTHS_HZ.len())];
            retune(state, core, None, Some(next));
        }
        KeyCode::Char('s') if shift => {
            let sync = metrics(state)
                .listen
                .tuning
                .is_some_and(|t| t.mode == ListenMode::Sam);
            set_sync(state, core, !sync);
        }
        KeyCode::Char('+' | '=' | '-' | '0') => listen::volume(state, core, key.code),
        KeyCode::Char('n') => listen::denoise(state, core),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::metrics;
    use crate::engine::testing::Bench;
    use crate::signal::listen::ListenMode;
    use ratatui::crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const PRESET: &str = "listen_sw";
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

    /// The shortwave screen on 41 m, listening on 7205 kHz in AM, 9 kHz wide.
    fn desk() -> Desk {
        let m = crate::ui::panels::radio::shortwave::sample::tuned();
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
            shortwave_band: crate::signal::listen::bands::band("sw_41"),
            ..crate::ui::panels::radio::shortwave::sample::ui(SIZE.width, SIZE.height)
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

    fn shifted(d: &mut Desk, c: char) {
        key(d, KeyEvent::new(KeyCode::Char(c), KeyModifiers::SHIFT));
    }

    fn khz(d: &Desk) -> u64 {
        metrics(&d.screen).listen.tuning.unwrap().hz / 1000
    }

    fn width(d: &Desk) -> f64 {
        metrics(&d.screen).listen.tuning.unwrap().bandwidth_hz
    }

    fn mode(d: &Desk) -> ListenMode {
        metrics(&d.screen).listen.tuning.unwrap().mode
    }

    fn chosen(d: &Desk) -> Option<&'static str> {
        metrics(&d.screen).ui.shortwave_choice.map(|b| b.id)
    }

    fn click(d: &Desk, panel: &str, dx: u16, dy: u16) -> bool {
        let r = {
            let m = metrics(&d.screen);
            d.layout.area_of(panel, SIZE, &m.view()).unwrap()
        };
        let event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: r.x + dx,
            row: r.y + dy,
            modifiers: KeyModifiers::NONE,
        };
        super::super::handle_mouse(event, SIZE, &d.screen, Some(&d.core), &d.layout, None)
    }

    #[test]
    fn left_right_go_station_to_station() {
        let mut d = desk();
        press(&mut d, KeyCode::Right);
        assert_eq!(khz(&d), 7210);
        press(&mut d, KeyCode::Right);
        assert_eq!(khz(&d), 7215);
        for _ in 0..3 {
            press(&mut d, KeyCode::Left);
        }
        assert_eq!(khz(&d), 7205, "the first row stays");
        assert_eq!(mode(&d), ListenMode::Am);
        assert_eq!(width(&d), 9_000.0, "the width goes along");
    }

    #[test]
    fn up_down_change_band_in_the_regions_order() {
        let mut d = desk();
        press(&mut d, KeyCode::Up);
        assert_eq!(chosen(&d), Some("sw_31"));
        press(&mut d, KeyCode::Up);
        assert_eq!(chosen(&d), Some("sw_25"));
        for _ in 0..3 {
            press(&mut d, KeyCode::Down);
        }
        assert_eq!(chosen(&d), Some("sw_49"));
        // The top band stays where it is.
        metrics(&d.screen).ui.shortwave_choice = crate::signal::listen::bands::band("sw_11");
        press(&mut d, KeyCode::Up);
        assert_eq!(chosen(&d), Some("sw_11"));
    }

    #[test]
    fn up_down_move_a_gain_stage_once_one_is_picked() {
        let mut d = desk();
        let before = metrics(&d.screen).radio.gains.clone();
        press(&mut d, KeyCode::Char('.'));
        assert!(metrics(&d.screen).ui.gain_stage.is_some());
        press(&mut d, KeyCode::Up);
        assert_eq!(chosen(&d), None, "no band change");
        assert_ne!(metrics(&d.screen).radio.gains, before);
    }

    #[test]
    fn capital_w_cycles_nine_six_four() {
        let mut d = desk();
        shifted(&mut d, 'W');
        assert_eq!(width(&d), 6_000.0);
        shifted(&mut d, 'W');
        assert_eq!(width(&d), 4_000.0);
        shifted(&mut d, 'W');
        assert_eq!(width(&d), 9_000.0);
        assert_eq!(khz(&d), 7205);
    }

    #[test]
    fn capital_s_switches_am_and_sync() {
        let mut d = desk();
        shifted(&mut d, 'S');
        assert_eq!(mode(&d), ListenMode::Sam);
        assert_eq!(width(&d), 9_000.0, "the width stays");
        shifted(&mut d, 'S');
        assert_eq!(mode(&d), ListenMode::Am);
    }

    #[test]
    fn plain_s_and_w_keep_their_global_meaning() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('w'));
        assert!(metrics(&d.screen).waterfall.buffer.paused);
        assert_eq!(width(&d), 9_000.0);
        press(&mut d, KeyCode::Char('s'));
        assert!(metrics(&d.screen).ui.input_mode == crate::ui::InputMode::SampleRateInput);
        assert_eq!(mode(&d), ListenMode::Am);
    }

    #[test]
    fn a_click_on_a_tile_a_row_and_a_chip() {
        let d = desk();
        // BANDS: 189 inner columns, 14 tiles of 13; 31 m is the seventh.
        assert!(click(&d, "sw_bands", 1 + 6 * 13 + 2, 1));
        assert_eq!(chosen(&d), Some("sw_31"));
        // STATIONS: the header, then 7205, then 7210.
        assert!(click(&d, "sw_stations", 3, 3));
        assert_eq!(khz(&d), 7210);
        // NOW's controls begin 52 columns from the inner right edge.
        let r = {
            let m = metrics(&d.screen);
            d.layout.area_of("sw_now", SIZE, &m.view()).unwrap()
        };
        let rb = r.width - 1 - 52;
        assert!(click(&d, "sw_now", rb + 6, 1), "SYNC");
        assert_eq!(mode(&d), ListenMode::Sam);
        assert!(click(&d, "sw_now", rb + 1, 1), "AM");
        assert_eq!(mode(&d), ListenMode::Am);
        assert!(click(&d, "sw_now", rb + 12, 3), "6 kHz");
        assert_eq!(width(&d), 6_000.0);
        // A click where nothing is changes nothing.
        assert!(!click(&d, "sw_now", 3, 7));
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Listen screen's keys, and what its mouse targets do.
//!
//! Each turns into the engine's own commands (listen, squelch, volume), the
//! ones a client of monasd sends: how a key gets from where the frequency is
//! to where it should go (a step, a digit, the next width) is decided here,
//! and the engine is told the result.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{global, metrics, InputCtx, KeyAction};
use crate::engine::command::{Command, Reply};
use crate::signal::listen::settings::{Demodulation, ListenSetting, SquelchSetting};
use crate::ui::panels::radio::listen::{bandwidths, step, steps, usual_mode};

/// The highest digit the arrows reach: a gigahertz.
const TOP_PLACE: u64 = 1_000_000_000;

/// Whether the Listen screen is the one on show.
pub(super) fn on_listen(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.listen_screen
}

/// What is listened to now: its frequency, mode, width and de-emphasis.
fn now(state: &crate::ui::Screen) -> Option<(u64, Demodulation, f64, u32)> {
    let m = metrics(state);
    m.listen.tuning.map(|t| {
        let de = match t.deemphasis {
            crate::signal::listen::Deemphasis::Us50 => 50,
            crate::signal::listen::Deemphasis::Us75 => 75,
        };
        (t.hz, t.mode.into(), t.bandwidth_hz, de)
    })
}

/// Send `command` and say in the log what came of it.
fn apply(state: &crate::ui::Screen, core: &crate::engine::Engine, command: Command) {
    let reply = core.apply(command);
    let mut m = metrics(state);
    match reply {
        Reply::Applied { detail } => m.push_log(format!("Listen: {detail}")),
        Reply::Refused { reason } => m.push_log(format!("Listen refused: {reason}")),
    }
}

/// Listen at `hz`: in `mode`, else the mode listened in now, else the one
/// that frequency is usually heard in; at `bandwidth`, else the present one
/// when the mode stays, else the mode's own.
pub(super) fn listen_at(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    hz: u64,
    mode: Option<Demodulation>,
    bandwidth: Option<f64>,
) {
    let current = now(state);
    let band = metrics(state).ui.listen_band;
    let mode = mode
        .or(current.map(|c| c.1))
        .or(band.map(|b| b.mode))
        .unwrap_or_else(|| usual_mode(hz));
    let bandwidth = bandwidth.or(current.filter(|c| c.1 == mode).map(|c| c.2));
    apply(
        state,
        core,
        Command::Listen {
            setting: ListenSetting {
                mode,
                hz,
                bandwidth_hz: bandwidth,
                deemphasis_us: current.map(|c| c.3),
            },
        },
    );
}

/// `hz` onto the grid of `step`.
pub(super) fn snapped(hz: f64, step: u64) -> u64 {
    let step = step.max(1) as f64;
    ((hz / step).round() * step).max(0.0) as u64
}

/// Where a click at `hz` listens: the band's nearest channel when the click
/// is on the band on screen, else `hz` onto the step's grid.
pub(super) fn clicked(state: &crate::ui::Screen, hz: f64) -> u64 {
    let m = metrics(state);
    if let Some(c) = m.ui.listen_band.and_then(|b| b.nearest(hz)) {
        return c.hz;
    }
    let mode = m
        .listen
        .tuning
        .map(|t| t.mode.into())
        .unwrap_or_else(|| usual_mode(hz as u64));
    snapped(hz, step(&m.ui, mode))
}

/// One step up or down: on a band, to its next channel; elsewhere onto the
/// grid first, so a frequency off it lands on the next channel rather than
/// as far off it as it was.
pub(super) fn step_listen(state: &crate::ui::Screen, core: &crate::engine::Engine, up: bool) {
    let Some((hz, mode, ..)) = now(state) else {
        metrics(state).push_log("Listen: nothing is listened to; f types a frequency");
        return;
    };
    let band = metrics(state).ui.listen_band;
    if let Some(b) = band.filter(|b| b.contains(hz as f64)) {
        match b.next(hz, up) {
            Some(c) => listen_at(state, core, c.hz, None, None),
            None => metrics(state).push_log(format!("Listen: {} ends here", b.title)),
        }
        return;
    }
    let s = step(&metrics(state).ui, mode);
    let on_grid = snapped(hz as f64, s);
    let next = match (up, on_grid.cmp(&hz)) {
        (true, std::cmp::Ordering::Greater) | (false, std::cmp::Ordering::Less) => on_grid,
        (true, _) => on_grid + s,
        (false, _) => on_grid.saturating_sub(s),
    };
    listen_at(state, core, next, None, None);
}

/// The digit at `place` up or down by one.
pub(super) fn move_place(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    place: u64,
    up: bool,
) {
    let Some((hz, ..)) = now(state) else {
        return;
    };
    let next = if up {
        hz + place
    } else {
        hz.saturating_sub(place)
    };
    listen_at(state, core, next, None, None);
}

/// The digit the arrows move now: the one chosen, else the step's highest.
fn active_place(state: &crate::ui::Screen, mode: Demodulation) -> u64 {
    let m = metrics(state);
    m.ui.listen_digit.unwrap_or_else(|| {
        let s = step(&m.ui, mode);
        10u64.pow((s as f64).log10().floor() as u32)
    })
}

/// The item after `current` in `list`, wrapping; the first when `current`
/// is not in it.
fn next_of<T: PartialEq + Copy>(list: &[T], current: T) -> T {
    list.iter()
        .position(|x| *x == current)
        .map_or(list[0], |i| list[(i + 1) % list.len()])
}

/// LISTEN in focus: the digits, the mode, the width, the step, the squelch
/// and the volume.
pub(super) fn focus(key: KeyEvent, ctx: &mut InputCtx<'_>) -> KeyAction {
    let (state, core) = (ctx.state, ctx.core);
    let Some(core) = core else {
        return global::handle(key, ctx);
    };
    let current = now(state);
    match (key.code, current) {
        (KeyCode::Left | KeyCode::Right, Some((_, mode, ..))) => {
            let place = active_place(state, mode);
            let next = if key.code == KeyCode::Left {
                (place * 10).min(TOP_PLACE)
            } else {
                (place / 10).max(1)
            };
            metrics(state).ui.listen_digit = Some(next);
        }
        (KeyCode::Up | KeyCode::Down, Some((_, mode, ..))) => {
            let place = active_place(state, mode);
            move_place(state, core, place, key.code == KeyCode::Up);
        }
        (KeyCode::Char('m'), Some((hz, mode, ..))) => {
            let modes = [
                Demodulation::Am,
                Demodulation::Nfm,
                Demodulation::Wfm,
                Demodulation::Lsb,
                Demodulation::Usb,
                Demodulation::Cw,
            ];
            listen_at(state, core, hz, Some(next_of(&modes, mode)), None);
        }
        (KeyCode::Char('b'), Some((hz, mode, bw, _))) => {
            let width = next_of(bandwidths(mode), bw);
            listen_at(state, core, hz, Some(mode), Some(width));
        }
        (KeyCode::Char('t'), Some(_)) if metrics(state).ui.listen_band.is_some() => {
            metrics(state).push_log(
                "Listen: on a band the arrows go channel by channel; f types any frequency",
            );
        }
        (KeyCode::Char('t'), Some((_, mode, ..))) => {
            let mut m = metrics(state);
            let s = next_of(steps(mode), step(&m.ui, mode));
            m.ui.listen_step_hz = Some(s);
            m.ui.listen_digit = None;
            m.push_log(format!("Listen: the step is {} kHz", s as f64 / 1e3));
        }
        (KeyCode::Char('<' | '>' | 'x'), _) => squelch(state, core, key.code),
        (KeyCode::Char('+' | '=' | '-' | '0'), _) => volume(state, core, key.code),
        _ => return global::handle(key, ctx),
    }
    KeyAction::Continue
}

/// `<` and `>` move the level squelch a decibel, from off or a tone starting
/// one; `x` puts it on or off.
pub(super) fn squelch(state: &crate::ui::Screen, core: &crate::engine::Engine, code: KeyCode) {
    let kind = metrics(state).listen.squelch;
    let setting = match (code, SquelchSetting::from(kind)) {
        (KeyCode::Char('x'), SquelchSetting::Off) => SquelchSetting::Snr { db: 10.0 },
        (KeyCode::Char('x'), _) => SquelchSetting::Off,
        (_, SquelchSetting::Snr { db }) => SquelchSetting::Snr {
            db: if code == KeyCode::Char('>') {
                (db + 1.0).min(crate::signal::listen::settings::SQUELCH_MAX_DB)
            } else {
                (db - 1.0).max(0.0)
            },
        },
        // From off or a tone, the arrows start a level squelch.
        _ => SquelchSetting::Snr { db: 10.0 },
    };
    apply(state, core, Command::Squelch { setting });
}

/// `+` (or `=`) and `-` a tenth up or down, `0` mute or sound again.
pub(super) fn volume(state: &crate::ui::Screen, core: &crate::engine::Engine, code: KeyCode) {
    let (level, muted) = {
        let m = metrics(state);
        (m.listen.volume, m.listen.muted)
    };
    let (level, muted) = match code {
        KeyCode::Char('0') => (level, !muted),
        KeyCode::Char('-') => ((level - 0.1).max(0.0), muted),
        _ => ((level + 0.1).min(1.0), muted),
    };
    apply(
        state,
        core,
        Command::Volume {
            level: (level * 10.0).round() / 10.0,
            muted,
        },
    );
}

/// The noise reduction on or off.
pub(super) fn denoise(state: &crate::ui::Screen, core: &crate::engine::Engine) {
    let on = !metrics(state).listen.denoise;
    apply(state, core, Command::Denoise { on });
}

/// DIAL in focus: the arrows step, as they do with nothing in focus.
pub(super) fn dial(key: KeyEvent, ctx: &mut InputCtx<'_>) -> KeyAction {
    match (key.code, ctx.core) {
        (KeyCode::Left | KeyCode::Right, Some(core)) => {
            step_listen(ctx.state, core, key.code == KeyCode::Right);
            KeyAction::Continue
        }
        _ => global::handle(key, ctx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testing::Bench;
    use crate::ui::panels::radio::listen::PRESET;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const SIZE: ratatui::layout::Rect = ratatui::layout::Rect {
        x: 0,
        y: 0,
        width: 160,
        height: 48,
    };

    struct Desk {
        screen: crate::ui::Screen,
        core: crate::engine::Engine,
        bench: Arc<Bench>,
        layout: crate::ui::LayoutEngine,
    }

    /// The Listen screen on a radio at 90.3 MHz and 10 MS/s, listening to
    /// broadcast FM at 92.8 MHz.
    fn desk() -> Desk {
        let mut m = crate::ui::panels::radio::listen::sample::listening();
        m.radio.config_sample_rate = 10_000_000.0;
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
            listen_screen: true,
            ..Default::default()
        };
        Desk {
            screen: crate::ui::Screen::new(state, ui),
            core,
            bench,
            layout,
        }
    }

    fn listened(d: &Desk) -> (u64, Demodulation, f64) {
        let t = metrics(&d.screen).listen.tuning.unwrap();
        (t.hz, t.mode.into(), t.bandwidth_hz)
    }

    fn press(d: &mut Desk, code: KeyCode) {
        let mut show_footer = true;
        let focus_keys = HashMap::new();
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        super::super::handle_key(
            key,
            &d.screen,
            Some(&d.core),
            &mut d.layout,
            &mut show_footer,
            &focus_keys,
        );
    }

    /// A click on the spectrum listens there, on the step's grid, and
    /// leaves the radio where it is while the channel fits its span.
    #[test]
    fn a_click_listens_there_and_leaves_the_radio_alone() {
        let d = desk();
        let r = {
            let m = metrics(&d.screen);
            d.layout.area_of("spectrum", SIZE, &m.view()).unwrap()
        };
        let event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: r.x + r.width / 4,
            row: r.y + r.height / 2,
            modifiers: KeyModifiers::NONE,
        };
        assert!(super::super::handle_mouse(
            event,
            SIZE,
            &d.screen,
            Some(&d.core),
            &d.layout,
            None
        ));
        let (hz, mode, _) = listened(&d);
        assert_eq!(hz % 100_000, 0, "{hz} is off the grid");
        assert!((92_200_000..92_800_000).contains(&hz), "{hz}");
        assert_eq!(mode, Demodulation::Wfm);
        assert!(d.bench.tuned.lock().unwrap().is_empty(), "the radio moved");
    }

    /// A click on a mode chip listens in that mode, and comes back: the
    /// state was still locked while the click retuned, and the app froze.
    #[test]
    fn a_click_on_a_mode_chip_listens_in_that_mode() {
        let d = desk();
        let at = {
            let m = metrics(&d.screen);
            let view = m.view();
            (0..SIZE.height)
                .flat_map(|y| (0..SIZE.width).map(move |x| (x, y)))
                .find(|&(x, y)| {
                    matches!(
                        d.layout.hit(SIZE, x, y, &view),
                        Some((_, crate::ui::panel::Target::Mode(Demodulation::Am)))
                    )
                })
                .expect("an AM chip on the screen")
        };
        let event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: at.0,
            row: at.1,
            modifiers: KeyModifiers::NONE,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let changed =
                super::super::handle_mouse(event, SIZE, &d.screen, Some(&d.core), &d.layout, None);
            let _ = tx.send((changed, listened(&d)));
        });
        let (changed, (hz, mode, _)) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the click never came back");
        assert!(changed);
        assert_eq!(mode, Demodulation::Am);
        assert_eq!(hz, 92_800_000);
    }

    #[test]
    fn the_arrows_step_the_listening_frequency() {
        let mut d = desk();
        press(&mut d, KeyCode::Right);
        press(&mut d, KeyCode::Right);
        press(&mut d, KeyCode::Left);
        assert_eq!(listened(&d).0, 92_900_000);
    }

    /// In LISTEN's focus: the mode, the step and a digit.
    #[test]
    fn listen_in_focus_changes_mode_step_and_digit() {
        let mut d = desk();
        d.layout.focus("listen");
        metrics(&d.screen).ui.focused_panel = Some("listen".into());
        press(&mut d, KeyCode::Char('m'));
        assert_eq!(listened(&d).1, Demodulation::Lsb);
        assert_eq!(listened(&d).2, 2_700.0, "LSB at its own width");
        press(&mut d, KeyCode::Char('m'));
        press(&mut d, KeyCode::Char('m'));
        assert_eq!(listened(&d).1, Demodulation::Cw);
        assert_eq!(listened(&d).2, 500.0, "CW at its own width");
        press(&mut d, KeyCode::Char('m'));
        assert_eq!(listened(&d).1, Demodulation::Am);
        assert_eq!(listened(&d).2, 8_000.0, "AM at its own width");
        press(&mut d, KeyCode::Char('t'));
        assert_eq!(metrics(&d.screen).ui.listen_step_hz, Some(10_000));
        // The step's digit is 10 kHz; one to the left is 100 kHz.
        press(&mut d, KeyCode::Left);
        press(&mut d, KeyCode::Up);
        assert_eq!(listened(&d).0, 92_900_000);
    }

    #[test]
    fn a_typed_frequency_is_listened_to() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('f'));
        for c in "93.3".chars() {
            press(&mut d, KeyCode::Char(c));
        }
        press(&mut d, KeyCode::Enter);
        assert_eq!(listened(&d).0, 93_300_000);
        assert!(d.bench.tuned.lock().unwrap().is_empty());
    }

    /// On a band the arrows go channel by channel, 8.33 kHz ones included,
    /// and a click lands on the nearest; off the band, on its raster.
    #[test]
    fn on_a_band_the_arrows_and_a_click_go_by_its_channels() {
        let mut d = desk();
        metrics(&d.screen).ui.listen_band = crate::signal::listen::bands::band("aviation");
        listen_at(
            &d.screen,
            &d.core,
            118_025_000,
            Some(Demodulation::Am),
            None,
        );
        press(&mut d, KeyCode::Right);
        assert_eq!(listened(&d).0, 118_033_333);
        press(&mut d, KeyCode::Left);
        press(&mut d, KeyCode::Left);
        assert_eq!(listened(&d).0, 118_016_667);
        assert_eq!(clicked(&d.screen, 118_040_000.0), 118_041_667);
        assert_eq!(clicked(&d.screen, 92_843_000.0), 92_850_000);
    }

    #[test]
    fn a_frequency_lands_on_its_grid() {
        assert_eq!(snapped(92_843_000.0, 100_000), 92_800_000);
        assert_eq!(snapped(145_506_000.0, 12_500), 145_500_000);
        assert_eq!(snapped(145_507_000.0, 12_500), 145_512_500);
    }

    #[test]
    fn the_next_wraps_and_an_unknown_starts_over() {
        assert_eq!(next_of(&[1, 2, 3], 3), 1);
        assert_eq!(next_of(&[1, 2, 3], 1), 2);
        assert_eq!(next_of(&[1, 2, 3], 9), 1);
    }
}

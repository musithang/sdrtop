// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ham voice screen's keys, and what its mouse targets do. The arrows
//! alone drive it, since a laptop has no Page Up: left and right walk the
//! voices, up and down the bands, Shift and the arrows tune by 10 Hz.
//! Where the screen listens on a band is kept, so going back to the band
//! goes back there.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{listen, metrics, InputCtx};
use crate::engine::command::{Command, Reply};
use crate::engine::view::ham::Ham;
use crate::signal::listen::bands::Band;
use crate::signal::listen::settings::Demodulation;
use crate::signal::listen::ListenMode;
use crate::state::listen::PlayKind;
use crate::ui::panels::radio::ham::{LOUPES_HZ, WIDTHS_HZ};

/// The keyboard's fine step, and the wheel's with Shift, Hz.
const FINE_HZ: u64 = 10;
const COARSE_HZ: u64 = 1_000;
/// How far `Shift+R` goes back each press, seconds.
const BACK_S: f64 = 15.0;
/// Where a click off any voice lands, Hz.
const CLICK_GRID_HZ: f64 = 100.0;
/// How far from a voice's carrier its sound reaches, Hz: the widest width
/// past the 300 Hz the passband starts at.
const VOICE_REACH_HZ: f64 = 3_300.0;
/// The waterfall's contrast, the top colour's dB over the floor, as `{`
/// and `}` walk it.
const CONTRASTS_DB: [f32; 5] = [10.0, 20.0, 30.0, 40.0, 50.0];

/// Whether the ham voice screen is the one on show.
pub(super) fn on_ham(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.ham_band.is_some()
}

/// The screen's readings as its panels have them.
fn readings(state: &crate::ui::Screen) -> Ham {
    let m = metrics(state);
    crate::engine::view::ham::ham(&m, crate::ui::panels::radio::ham::clock()).readings
}

/// What is kept of `tuning` on amateur band `band`: where it listens, in
/// which sideband, how wide; nothing off the band or in another mode.
pub(crate) fn ham_tuning(
    band: &Band,
    tuning: crate::state::listen::ListenTuning,
) -> Option<crate::config::HamBandConfig> {
    let sideband = match tuning.mode {
        ListenMode::Lsb => "LSB",
        ListenMode::Usb => "USB",
        _ => return None,
    };
    band.contains(tuning.hz as f64)
        .then(|| crate::config::HamBandConfig {
            hz: tuning.hz,
            sideband: sideband.to_string(),
            width: tuning.bandwidth_hz,
        })
}

/// Keep where the screen listens on its band, for when it comes back.
fn remember(state: &crate::ui::Screen) {
    let mut m = metrics(state);
    let (Some(band), Some(t)) = (m.ui.ham_band, m.listen.tuning) else {
        return;
    };
    if let Some(kept) = ham_tuning(band, t) {
        m.ui.ham_tunings.insert(band.id.to_string(), kept);
    }
}

fn apply(state: &crate::ui::Screen, core: &crate::engine::Engine, command: Command) {
    let reply = core.apply(command);
    let mut m = metrics(state);
    match reply {
        Reply::Applied { detail } => m.push_log(format!("Ham: {detail}")),
        Reply::Refused { reason } => m.push_log(format!("Ham refused: {reason}")),
    }
}

/// Listen at `hz`, keeping the sideband and the width, or with `mode`
/// and `width` changed.
pub(super) fn listen_on(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    hz: u64,
    mode: Option<Demodulation>,
    width: Option<f64>,
) {
    let now = metrics(state).listen.tuning;
    let width = width.or(now.map(|t| t.bandwidth_hz));
    listen::listen_at(state, core, hz, mode, width);
    remember(state);
}

/// The listened frequency moved by `hz` up or down.
fn nudge(state: &crate::ui::Screen, core: &crate::engine::Engine, hz: u64, up: bool) {
    let Some(t) = metrics(state).listen.tuning else {
        return;
    };
    let to = if up {
        t.hz + hz
    } else {
        t.hz.saturating_sub(hz)
    };
    listen_on(state, core, to, None, None);
}

/// The next voice up or down from where the listener is, in VOICES'
/// order; none that way, 1 kHz.
fn step_voice(state: &crate::ui::Screen, core: &crate::engine::Engine, up: bool) {
    let Some(t) = metrics(state).listen.tuning else {
        return;
    };
    let here = t.hz as f64;
    let voices: Vec<f64> = readings(state)
        .voices
        .iter()
        .filter(|s| s.kind == "voice")
        .map(|s| s.carrier_hz)
        .collect();
    let next = if up {
        voices.iter().copied().find(|&c| c > here + FINE_HZ as f64)
    } else {
        voices
            .iter()
            .rev()
            .copied()
            .find(|&c| c < here - FINE_HZ as f64)
    };
    match next {
        Some(c) => listen_on(state, core, c.round() as u64, None, None),
        None => nudge(state, core, COARSE_HZ, up),
    }
}

/// Where a click at `hz` listens: inside a voice, its carrier; elsewhere
/// `hz` to 100 Hz as the carrier.
pub(super) fn clicked(state: &crate::ui::Screen, hz: f64) -> u64 {
    let lsb = metrics(state)
        .listen
        .tuning
        .is_some_and(|t| t.mode == ListenMode::Lsb);
    let inside = |c: f64| {
        if lsb {
            (c - VOICE_REACH_HZ..=c).contains(&hz)
        } else {
            (c..=c + VOICE_REACH_HZ).contains(&hz)
        }
    };
    let voice = readings(state)
        .voices
        .iter()
        .filter(|s| s.kind == "voice" && inside(s.carrier_hz))
        .min_by(|a, b| {
            (a.carrier_hz - hz)
                .abs()
                .total_cmp(&(b.carrier_hz - hz).abs())
        })
        .map(|s| s.carrier_hz);
    let to = voice.unwrap_or_else(|| (hz / CLICK_GRID_HZ).round() * CLICK_GRID_HZ);
    to.max(0.0).round() as u64
}

/// Watch band `id`, keeping where the screen listened on the one it
/// leaves; the frame asks the engine for it.
pub(super) fn choose_band(state: &crate::ui::Screen, id: &str) {
    remember(state);
    let band = crate::signal::listen::bands::band(id);
    metrics(state).ui.ham_choice = band;
}

/// The next band up or down in frequency that the radio can tune; the
/// ends stay the ends.
fn step_band(state: &crate::ui::Screen, up: bool) {
    let r = readings(state);
    let ids: Vec<&str> = r
        .bands
        .iter()
        .filter(|t| t.tunable.value().is_some())
        .map(|t| t.id.as_str())
        .collect();
    let current = {
        let m = metrics(state);
        m.ui.ham_choice.or(m.ui.ham_band)
    };
    let Some(at) = current.and_then(|b| ids.iter().position(|id| *id == b.id)) else {
        if let Some(first) = ids.first() {
            choose_band(state, first);
        }
        return;
    };
    let to = if up {
        (at + 1).min(ids.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    if to != at {
        choose_band(state, ids[to]);
    }
}

/// The other sideband, at the same frequency and width.
fn swap_sideband(state: &crate::ui::Screen, core: &crate::engine::Engine) {
    let Some(t) = metrics(state).listen.tuning else {
        return;
    };
    let mode = if t.mode == ListenMode::Lsb {
        Demodulation::Usb
    } else {
        Demodulation::Lsb
    };
    listen_on(state, core, t.hz, Some(mode), Some(t.bandwidth_hz));
}

/// The next width of NOW's three.
fn next_width(state: &crate::ui::Screen, core: &crate::engine::Engine) {
    let Some(t) = metrics(state).listen.tuning else {
        return;
    };
    let at = WIDTHS_HZ
        .iter()
        .position(|w| (w - t.bandwidth_hz).abs() < 1.0);
    let next = WIDTHS_HZ[at.map_or(0, |i| (i + 1) % WIDTHS_HZ.len())];
    listen_on(state, core, t.hz, None, Some(next));
}

/// Play the listened frequency from `back_s` seconds ago to now.
pub(super) fn play_from(state: &crate::ui::Screen, core: &crate::engine::Engine, back_s: f64) {
    apply(
        state,
        core,
        Command::PlayEarlier {
            back_s: back_s.max(0.0),
            for_s: None,
        },
    );
}

/// `Shift+R`: 15 s back, and pressed again while that plays, 15 s further
/// back than where it began.
fn back_again(state: &crate::ui::Screen, core: &crate::engine::Engine) {
    let back = {
        let m = metrics(state);
        match (m.listen.playback.map(|p| p.kind), m.earlier.span()) {
            (Some(PlayKind::Earlier { from_s, .. }), Some((_, end))) => end - from_s + BACK_S,
            _ => BACK_S,
        }
    };
    play_from(state, core, back);
}

/// The screen's own keys, claimed only while it is on show; anything else
/// declines to the global table.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let state = ctx.state;
    let (true, Some(core)) = (on_ham(state), ctx.core) else {
        return false;
    };
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let (playing, scanning) = {
        let m = metrics(state);
        (m.listen.playback.is_some(), m.watch.scan.is_some())
    };
    match key.code {
        KeyCode::Left | KeyCode::Right if shift => {
            nudge(state, core, FINE_HZ, key.code == KeyCode::Right)
        }
        KeyCode::Left | KeyCode::Right => step_voice(state, core, key.code == KeyCode::Right),
        // A gain stage picked with `,` or `.` keeps the arrows, as on every
        // other screen; otherwise they walk the bands.
        KeyCode::Up | KeyCode::Down if metrics(state).ui.gain_stage.is_none() => {
            step_band(state, key.code == KeyCode::Up)
        }
        KeyCode::Char('u') => swap_sideband(state, core),
        // Shift, so a plain `w`, `r` and `b` keep their meaning everywhere.
        KeyCode::Char('w') if shift => next_width(state, core),
        KeyCode::Char('r') if shift => back_again(state, core),
        KeyCode::Char('b') if shift => apply(state, core, Command::Scan { on: !scanning }),
        KeyCode::Char('z') => {
            let mut m = metrics(state);
            let at = LOUPES_HZ.iter().position(|&l| l == m.ui.ham_loupe_hz);
            m.ui.ham_loupe_hz = LOUPES_HZ[at.map_or(0, |i| (i + 1) % LOUPES_HZ.len())];
        }
        KeyCode::Char('{') => step_contrast(state, false),
        KeyCode::Char('}') => step_contrast(state, true),
        // Back to live, from a playback or a scan; with neither, Esc is the
        // menu's and Space the radio's as ever.
        KeyCode::Esc | KeyCode::Char(' ') if playing => apply(state, core, Command::Live),
        KeyCode::Esc if scanning => apply(state, core, Command::Scan { on: false }),
        KeyCode::Char('+' | '=' | '-' | '0') => listen::volume(state, core, key.code),
        KeyCode::Char('n') => listen::denoise(state, core),
        _ => return false,
    }
    true
}

/// The waterfall's top colour a step further over the floor, or nearer.
fn step_contrast(state: &crate::ui::Screen, up: bool) {
    let mut m = metrics(state);
    let at = CONTRASTS_DB
        .iter()
        .position(|&c| (c - m.ui.ham_contrast_db).abs() < 0.5)
        .unwrap_or(2);
    let to = if up {
        (at + 1).min(CONTRASTS_DB.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    m.ui.ham_contrast_db = CONTRASTS_DB[to];
}

/// What the mouse does on the screen: a tile watches its band, a voice or
/// a point of the waterfall is listened to, the wheel tunes by 10 Hz
/// (`Shift`, 1 kHz), a moment of OVERS plays from there, a chip sets its
/// sideband or width. Whether it was the screen's.
pub(super) fn mouse(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    hit: Option<crate::ui::panel::Target>,
    wheel: Option<bool>,
    shift: bool,
) -> bool {
    use crate::ui::panel::Target;
    match (hit, wheel) {
        (Some(Target::Band(id)), None) => choose_band(state, id),
        (Some(Target::Frequency(_)), Some(up)) => {
            nudge(state, core, if shift { COARSE_HZ } else { FINE_HZ }, up)
        }
        (Some(Target::Frequency(hz)), None) => {
            let to = clicked(state, hz);
            listen_on(state, core, to, None, None);
        }
        (Some(Target::Digit(place)), Some(up)) => {
            listen::move_place(state, core, place, up);
            remember(state);
        }
        (Some(Target::Digit(place)), None) => metrics(state).ui.listen_digit = Some(place),
        (Some(Target::Mode(mode)), None) => {
            let hz = metrics(state).listen.tuning.map(|t| t.hz);
            if let Some(hz) = hz {
                listen_on(state, core, hz, Some(mode), None);
            }
        }
        (Some(Target::Width(hz)), None) => {
            let at = metrics(state).listen.tuning.map(|t| t.hz);
            if let Some(at) = at {
                listen_on(state, core, at, None, Some(f64::from(hz)));
            }
        }
        (Some(Target::Earlier(back_s)), None) => play_from(state, core, back_s),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::metrics;
    use crate::engine::testing::Bench;
    use crate::signal::listen::ListenMode;
    use crate::state::listen::PlayKind;
    use ratatui::crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const PRESET: &str = "listen_ham";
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

    /// The ham screen on 20 m, listening on 14 240 kHz in USB, 2.7 kHz
    /// wide, with two minutes of sound kept.
    fn desk() -> Desk {
        let m = crate::ui::panels::radio::ham::sample::twenty();
        for k in 0..120 {
            m.earlier
                .push(f64::from(k + 1), 14_240_000, &[0.0f32; 8_000]);
        }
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
            section: PRESET.into(),
            ..crate::ui::panels::radio::ham::sample::ui(SIZE.width, SIZE.height)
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

    fn shifted(d: &mut Desk, code: KeyCode) {
        key(d, KeyEvent::new(code, KeyModifiers::SHIFT));
    }

    fn hz(d: &Desk) -> u64 {
        metrics(&d.screen).listen.tuning.unwrap().hz
    }

    fn width(d: &Desk) -> f64 {
        metrics(&d.screen).listen.tuning.unwrap().bandwidth_hz
    }

    fn mode(d: &Desk) -> ListenMode {
        metrics(&d.screen).listen.tuning.unwrap().mode
    }

    fn chosen(d: &Desk) -> Option<&'static str> {
        metrics(&d.screen).ui.ham_choice.map(|b| b.id)
    }

    fn area(d: &Desk, panel: &str) -> ratatui::layout::Rect {
        let m = metrics(&d.screen);
        d.layout.area_of(panel, SIZE, &m.view()).unwrap()
    }

    fn mouse_at(d: &Desk, kind: MouseEventKind, column: u16, row: u16, mods: KeyModifiers) -> bool {
        let event = MouseEvent {
            kind,
            column,
            row,
            modifiers: mods,
        };
        super::super::handle_mouse(event, SIZE, &d.screen, Some(&d.core), &d.layout, None)
    }

    fn click(d: &Desk, panel: &str, dx: u16, dy: u16) -> bool {
        let r = area(d, panel);
        mouse_at(
            d,
            MouseEventKind::Down(MouseButton::Left),
            r.x + dx,
            r.y + dy,
            KeyModifiers::NONE,
        )
    }

    /// Run `f` on a thread of its own and fail rather than hang if it
    /// deadlocks on the state's lock.
    fn within_a_second(f: impl FnOnce() + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            f();
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("the input deadlocked on the state's lock");
    }

    #[test]
    fn left_right_go_voice_to_voice() {
        let mut d = desk();
        press(&mut d, KeyCode::Right);
        assert_eq!(hz(&d), 14_270_000);
        press(&mut d, KeyCode::Left);
        assert_eq!(hz(&d), 14_240_000);
        press(&mut d, KeyCode::Left);
        assert_eq!(hz(&d), 14_222_000);
        assert_eq!(mode(&d), ListenMode::Usb);
        assert_eq!(width(&d), 2_700.0, "the width goes along");
        // Past the last voice, a kilohertz.
        metrics(&d.screen).listen.tuning.as_mut().unwrap().hz = 14_313_000;
        press(&mut d, KeyCode::Right);
        assert_eq!(hz(&d), 14_314_000);
    }

    #[test]
    fn shift_left_right_tune_ten_hertz() {
        let mut d = desk();
        shifted(&mut d, KeyCode::Right);
        assert_eq!(hz(&d), 14_240_010);
        shifted(&mut d, KeyCode::Left);
        shifted(&mut d, KeyCode::Left);
        assert_eq!(hz(&d), 14_239_990);
    }

    #[test]
    fn the_wheel_tunes_ten_hertz_and_shift_wheel_one_khz() {
        let d = desk();
        let r = area(&d, "ham_waterfall");
        let (x, y) = (r.x + 40, r.y + 4);
        assert!(mouse_at(
            &d,
            MouseEventKind::ScrollUp,
            x,
            y,
            KeyModifiers::NONE
        ));
        assert_eq!(hz(&d), 14_240_010);
        assert!(mouse_at(
            &d,
            MouseEventKind::ScrollDown,
            x,
            y,
            KeyModifiers::SHIFT
        ));
        assert_eq!(hz(&d), 14_239_010);
    }

    #[test]
    fn up_down_change_band_skipping_what_the_radio_cannot_tune() {
        let mut d = desk();
        press(&mut d, KeyCode::Up);
        assert_eq!(chosen(&d), Some("ssb_17"));
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Down);
        assert_eq!(chosen(&d), Some("ssb_40"));
        // 2 m is the HF+'s last; 70 cm is past its reach.
        metrics(&d.screen).ui.ham_choice = crate::signal::listen::bands::band("ssb_2");
        press(&mut d, KeyCode::Up);
        assert_eq!(chosen(&d), Some("ssb_2"));
    }

    #[test]
    fn a_picked_gain_stage_takes_up_down_back() {
        let mut d = desk();
        let before = metrics(&d.screen).radio.gains.clone();
        press(&mut d, KeyCode::Char('.'));
        assert!(metrics(&d.screen).ui.gain_stage.is_some());
        // The HF+'s attenuator is at its top, 0 dB: down it goes.
        press(&mut d, KeyCode::Down);
        assert_eq!(chosen(&d), None, "no band change");
        assert_ne!(metrics(&d.screen).radio.gains, before);
    }

    #[test]
    fn u_swaps_the_sideband_and_it_is_kept_for_the_band() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('u'));
        assert_eq!(mode(&d), ListenMode::Lsb);
        assert_eq!(hz(&d), 14_240_000);
        let kept = metrics(&d.screen).ui.ham_tunings.get("ssb_20").cloned();
        assert_eq!(kept.map(|k| k.sideband), Some("LSB".to_string()));
        press(&mut d, KeyCode::Char('u'));
        assert_eq!(mode(&d), ListenMode::Usb);
    }

    #[test]
    fn capital_w_cycles_the_widths() {
        let mut d = desk();
        shifted(&mut d, KeyCode::Char('W'));
        assert_eq!(width(&d), 3_000.0);
        shifted(&mut d, KeyCode::Char('W'));
        assert_eq!(width(&d), 2_400.0);
        shifted(&mut d, KeyCode::Char('W'));
        assert_eq!(width(&d), 2_700.0);
        assert_eq!(hz(&d), 14_240_000);
    }

    #[test]
    fn z_cycles_the_loupe() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(metrics(&d.screen).ui.ham_loupe_hz, 12_000);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(metrics(&d.screen).ui.ham_loupe_hz, 25_000);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(metrics(&d.screen).ui.ham_loupe_hz, 5_000);
    }

    /// `{ }` walk the contrast, 30 dB its middle; `0` keeps its meaning
    /// from the Kitchen radio, the sound's mute.
    #[test]
    fn braces_set_contrast_and_zero_still_mutes() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('}'));
        assert_eq!(metrics(&d.screen).ui.ham_contrast_db, 40.0);
        for _ in 0..5 {
            press(&mut d, KeyCode::Char('{'));
        }
        assert_eq!(metrics(&d.screen).ui.ham_contrast_db, 10.0);
        press(&mut d, KeyCode::Char('}'));
        press(&mut d, KeyCode::Char('}'));
        assert_eq!(metrics(&d.screen).ui.ham_contrast_db, 30.0);
        press(&mut d, KeyCode::Char('0'));
        assert!(metrics(&d.screen).listen.muted);
        assert!(metrics(&d.screen).listen.denoise);
        press(&mut d, KeyCode::Char('n'));
        assert!(!metrics(&d.screen).listen.denoise);
        press(&mut d, KeyCode::Char('n'));
        assert!(metrics(&d.screen).listen.denoise);
    }

    #[test]
    fn capital_r_goes_back_fifteen_then_thirty() {
        let mut d = desk();
        shifted(&mut d, KeyCode::Char('R'));
        let span = metrics(&d.screen).earlier.span().unwrap();
        let p = metrics(&d.screen).listen.playback.expect("playing");
        match p.kind {
            PlayKind::Earlier { from_s, .. } => assert!((span.1 - from_s - 15.0).abs() < 0.1),
            other => panic!("{other:?}"),
        }
        shifted(&mut d, KeyCode::Char('R'));
        let p = metrics(&d.screen).listen.playback.expect("playing");
        match p.kind {
            PlayKind::Earlier { from_s, .. } => assert!((span.1 - from_s - 30.0).abs() < 0.1),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn escape_and_space_return_to_live() {
        let mut d = desk();
        shifted(&mut d, KeyCode::Char('R'));
        assert!(metrics(&d.screen).listen.playback.is_some());
        press(&mut d, KeyCode::Esc);
        assert!(metrics(&d.screen).listen.playback.is_none());
        assert!(metrics(&d.screen).ui.menu.is_none(), "live, not the menu");
        shifted(&mut d, KeyCode::Char('R'));
        let streaming = metrics(&d.screen).radio.hw_streaming;
        press(&mut d, KeyCode::Char(' '));
        assert!(metrics(&d.screen).listen.playback.is_none());
        assert_eq!(metrics(&d.screen).radio.hw_streaming, streaming, "RX stays");
    }

    #[test]
    fn capital_b_starts_the_scan_and_escape_stops_it() {
        let mut d = desk();
        shifted(&mut d, KeyCode::Char('B'));
        assert!(metrics(&d.screen).watch.scan.is_some());
        press(&mut d, KeyCode::Esc);
        assert!(metrics(&d.screen).watch.scan.is_none());
        assert!(
            metrics(&d.screen).ui.menu.is_none(),
            "stopped, not the menu"
        );
        assert_eq!(hz(&d), 14_240_000, "back where it began");
    }

    #[test]
    fn a_click_on_a_voice_tunes_its_carrier_and_elsewhere_rounds_to_100_hz() {
        let d = desk();
        // Inside 14 270's sound, a kilohertz over its carrier.
        assert_eq!(super::clicked(&d.screen, 14_271_000.0), 14_270_000);
        // Off any voice: to 100 Hz.
        assert_eq!(super::clicked(&d.screen, 14_330_049.0), 14_330_000);
        // Through the waterfall's loupe: a click a kilohertz up is inside
        // the voice listened to.
        let r = area(&d, "ham_waterfall");
        let mid = r.x + 1 + 6 + (r.width - 2 - 6) / 2;
        let loupe_row = r.height - 4;
        assert!(click(&d, "ham_waterfall", mid - r.x + 2, loupe_row));
        assert_eq!(hz(&d), 14_240_000);
    }

    #[test]
    fn a_click_on_overs_plays_from_there() {
        let d = desk();
        let r = area(&d, "ham_now");
        // The strip's middle, a minute back.
        assert!(click(&d, "ham_now", r.width / 2, 7));
        let span = metrics(&d.screen).earlier.span().unwrap();
        let p = metrics(&d.screen).listen.playback.expect("playing");
        match p.kind {
            PlayKind::Earlier { from_s, .. } => {
                assert!((span.1 - from_s - 60.0).abs() < 2.0, "{}", span.1 - from_s)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_click_on_a_tile_a_row_and_a_chip() {
        within_a_second(|| {
            let d = desk();
            // BANDS: 189 inner columns, 11 tiles of 17; 40 m is the fourth.
            assert!(click(&d, "ham_bands", 1 + 3 * 17 + 2, 1));
            assert_eq!(chosen(&d), Some("ssb_40"));
            // VOICES: the header, then 14 100.0, then 14 140.0.
            assert!(click(&d, "ham_voices", 3, 3));
            assert_eq!(hz(&d), 14_140_000);
            // NOW's chips: LSB first, 31 columns from the inner right edge.
            let r = area(&d, "ham_now");
            let rb = r.width - 1 - 31;
            assert!(click(&d, "ham_now", rb + 2, 1), "LSB");
            assert_eq!(mode(&d), ListenMode::Lsb);
            assert!(click(&d, "ham_now", rb + 4 * 6 + 2, 1), "3.0 kHz");
            assert_eq!(width(&d), 3_000.0);
        });
    }

    #[test]
    fn plain_w_a_r_brackets_keep_their_global_meaning() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('w'));
        assert!(metrics(&d.screen).waterfall.buffer.paused);
        assert_eq!(width(&d), 2_700.0);
        press(&mut d, KeyCode::Char('a'));
        let last = metrics(&d.screen).log.back().map(|e| e.text.to_string());
        // On the HF+ `a` is the automatic gain.
        assert!(
            last.as_ref().is_some_and(|t| t.starts_with("AGC")),
            "{last:?}"
        );
        press(&mut d, KeyCode::Char('r'));
        assert!(
            metrics(&d.screen).listen.playback.is_none(),
            "plain r plays nothing"
        );
        press(&mut d, KeyCode::Char(']'));
        assert_eq!(
            metrics(&d.screen).ui.ham_contrast_db,
            30.0,
            "] is no contrast"
        );
    }

    #[test]
    fn the_band_and_its_tuning_are_remembered() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('u'));
        press(&mut d, KeyCode::Down);
        assert_eq!(chosen(&d), Some("ssb_40"));
        let kept = metrics(&d.screen)
            .ui
            .ham_tunings
            .get("ssb_20")
            .cloned()
            .unwrap();
        assert_eq!(
            (kept.hz, kept.sideband.as_str(), kept.width),
            (14_240_000, "LSB", 2_700.0)
        );
        // Written and read back.
        let mut cfg = crate::config::SdrtopConfig::default();
        cfg.tui.ham.band = Some("ssb_40".into());
        cfg.tui.ham.bands.insert("ssb_20".into(), kept.clone());
        cfg.tui.ham.bands.insert("sw_41".into(), kept.clone());
        let text = toml::to_string(&cfg).unwrap();
        assert!(
            text.contains("[ham]") && text.contains("[ham.bands.ssb_20]"),
            "{text}"
        );
        let back: crate::config::SdrtopConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.tui.ham, cfg.tui.ham);
        let ui = |band: Option<&str>| {
            let mut config = back.clone();
            config.tui.ham.band = band.map(str::to_string);
            let app = crate::app::App::assemble(
                config,
                None,
                Arc::new(Mutex::new(crate::state::SdrMetrics::fixture())),
                None,
                None,
                None,
            )
            .unwrap();
            let ui = app.screen.ui.borrow();
            (
                ui.ham_choice.map(|b| b.id),
                ui.ham_tunings.keys().cloned().collect::<Vec<_>>(),
            )
        };
        let (choice, kept) = ui(Some("ssb_40"));
        assert_eq!(choice, Some("ssb_40"));
        assert_eq!(kept, ["ssb_20"], "an id that is no amateur band is dropped");
        // An unknown id is no choice: the layout's 20 m stands.
        assert_eq!(ui(Some("ssb_99")).0, None);
        assert_eq!(ui(Some("sw_41")).0, None);
    }
}

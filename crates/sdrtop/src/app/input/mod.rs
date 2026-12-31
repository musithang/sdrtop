// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Keyboard dispatch.
//!
//! Four layers, in this order:
//!
//! 1. **Input mode.** [`handle_key`] looks at `UiState::input_mode` first: while
//!    a frequency, sample rate, sweep bound or marker label is being typed, the
//!    keyboard belongs to [`text`] and nothing else sees it.
//! 2. **The menu.** While it is open it is modal and owns the keyboard, so a
//!    focus handler cannot act on a deck that is currently behind it. It is not
//!    an `InputMode` because input modes represent text being typed.
//! 3. **Panel focus.** [`handle_normal`] asks the layout engine which panel holds
//!    focus and hands the key to that panel's own handler - [`core`], [`bench`](mod@bench),
//!    [`signal`], [`sweep`] or [`rail`].
//! 4. **Global.** Anything a focus handler does not claim falls through to
//!    [`global`], which is also where an unfocused key lands.
//!
//! Every handler below the first layer takes the same [`InputCtx`], so adding a
//! panel handler means writing one function and one line in the dispatch table -
//! not threading six more parameters through the file.

mod airband;
mod bench;
mod castaway;
mod core;
mod ft8;
mod global;
mod ham;
pub(crate) use ham::ham_tuning;
mod adsb;
mod listen;
mod menu;
mod net;
mod noaa;
mod pager;
mod paths;
mod rail;
mod shortwave;
mod signal;
mod sweep;
mod text;
mod watch;

use ratatui::crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};

use crate::event::{DeviceOptionCompletion, DeviceOptionRequest};
use crate::ui;
use crate::ui::InputMode;

/// What the main loop should do next. `PartialEq`/`Debug` so a test can say
/// which one it expected.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum KeyAction {
    Continue,
    Quit,
    ApplyDeviceOption(DeviceOptionRequest),
}

/// Everything a key handler is allowed to touch.
///
/// This used to be seven parameters repeated on every handler and forwarded by
/// hand at each fall-through, which is why some handlers took `device` and some
/// did not, and why the waterfall's fall-through needed a separate
/// `handle_global_no_device` to express "not this one".
///
/// The shared references are `Copy`, so a handler can pull `state` and `core`
/// out into locals and still pass `ctx` on to [`global::handle`] afterwards -
/// that is what keeps the fall-through a single line.
pub(super) struct InputCtx<'a> {
    pub state: &'a crate::ui::Screen,
    /// The engine the keys send their commands to. `None` in observer mode,
    /// when the radio belongs to another process - and temporarily `None`
    /// inside [`global::handle_no_device`].
    pub core: Option<&'a crate::engine::Engine>,
    pub engine: &'a mut ui::LayoutEngine,
    pub show_footer: &'a mut bool,
    /// Focus key → panel name, harvested from the registry by `App::build_ui`.
    pub focus_keys: &'a crate::app::FocusKeys,
}

/// The metrics, locked.
///
/// A poisoned mutex must not kill the TUI - a panic while one handler holds the
/// lock would otherwise take the whole app down on the *next* key. Recovering the
/// guard is that rule, and it was written out at all 122 lock sites in this module
/// before it was written down once here.
pub(super) fn metrics(state: &crate::ui::Screen) -> crate::ui::screen::Locked<'_> {
    state.lock()
}

/// Tune through the engine: the frequency the radio settled on, which a
/// receiver on a tuning grid may round, or the reason it did not.
pub(super) fn tune(core: &crate::engine::Engine, hz: u64) -> Result<u64, String> {
    use crate::engine::command::{Command, Reply};
    match core.apply(Command::Tune { hz }) {
        Reply::Applied { .. } => Ok(core.with_state(|m| m.radio.frequency)),
        Reply::Refused { reason } => Err(reason),
    }
}

/// Tune one step up or down within the band: what ← and → do, and the wheel
/// over a plot. One path, so the two never step differently.
pub(super) fn step_tune(state: &crate::ui::Screen, core: &crate::engine::Engine, up: bool) {
    let new_freq = {
        let m = metrics(state);
        m.caps
            .step_within_band(m.radio.frequency, m.spectrum.step_hz, up)
    };
    let result = tune(core, new_freq);
    let mut m = metrics(state);
    match result {
        Ok(_) => m.ui.note_mode_action(crate::ui::RailMode::Hunt),
        Err(e) => m.push_log(format!("Tune error: {e}")),
    }
}

/// The mouse, turned into what a key would have done, on a screen of `size`:
/// a click on a plot tunes to the frequency under it, snapped to the step;
/// the wheel steps as ← and → do. Anything else, and anything while the
/// menu is open or text is being typed, does nothing. Whether it changed
/// anything, so the frame is redrawn only when it did.
pub fn handle_mouse(
    event: MouseEvent,
    size: ratatui::layout::Rect,
    state: &crate::ui::Screen,
    core: Option<&crate::engine::Engine>,
    engine: &ui::LayoutEngine,
    canvas: Option<&ui::picture::Canvas>,
) -> bool {
    use crate::ui::panel::Target;
    let right = event.kind == MouseEventKind::Down(MouseButton::Right);
    let wheel = match event.kind {
        MouseEventKind::Down(MouseButton::Left | MouseButton::Right) => None,
        MouseEventKind::ScrollUp => Some(true),
        MouseEventKind::ScrollDown => Some(false),
        _ => return false,
    };
    let (Some(core), hit) = (core, {
        let m = metrics(state);
        if m.ui.input_mode != InputMode::Normal || m.ui.menu.is_some() {
            return false;
        }
        // With the pictures: a map in pixels has its marks elsewhere.
        let view = match canvas {
            Some(canvas) => m.view().with_canvas(canvas),
            None => m.view(),
        };
        engine.hit(size, event.column, event.row, &view)
    }) else {
        return false;
    };
    if watch::on_watch(state) {
        match (hit, wheel, right) {
            (Some((_, Target::Follow(mode))), None, false) => watch::set_follow(state, core, mode),
            (Some((_, Target::WatchChannel(i))), None, false) => watch::listen_on(state, core, i),
            (Some((_, Target::WatchChannel(i))), None, true) => watch::toggle_skip(state, core, i),
            (Some((_, Target::WatchCode)), None, false) => watch::lock_on_code(state, core),
            _ => return false,
        }
        return true;
    }
    if airband::on_airband(state) {
        match (hit, wheel, right) {
            (Some((_, Target::Follow(mode))), None, false) => {
                airband::set_follow(state, core, mode)
            }
            (Some((_, Target::Lane(i))), None, false) => airband::listen_on(state, core, i),
            (Some((_, Target::Lane(i))), None, true) => airband::toggle_skip(state, core, i),
            (Some((_, Target::Over(id))), None, false) => airband::play(state, core, id),
            (Some((_, Target::Airport(ident))), None, false) => {
                airband::choose_airport(state, core, ident)
            }
            _ => return false,
        }
        return true;
    }
    if right {
        return false;
    }
    if adsb::on_adsb(state) {
        match (hit, wheel) {
            (Some((_, Target::Aircraft(address))), None) => adsb::choose(state, address),
            _ => return false,
        }
        return true;
    }
    if shortwave::on_shortwave(state) {
        match (hit, wheel) {
            (Some((_, Target::Band(id))), None) => shortwave::choose_band(state, id),
            (Some((_, Target::Station(khz))), None) => shortwave::listen_on(state, core, khz),
            (Some((_, Target::Width(hz))), None) => {
                shortwave::retune(state, core, None, Some(f64::from(hz)))
            }
            (Some((_, Target::Sync(sync))), None) => shortwave::set_sync(state, core, sync),
            _ => return false,
        }
        return true;
    }
    if noaa::on_noaa(state) {
        match (hit, wheel) {
            (Some((_, Target::WatchChannel(i))), None) => noaa::listen_on(state, core, i),
            (Some((_, Target::Alert(id))), None) => noaa::play(state, core, Some(id)),
            _ => return false,
        }
        return true;
    }
    if ham::on_ham(state) {
        let shift = event
            .modifiers
            .contains(ratatui::crossterm::event::KeyModifiers::SHIFT);
        return ham::mouse(state, core, hit.map(|(_, t)| t), wheel, shift);
    }
    if listen::on_listen(state) {
        match (hit, wheel) {
            (Some((_, Target::Frequency(_))), Some(up)) => listen::step_listen(state, core, up),
            (Some((_, Target::Frequency(hz))), None) => {
                let to = listen::clicked(state, hz);
                listen::listen_at(state, core, to, None, None);
            }
            (Some((_, Target::Digit(place))), Some(up)) => {
                listen::move_place(state, core, place, up)
            }
            (Some((_, Target::Digit(place))), None) => metrics(state).ui.listen_digit = Some(place),
            (Some((_, Target::Mode(mode))), None) => {
                // Read apart from the retune: a guard in the `if let` itself
                // lives through its block, and listen_at locks the state too.
                let hz = metrics(state).listen.tuning.map(|t| t.hz);
                if let Some(hz) = hz {
                    listen::listen_at(state, core, hz, Some(mode), None);
                }
            }
            _ => return false,
        }
        return true;
    }
    let Some((_, Target::Frequency(hz))) = hit else {
        return false;
    };
    match wheel {
        Some(up) => step_tune(state, core, up),
        None => {
            let step = metrics(state).spectrum.step_hz.max(1);
            let snapped = (hz / step as f64).round().max(0.0) as u64 * step;
            let result = tune(core, snapped);
            let mut m = metrics(state);
            match result {
                Ok(tuned) => {
                    m.ui.note_mode_action(crate::ui::RailMode::Hunt);
                    m.push_log(format!("Tuned to {:.6} MHz", tuned as f64 / 1e6));
                }
                Err(e) => m.push_log(format!("Tune error: {e}")),
            }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn handle_key(
    key: KeyEvent,
    state: &crate::ui::Screen,
    core: Option<&crate::engine::Engine>,
    engine: &mut ui::LayoutEngine,
    show_footer: &mut bool,
    focus_keys: &crate::app::FocusKeys,
) -> KeyAction {
    let mut ctx = InputCtx {
        state,
        core,
        engine,
        show_footer,
        focus_keys,
    };
    let input_mode = metrics(state).ui.input_mode.clone();
    match input_mode {
        InputMode::Normal => {
            // Layer 2. The menu is modal, so while it is open it owns the
            // keyboard: a panel's focus handler must not act on a deck the user
            // is not currently looking at.
            if metrics(state).ui.menu.is_some() {
                menu::handle(key, &mut ctx)
            } else {
                handle_normal(key, &mut ctx)
            }
        }

        InputMode::FrequencyInput => {
            text::frequency(key, state, core);
            KeyAction::Continue
        }
        InputMode::DeviceOptionInput { id, .. } => text::device_option(key, state, &id),
        InputMode::StationInput { field, .. } => {
            text::station(key, state, field);
            KeyAction::Continue
        }
        InputMode::SampleRateInput => {
            text::sample_rate(key, state, core);
            KeyAction::Continue
        }
        InputMode::MarkerNameInput => {
            text::marker_name(key, state);
            KeyAction::Continue
        }
        InputMode::SweepStartInput => {
            text::sweep_range(key, state, true);
            KeyAction::Continue
        }
        InputMode::SweepStopInput => {
            text::sweep_range(key, state, false);
            KeyAction::Continue
        }
        InputMode::Question(q) => {
            castaway::answer(key, state, q);
            KeyAction::Continue
        }
        InputMode::ReferenceAccuracyInput { address } => {
            text::reference_accuracy(key, state, address);
            KeyAction::Continue
        }
    }
}

pub(super) fn complete_device_option(
    state: &crate::ui::Screen,
    completion: DeviceOptionCompletion,
) -> bool {
    menu::complete_device_option(state, completion)
}

/// Fold an uppercase letter key onto its lowercase twin, leaving every other key
/// alone. See the note in [`handle_normal`] for why this exists and why it lives
/// there rather than at [`handle_key`].
///
/// ASCII only, and letters only: a shifted digit or symbol arrives as its own
/// character (`Shift+1` is `!`), so there is nothing to fold, and folding a
/// non-ASCII character would change what a non-English keyboard sent.
fn fold_key_case(key: KeyEvent) -> KeyEvent {
    match key.code {
        KeyCode::Char(c) if c.is_ascii_uppercase() => KeyEvent {
            code: KeyCode::Char(c.to_ascii_lowercase()),
            ..key
        },
        _ => key,
    }
}

/// The dispatch table: focused panel name → that panel's handler.
///
/// The handler is named after the panel it serves, so this reads as a list of
/// pairs and a missing entry is visible rather than inferred.
fn handle_normal(key: KeyEvent, ctx: &mut InputCtx<'_>) -> KeyAction {
    // Every key hint in the app is capitalised - `[C] Snapshot to log`, `[Q] Quit`,
    // `[J K] Cursor`, `[S/E] Start/End` - but the handlers below are written against
    // lowercase, and only some of them spelled out `Char('c') | Char('C')`. So the
    // same displayed key worked with Shift on the IQ bench and did nothing on the
    // characterization panel next to it, and Shift+Q never quit anywhere.
    //
    // Folding case here rather than in twelve match arms makes it one rule that a
    // new handler cannot forget. It sits in `handle_normal`, not `handle_key`, so
    // the text-entry modes - a marker label is typed, capitals and all - are
    // untouched.
    let key = fold_key_case(key);
    let focused = ctx.engine.focused_panel_name().map(|s| s.to_string());

    match focused.as_deref() {
        Some("spectrum") => core::spectrum(key, ctx),
        Some("waterfall") => core::waterfall(key, ctx),
        Some("iq_diagnostics") => bench::iq_diagnostics(key, ctx),
        Some("rf_chain") => bench::rf_chain(key, ctx),
        Some("timing_vitals") => bench::timing_vitals(key, ctx),
        Some("timing_diagnostics") => bench::timing_diagnostics(key, ctx),
        Some("lab_banner") => bench::lab_banner(key, ctx),
        Some("signal_metrics") => signal::signal_metrics(key, ctx),
        Some("signal_characterization") => signal::signal_characterization(key, ctx),
        Some("fm_demod") => signal::fm_demod(key, ctx),
        Some("sweep_panel") => sweep::sweep_panel(key, ctx),
        Some("net_census") => net::net_census(key, ctx),
        Some("net_bt_piconets") => net::net_bt_piconets(key, ctx),
        Some("net_bt_packets") => net::net_bt_packets(key, ctx),
        Some("net_bt_bench") => net::net_bt_bench(key, ctx),
        Some("net_bt_hops") => net::net_bt_hops(key, ctx),
        Some("net_ble_packets") => net::net_ble_packets(key, ctx),
        Some("net_coded_packets") => net::net_coded_packets(key, ctx),
        Some("net_ble_connection") => net::net_ble_connection(key, ctx),
        Some("net_capability") => net::net_capability(key, ctx),
        Some("net_occupancy") => net::net_occupancy(key, ctx),
        Some("net_coexist") => net::net_coexist(key, ctx),
        Some("net_wifi_survey") => net::net_wifi_survey(key, ctx),
        Some("net_wifi_frames") => net::net_wifi_frames(key, ctx),
        Some("command_rail") => rail::command_rail(key, ctx),
        Some("ft8_map") => ft8::ft8_map(key, ctx),
        Some("listen") => listen::focus(key, ctx),
        Some("listen_dial") => listen::dial(key, ctx),
        // Nothing of its own to move: the global keys, focused or not.
        Some("listen_sound") => global::handle(key, ctx),
        Some("watch_now") => global::handle(key, ctx),
        Some("watch_activity") => global::handle(key, ctx),
        Some("watch_calls") => global::handle(key, ctx),
        Some("watch_band") => global::handle(key, ctx),
        Some("air_now") => global::handle(key, ctx),
        Some("air_desk") => global::handle(key, ctx),
        Some("air_talk") => global::handle(key, ctx),
        Some("air_overs") => global::handle(key, ctx),
        Some("air_band") => global::handle(key, ctx),
        Some("sw_now") => global::handle(key, ctx),
        Some("sw_stations") => global::handle(key, ctx),
        Some("ham_now") => global::handle(key, ctx),
        Some("ham_voices") => global::handle(key, ctx),
        Some("ham_beacons") => global::handle(key, ctx),
        Some("sw_band") => global::handle(key, ctx),
        _ => global::handle(key, ctx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;

    fn ev(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn fold_key_case_matches_the_capitalised_hints() {
        // C6: every hint in the app is capitalised (`[C] Snapshot to log`,
        // `[Q] Quit`, `[S/E] Start/End`) while the handlers are written lowercase.
        for (from, to) in [('C', 'c'), ('Q', 'q'), ('J', 'j'), ('S', 's')] {
            assert_eq!(
                fold_key_case(ev(KeyCode::Char(from))).code,
                KeyCode::Char(to)
            );
        }
        // Lowercase and non-letters pass through untouched.
        for c in ['c', '0', '[', '+', '/'] {
            assert_eq!(fold_key_case(ev(KeyCode::Char(c))).code, KeyCode::Char(c));
        }
        assert_eq!(fold_key_case(ev(KeyCode::Left)).code, KeyCode::Left);
    }

    #[test]
    fn fold_key_case_leaves_non_ascii_alone() {
        // A non-English layout can send letters whose "lowercase" is not what the
        // handlers match on; folding them would change the key that was pressed.
        for c in ['\u{00c1}', '\u{0150}', '\u{00dc}'] {
            assert_eq!(fold_key_case(ev(KeyCode::Char(c))).code, KeyCode::Char(c));
        }
    }

    #[test]
    fn fold_key_case_keeps_the_modifiers() {
        // Shift is still on the event after the fold; nothing downstream reads it
        // today, and a handler that starts to must see what was actually pressed.
        let k = KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT);
        let folded = fold_key_case(k);
        assert_eq!(folded.code, KeyCode::Char('c'));
        assert_eq!(folded.modifiers, KeyModifiers::SHIFT);
    }
}

/// The mouse through the real dispatch: the Tuning desk as it is drawn, every
/// panel registered, a test radio answering the engine's commands.
#[cfg(test)]
mod mouse_tests {
    use super::*;
    use crate::engine::testing::Bench;
    use ratatui::crossterm::event::KeyModifiers;
    use ratatui::layout::Rect;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const SIZE: Rect = Rect {
        x: 0,
        y: 0,
        width: 160,
        height: 48,
    };

    struct Desk {
        screen: crate::ui::Screen,
        core: crate::engine::Engine,
        bench: Arc<Bench>,
        layout: ui::LayoutEngine,
    }

    /// The Tuning desk on a radio at 100 MHz, 10 MS/s, a 100 kHz step, with
    /// a spectrum frame and a waterfall row to click on.
    fn desk() -> Desk {
        let m = crate::state::SdrMetrics::fixture()
            .streaming()
            .with_carrier(1_000_000.0, 30.0);
        let state = Arc::new(Mutex::new(m));
        let bench = Arc::new(Bench::new());
        let core = crate::engine::Engine::new(
            Arc::clone(&state),
            Arc::clone(&bench) as Arc<dyn crate::hardware::SdrDevice>,
        );
        let (layout, _) = crate::app::App::build_ui("command_rail", &HashMap::new(), None, true);
        let screen = crate::ui::Screen::new(state, Default::default());
        Desk {
            screen,
            core,
            bench,
            layout,
        }
    }

    fn at(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn area(d: &Desk, panel: &str) -> Rect {
        let m = metrics(&d.screen);
        d.layout.area_of(panel, SIZE, &m.view()).unwrap()
    }

    fn tuned(d: &Desk) -> Vec<u64> {
        d.bench.tuned.lock().unwrap().clone()
    }

    #[test]
    fn the_tuning_desk_and_listen_capture_the_mouse_and_no_other_layout_does() {
        let d = desk();
        assert!(d.layout.wants_mouse());
        for name in d.layout.preset_names() {
            let mut layout = crate::app::App::build_ui(&name, &HashMap::new(), None, true).0;
            layout.set_preset(&name);
            assert_eq!(
                layout.wants_mouse(),
                name == "command_rail"
                    || name == "listen"
                    || name.starts_with("listen_")
                    || name == "radio_adsb",
                "{name}"
            );
        }
    }

    /// A click on a plot tunes to the frequency the column under it draws,
    /// snapped to the step: on the spectrum and the waterfall alike, and the
    /// two agree on a column they share.
    #[test]
    fn a_click_on_a_plot_tunes_to_the_frequency_its_column_draws() {
        for panel in ["spectrum", "waterfall"] {
            let d = desk();
            let r = area(&d, panel);
            // Three quarters of the way across the plot: 100 MHz + about
            // 2.5 MHz of the 10 MHz span, well clear of the gutter.
            let column = r.x + r.width * 3 / 4;
            let row = r.y + r.height / 2;
            let hit = {
                let m = metrics(&d.screen);
                d.layout.hit(SIZE, column, row, &m.view())
            };
            let Some((name, crate::ui::panel::Target::Frequency(hz))) = hit else {
                panic!("{panel}: nothing under the pointer");
            };
            assert_eq!(name, panel);
            assert!(handle_mouse(
                at(MouseEventKind::Down(MouseButton::Left), column, row),
                SIZE,
                &d.screen,
                Some(&d.core),
                &d.layout,
                None
            ));
            let snapped = (hz / 100_000.0).round() as u64 * 100_000;
            assert_eq!(tuned(&d), vec![snapped], "{panel}");
            assert!(
                (101_500_000..=103_500_000).contains(&snapped),
                "{panel}: {snapped} is not three quarters across 95 to 105 MHz"
            );
        }
    }

    #[test]
    fn the_wheel_steps_as_the_arrow_keys_do() {
        let d = desk();
        let r = area(&d, "spectrum");
        let (column, row) = (r.x + r.width / 2, r.y + r.height / 2);
        handle_mouse(
            at(MouseEventKind::ScrollUp, column, row),
            SIZE,
            &d.screen,
            Some(&d.core),
            &d.layout,
            None,
        );
        handle_mouse(
            at(MouseEventKind::ScrollUp, column, row),
            SIZE,
            &d.screen,
            Some(&d.core),
            &d.layout,
            None,
        );
        handle_mouse(
            at(MouseEventKind::ScrollDown, column, row),
            SIZE,
            &d.screen,
            Some(&d.core),
            &d.layout,
            None,
        );
        assert_eq!(tuned(&d), vec![100_100_000, 100_200_000, 100_100_000]);
    }

    /// What has no target does nothing: a drag, a click off the plots, a
    /// right click, and anything at all while the menu is open.
    #[test]
    fn a_click_or_drag_on_nothing_does_nothing() {
        let d = desk();
        let rail = area(&d, "command_rail");
        let plot = area(&d, "spectrum");
        let (pc, pr) = (plot.x + plot.width / 2, plot.y + plot.height / 2);
        let nothing = [
            at(
                MouseEventKind::Down(MouseButton::Left),
                rail.x + 2,
                rail.y + 2,
            ),
            at(MouseEventKind::ScrollUp, rail.x + 2, rail.y + 2),
            at(MouseEventKind::Drag(MouseButton::Left), pc, pr),
            at(MouseEventKind::Down(MouseButton::Right), pc, pr),
            at(MouseEventKind::Up(MouseButton::Left), pc, pr),
        ];
        for event in nothing {
            assert!(
                !handle_mouse(event, SIZE, &d.screen, Some(&d.core), &d.layout, None),
                "{event:?}"
            );
        }
        metrics(&d.screen).ui.input_mode = InputMode::FrequencyInput;
        assert!(!handle_mouse(
            at(MouseEventKind::Down(MouseButton::Left), pc, pr),
            SIZE,
            &d.screen,
            Some(&d.core),
            &d.layout,
            None
        ));
        assert!(tuned(&d).is_empty());
    }

    /// Every layout that captures the mouse shows a panel that answers it,
    /// so `mouse = true` on a layout with nothing to click is caught.
    #[test]
    fn a_layout_that_captures_the_mouse_shows_a_panel_that_takes_it() {
        let d = desk();
        let cfg = crate::config::LayoutConfig::default_config();
        for (name, preset) in &cfg.presets {
            if preset.mouse {
                assert!(
                    preset.panels.iter().any(|p| d
                        .layout
                        .registry()
                        .get(&p.name)
                        .is_some_and(|panel| panel.takes_mouse())),
                    "{name} captures the mouse and nothing on it takes a click"
                );
            }
        }
    }
}

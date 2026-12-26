// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The airband screen's keys, and what its mouse targets do. Left and right
//! walk the desk's frequencies, up and down the airports; Shift+R plays the
//! session back an over at a time, and Esc returns to live.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{listen, metrics, InputCtx};
use crate::engine::command::{Command, Reply};
use crate::engine::view::airband::Airband;
use crate::signal::watch::FollowMode;

/// What the lanes reach back, seconds: 2, 10 or 30 minutes.
pub(crate) const SPANS_S: [u32; 3] = [120, 600, 1800];

/// Whether the airband screen is the one on show.
pub(super) fn on_airband(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.airband_screen
}

/// The screen's readings as its panels have them.
fn readings(state: &crate::ui::Screen) -> Airband {
    let m = metrics(state);
    crate::ui::panels::radio::airband::readings(&m.view()).readings
}

/// Apply a command, its answer in the log.
fn apply(state: &crate::ui::Screen, core: &crate::engine::Engine, command: Command) {
    let reply = core.apply(command);
    let mut m = metrics(state);
    match reply {
        Reply::Applied { detail } => m.push_log(format!("Airband: {detail}")),
        Reply::Refused { reason } => m.push_log(format!("Airband refused: {reason}")),
    }
}

/// Follow whoever talks, or stay on the frequency listened to.
pub(super) fn set_follow(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    mode: FollowMode,
) {
    apply(state, core, Command::Follow { mode });
}

/// Listen on the desk's frequency `index`, locked there.
pub(super) fn listen_on(state: &crate::ui::Screen, core: &crate::engine::Engine, index: usize) {
    let r = readings(state);
    let Some(hz) = r
        .desk
        .get(index)
        .filter(|l| l.inside)
        .and_then(|l| l.channel.value().map(|c| c.hz))
    else {
        return;
    };
    set_follow(state, core, FollowMode::Lock);
    listen::listen_at(state, core, hz, None, None);
}

/// Never follow the desk's frequency `index`, or follow it again.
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

/// Add the listener's own frequency to the airport watched, or with none
/// take it off.
pub(in crate::app::input) fn add_own(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    hz: Option<u64>,
) {
    match hz {
        Some(hz) => apply(state, core, Command::Custom { hz: Some(hz) }),
        None => metrics(state).push_log("Airband: that is not a frequency"),
    }
}

/// Play over `id` back.
pub(super) fn play(state: &crate::ui::Screen, core: &crate::engine::Engine, id: u64) {
    apply(state, core, Command::PlayOver { id });
}

/// Watch airport `ident`; the frame asks the engine for it. The airport
/// already watched is asked again, which brings a desk the radio has left
/// back into its window.
pub(super) fn choose_airport(
    state: &crate::ui::Screen,
    core: &crate::engine::Engine,
    ident: &'static str,
) {
    let watched = readings(state).airport.value().map(|a| a.ident.clone());
    if watched.as_deref() == Some(ident) {
        apply(
            state,
            core,
            Command::Airport {
                ident: Some(ident.to_string()),
            },
        );
    }
    metrics(state).ui.airband_choice = Some(ident);
}

/// The next watched frequency of the desk left or right of the one
/// listened to; the ends stay the ends.
fn step_lane(state: &crate::ui::Screen, core: &crate::engine::Engine, right: bool) {
    let r = readings(state);
    let lanes: Vec<usize> = (0..r.desk.len())
        .filter(|&i| crate::ui::panels::radio::airband::watched(&r.desk[i]))
        .collect();
    let at = r
        .desk
        .iter()
        .position(|l| l.listened)
        .and_then(|i| lanes.iter().position(|&l| l == i));
    let to = match at {
        Some(k) if right => lanes.get(k + 1).or(lanes.get(k)),
        Some(k) => lanes.get(k.saturating_sub(1)),
        None => lanes.first(),
    };
    if let Some(&to) = to {
        listen_on(state, core, to);
    }
}

/// The next airport up or down the list DESK offers, controlled ones
/// first; the ends stay the ends.
fn step_airport(state: &crate::ui::Screen, core: &crate::engine::Engine, further: bool) {
    let r = readings(state);
    let Some(near) = r.airports.value() else {
        return;
    };
    let at = near.iter().position(|a| a.watched);
    let to = match at {
        Some(i) if further => near.get(i + 1).or(near.get(i)),
        Some(i) => near.get(i.saturating_sub(1)),
        None => near.first(),
    };
    if let Some(ident) = to.and_then(|a| crate::ui::panels::radio::airband::airport_ident(&a.ident))
    {
        choose_airport(state, core, ident);
    }
}

/// The screen's own keys, claimed only while it is on show; anything else
/// declines to the global table.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let state = ctx.state;
    let (true, Some(core)) = (on_airband(state), ctx.core) else {
        return false;
    };
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    match key.code {
        KeyCode::Left | KeyCode::Right => step_lane(state, core, key.code == KeyCode::Right),
        // A gain stage picked with `,` or `.` keeps the arrows, as on every
        // other screen; otherwise they walk the airports.
        KeyCode::Up | KeyCode::Down if metrics(state).ui.gain_stage.is_none() => {
            step_airport(state, core, key.code == KeyCode::Down)
        }
        // Shift, so a plain `r` still resets as everywhere else.
        KeyCode::Char('r') if shift => apply(state, core, Command::PlayBack),
        // Back to live; with nothing playing, Esc is the menu's as ever.
        KeyCode::Esc if metrics(state).listen.playback.is_some() => {
            apply(state, core, Command::Live)
        }
        KeyCode::Enter => {
            // Read apart: the state's guard would live through the whole
            // statement, and the readings lock it again.
            let chosen = metrics(state).ui.airband_choice;
            let ident = chosen.or_else(|| {
                readings(state)
                    .airport
                    .value()
                    .and_then(|a| crate::ui::panels::radio::airband::airport_ident(&a.ident))
            });
            apply(
                state,
                core,
                Command::Airport {
                    ident: ident.map(str::to_string),
                },
            );
        }
        KeyCode::Delete if shift => apply(state, core, Command::Custom { hz: None }),
        KeyCode::Char('f') if shift => set_follow(state, core, FollowMode::Follow),
        KeyCode::Char('l') => set_follow(state, core, FollowMode::Lock),
        KeyCode::Char('x') if shift => {
            let listened = readings(state).desk.iter().position(|l| l.listened);
            match listened {
                Some(i) => toggle_skip(state, core, i),
                None => metrics(state).push_log("Airband: nothing is listened to, to skip"),
            }
        }
        KeyCode::Char('z') => {
            let mut m = metrics(state);
            let at = SPANS_S.iter().position(|s| *s == m.ui.airband_span_s);
            m.ui.airband_span_s = SPANS_S[at.map_or(0, |i| (i + 1) % SPANS_S.len())];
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
    use crate::signal::watch::FollowMode;
    use crate::ui::panels::radio::airband::sample;
    use ratatui::crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const PRESET: &str = "listen_air";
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

    /// The airband screen on Vienna, the tower listened to.
    fn desk() -> Desk {
        let m = sample::tuned();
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
            airband_screen: true,
            ..sample::ui(SIZE.width, SIZE.height)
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

    fn hz(d: &Desk) -> u64 {
        metrics(&d.screen).listen.tuning.unwrap().hz
    }

    fn desk_hz(kind: &str) -> u64 {
        let desk = monas::sked::airports::desk("LOWW").unwrap();
        desk.freqs
            .iter()
            .find(|f| f.kind == kind)
            .and_then(|f| f.hz)
            .unwrap()
    }

    fn follow(d: &Desk) -> FollowMode {
        metrics(&d.screen).watch.follow
    }

    fn area(d: &Desk, panel: &str) -> ratatui::layout::Rect {
        let m = metrics(&d.screen);
        d.layout.area_of(panel, SIZE, &m.view()).unwrap()
    }

    fn mouse(d: &Desk, button: MouseButton, panel: &str, dx: u16, dy: u16) -> bool {
        let r = area(d, panel);
        let event = MouseEvent {
            kind: MouseEventKind::Down(button),
            column: r.x + dx,
            row: r.y + dy,
            modifiers: KeyModifiers::NONE,
        };
        super::super::handle_mouse(event, SIZE, &d.screen, Some(&d.core), &d.layout, None)
    }

    fn click(d: &Desk, panel: &str, dx: u16, dy: u16) -> bool {
        mouse(d, MouseButton::Left, panel, dx, dy)
    }

    #[test]
    fn left_right_walk_the_desk_and_lock() {
        let mut d = desk();
        assert_eq!(follow(&d), FollowMode::Follow);
        press(&mut d, KeyCode::Right);
        assert_eq!(hz(&d), desk_hz("DIR"), "RMP and APP are out of the window");
        assert_eq!(follow(&d), FollowMode::Lock);
        press(&mut d, KeyCode::Left);
        press(&mut d, KeyCode::Left);
        assert_eq!(hz(&d), desk_hz("GND"));
        for _ in 0..3 {
            press(&mut d, KeyCode::Left);
        }
        assert_eq!(hz(&d), desk_hz("CLD"), "the first stays the first");
    }

    #[test]
    fn up_down_walk_the_airports_unless_a_stage_is_picked() {
        let mut d = desk();
        press(&mut d, KeyCode::Down);
        assert_eq!(metrics(&d.screen).ui.airband_choice, Some("LOAV"));
        press(&mut d, KeyCode::Up);
        assert_eq!(metrics(&d.screen).ui.airband_choice, Some("LOWW"));
        press(&mut d, KeyCode::Up);
        assert_eq!(metrics(&d.screen).ui.airband_choice, Some("LOWW"));
        let mut d = desk();
        let before = metrics(&d.screen).radio.gains.clone();
        press(&mut d, KeyCode::Char('.'));
        press(&mut d, KeyCode::Down);
        assert_eq!(
            metrics(&d.screen).ui.airband_choice,
            None,
            "no airport change"
        );
        assert_ne!(metrics(&d.screen).radio.gains, before);
    }

    #[test]
    fn capital_r_walks_back_and_escape_returns_live() {
        let mut d = desk();
        let list = metrics(&d.screen).overs.list();
        shifted(&mut d, 'R');
        let first = metrics(&d.screen).listen.playback.expect("playing").id;
        assert_eq!(
            first, list[1].id,
            "the newest ended over, not the one on air"
        );
        shifted(&mut d, 'R');
        assert_eq!(metrics(&d.screen).listen.playback.unwrap().id, list[2].id);
        press(&mut d, KeyCode::Esc);
        assert!(metrics(&d.screen).listen.playback.is_none());
        assert!(
            metrics(&d.screen).ui.menu.is_none(),
            "Esc went to live, not the menu"
        );
        press(&mut d, KeyCode::Esc);
        assert!(
            metrics(&d.screen).ui.menu.is_some(),
            "with nothing playing, the menu"
        );
    }

    #[test]
    fn z_cycles_two_ten_thirty_minutes() {
        let mut d = desk();
        let span = |d: &Desk| metrics(&d.screen).ui.airband_span_s;
        assert_eq!(span(&d), 120);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(span(&d), 600);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(span(&d), 1800);
        press(&mut d, KeyCode::Char('z'));
        assert_eq!(span(&d), 120);
    }

    #[test]
    fn capital_x_and_a_right_click_skip_a_lane() {
        let mut d = desk();
        let skipped = |d: &Desk| metrics(&d.screen).watch.skipped.clone();
        shifted(&mut d, 'X');
        assert!(skipped(&d).contains(&3), "the tower: {:?}", skipped(&d));
        shifted(&mut d, 'X');
        assert!(!skipped(&d).contains(&3));
        // TALK: the clearance first, the ground under it.
        assert!(mouse(&d, MouseButton::Right, "air_talk", 3, 2));
        assert!(skipped(&d).contains(&1), "the ground: {:?}", skipped(&d));
    }

    #[test]
    fn plain_r_still_resets() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('r'));
        assert!(metrics(&d.screen).listen.playback.is_none());
        let log = metrics(&d.screen)
            .log
            .iter()
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!log.contains("Airband"), "{log}");
    }

    #[test]
    fn f_adds_an_own_frequency_and_shift_delete_takes_it_off() {
        let mut d = desk();
        press(&mut d, KeyCode::Char('f'));
        for c in "122.975".chars() {
            press(&mut d, KeyCode::Char(c));
        }
        press(&mut d, KeyCode::Enter);
        assert_eq!(metrics(&d.screen).watch.own_hz, Some(122_975_000));
        assert_eq!(hz(&d), 122_975_000);
        assert_eq!(follow(&d), FollowMode::Lock);
        key(&mut d, KeyEvent::new(KeyCode::Delete, KeyModifiers::SHIFT));
        assert_eq!(metrics(&d.screen).watch.own_hz, None);
    }

    #[test]
    fn enter_watches_the_airport_again() {
        let mut d = desk();
        press(&mut d, KeyCode::Enter);
        let log = metrics(&d.screen)
            .log
            .iter()
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(log.contains("Airband: watching LOWW"), "{log}");
    }

    #[test]
    fn a_click_on_a_tile_a_lane_an_over_and_an_airport() {
        let d = desk();
        // DESK: tiles of 16 from the inner left edge, a column in; DIR is
        // the fifth.
        assert!(click(&d, "air_desk", 2 + 4 * 16, 2));
        assert_eq!(hz(&d), desk_hz("DIR"));
        assert_eq!(follow(&d), FollowMode::Lock);
        // TALK: the ground's name.
        assert!(click(&d, "air_talk", 3, 2));
        assert_eq!(hz(&d), desk_hz("GND"));
        // NOW: FOLLOW, 28 columns from the inner right edge.
        let now = area(&d, "air_now");
        assert!(click(&d, "air_now", now.width - 1 - 28 + 2, 1));
        assert_eq!(follow(&d), FollowMode::Follow);
        // OVERS: the header, then the over on air, then the ground's.
        let list = metrics(&d.screen).overs.list();
        assert!(click(&d, "air_overs", 5, 3));
        assert_eq!(metrics(&d.screen).listen.playback.unwrap().id, list[1].id);
        // TALK: an over on the clearance's lane plays it.
        let (cld, mid) = {
            let m = metrics(&d.screen);
            let r = crate::ui::panels::radio::airband::readings(&m.view()).readings;
            let o = r.overs.iter().find(|o| o.channel == 0).unwrap().clone();
            (o.id, (o.began_ago_s + o.ended_ago_s.unwrap()) / 2.0)
        };
        let talk = area(&d, "air_talk");
        let at = crate::ui::panels::radio::airband::talk::column_of(talk.width - 2, mid, 120.0);
        assert!(click(&d, "air_talk", 1 + at, 1));
        assert_eq!(metrics(&d.screen).listen.playback.unwrap().id, cld);
        // DESK: the second airport's chip.
        assert!(click(&d, "air_desk", 5 + 13 + 2, 1));
        assert_eq!(metrics(&d.screen).ui.airband_choice, Some("LOAV"));
        // A click where nothing is changes nothing.
        assert!(!click(&d, "air_band", 3, 3));
    }
}

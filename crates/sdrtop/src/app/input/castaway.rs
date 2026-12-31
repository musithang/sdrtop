// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Castaway's keys, live whenever its sky is on screen, on either look.
//!
//! **Section-scoped and declining**, as the ADS-B sky's are. `↑` `↓` choose a
//! satellite by its number, unless a gain stage was picked. `v` goes from the
//! dome to the panorama and back, `k` keeps the sky in a file and `c` sets
//! this one against those kept; on the screen of one satellite there is no
//! sky, and those two decline. `Enter` goes to that screen and back.
//!
//! **What cannot be undone is asked first**: `0`, which lets go of the
//! night, and `u`, which writes the place over the station's. The place that
//! was asked about is the one taken, whatever is worked out meanwhile.
//!
//! **No line of the log holds the place**: a log gets pasted into reports.

use std::path::Path;
use std::sync::Arc;

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{metrics, InputCtx};
use crate::export::castaway::{kept, name, read};
use crate::ui::panels::radio::castaway::{now, place::decimals, to_follow, SATELLITE};
use crate::ui::screen::{InputMode, Question};

const DOME: &str = "radio_castaway";
const PANORAMA: &str = "radio_castaway_panorama";

/// Handle `key` if Castaway is on and it is one of its own. Returns whether
/// it was.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let mut m = metrics(ctx.state);
    if !m.ui.is_castaway_section() {
        return false;
    }
    let gain_picked = m.ui.gain_stage.is_some();
    let one = ctx.engine.active_preset() == SATELLITE;
    match key.code {
        KeyCode::Char('v' | 'c') if one => return false,
        KeyCode::Enter => {
            let to = if !one {
                if let Some(n) = to_follow(&m.castaway) {
                    m.castaway.view.selected = Some(n);
                }
                m.castaway.view.from_panorama = ctx.engine.active_preset() == PANORAMA;
                SATELLITE
            } else if m.castaway.view.from_panorama {
                PANORAMA
            } else {
                DOME
            };
            drop(m);
            super::global::presets::try_set_preset(ctx.engine, ctx.state, to);
        }
        KeyCode::Up | KeyCode::Down if gain_picked => return false,
        KeyCode::Up | KeyCode::Down => {
            let night = crate::engine::view::castaway::of(&m.castaway, now());
            let up: Vec<u8> = night
                .overhead
                .value()
                .map(|v| v.iter().map(|u| u.satellite).collect())
                .unwrap_or_default();
            m.castaway.view.step(&up, key.code == KeyCode::Down);
        }
        KeyCode::Char('v') => {
            drop(m);
            let to = if ctx.engine.active_preset() == DOME {
                PANORAMA
            } else {
                DOME
            };
            super::global::presets::try_set_preset(ctx.engine, ctx.state, to);
        }
        KeyCode::Char('k') => {
            drop(m);
            keep(ctx.state, &crate::export::destination::default_dir());
        }
        KeyCode::Char('c') => {
            drop(m);
            compare(ctx.state, &crate::export::destination::default_dir());
        }
        KeyCode::Char('u') => {
            let night = crate::engine::view::castaway::of(&m.castaway, now());
            match night.place.value() {
                Some(p) => {
                    m.ui.input_mode = InputMode::Question(Question::TakePlace {
                        latitude_deg: p.latitude_deg,
                        longitude_deg: p.longitude_deg,
                        within_km: p.within_km,
                    });
                }
                None => m.push_log("Castaway: there is no place to use yet"),
            }
        }
        KeyCode::Char('0') => {
            if m.castaway.calls > 0 {
                m.ui.input_mode = InputMode::Question(Question::ForgetNight);
            } else {
                m.push_log("Castaway: there is nothing to forget");
            }
        }
        _ => return false,
    }
    true
}

/// The answer to a question: only `y` is a yes, and any other key but `n`
/// and Esc leaves it asked.
pub(super) fn answer(key: KeyEvent, state: &crate::ui::Screen, q: Question) {
    let mut m = metrics(state);
    let yes = match key.code {
        KeyCode::Char('y' | 'Y') => true,
        KeyCode::Char('n' | 'N') | KeyCode::Esc => false,
        _ => return,
    };
    m.ui.input_mode = InputMode::Normal;
    if !yes {
        return;
    }
    match q {
        Question::ForgetNight => {
            m.castaway.forget();
            m.push_log("Castaway: all forgotten, it begins again");
        }
        Question::TakePlace {
            latitude_deg,
            longitude_deg,
            within_km,
        } => {
            // As it was shown, and no finer than it is known.
            let fine = 10f64.powi(decimals(within_km));
            m.home.latitude = Some((latitude_deg * fine).round() / fine);
            m.home.longitude = Some((longitude_deg * fine).round() / fine);
            m.push_log("Castaway: its place is your station now (Options \u{203a} Station)");
        }
    }
}

fn keep(state: &crate::ui::Screen, dir: &Path) {
    let mut m = metrics(state);
    let unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let writer = format!("sdrtop {}", crate::cli::VERSION);
    let written = std::fs::create_dir_all(dir)
        .map_err(|e| format!("cannot use {}: {e}", dir.display()))
        .and_then(|()| crate::export::castaway_sky(&m, dir, unix_secs, &writer));
    m.push_log(match written {
        Ok(w) => format!("Castaway: this sky is kept in {}", w.path.display()),
        Err(why) => format!("Castaway: {why}"),
    });
}

/// The kept sky before the one compared with now: the newest first, and
/// after the oldest none.
fn compare(state: &crate::ui::Screen, dir: &Path) {
    let mut m = metrics(state);
    let all = kept(dir);
    let next = match &m.castaway.view.against {
        None => all.first(),
        Some(k) => all.iter().find(|p| name(p) < k.file),
    };
    let Some(path) = next else {
        let line = if m.castaway.view.against.take().is_some() {
            "Castaway: compared with none"
        } else {
            "Castaway: no sky is kept yet; K keeps this one"
        };
        m.push_log(line);
        return;
    };
    match read(path) {
        Ok(k) => {
            m.push_log(format!("Castaway: compared with the sky of {}", k.when));
            m.castaway.view.against = Some(Arc::new(k));
        }
        Err(why) => m.push_log(format!("Castaway: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::ui::panels::radio::castaway::sample;
    use std::collections::HashMap;

    struct Desk {
        state: crate::ui::Screen,
        engine: crate::ui::LayoutEngine,
        _clock: sample::Clock,
    }

    fn desk(section: &str) -> Desk {
        let (m, _clock) = sample::after(3.0);
        let ui = crate::ui::UiState {
            section: section.into(),
            ..crate::ui::UiState::default()
        };
        let mut engine = App::build_ui(DOME, &HashMap::new(), None, true).0;
        engine.set_preset(DOME);
        Desk {
            state: crate::ui::Screen::new(Arc::new(std::sync::Mutex::new(m)), ui),
            engine,
            _clock,
        }
    }

    impl Desk {
        fn press(&mut self, code: KeyCode) {
            super::super::handle_key(
                KeyEvent::from(code),
                &self.state,
                None,
                &mut self.engine,
                &mut true,
                &HashMap::new(),
            );
        }

        fn key(&mut self, c: char) {
            self.press(KeyCode::Char(c));
        }
    }

    const ON: &str = crate::signal::castaway::SECTION;

    #[test]
    fn nothing_is_taken_over_without_a_yes() {
        let mut d = desk(ON);
        for no in [KeyCode::Char('n'), KeyCode::Esc] {
            d.key('u');
            assert!(matches!(
                d.state.lock().ui.input_mode,
                InputMode::Question(Question::TakePlace { .. })
            ));
            // Neither Enter nor a slip of the finger is a yes.
            d.press(KeyCode::Enter);
            d.key('x');
            assert!(d.state.lock().ui.input_mode != InputMode::Normal);
            d.press(no);
            assert!(d.state.lock().ui.input_mode == InputMode::Normal);
            assert_eq!(d.state.lock().home.position(), None);
            d.key('0');
            d.press(no);
            assert!(d.state.lock().castaway.calls > 0);
        }
        d.key('u');
        d.key('y');
        let (lat, lon) = d.state.lock().home.position().unwrap();
        assert!((lat - 47.497).abs() < 0.03 && (lon - 19.04).abs() < 0.04);
        assert_eq!(lat, (lat * 100.0).round() / 100.0, "no finer than shown");
        d.key('0');
        d.key('y');
        let m = d.state.lock();
        assert!(m.castaway.calls == 0 && m.castaway.answer.is_none());
        assert_eq!(m.home.position(), Some((lat, lon)), "the station stays");
    }

    #[test]
    fn the_place_is_not_in_the_log() {
        let mut d = desk(ON);
        d.key('u');
        d.key('y');
        d.key('0');
        d.key('y');
        d.key('u');
        let m = d.state.lock();
        let log: String = m.log.iter().map(|l| format!("{}\n", l.text)).collect();
        assert!(log.contains("its place is your station now"), "{log}");
        assert!(!log.contains("47.") && !log.contains("19.0"), "{log}");
    }

    #[test]
    fn a_picked_gain_stage_takes_the_arrows_back() {
        let mut d = desk(ON);
        d.press(KeyCode::Down);
        let chosen = d.state.lock().castaway.view.selected;
        assert!(chosen.is_some());
        d.state.lock().ui.gain_stage = Some(0);
        d.press(KeyCode::Down);
        assert_eq!(d.state.lock().castaway.view.selected, chosen);
    }

    #[test]
    fn v_goes_to_the_other_look_and_back() {
        let mut d = desk(ON);
        d.key('v');
        assert_eq!(d.engine.active_preset(), PANORAMA);
        d.key('v');
        assert_eq!(d.engine.active_preset(), DOME);
    }

    #[test]
    fn enter_goes_and_comes_back_to_the_same_look() {
        let mut d = desk(ON);
        d.press(KeyCode::Enter);
        assert_eq!(d.engine.active_preset(), SATELLITE);
        let followed = d.state.lock().castaway.view.selected;
        assert!(followed.is_some(), "the highest up, with none chosen");
        // The sky's own keys do nothing where there is none.
        d.key('v');
        d.key('c');
        assert_eq!(d.engine.active_preset(), SATELLITE);
        assert!(d.state.lock().castaway.view.against.is_none());
        d.press(KeyCode::Enter);
        assert_eq!(d.engine.active_preset(), DOME);
        d.key('v');
        d.press(KeyCode::Enter);
        d.press(KeyCode::Enter);
        assert_eq!(d.engine.active_preset(), PANORAMA);
        assert_eq!(d.state.lock().castaway.view.selected, followed);
    }

    /// Following does not hop to another when the one followed has set.
    #[test]
    fn it_stays_with_one_that_has_set() {
        let mut d = desk(ON);
        let set = sample::one(&d.state.lock(), |s| s.now.value().is_none());
        d.state.lock().castaway.view.selected = Some(set);
        d.press(KeyCode::Enter);
        assert_eq!(to_follow(&d.state.lock().castaway), None);
        assert_eq!(d.state.lock().castaway.view.selected, Some(set));
        d.press(KeyCode::Down);
        let now = d.state.lock().castaway.view.selected;
        assert!(now.is_some() && now != Some(set), "asked to, it moves on");
    }

    #[test]
    fn elsewhere_they_decline() {
        let mut d = desk("lab");
        for c in ['v', 'u', '0'] {
            d.key(c);
        }
        d.press(KeyCode::Down);
        assert_eq!(d.engine.active_preset(), DOME);
        let m = d.state.lock();
        assert!(m.ui.input_mode == InputMode::Normal && m.castaway.view.selected.is_none());
    }

    #[test]
    fn a_kept_sky_is_compared_with_and_then_let_go() {
        let d = desk(ON);
        let dir = std::env::temp_dir().join(format!("sdrtop-compare-{}", std::process::id()));
        compare(&d.state, &dir);
        assert!(d.state.lock().castaway.view.against.is_none());
        keep(&d.state, &dir);
        compare(&d.state, &dir);
        let m = d.state.lock().castaway.clone();
        let a = crate::engine::view::castaway::against(&m).unwrap();
        assert!(a.ways.iter().flatten().all(|(now, then)| now == then));
        assert!(a.ways.iter().flatten().count() > 0);
        assert_eq!(a.turned, crate::engine::view::castaway::Turned::Unsure);
        compare(&d.state, &dir);
        assert!(d.state.lock().castaway.view.against.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The NOAA Weather Radio screen's keys, and what its mouse targets do.
//! The digits are its channels, as a weather receiver's are.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{listen, metrics, watch, InputCtx};
use crate::engine::command::Command;
use crate::engine::view::noaa::Noaa;
use crate::engine::view::Clock;
use crate::signal::listen::bands::band;
use crate::state::listen::PlayKind;
use crate::ui::panels::radio::noaa::{in_force, now_ms, shown, MAP_FROM, RANGES_KM, SPANS_S};

/// Whether the weather radio is the screen on show.
pub(super) fn on_noaa(state: &crate::ui::Screen) -> bool {
    metrics(state).ui.noaa_screen
}

fn readings(state: &crate::ui::Screen) -> Noaa {
    let m = metrics(state);
    crate::engine::view::noaa::noaa(&m, Clock::now()).readings
}

/// Listen on channel `index` (from 0), as the band is listened to.
pub(super) fn listen_on(state: &crate::ui::Screen, core: &crate::engine::Engine, index: usize) {
    let Some(b) = band("noaa") else {
        return;
    };
    if let Some(c) = b.channels().get(index) {
        listen::listen_at(state, core, c.hz, Some(b.mode), Some(b.bandwidth_hz));
    }
}

/// Play the message after alert `id`, or with none after the newest.
pub(super) fn play(state: &crate::ui::Screen, core: &crate::engine::Engine, id: Option<u64>) {
    watch::apply(state, core, Command::PlayAlert { id });
}

/// Whether an alert's message is playing.
fn playing(state: &crate::ui::Screen) -> bool {
    let playback = metrics(state).listen.playback;
    playback.is_some_and(|p| p.kind == PlayKind::Alert)
}

/// The screen's own keys, claimed only while it is on show; anything else
/// declines to the global table.
pub(super) fn handle(key: KeyEvent, ctx: &mut InputCtx<'_>) -> bool {
    let state = ctx.state;
    let (true, Some(core)) = (on_noaa(state), ctx.core) else {
        return false;
    };
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    match key.code {
        KeyCode::Char(c @ '1'..='7') => listen_on(state, core, c as usize - '1' as usize),
        KeyCode::Left | KeyCode::Right => {
            let r = readings(state);
            let to = match r.listened.value().map(|&n| usize::from(n) - 1) {
                Some(i) if key.code == KeyCode::Right => (i + 1).min(6),
                Some(i) => i.saturating_sub(1),
                None => r.strongest.value().map_or(0, |&n| usize::from(n) - 1),
            };
            listen_on(state, core, to);
        }
        // Shift, so a plain `s` and `w` keep their meaning everywhere.
        KeyCode::Char('s') if shift => {
            let strongest = readings(state).strongest;
            match strongest.value() {
                Some(&n) => listen_on(state, core, usize::from(n) - 1),
                None => metrics(state).push_log(format!(
                    "Weather radio: {}",
                    strongest.absent().unwrap_or("nothing measured")
                )),
            }
        }
        KeyCode::Char('w') if shift => {
            let mut m = metrics(state);
            let at = SPANS_S.iter().position(|s| *s == m.ui.noaa_span_s);
            m.ui.noaa_span_s = SPANS_S[at.map_or(0, |i| (i + 1) % SPANS_S.len())];
        }
        KeyCode::Char('z') if metrics(state).ui.screen_cols >= MAP_FROM => {
            let mut m = metrics(state);
            let at = RANGES_KM.iter().position(|r| *r == m.ui.noaa_range_km);
            m.ui.noaa_range_km = RANGES_KM[at.map_or(0, |i| (i + 1) % RANGES_KM.len())];
        }
        // The warning on show, else the newest alert; again, back to live.
        KeyCode::Char('p') if playing(state) => watch::apply(state, core, Command::Live),
        KeyCode::Char('p') => {
            let put_by = metrics(state).ui.noaa_put_by;
            let r = readings(state);
            let on_show = shown(&in_force(&r, now_ms()), put_by);
            let id = on_show.or(r.alerts.first()).and_then(|a| a.on.first());
            play(state, core, id.map(|c| c.id));
        }
        KeyCode::Esc if playing(state) => watch::apply(state, core, Command::Live),
        // The warnings in force put aside, or shown again.
        KeyCode::Backspace => {
            let r = readings(state);
            let force = in_force(&r, now_ms());
            if force.is_empty() {
                return false;
            }
            let mut m = metrics(state);
            m.ui.noaa_put_by = shown(&force, m.ui.noaa_put_by)
                .and_then(|_| force.iter().filter_map(|a| a.first_id()).max());
        }
        KeyCode::Char('<' | '>' | 'x') => listen::squelch(state, core, key.code),
        KeyCode::Char('+' | '=' | '-' | '0') => listen::volume(state, core, key.code),
        // Only while the radio is off the band; otherwise `o` is what it is
        // everywhere else.
        KeyCode::Char('o') if crate::ui::panels::radio::noaa::outside(&readings(state)) => {
            watch::apply(
                state,
                core,
                Command::Watch {
                    band: Some("noaa".to_string()),
                    at_hz: None,
                },
            );
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::metrics;
    use crate::engine::testing::Bench;
    use ratatui::crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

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

    /// The screen on channel 6, channel 4 the strongest.
    fn desk() -> Desk {
        desk_of(crate::ui::panels::radio::noaa::sample::tuned())
    }

    fn desk_of(mut m: crate::state::SdrMetrics) -> Desk {
        m.listen.tuning.as_mut().unwrap().hz = 162_525_000;
        let state = Arc::new(Mutex::new(m));
        let core = crate::engine::Engine::new(
            Arc::clone(&state),
            Arc::new(Bench::new()) as Arc<dyn crate::hardware::SdrDevice>,
        );
        let (mut layout, _) = crate::app::App::build_ui("listen_noaa", &HashMap::new(), None, true);
        layout.set_preset("listen_noaa");
        let ui = crate::ui::panels::radio::noaa::sample::ui(SIZE.width, SIZE.height);
        Desk {
            screen: crate::ui::Screen::new(state, ui),
            core,
            layout,
        }
    }

    fn key(d: &mut Desk, code: KeyCode, modifiers: KeyModifiers) {
        let mut show_footer = true;
        super::super::handle_key(
            KeyEvent::new(code, modifiers),
            &d.screen,
            Some(&d.core),
            &mut d.layout,
            &mut show_footer,
            &HashMap::new(),
        );
    }

    fn khz(d: &Desk) -> u64 {
        metrics(&d.screen).listen.tuning.unwrap().hz / 1000
    }

    #[test]
    fn a_digit_is_a_channel() {
        let mut d = desk();
        key(&mut d, KeyCode::Char('1'), KeyModifiers::NONE);
        assert_eq!(khz(&d), 162_400);
        key(&mut d, KeyCode::Char('7'), KeyModifiers::NONE);
        assert_eq!(khz(&d), 162_550);
        key(&mut d, KeyCode::Char('8'), KeyModifiers::NONE);
        assert_eq!(khz(&d), 162_550, "there is no eighth");
    }

    #[test]
    fn the_arrows_step_and_stop_at_the_ends() {
        let mut d = desk();
        key(&mut d, KeyCode::Right, KeyModifiers::NONE);
        key(&mut d, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(khz(&d), 162_550);
        key(&mut d, KeyCode::Left, KeyModifiers::NONE);
        assert_eq!(khz(&d), 162_525);
    }

    #[test]
    fn capital_s_is_the_strongest_and_a_plain_s_still_the_rate() {
        let mut d = desk();
        key(&mut d, KeyCode::Char('S'), KeyModifiers::SHIFT);
        assert_eq!(khz(&d), 162_475);
        key(&mut d, KeyCode::Char('s'), KeyModifiers::NONE);
        assert!(metrics(&d.screen).ui.input_mode == crate::ui::InputMode::SampleRateInput);
    }

    #[test]
    fn capital_w_walks_the_waterfalls_spans() {
        let mut d = desk();
        let mut seen = Vec::new();
        for _ in 0..3 {
            key(&mut d, KeyCode::Char('W'), KeyModifiers::SHIFT);
            seen.push(metrics(&d.screen).ui.noaa_span_s);
        }
        assert_eq!(seen, [600, 3600, 30]);
    }

    #[test]
    fn z_walks_the_maps_range_where_there_is_a_map() {
        let mut d = desk();
        let mut seen = Vec::new();
        for _ in 0..5 {
            key(&mut d, KeyCode::Char('z'), KeyModifiers::NONE);
            seen.push(metrics(&d.screen).ui.noaa_range_km);
        }
        assert_eq!(seen, [50, 100, 200, 400, 0]);
        metrics(&d.screen).ui.screen_cols = 120;
        key(&mut d, KeyCode::Char('z'), KeyModifiers::NONE);
        assert_eq!(metrics(&d.screen).ui.noaa_range_km, 0);
    }

    #[test]
    fn p_plays_the_warning_on_show_and_again_goes_live() {
        let mut d = desk_of(crate::ui::panels::radio::noaa::sample::warned());
        let clearest = {
            let m = metrics(&d.screen);
            let clock = crate::engine::view::Clock::now();
            crate::engine::view::noaa::noaa(&m, clock).readings.alerts[0].on[0].id
        };
        key(&mut d, KeyCode::Char('p'), KeyModifiers::NONE);
        assert_eq!(
            metrics(&d.screen).listen.playback.map(|p| p.id),
            Some(clearest)
        );
        key(&mut d, KeyCode::Char('p'), KeyModifiers::NONE);
        assert_eq!(metrics(&d.screen).listen.playback, None);
        key(&mut d, KeyCode::Char('p'), KeyModifiers::NONE);
        key(&mut d, KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(metrics(&d.screen).listen.playback, None);
    }

    #[test]
    fn with_no_alert_p_plays_nothing_and_keeps_the_layout() {
        let mut d = desk();
        key(&mut d, KeyCode::Char('p'), KeyModifiers::NONE);
        assert_eq!(metrics(&d.screen).listen.playback, None);
        assert!(d.layout.lists_panel("noaa_now"));
    }

    #[test]
    fn backspace_puts_a_warning_aside_and_back() {
        let mut d = desk_of(crate::ui::panels::radio::noaa::sample::warned());
        key(&mut d, KeyCode::Backspace, KeyModifiers::NONE);
        assert!(metrics(&d.screen).ui.noaa_put_by.is_some());
        key(&mut d, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(metrics(&d.screen).ui.noaa_put_by, None);
    }

    #[test]
    fn a_click_on_a_card_or_its_waterfall_listens_there() {
        let d = desk();
        let r = {
            let m = metrics(&d.screen);
            d.layout.area_of("noaa_channels", SIZE, &m.view()).unwrap()
        };
        for (dx, dy, want) in [(12, 2, 162_400), (r.width - 12, r.height - 3, 162_550)] {
            let event = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: r.x + dx,
                row: r.y + dy,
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
            assert_eq!(khz(&d), want);
        }
    }

    /// On a map in pixels the marks are where its cells' real shape puts them,
    /// and a click finds them there.
    #[test]
    fn a_click_on_the_map_in_pixels_is_the_channel_drawn_there() {
        use crate::ui::picture::Canvas;
        let d = desk();
        let canvas = Canvas::drawing(SIZE.as_size());
        let backend = ratatui::backend::TestBackend::new(SIZE.width, SIZE.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let map = {
            let m = metrics(&d.screen);
            let view = m.view().with_canvas(&canvas);
            let drawn = |f: &mut ratatui::Frame| d.layout.draw(f, &view, &crate::Theme::sdr());
            terminal.draw(drawn).unwrap();
            d.layout.area_of("noaa_map", SIZE, &view).unwrap()
        };
        assert!(canvas.places().iter().any(|p| map.intersects(*p)));
        let screen = terminal.backend().buffer();
        let row = |y: u16| -> String {
            let across = map.left()..map.right();
            across.map(|x| screen[(x, y)].symbol()).collect()
        };
        // Its mark, two cells before the name, and the name's two ends: a map
        // a little off still has the middles of most names.
        let sites = [
            "1 Springfield",
            "2 Princeton",
            "3 Odell",
            "4 Peoria",
            "5 Macomb",
            "6 Bloomington",
            "7 Champaign",
        ];
        for (site, want) in sites.into_iter().zip((162_400..).step_by(25)) {
            let (first, row) = (map.top()..map.bottom())
                .find_map(|y| {
                    let line = row(y);
                    let before = line[..line.find(site)?].chars().count();
                    Some((map.x + before as u16, y))
                })
                .expect(site);
            for column in [first - 2, first, first + site.len() as u16 - 1] {
                let event = MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column,
                    row,
                    modifiers: KeyModifiers::NONE,
                };
                let canvas = Some(&canvas);
                super::super::handle_mouse(
                    event,
                    SIZE,
                    &d.screen,
                    Some(&d.core),
                    &d.layout,
                    canvas,
                );
                assert_eq!(khz(&d), want, "{site} at {column},{row}");
            }
        }
    }
}

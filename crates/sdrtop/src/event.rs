// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use ratatui::crossterm::event::{self, Event, KeyEvent, MouseEvent, MouseEventKind};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::hardware::DeviceOption;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceOptionRequest {
    pub id: String,
    pub label: String,
    pub choice: String,
}

#[derive(Debug)]
pub struct DeviceOptionCompletion {
    pub result: Result<Vec<DeviceOption>, String>,
    /// For an option that moves the tuning, what setting the frequency again
    /// after it gave: where the radio is now tuned, or why it refused.
    pub retune: Option<Result<u64, String>>,
}

pub enum AppEvent {
    Key(KeyEvent),
    /// A click, a wheel turn or a drag, while a layout captures the mouse.
    Mouse(MouseEvent),
    Tick,
    DeviceOptionComplete(DeviceOptionCompletion),
    InputError(std::io::Error),
    /// The program is asked to end from outside: its terminal was closed, or
    /// something sent it a signal.
    End,
}

/// Send [`AppEvent::End`] when the terminal goes away (SIGHUP) or a signal
/// asks for the end (SIGTERM, and SIGINT from outside: the key itself arrives
/// as a key). Left to the system these end the program on the spot, with the
/// radio still streaming. A second signal ends it on the spot after all.
pub fn end_on_signals(tx: Sender<AppEvent>) {
    use tokio::signal::unix::{signal, SignalKind};
    for kind in [
        SignalKind::hangup(),
        SignalKind::terminate(),
        SignalKind::interrupt(),
    ] {
        let tx = tx.clone();
        // One that cannot be listened for keeps the system's way.
        let Ok(mut asked) = signal(kind) else {
            continue;
        };
        tokio::spawn(async move {
            asked.recv().await;
            let _ = tx.send(AppEvent::End);
            asked.recv().await;
            std::process::exit(1);
        });
    }
}

/// When the next tick is due. Ticks come on the clock, not only when the
/// terminal has been quiet for a whole frame: with the mouse captured, every
/// cell it crosses is an event, and a poll that never times out sent no tick
/// at all while the mouse moved.
struct Pace {
    rate: Duration,
    next: Instant,
}

impl Pace {
    fn new(rate: Duration, now: Instant) -> Self {
        Self {
            rate,
            next: now + rate,
        }
    }

    /// How long a poll may wait before the next tick is due.
    fn wait(&self, now: Instant) -> Duration {
        self.next.saturating_duration_since(now)
    }

    /// Whether a tick is due now; if so, the one after is a frame away.
    fn due(&mut self, now: Instant) -> bool {
        if now < self.next {
            return false;
        }
        self.next += self.rate;
        if self.next <= now {
            self.next = now + self.rate;
        }
        true
    }
}

pub struct EventStream {
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
}

impl EventStream {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let event_tx = tx.clone();
        let spawned = thread::Builder::new()
            .name("key-input".to_string())
            .spawn(move || {
                let mut pace = Pace::new(tick_rate, Instant::now());
                loop {
                    let has_event = match event::poll(pace.wait(Instant::now())) {
                        Ok(has_event) => has_event,
                        Err(error) => {
                            let _ = event_tx.send(AppEvent::InputError(error));
                            break;
                        }
                    };

                    if pace.due(Instant::now()) && event_tx.send(AppEvent::Tick).is_err() {
                        break;
                    }
                    if !has_event {
                        continue;
                    }

                    match event::read() {
                        Ok(Event::Key(key)) => {
                            if event_tx.send(AppEvent::Key(key)).is_err() {
                                break;
                            }
                        }
                        // Plain movement is not sent: with the mouse captured it
                        // arrives on every cell crossed, and nothing reads it.
                        Ok(Event::Mouse(m)) if m.kind != MouseEventKind::Moved => {
                            if event_tx.send(AppEvent::Mouse(m)).is_err() {
                                break;
                            }
                        }
                        // Trigger an immediate redraw so preferred_height re-runs with the new width.
                        Ok(Event::Resize(..)) => {
                            if event_tx.send(AppEvent::Tick).is_err() {
                                break;
                            }
                        }
                        Ok(_) => {}
                        Err(error) => {
                            let _ = event_tx.send(AppEvent::InputError(error));
                            break;
                        }
                    }
                }
            });
        spawned.expect("cannot start the key-input thread");
        Self { tx, rx }
    }

    pub fn recv(&self) -> AppEvent {
        self.rx.recv().unwrap_or(AppEvent::Tick)
    }

    pub fn sender(&self) -> Sender<AppEvent> {
        self.tx.clone()
    }

    #[cfg(test)]
    pub fn from_channel(tx: Sender<AppEvent>, rx: Receiver<AppEvent>) -> Self {
        Self { tx, rx }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_stream_of_mouse_movement_does_not_hold_the_ticks_back() {
        // The mouse crossing a cell every 5 ms for a second: poll never times
        // out, and the screen still has to be drawn at the frame rate.
        let rate = Duration::from_millis(33);
        let start = Instant::now();
        let mut pace = Pace::new(rate, start);
        let mut ticks = 0;
        for ms in (0..1000).step_by(5) {
            let now = start + Duration::from_millis(ms);
            assert!(pace.wait(now) <= rate);
            if pace.due(now) {
                ticks += 1;
            }
        }
        assert!((29..=31).contains(&ticks), "{ticks} ticks in a second");
    }

    #[test]
    fn a_quiet_poll_waits_only_until_the_next_tick() {
        let rate = Duration::from_millis(33);
        let start = Instant::now();
        let mut pace = Pace::new(rate, start);
        assert!(!pace.due(start + Duration::from_millis(20)));
        assert_eq!(
            pace.wait(start + Duration::from_millis(20)),
            Duration::from_millis(13)
        );
        assert!(pace.due(start + Duration::from_millis(33)));
        // A late tick does not bunch the next ones up behind it.
        assert!(pace.due(start + Duration::from_millis(200)));
        assert!(!pace.due(start + Duration::from_millis(210)));
    }
}

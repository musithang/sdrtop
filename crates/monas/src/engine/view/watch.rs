// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A band watched whole: every channel's level, the conversations heard,
//! and where the listener stands.
//!
//! **A code is measured, never assumed.** One demodulator listens, so a
//! CTCSS tone is known only for the channel it is on, and for calls it
//! heard; every other code is absent and says so. The code's number is the
//! order most handhelds count the 38 standard tones in, a habit of the
//! makers and not a standard, so the tone in Hz always stands beside it.
//!
//! **Times are the stream's.** How long an over lasted and how long ago
//! it was come from the samples' own clock, carried to the wall clock only
//! at the last measurement.

use std::time::Duration;

use serde::Serialize;

use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::signal::watch::{Call, FollowMode, Tracker};
use crate::state::SdrMetrics;

/// How recent a loss of the feed must be to caveat the readings.
const LOSS_WITHIN: Duration = Duration::from_secs(1);

/// The tones the handhelds number, in their order: the CTCSS table without
/// its two extras, 69.3 and 254.1 Hz.
const NUMBERED_TONES: [f32; 38] = [
    67.0, 71.9, 74.4, 77.0, 79.7, 82.5, 85.4, 88.5, 91.5, 94.8, 97.4, 100.0, 103.5, 107.2, 110.9,
    114.8, 118.8, 123.0, 127.3, 131.8, 136.5, 141.3, 146.2, 151.4, 156.7, 162.2, 167.9, 173.8,
    179.9, 186.2, 192.8, 203.5, 210.7, 218.1, 225.7, 233.6, 241.8, 250.3,
];

/// The number most handhelds give the CTCSS tone `hz` ("code 8" for
/// 88.5 Hz), within half a hertz; None for a tone they do not number. The
/// order is the makers' habit, not a standard: some radios count otherwise.
pub fn ctcss_code(hz: f32) -> Option<u8> {
    NUMBERED_TONES
        .iter()
        .position(|t| (t - hz).abs() <= 0.5)
        .map(|i| i as u8 + 1)
}

/// A CTCSS tone, with its handheld number where it has one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Code {
    /// The tone, Hz.
    pub hz: f32,
    /// Its number in the order most handhelds count the 38 standard tones
    /// (1 is 67.0 Hz, 8 is 88.5 Hz); null for a tone they do not number.
    pub number: Option<u8>,
}

impl Code {
    fn of(hz: f32) -> Self {
        Self {
            hz,
            number: ctcss_code(hz),
        }
    }
}

/// One channel of the band.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelReading {
    /// Its number on the band, from 1.
    pub number: u8,
    /// Its frequency, Hz.
    pub hz: u64,
    /// What is on it over the band's floor, dB.
    pub snr_db: Reading<f64>,
    /// Whether a transmission is on it now.
    pub open: bool,
    /// Whether the follower passes it by.
    pub skipped: bool,
    /// How long ago its last over ended, seconds; 0 while one lasts.
    pub last_heard_s: Reading<f64>,
    /// The last CTCSS tone heard on it.
    pub code: Reading<Code>,
    /// The conversations on it this session.
    pub calls: u32,
}

/// One over of a conversation, as the timeline draws it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OverSpan {
    /// How long ago it began, seconds.
    pub began_ago_s: f64,
    /// How long ago it ended, seconds; null while it lasts.
    pub ended_ago_s: Option<f64>,
    /// Its strongest level over the band's floor, dB.
    pub peak_db: f64,
    /// Whether the listener was on its channel.
    pub heard: bool,
}

/// One conversation: overs on one channel under half a minute apart.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CallReading {
    /// The channel's number on the band, from 1.
    pub channel: u8,
    /// When it began, milliseconds since the Unix epoch.
    pub began_unix_ms: u64,
    /// How many times a button was pressed in it.
    pub overs: u32,
    /// From its first over's start to its last over's end, or to now while
    /// it lasts, seconds.
    pub length_s: f64,
    /// Whether its last over lasts.
    pub live: bool,
    /// Its strongest level over the band's floor, dB.
    pub peak_db: f64,
    /// Whether the listener heard every over of it.
    pub heard: bool,
    /// Whether its channel is skipped now.
    pub skipped: bool,
    /// Whether the feed broke while it lasted: its times are then bounds.
    pub gap: bool,
    /// The CTCSS tone heard in it.
    pub code: Reading<Code>,
    /// Its overs, oldest first.
    pub spans: Vec<OverSpan>,
}

/// The band's spectrum and its last minute.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BandSpectrum {
    /// The band's low edge, Hz.
    pub lo_hz: f64,
    /// The band's high edge, Hz.
    pub hi_hz: f64,
    /// From the low edge to the high, dB under full scale.
    pub dbfs: Vec<f32>,
    /// What one channel's width holds with nothing on it, dB under full
    /// scale.
    pub floor_dbfs: f64,
    // Shared with the state, not copied: every panel on the screen reads
    // it every frame.
    /// The band over the last minute, oldest first, a row each `row_s`, each
    /// row a level as it was measured.
    #[serde(serialize_with = "shared_rows")]
    pub history: std::sync::Arc<std::collections::VecDeque<Vec<f32>>>,
    /// How long one row of the history covers, seconds.
    pub row_s: f64,
}

fn shared_rows<S: serde::Serializer>(
    rows: &std::sync::Arc<std::collections::VecDeque<Vec<f32>>>,
    s: S,
) -> Result<S::Ok, S::Error> {
    rows.as_ref().serialize(s)
}

/// The band watch.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Watch {
    /// The band's name.
    pub band: Reading<String>,
    /// When the watch of this band began, milliseconds since the Unix
    /// epoch; null while none is watched.
    pub since_unix_ms: Option<u64>,
    /// Whether the listener follows whoever talks.
    #[serde(with = "crate::engine::command::FollowModeName")]
    pub follow: FollowMode,
    /// The index of the channel listened to.
    pub listened: Reading<usize>,
    /// The level a channel lights at, dB over the band's floor: the SNR
    /// squelch's, else 12.
    pub open_db: f64,
    /// Whether `open_db` is the 12 dB default, because the squelch is off
    /// or on a tone and gives no level.
    pub lit_at_default: bool,
    /// How much longer the channel just heard is held for its reply,
    /// seconds; null when nothing is held.
    pub hold_left_s: Option<f64>,
    /// Whether the radio has moved so that none of the band is in its
    /// window.
    pub outside_window: bool,
    /// Every channel of the band, lowest first.
    pub channels: Vec<ChannelReading>,
    /// The conversations, the latest activity first.
    pub calls: Vec<CallReading>,
    /// The band's spectrum and its last minute.
    pub spectrum: Reading<BandSpectrum>,
}

const NOT_WATCHING: &str = "no band is watched: send the watch command";
const NOT_MEASURED: &str = "not measured yet";
const OFF_LISTENER: &str = "the code is measured only on the listened channel";

/// The watch readings, with their testimony.
pub fn watch(m: &SdrMetrics, clock: Clock) -> Group<Watch> {
    let w = &m.watch;
    let mut readings = Watch {
        band: Reading::Absent(NOT_WATCHING.to_string()),
        since_unix_ms: w.since.and_then(|t| {
            t.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_millis() as u64)
        }),
        follow: w.follow,
        listened: Reading::Absent(NOT_WATCHING.to_string()),
        open_db: w.open_db,
        lit_at_default: w.lit_at_default,
        hold_left_s: w.hold_left_s,
        outside_window: false,
        channels: Vec::new(),
        calls: Vec::new(),
        spectrum: Reading::Absent(NOT_WATCHING.to_string()),
    };
    let mut testimony = Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        w.levels.as_ref().map(|(at, _)| clock.unix_ms_of(*at)),
    );
    let Some(band) = w.band else {
        testimony.absent = Some(NOT_WATCHING.to_string());
        return Group {
            testimony,
            readings,
        };
    };
    testimony.feed_loss = w
        .feed
        .last_loss
        .is_some_and(|t| clock.now.saturating_duration_since(t) <= LOSS_WITHIN);
    let channels = band.channels();
    readings.band = Reading::Value(band.title.to_string());
    readings.listened = match m.listen.tuning {
        None => Reading::Absent("nothing is listened to".to_string()),
        Some(t) => Reading::of(
            channels.iter().position(|c| c.hz.abs_diff(t.hz) <= 2),
            || format!("the listener is off {}", band.title),
        ),
    };
    let listened = readings.listened.value().copied();
    let levels = w.levels.as_ref().map(|(_, l)| l);
    let outside = format!(
        "outside the radio's window ({:.3} MHz)",
        m.radio.frequency as f64 / 1e6
    );
    readings.outside_window =
        levels.is_some_and(|l| !l.channels.is_empty() && l.channels.iter().all(Option::is_none));

    // Ages on the stream's clock, carried to now by how long ago the last
    // level was taken.
    let lag = w.levels.as_ref().map_or(0.0, |(at, _)| {
        clock.now.saturating_duration_since(*at).as_secs_f64()
    });
    let age = |t: f64| (w.now_s - t).max(0.0) + lag;
    let tracker = w.tracker.as_deref();
    let open: Vec<usize> = tracker.map_or(Vec::new(), |t| t.open().iter().map(|o| o.0).collect());
    let heard_tone = m
        .listen
        .heard
        .as_ref()
        .filter(|_| m.listen.tuning.is_some())
        .and_then(|h| h.tone_hz);

    readings.channels = channels
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let on: Vec<&Call> = tracker.map_or(Vec::new(), |t| on_channel(t, i));
            let last = on.last();
            let measured_tone = on.iter().rev().find_map(|c| c.tone_hz());
            let code = if Some(i) == listened {
                Reading::of(heard_tone.or(measured_tone).map(Code::of), || {
                    "no CTCSS tone heard on this channel".to_string()
                })
            } else {
                Reading::of(measured_tone.map(Code::of), || OFF_LISTENER.to_string())
            };
            ChannelReading {
                number: i as u8 + 1,
                hz: c.hz,
                snr_db: match levels {
                    None => Reading::Absent(NOT_MEASURED.to_string()),
                    Some(l) => Reading::of(
                        l.channels.get(i).copied().flatten().map(|p| p.snr_db),
                        || outside.clone(),
                    ),
                },
                open: open.contains(&i),
                skipped: w.skipped.contains(&i),
                last_heard_s: Reading::of(last.map(|c| c.end_s().map_or(0.0, age)), || {
                    "nothing heard on it this session".to_string()
                }),
                code,
                calls: on.len() as u32,
            }
        })
        .collect();

    if let Some(t) = tracker {
        let mut calls: Vec<&Call> = t.calls().iter().collect();
        // The latest activity first: a call still going is the latest.
        calls.sort_by(|a, b| {
            let latest = |c: &Call| c.end_s().unwrap_or(f64::INFINITY);
            latest(b).total_cmp(&latest(a))
        });
        readings.calls = calls
            .into_iter()
            .map(|c| {
                let heard = c.heard();
                CallReading {
                    channel: c.channel as u8 + 1,
                    began_unix_ms: clock
                        .unix_ms
                        .saturating_sub((age(c.start_s()) * 1e3) as u64),
                    overs: c.overs.len() as u32,
                    length_s: c.end_s().unwrap_or(w.now_s) - c.start_s(),
                    live: c.end_s().is_none(),
                    peak_db: c.peak_db(),
                    heard,
                    skipped: w.skipped.contains(&c.channel),
                    gap: c.gap(),
                    code: Reading::of(c.tone_hz().map(Code::of), || {
                        if heard {
                            "no CTCSS tone heard in it".to_string()
                        } else {
                            format!("{OFF_LISTENER}, and this was not heard")
                        }
                    }),
                    spans: c
                        .overs
                        .iter()
                        .map(|o| OverSpan {
                            began_ago_s: age(o.start_s),
                            ended_ago_s: o.end_s.map(age),
                            peak_db: o.peak_db,
                            heard: o.heard,
                        })
                        .collect(),
                }
            })
            .collect();
    }

    readings.spectrum = match (levels, band.edges()) {
        (None, _) | (_, None) => Reading::Absent(NOT_MEASURED.to_string()),
        (Some(_), _) if readings.outside_window => Reading::Absent(outside),
        (Some(l), Some((lo_hz, hi_hz))) => Reading::Value(BandSpectrum {
            lo_hz,
            hi_hz,
            dbfs: l.spectrum_dbfs.clone(),
            floor_dbfs: l.floor_dbfs,
            history: w
                .history
                .as_ref()
                .map(|h| std::sync::Arc::clone(&h.rows))
                .unwrap_or_default(),
            row_s: w.history.as_ref().map_or(0.0, |h| h.row_s),
        }),
    };
    Group {
        testimony,
        readings,
    }
}

/// The calls on channel `i`, oldest first.
fn on_channel(t: &Tracker, i: usize) -> Vec<&Call> {
    t.calls().iter().filter(|c| c.channel == i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::bands::band;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{ChannelPower, Levels, Tracker};
    use crate::state::listen::{Heard, ListenTuning};
    use std::sync::Arc;
    use std::time::{Instant, SystemTime};

    fn clock() -> Clock {
        Clock {
            now: Instant::now(),
            unix_ms: 1_795_000_000_000,
        }
    }

    fn levels(on: &[(usize, f64)]) -> Levels {
        let mut ch = vec![
            Some(ChannelPower {
                dbfs: -100.0,
                snr_db: 0.0
            });
            16
        ];
        for &(c, db) in on {
            ch[c] = Some(ChannelPower {
                dbfs: db - 100.0,
                snr_db: db,
            });
        }
        Levels {
            channels: ch,
            spectrum_dbfs: vec![-100.0; 205],
            floor_dbfs: -100.0,
        }
    }

    /// PMR446 watched with the listener on channel `listened` (an index),
    /// and the tracker's pushes as given: each a time and who is on.
    fn watching(listened: usize, pushes: &[(f64, &[(usize, f64)])]) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.radio.frequency = 445_600_000;
        m.radio.config_sample_rate = 2_400_000.0;
        m.watch.watch(band("pmr446"));
        let channels = band("pmr446").unwrap().channels();
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Nfm,
            hz: channels[listened].hz,
            bandwidth_hz: 12_500.0,
            deemphasis: Deemphasis::Us50,
        });
        let mut t = Tracker::new(16);
        let mut last = levels(&[]);
        let mut now = 0.0;
        for (at, on) in pushes {
            last = levels(on);
            t.push(&last, *at, false, 12.0);
            t.note_listened(Some(listened), Some(88.5));
            now = *at;
        }
        m.watch.tracker = Some(Arc::new(t));
        m.watch.levels = Some((Instant::now(), last));
        m.watch.now_s = now;
        m.watch.now_wall = Some(SystemTime::now());
        m
    }

    #[test]
    fn ctcss_code_numbers_the_usual_order() {
        assert_eq!(ctcss_code(67.0), Some(1));
        assert_eq!(ctcss_code(88.5), Some(8));
        assert_eq!(ctcss_code(100.0), Some(12));
        assert_eq!(ctcss_code(250.3), Some(38));
        assert_eq!(ctcss_code(90.0), None);
        assert_eq!(ctcss_code(69.3), None, "not one of the 38");
    }

    #[test]
    fn a_tone_off_the_listened_channel_is_absent_and_says_why() {
        let m = watching(
            2,
            &[
                (0.0, &[(2, 25.0), (6, 30.0)]),
                (1.0, &[(2, 25.0), (6, 30.0)]),
            ],
        );
        let w = watch(&m, clock()).readings;
        assert_eq!(w.listened, Reading::Value(2));
        let code = w.channels[2]
            .code
            .value()
            .expect("the listened channel's code");
        assert_eq!((code.hz, code.number), (88.5, Some(8)));
        let why = w.channels[6].code.absent().expect("absent");
        assert!(why.contains("only on the listened channel"), "{why}");
        let on6 = w.calls.iter().find(|c| c.channel == 7).unwrap();
        assert!(on6.code.absent().is_some());
        assert!(!on6.heard);
        assert!(on6.live);
    }

    #[test]
    fn outside_the_window_every_channel_says_so() {
        let mut m = watching(0, &[]);
        m.radio.frequency = 433_920_000;
        m.watch.levels = Some((
            Instant::now(),
            Levels {
                channels: vec![None; 16],
                spectrum_dbfs: Vec::new(),
                floor_dbfs: -100.0,
            },
        ));
        let w = watch(&m, clock()).readings;
        assert!(w.outside_window);
        for c in &w.channels {
            let why = c.snr_db.absent().expect("absent");
            assert!(
                why.contains("outside the radio's window (433.920 MHz)"),
                "{why}"
            );
        }
    }

    #[test]
    fn calls_come_newest_activity_first_and_say_whether_they_were_heard() {
        let m = watching(
            0,
            &[
                (0.0, &[(4, 20.0)]),
                (2.0, &[]),
                (3.0, &[(0, 25.0)]),
                (4.0, &[]),
                (50.0, &[(4, 20.0)]),
                (51.0, &[]),
            ],
        );
        let w = watch(&m, clock()).readings;
        let order: Vec<(u8, bool)> = w.calls.iter().map(|c| (c.channel, c.heard)).collect();
        assert_eq!(order, vec![(5, false), (1, true), (5, false)]);
        assert_eq!(w.channels[4].calls, 2);
        assert!(w.channels[4].last_heard_s.value().is_some());
        assert!(w.channels[9].last_heard_s.absent().is_some());
    }

    #[test]
    fn with_no_band_the_watch_is_absent_and_says_how_to_start() {
        let m = SdrMetrics::fixture();
        let g = watch(&m, clock());
        assert!(g.readings.band.absent().is_some());
        assert!(g.readings.channels.is_empty());
        assert!(g
            .testimony
            .absent
            .as_deref()
            .is_some_and(|w| w.contains("send the watch command")));
    }

    #[test]
    fn the_listened_channel_heard_says_its_tone_even_before_a_call_logs_it() {
        let mut m = watching(3, &[(0.0, &[])]);
        m.listen.heard = Some(Heard {
            at: Instant::now(),
            level: None,
            squelch: crate::signal::listen::SquelchState::Open("open".into()),
            stereo: false,
            pilot_hz: None,
            gain_db: None,
            tone_hz: Some(100.0),
            sync: None,
            notched_hz: Vec::new(),
            blanked: None,
            peak_dbfs: None,
        });
        let w = watch(&m, clock()).readings;
        assert_eq!(w.channels[3].code.value().map(|c| c.number), Some(Some(12)));
    }
}

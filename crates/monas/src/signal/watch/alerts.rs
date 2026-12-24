// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOAA Weather Radio's seven channels each listened to for alerts, whoever
//! is heard, and what is read after an alert kept.
//!
//! **A break costs what it covers, not the message.** A warning is read once:
//! a block lost, or the radio moved, in the middle of one marks it and its
//! sound goes on, as long as the channel is still held.
//!
//! **What was not read is kept too.** A header that began and could not be
//! read was still an alert, and its message may be plain to the ear.

use std::collections::VecDeque;

use num_complex::Complex;

use super::{BandWatch, LaneCutter, LANE_AUDIO_HZ};
use crate::signal::same::receive::{Heard, Receiver};
use crate::state::alerts::{AlertEnd, AlertStore};

/// How much of each channel is held, seconds: a header is given up to its
/// own length and a few seconds after it ended, and the message may have
/// begun by then.
const HELD_S: f64 = 12.0;
/// The longest a message is kept with no end heard, seconds. The alarm is
/// up to ten and the voice up to two minutes (NWSI 10-1712); the rest is
/// room.
const LONGEST_S: f64 = 180.0;
/// How long the end of message's letters stand after its first tone,
/// seconds: twenty bytes.
const END_BURST_S: f64 = 20.0 * 8.0 * 1.92e-3;

struct Lane {
    hz: u64,
    receiver: Receiver,
    /// The last of the sound, up to sample `now`.
    held: VecDeque<f32>,
    now: u64,
    /// The alert whose message is being kept, and the sample it is given up
    /// at.
    keeping: Option<(u64, u64)>,
}

/// The seven channels listened to. See the module comment.
pub(super) struct AlertWatch {
    cutter: LaneCutter,
    out: Vec<Vec<f32>>,
    held: Vec<bool>,
    lanes: Vec<Lane>,
    heard: Vec<Heard>,
}

fn samples(seconds: f64) -> u64 {
    (seconds * LANE_AUDIO_HZ).round() as u64
}

impl AlertWatch {
    /// For the channels at `hz` in the band `watch` holds, `width_hz` wide.
    pub(super) fn new(watch: &BandWatch, hz: &[u64], width_hz: f64) -> Self {
        Self {
            cutter: LaneCutter::fm(watch.offsets(), watch.rate_hz(), width_hz),
            out: vec![Vec::new(); hz.len()],
            held: watch.offsets().iter().map(Option::is_some).collect(),
            lanes: hz
                .iter()
                .map(|&hz| Lane {
                    hz,
                    receiver: Receiver::new(LANE_AUDIO_HZ)
                        .expect("the lanes' rate holds the tones"),
                    held: VecDeque::new(),
                    now: 0,
                    keeping: None,
                })
                .collect(),
            heard: Vec::new(),
        }
    }

    /// The radio moved, or its rate did: the same channels cut from the band
    /// as `watch` now holds it.
    pub(super) fn moved(&mut self, watch: &BandWatch, width_hz: f64, store: &AlertStore) {
        self.cutter = LaneCutter::fm(watch.offsets(), watch.rate_hz(), width_hz);
        self.held = watch.offsets().iter().map(Option::is_some).collect();
        self.broken(0.0, store);
        for (lane, held) in self.lanes.iter_mut().zip(&self.held) {
            if let (false, Some((id, _))) = (held, lane.keeping) {
                store.end(id, AlertEnd::Left, 0);
                lane.keeping = None;
            }
        }
    }

    /// The stream broke, `lost_s` seconds of it gone.
    pub(super) fn broken(&mut self, lost_s: f64, store: &AlertStore) {
        self.cutter.reset();
        let lost = samples(lost_s);
        for lane in &mut self.lanes {
            lane.now += lost;
            lane.receiver.broken(lost);
            lane.held.clear();
            if let Some((id, _)) = lane.keeping {
                store.broke(id);
            }
        }
    }

    /// The watch is over.
    pub(super) fn left(self, store: &AlertStore) {
        for (id, _) in self.lanes.iter().filter_map(|l| l.keeping) {
            store.end(id, AlertEnd::Left, 0);
        }
    }

    /// The band's latest block, which ended at `at_s`, Unix seconds.
    pub(super) fn push(&mut self, band_iq: &[Complex<f32>], at_s: f64, store: &AlertStore) {
        self.cutter.push(band_iq, &mut self.out);
        for (channel, (lane, sound)) in self.lanes.iter_mut().zip(&self.out).enumerate() {
            lane.push(channel, sound, at_s, store, &mut self.heard);
        }
    }
}

impl Lane {
    fn push(
        &mut self,
        channel: usize,
        sound: &[f32],
        at_s: f64,
        store: &AlertStore,
        heard: &mut Vec<Heard>,
    ) {
        heard.clear();
        self.receiver.push(sound, heard);
        self.now += sound.len() as u64;
        self.held.extend(sound);
        let extra = self.held.len().saturating_sub(samples(HELD_S) as usize);
        self.held.drain(..extra);
        if let Some((id, _)) = self.keeping {
            store.append(id, sound);
        }
        for h in heard.drain(..) {
            let (message, copies, from, to) = match h {
                Heard::End { at } => {
                    if let Some((id, _)) = self.keeping.take() {
                        let extra = self.now.saturating_sub(at) + samples(END_BURST_S);
                        store.end(id, AlertEnd::Heard, extra as usize);
                    }
                    continue;
                }
                Heard::Unread { copies, from, to } => (None, copies, from, to),
                Heard::Message(m) => {
                    let (copies, from, to) = (m.copies.heard, m.from, m.to);
                    (Some(m), copies, from, to)
                }
            };
            if let Some((id, _)) = self.keeping.take() {
                let extra = self.now.saturating_sub(from) as usize;
                store.end(id, AlertEnd::Next, extra);
            }
            let ago = |at: u64| self.now.saturating_sub(at);
            let heard_s = at_s - ago(from) as f64 / LANE_AUDIO_HZ;
            let id = store.begin(channel, self.hz, heard_s, message, copies);
            let skip = self.held.len().saturating_sub(ago(to) as usize);
            let since: Vec<f32> = self.held.iter().skip(skip).copied().collect();
            store.append(id, &since);
            self.keeping = Some((id, to + samples(LONGEST_S)));
        }
        if let Some((id, until)) = self.keeping {
            if self.now >= until {
                store.end(id, AlertEnd::Missed, (self.now - until) as usize);
                self.keeping = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::same::testing::{alert, burst, quiet, thrice};
    use crate::state::alerts::AlertMeta;

    const RATE: f64 = LANE_AUDIO_HZ;
    const TORNADO: &str = "ZCZC-WXR-TOR-017143-017179+0045-0011830-KILX/NWS-";
    const TEST: &str = "ZCZC-WXR-RWT-017143+0100-0011800-KILX/NWS-";

    fn lane() -> Lane {
        Lane {
            hz: 162_475_000,
            receiver: Receiver::new(RATE).unwrap(),
            held: VecDeque::new(),
            now: 0,
            keeping: None,
        }
    }

    fn play(lane: &mut Lane, sound: &[f32], store: &AlertStore) {
        for block in sound.chunks(400) {
            lane.push(3, block, 1_000.0, store, &mut Vec::new());
        }
    }

    fn event(m: &AlertMeta) -> Option<&str> {
        m.message.as_ref().map(|m| m.header.event.as_str())
    }

    /// The sound kept starts where the header read ended and stops where
    /// the end of message starts: the last header, the alarm, the voice.
    #[test]
    fn a_message_is_kept_from_its_header_to_its_end() {
        let (mut l, store) = (lane(), AlertStore::default());
        play(&mut l, &alert(TORNADO, 20.0, RATE), &store);
        let list = store.list();
        assert_eq!(list.len(), 1);
        let m = &list[0];
        assert_eq!((event(m), m.end), (Some("TOR"), Some(AlertEnd::Heard)));
        assert_eq!((m.channel, m.copies, m.gap), (3, 2, false));
        // A second and the third header, two seconds, nine of alarm, twenty
        // of voice, and the second before the end's own first burst.
        let header = burst(TORNADO, RATE, 0.0).len() as f64 / RATE;
        let want = 1.0 + header + 2.0 + 9.0 + 20.0 + 1.0;
        assert!((m.sound_s - want).abs() < 0.05, "{} for {want}", m.sound_s);
    }

    #[test]
    fn a_message_with_no_end_heard_is_let_go_at_the_longest() {
        let (mut l, store) = (lane(), AlertStore::default());
        play(&mut l, &thrice(TEST, RATE, LONGEST_S + 5.0), &store);
        let m = &store.list()[0];
        assert_eq!(m.end, Some(AlertEnd::Missed));
        assert!((m.sound_s - LONGEST_S).abs() < 0.01, "{}", m.sound_s);
    }

    #[test]
    fn the_next_alert_ends_the_one_before() {
        let (mut l, store) = (lane(), AlertStore::default());
        play(&mut l, &thrice(TEST, RATE, 10.0), &store);
        play(&mut l, &thrice(TORNADO, RATE, 3.0), &store);
        let list = store.list();
        assert_eq!(
            [event(&list[0]), event(&list[1])],
            [Some("TOR"), Some("RWT")]
        );
        assert_eq!((list[0].end, list[1].end), (None, Some(AlertEnd::Next)));
        // The third header, the ten seconds, and the second of quiet before
        // the next one's first.
        let header = burst(TEST, RATE, 0.0).len() as f64 / RATE;
        let want = 1.0 + header + 10.0 + 1.0;
        assert!((list[1].sound_s - want).abs() < 0.05, "{}", list[1].sound_s);
    }

    /// A header cut off before its end says nothing, but something was sent.
    #[test]
    fn a_header_not_read_is_kept_as_one() {
        let (mut l, store) = (lane(), AlertStore::default());
        let mut sound = quiet(1.0, RATE);
        let cut = burst(TORNADO, RATE, 0.0);
        sound.extend(&cut[..cut.len() / 2]);
        sound.extend(quiet(12.0, RATE));
        play(&mut l, &sound, &store);
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!((event(&list[0]), list[0].copies), (None, 1));
        assert!(list[0].sound_s > 5.0);
    }

    /// Channels with nothing on them are FM's own noise: ten minutes of
    /// seven hold no alert, and take a small part of ten minutes to hear.
    #[test]
    #[ignore = "a measurement: run in release with --nocapture"]
    fn empty_channels_hold_no_alert() {
        use crate::signal::watch::BandSpec;
        let band = crate::signal::listen::bands::band("noaa").unwrap();
        let hz: Vec<u64> = band.channels().iter().map(|c| c.hz).collect();
        let (lo_hz, hi_hz) = band.edges().unwrap();
        let spec = BandSpec {
            lo_hz,
            hi_hz,
            channels_hz: hz.iter().map(|&h| h as f64).collect(),
            channel_width_hz: band.bandwidth_hz,
            bin_hz: 1_000.0,
            measure: crate::signal::watch::Measure::Channel,
        };
        let watch = BandWatch::new(spec, 162_475_000.0, 2_400_000.0);
        let mut w = AlertWatch::new(&watch, &hz, band.bandwidth_hz);
        let store = AlertStore::default();
        let mut rng = monas_dsp::testkit::Rng::new(9);
        let mut took = std::time::Duration::ZERO;
        const SECONDS: usize = 600;
        for _ in 0..SECONDS {
            let second = rng.noise(watch.rate_hz() as usize, 1e-6);
            let t = std::time::Instant::now();
            w.push(&second, 0.0, &store);
            took += t.elapsed();
        }
        println!(
            "{} Hz band, {:.2} % of a core, {:?}",
            watch.rate_hz(),
            100.0 * took.as_secs_f64() / SECONDS as f64,
            store.list()
        );
        assert!(store.list().is_empty());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! One router's path, followed beacon by beacon: which network, how much its
//! path is changing now, and how far it is from a picture that was kept.
//!
//! Time is the stream's, in seconds, given by the caller: nothing here reads
//! a clock, so a recording gives what the air gave.
//!
//! **Only the chosen network's beacons are worked into responses.** Reading
//! a beacon is cheap and a response is not, so the others are only counted.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::signal::dsp::uncertainty::Uncertain;
use crate::signal::wifi::dsss::beacon::Beacon;
use crate::signal::wifi::dsss::path::{change, difference, Response};
use crate::state::paths::{
    Level, PathNetwork, PathSecond, Paths, Picture, Since, NETWORKS_KEPT, PAIRS_MIN, PICTURE_MIN,
    PICTURE_S, ROWS_KEPT, SILENT_S, WINDOW_S,
};

/// How long it listens before it chooses a network by itself.
const LISTEN_S: f64 = 2.0;

/// Each beacon is held against the third before it, 0.3 s at the usual rate:
/// long enough for a walk to change the path, short enough to be now.
const LAG: usize = 3;

/// The farthest apart those two may be, in beacon intervals: a missed one
/// between them is let pass, more is another lag.
const LAG_MAX: f64 = 4.4;

/// A second is closed this much after it ended, when every beacon begun in
/// it has been read: the longest frame lasts 19 ms, and a block 7.
const SETTLED_S: f64 = 0.04;

/// Follows the path of one network. See the module comment.
#[derive(Default)]
pub struct PathTracker {
    /// When it began to listen.
    began: Option<f64>,
    /// Where the stream stands.
    now_s: f64,
    networks: Vec<Heard>,
    /// The network someone asked for, chosen again when it is heard after a
    /// break.
    wanted: Option<[u8; 6]>,
    followed: Option<Followed>,
    /// What is shown changed since [`Self::advance`] last said so.
    news: bool,
}

/// A network, and when its beacons came over the last [`SILENT_S`].
struct Heard {
    beacon: Beacon,
    snr_db: f64,
    at: VecDeque<f64>,
}

struct Followed {
    bssid: [u8; 6],
    /// When it was chosen: its first second begins here.
    from_s: f64,
    /// Whole seconds closed.
    closed: u64,
    /// The last responses and when each came, a little past [`WINDOW_S`].
    responses: VecDeque<(f64, Response)>,
    /// Each pair's change over its noise, at the later beacon's time.
    pairs: VecDeque<(f64, f64)>,
    gaps: VecDeque<(f64, f64)>,
    picture: Kept,
    levels: Option<[Option<Level>; crate::signal::wifi::dsss::path::TONES]>,
    seconds: VecDeque<Arc<PathSecond>>,
}

enum Kept {
    Taking {
        from: u64,
        all: Vec<Response>,
    },
    Kept {
        at: u64,
        beacons: usize,
        mean: Box<Response>,
    },
}

impl PathTracker {
    /// Another channel, another stream or none: all of it belonged to the
    /// old one, but for which network was asked for.
    pub fn reset(&mut self) {
        *self = PathTracker {
            wanted: self.wanted,
            ..PathTracker::default()
        };
    }

    /// A beacon that began at `at_s`. Whether its response is wanted, by
    /// [`Self::respond`].
    pub fn hear(&mut self, at_s: f64, beacon: Beacon, snr_db: Option<f64>) -> bool {
        self.now_s = self.now_s.max(at_s);
        self.began.get_or_insert(at_s);
        let bssid = beacon.bssid;
        let snr_db = snr_db.unwrap_or(f64::NEG_INFINITY);
        match self.networks.iter_mut().find(|n| n.beacon.bssid == bssid) {
            Some(n) => {
                n.beacon = beacon;
                n.snr_db = snr_db;
                n.at.push_back(at_s);
            }
            None => {
                if self.networks.len() == NETWORKS_KEPT {
                    self.drop_the_longest_silent();
                }
                self.news = true;
                self.networks.push(Heard {
                    beacon,
                    snr_db,
                    at: VecDeque::from([at_s]),
                });
            }
        }
        if self.followed.is_none() && self.wanted == Some(bssid) {
            self.follow(bssid, at_s);
        }
        self.followed
            .as_ref()
            .is_some_and(|f| f.bssid == bssid && at_s >= f.from_s)
    }

    /// The followed network's beacon at `at_s` came through `response`.
    pub fn respond(&mut self, at_s: f64, response: Response) {
        let Some(f) = self.followed.as_mut() else {
            return;
        };
        let network = self.networks.iter().find(|n| n.beacon.bssid == f.bssid);
        let interval_s = network.map_or(0.0, |n| f64::from(n.beacon.interval_tu) * 1024e-6);
        let earlier = f.responses.len().checked_sub(LAG);
        if let Some((from_s, from)) = earlier.and_then(|i| f.responses.get(i)) {
            let whole = f.gaps.back().is_none_or(|&(_, to)| to <= *from_s);
            if whole && at_s - from_s <= LAG_MAX * interval_s {
                if let Some(c) = change(from, &response) {
                    f.pairs.push_back((at_s, c.over_noise()));
                }
            }
        }
        f.responses.push_back((at_s, response));
    }

    /// The feed lost the stream between the two.
    pub fn gap(&mut self, from_s: f64, to_s: f64) {
        if let Some(f) = self.followed.as_mut() {
            f.gaps.push_back((from_s, to_s));
        }
    }

    /// Follow this network from now on; `false` if it is not heard.
    pub fn choose(&mut self, bssid: [u8; 6]) -> bool {
        let heard = self.networks.iter().any(|n| n.beacon.bssid == bssid);
        if heard {
            self.wanted = Some(bssid);
            self.follow(bssid, self.now_s);
        }
        heard
    }

    fn follow(&mut self, bssid: [u8; 6], from_s: f64) {
        self.news = true;
        self.followed = Some(Followed {
            bssid,
            from_s,
            closed: 0,
            responses: VecDeque::new(),
            pairs: VecDeque::new(),
            gaps: VecDeque::new(),
            picture: Kept::Taking {
                from: 0,
                all: Vec::new(),
            },
            levels: None,
            seconds: VecDeque::new(),
        });
    }

    /// Keep a new picture, from the next second on. The rows held against
    /// the old one lose what they said of it.
    pub fn retake(&mut self) {
        let Some(f) = self.followed.as_mut() else {
            return;
        };
        self.news = true;
        f.picture = Kept::Taking {
            from: f.closed,
            all: Vec::new(),
        };
        for row in f.seconds.iter_mut().filter(|r| r.since.is_some()) {
            Arc::make_mut(row).since = None;
        }
    }

    /// The stream was heard to `now_s`: choose if it is time, and close the
    /// seconds that are over. Whether anything shown changed.
    pub fn advance(&mut self, now_s: f64) -> bool {
        self.now_s = self.now_s.max(now_s);
        let began = *self.began.get_or_insert(now_s);
        let since = self.now_s - SILENT_S;
        for n in &mut self.networks {
            while n.at.len() > 1 && n.at.front().is_some_and(|&at| at < since) {
                n.at.pop_front();
            }
        }
        let followed = self.followed.as_ref().map(|f| f.bssid);
        let listed = self.networks.len();
        self.networks.retain(|n| {
            Some(n.beacon.bssid) == followed || n.at.back().is_some_and(|&at| at >= since)
        });
        if followed.is_none() && self.now_s - began >= LISTEN_S {
            let most = self
                .networks
                .iter()
                .max_by(|a, b| (a.at.len().cmp(&b.at.len())).then(a.snr_db.total_cmp(&b.snr_db)));
            if let Some(bssid) = most.map(|n| n.beacon.bssid) {
                self.follow(bssid, self.now_s);
            }
        }
        self.news |= self.networks.len() != listed;
        if let Some(f) = self.followed.as_mut() {
            let heard = self.networks.iter().find(|n| n.beacon.bssid == f.bssid);
            while f.from_s + (f.closed + 1) as f64 + SETTLED_S <= self.now_s {
                f.close(heard.map(|n| &n.at));
                self.news = true;
            }
        }
        std::mem::take(&mut self.news)
    }

    fn drop_the_longest_silent(&mut self) {
        let followed = self.followed.as_ref().map(|f| f.bssid);
        let last = |n: &Heard| n.at.back().copied().unwrap_or(f64::NEG_INFINITY);
        let longest = (0..self.networks.len())
            .filter(|&i| Some(self.networks[i].beacon.bssid) != followed)
            .min_by(|&a, &b| last(&self.networks[a]).total_cmp(&last(&self.networks[b])));
        if let Some(i) = longest {
            self.networks.remove(i);
        }
    }

    /// What there is to show, `asked` left as nothing.
    pub fn shown(&self) -> Paths {
        let networks = self.networks.iter().map(|n| {
            let from = self.now_s - WINDOW_S;
            PathNetwork {
                bssid: n.beacon.bssid,
                ssid: n.beacon.ssid.clone(),
                interval_tu: n.beacon.interval_tu,
                beacons: n.at.iter().filter(|&&at| at > from).count() as u16,
                silent_s: n.at.back().map_or(SILENT_S, |&at| self.now_s - at),
            }
        });
        let f = self.followed.as_ref();
        Paths {
            listened_s: self.began.map_or(0.0, |b| self.now_s - b),
            networks: networks.collect(),
            chosen: f.map(|f| f.bssid),
            picture: f.map(|f| match &f.picture {
                Kept::Taking { from, all } => Picture::Taking {
                    seconds: f.closed - from,
                    beacons: all.len(),
                },
                Kept::Kept { at, beacons, .. } => Picture::Kept {
                    at: *at,
                    beacons: *beacons,
                },
            }),
            levels: f.and_then(|f| f.levels),
            seconds: f.map(|f| f.seconds.clone()).unwrap_or_default(),
            asked: Default::default(),
        }
    }
}

impl Followed {
    /// Close the next second: its beacons came at `heard`.
    fn close(&mut self, heard: Option<&VecDeque<f64>>) {
        let at = self.closed;
        let from = self.from_s + at as f64;
        let to = from + 1.0;
        let within = |t: f64| t >= from && t < to;
        let here: Vec<&Response> = self
            .responses
            .iter()
            .filter(|(t, _)| within(*t))
            .map(|(_, r)| r)
            .collect();
        let snr = here.iter().map(|r| r.tone_snr_db()).collect();
        let owned: Vec<Response> = here.into_iter().cloned().collect();
        let mean = owned.first().and_then(|on| Response::mean(on, &owned));
        self.levels = mean.as_ref().map(|m| m.levels().map(|l| l.map(level)));

        let since = match (&self.picture, &mean) {
            (Kept::Kept { mean: kept, .. }, Some(now)) => change(kept, now).map(|c| Since {
                change_db: 10.0 * c.power.log10(),
                noise_db: 10.0 * c.noise.log10(),
                tones: difference(kept, now).map(|d| d.map(level)),
            }),
            _ => None,
        };
        let window: Vec<f64> = self
            .pairs
            .iter()
            .filter(|(t, _)| *t >= to - WINDOW_S && *t < to)
            .map(|(_, over)| *over)
            .collect();
        self.seconds.push_back(Arc::new(PathSecond {
            at,
            beacons: heard.map_or(0, |h| h.iter().filter(|&&t| within(t)).count()) as u16,
            gap: self.gaps.iter().any(|&(a, b)| a < to && b > from),
            over_noise: (window.len() >= PAIRS_MIN)
                .then(|| median(window))
                .flatten(),
            tone_snr_db: median(snr),
            since,
        }));
        while self.seconds.len() > ROWS_KEPT {
            self.seconds.pop_front();
        }
        self.closed += 1;

        if let Kept::Taking { from, all } = &mut self.picture {
            all.extend(owned);
            if self.closed - *from >= PICTURE_S && all.len() >= PICTURE_MIN {
                if let Some(mean) = Response::mean(&all[0], all) {
                    self.picture = Kept::Kept {
                        at: self.closed,
                        beacons: all.len(),
                        mean: Box::new(mean),
                    };
                }
            }
        }

        // What the next second can no longer ask of. The last few responses
        // stay whatever their age: the next pair is made with them.
        let old = to - WINDOW_S;
        while self.responses.len() > LAG && self.responses[0].0 < old {
            self.responses.pop_front();
        }
        while self.pairs.front().is_some_and(|p| p.0 < old) {
            self.pairs.pop_front();
        }
        while self.gaps.len() > 1 && self.gaps[0].1 < old {
            self.gaps.pop_front();
        }
    }
}

/// A path as the tracker makes it, for the tests that draw or serve one:
/// "Workbench" followed for `seconds`, its echo at `turn(second)` radians,
/// its beacons heard where `sent(second)`, beside a network with no name.
#[cfg(any(test, feature = "testing"))]
pub fn sample(seconds: u64, turn: impl Fn(f64) -> f64, sent: impl Fn(f64) -> bool) -> Paths {
    use num_complex::Complex;
    const EVERY_S: f64 = 0.1024;
    let beacon = |last: u8, ssid: Option<&[u8]>| Beacon {
        bssid: [2, 0, 0, 0, 0, last],
        ssid: ssid.map(<[u8]>::to_vec),
        interval_tu: 100,
    };
    // Any even spread will do for noise that only has to be the same twice.
    let mut state = 1u64;
    let mut noise = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((state >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * (12.0f64 * 0.005).sqrt()
    };
    let mut t = PathTracker::default();
    t.hear(0.0, beacon(1, Some(b"Workbench")), Some(20.0));
    t.choose([2, 0, 0, 0, 0, 1]);
    for k in 1..((seconds as f64 + 0.05) / EVERY_S) as usize + 1 {
        let at = k as f64 * EVERY_S;
        t.hear(at - 0.05, beacon(2, None), Some(9.0));
        if sent(at) && t.hear(at, beacon(1, Some(b"Workbench")), Some(20.0)) {
            let turn = turn(at);
            let tones = std::array::from_fn(|i| {
                let echo = Complex::from_polar(0.4, turn - 0.4 * i as f64);
                Complex::new(1.0 + noise(), noise()) + echo
            });
            let variance = 0.01;
            t.respond(at, Response { tones, variance });
        }
        t.advance(at);
    }
    t.advance(seconds as f64 + SETTLED_S);
    t.shown()
}

fn level(u: Uncertain) -> Level {
    (u.value() as f32, u.sigma() as f32)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::dsp::testkit::Rng;
    use crate::signal::wifi::dsss::path::TONES;
    use num_complex::Complex;

    /// The usual interval, 100 TU.
    const EVERY_S: f64 = 0.1024;
    const HOME: [u8; 6] = [2, 0, 0, 0, 0, 1];
    const OTHER: [u8; 6] = [2, 0, 0, 0, 0, 2];

    fn beacon(bssid: [u8; 6]) -> Beacon {
        Beacon {
            bssid,
            ssid: Some(b"Workbench".to_vec()),
            interval_tu: 100,
        }
    }

    /// A path with an echo turned by `turn`, 20 dB over its noise.
    fn through(turn: f64, rng: &mut Rng) -> Response {
        let noise = rng.noise(TONES, 0.01);
        Response {
            tones: std::array::from_fn(|i| {
                let echo = Complex::from_polar(0.4, turn - 0.4 * i as f64);
                Complex::new(1.0, 0.0)
                    + echo
                    + Complex::new(f64::from(noise[i].re), f64::from(noise[i].im))
            }),
            variance: 0.01,
        }
    }

    /// Beacons of `HOME` from beacon `from` to `to`, `turn` saying what the
    /// echo does at each second, `sent` which of them are heard.
    fn run(
        t: &mut PathTracker,
        rng: &mut Rng,
        (from, to): (usize, usize),
        turn: impl Fn(f64) -> f64,
        sent: impl Fn(usize) -> bool,
    ) {
        for k in from..to {
            let at = k as f64 * EVERY_S;
            if sent(k) && t.hear(at, beacon(HOME), Some(20.0)) {
                t.respond(at, through(turn(at), rng));
            }
            t.advance(at + 0.05);
        }
    }

    fn still(_: f64) -> f64 {
        0.3
    }

    /// A tracker asked for `HOME`, so its seconds are the stream's own.
    fn following() -> PathTracker {
        let mut t = PathTracker::default();
        t.hear(0.0, beacon(HOME), Some(20.0));
        assert!(t.choose(HOME));
        t
    }

    fn rows(t: &PathTracker) -> Vec<Arc<PathSecond>> {
        t.shown().seconds.into_iter().collect()
    }

    #[test]
    fn it_listens_and_then_takes_the_most_heard() {
        let mut t = PathTracker::default();
        for k in 0..19 {
            let at = k as f64 * EVERY_S;
            assert!(!t.hear(at, beacon(HOME), Some(10.0)), "not chosen yet");
            if k % 2 == 0 {
                t.hear(at + 0.01, beacon(OTHER), Some(30.0));
            }
            t.advance(at + 0.02);
            assert_eq!(t.shown().chosen, None);
        }
        t.advance(2.01);
        assert_eq!(t.shown().chosen, Some(HOME));
        assert_eq!(t.shown().networks.len(), 2);
    }

    /// As many beacons from each: the stronger.
    #[test]
    fn as_many_beacons_give_it_to_the_stronger() {
        let mut t = PathTracker::default();
        for k in 0..15 {
            t.hear(k as f64 * EVERY_S, beacon(HOME), Some(10.0));
            t.hear(k as f64 * EVERY_S + 0.01, beacon(OTHER), Some(30.0));
        }
        t.advance(2.01);
        assert_eq!(t.shown().chosen, Some(OTHER));
    }

    #[test]
    fn the_choice_stays_when_another_gets_stronger() {
        let mut t = following();
        for k in 0..60 {
            let at = k as f64 * EVERY_S;
            t.hear(at, beacon(OTHER), Some(40.0));
            t.advance(at);
        }
        assert_eq!(t.shown().chosen, Some(HOME));
    }

    /// A network asked for comes back by itself after a break; one nobody
    /// has heard is not followed.
    #[test]
    fn a_network_asked_for_is_taken_again_after_a_break() {
        let mut t = following();
        assert!(!t.choose([9; 6]));
        t.reset();
        assert_eq!(t.shown().chosen, None);
        assert!(!t.hear(0.0, beacon(OTHER), Some(30.0)));
        assert!(t.hear(0.1, beacon(HOME), Some(5.0)));
        assert_eq!(t.shown().chosen, Some(HOME));
    }

    #[test]
    fn a_still_path_is_about_its_noise_and_a_changing_one_far_over() {
        let mut rng = Rng::new(1);
        let mut t = following();
        run(&mut t, &mut rng, (1, 120), still, |_| true);
        let said = rows(&t).last().unwrap().over_noise.expect("a figure");
        assert!((0.8..1.25).contains(&said), "{said}");
        // The echo turns 1.2 rad between the two: 4 x 0.16 x sin^2(0.6) of
        // power over the 0.02 of noise, and the noise itself.
        run(&mut t, &mut rng, (120, 240), |s| 4.0 * s, |_| true);
        let said = rows(&t).last().unwrap().over_noise.expect("a figure");
        assert!((8.0..13.0).contains(&said), "{said}");
    }

    /// The figure looks back five seconds and is their median: two seconds
    /// of change in them do not carry it, three do.
    #[test]
    fn the_figure_is_the_median_over_five_seconds() {
        let mut rng = Rng::new(2);
        let mut t = following();
        let turn = |s: f64| {
            if s < 10.0 {
                0.3
            } else {
                0.3 + 3.0 * (s - 10.0)
            }
        };
        run(&mut t, &mut rng, (1, 200), turn, |_| true);
        let said: Vec<f64> = rows(&t)
            .iter()
            .skip(9)
            .map(|r| r.over_noise.unwrap())
            .collect();
        // The seconds that end at 10, 12, 13 and 15.
        assert!(said[0] < 1.3 && said[2] < 1.6, "{said:?}");
        assert!(said[3] > 2.0 && said[5] > 5.0, "{said:?}");
    }

    #[test]
    fn under_twenty_pairs_there_is_no_figure() {
        let mut rng = Rng::new(3);
        let mut t = following();
        run(&mut t, &mut rng, (1, 60), still, |_| true);
        let all = rows(&t);
        // Ten beacons a second, the first three of them with none before.
        assert_eq!(all[0].over_noise, None);
        assert_eq!(all[1].over_noise, None);
        assert!(all[2].over_noise.is_some());
    }

    /// Two beacons with more than one missing between them, or with a gap,
    /// are not the same lag.
    #[test]
    fn a_pair_too_far_apart_or_across_a_gap_is_not_made() {
        let mut rng = Rng::new(4);
        let mut t = following();
        run(&mut t, &mut rng, (1, 80), still, |k| k % 2 == 0);
        assert!(rows(&t).iter().all(|r| r.over_noise.is_none()));

        let mut t = following();
        for k in 1..80 {
            let at = k as f64 * EVERY_S;
            // Between every other two beacons.
            if k % 2 == 0 {
                t.gap(at - 0.06, at - 0.05);
            }
            assert!(t.hear(at, beacon(HOME), None));
            t.respond(at, through(0.3, &mut rng));
            t.advance(at + 0.05);
        }
        let all = rows(&t);
        assert!(all.iter().all(|r| r.over_noise.is_none() && r.gap));
        assert!(all[6].since.is_some(), "its beacons were read all the same");
    }

    #[test]
    fn a_second_without_a_beacon_is_a_row_that_says_so() {
        let mut rng = Rng::new(5);
        let mut t = following();
        // None from 10 s to 12 s, and the feed lost from 11.2 to 11.3.
        run(&mut t, &mut rng, (1, 110), still, |k| k < 97);
        t.gap(11.2, 11.3);
        run(&mut t, &mut rng, (111, 140), still, |k| k > 117);
        let all = rows(&t);
        assert!(all.iter().enumerate().all(|(i, r)| r.at == i as u64));
        assert!(all[9].since.is_some() && !all[9].gap);
        for (at, gap) in [(10, false), (11, true)] {
            assert_eq!(all[at].beacons, 0);
            assert_eq!(all[at].since, None);
            assert_eq!(all[at].tone_snr_db, None);
            assert_eq!(all[at].gap, gap, "second {at}");
        }
        assert!(all[12].since.is_some());
    }

    #[test]
    fn the_picture_waits_for_its_beacons() {
        let mut rng = Rng::new(6);
        let mut t = following();
        run(&mut t, &mut rng, (1, 32), still, |_| true);
        assert!(matches!(
            t.shown().picture,
            Some(Picture::Taking { seconds: 3, .. })
        ));
        // A third of the beacons: 16 in five seconds, 25 in under eight.
        let mut t = following();
        run(&mut t, &mut rng, (1, 100), still, |k| k % 3 == 0);
        let Some(Picture::Kept { at, beacons }) = t.shown().picture else {
            panic!("no picture");
        };
        assert!(
            (7..=9).contains(&at) && beacons >= PICTURE_MIN,
            "{at} {beacons}"
        );
        let all = rows(&t);
        assert!(all[..at as usize].iter().all(|r| r.since.is_none()));
    }

    /// A path that changed once is steady now, and stays far from the
    /// picture: tone by tone, both ways.
    #[test]
    fn a_step_shows_against_the_picture_and_not_now() {
        let mut rng = Rng::new(7);
        let mut t = following();
        let turn = |s: f64| if s < 8.0 { 0.3 } else { 1.8 };
        run(&mut t, &mut rng, (1, 200), turn, |_| true);
        let all = rows(&t);
        let (before, after) = (all[7].since.as_ref(), all[18].since.as_ref());
        let (before, after) = (before.unwrap(), after.unwrap());
        assert!(before.change_db < before.noise_db + 3.0, "{before:?}");
        assert!(after.change_db > after.noise_db + 10.0, "{after:?}");
        assert!(all[18].over_noise.unwrap() < 1.3);
        let most = |s: &Since, sign: f32| {
            let tones = s.tones.iter().flatten();
            tones.map(|t| sign * t.0).fold(f32::MIN, f32::max)
        };
        assert!(most(after, 1.0) > 1.0 && most(after, -1.0) > 1.0);
        assert!(most(before, 1.0) < 1.0 && most(before, -1.0) < 1.0);
    }

    #[test]
    fn a_new_picture_drops_the_old_ones_differences() {
        let mut rng = Rng::new(8);
        let mut t = following();
        let turn = |s: f64| if s < 8.0 { 0.3 } else { 1.8 };
        run(&mut t, &mut rng, (1, 120), turn, |_| true);
        let figure = rows(&t)[9].over_noise;
        t.retake();
        assert!(rows(&t).iter().all(|r| r.since.is_none()));
        assert_eq!(rows(&t)[9].over_noise, figure, "the strip goes on");
        assert!(matches!(t.shown().picture, Some(Picture::Taking { .. })));
        run(&mut t, &mut rng, (120, 220), turn, |_| true);
        let last = rows(&t).last().unwrap().since.clone().expect("kept anew");
        assert!(last.change_db < last.noise_db + 3.0, "{last:?}");
    }

    #[test]
    fn a_silent_network_has_no_figure_and_says_how_long() {
        let mut rng = Rng::new(9);
        let mut t = following();
        run(&mut t, &mut rng, (1, 100), still, |_| true);
        assert!(t.shown().levels.is_some());
        t.advance(22.0);
        let p = t.shown();
        assert_eq!(p.seconds.back().unwrap().over_noise, None);
        assert_eq!(p.levels, None);
        let n = p.network().expect("the followed one stays listed");
        assert_eq!(n.beacons, 0);
        assert!(n.silent_s > SILENT_S, "{}", n.silent_s);
    }

    #[test]
    fn rows_and_networks_are_bounded() {
        let mut t = following();
        for k in 0..100u8 {
            t.hear(1.0 + f64::from(k) * 0.01, beacon([4, 0, 0, 0, 0, k]), None);
        }
        assert_eq!(t.shown().networks.len(), NETWORKS_KEPT);
        assert_eq!(t.shown().networks[0].bssid, HOME, "never the followed one");
        t.advance(400.0);
        let p = t.shown();
        assert_eq!(p.networks.len(), 1, "the silent ones are gone");
        assert_eq!(p.seconds.len(), ROWS_KEPT);
        assert_eq!(p.seconds.back().unwrap().at, 398);
    }

    #[test]
    fn the_next_network_goes_round() {
        let mut p = Paths::default();
        assert_eq!(p.next(), None);
        let mut t = following();
        t.hear(0.1, beacon(OTHER), None);
        p = t.shown();
        assert_eq!(p.next(), Some(OTHER));
        p.asked.network = Some(OTHER);
        assert_eq!(p.next(), Some(HOME), "after the one just asked for");
        p.networks.truncate(1);
        p.asked.network = None;
        assert_eq!(p.next(), None);
    }
}

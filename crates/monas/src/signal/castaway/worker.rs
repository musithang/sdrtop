// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Castaway worker: the ADS-B worker's shape, and a second thread beside
//! it that works the calls out, so a night's worth of them never holds up the
//! samples.
//!
//! **Beside the channel, not on it.** The ring channel is mixed down from
//! wherever it lies in the band, and the band brought down to the 250 kHz the
//! decoder takes. The radio is put a quarter of a megahertz under it
//! ([`CENTRE_HZ`]), so its own DC falls outside.
//!
//! **One clock for a night.** An orbit joins calls that are hours apart, so
//! they are all timed on the machine's steady clock: a call's place in its
//! run is counted in samples, and the run is held to the steady clock by the
//! blocks' arrival, slowly ([`FOLLOW_S`]). Two days of a crystal 20 ppm off
//! would otherwise be three seconds wrong. A hole, a retune or an hour on
//! another screen ends a stretch of listening ([`Span`]) and nothing else.
//!
//! **Unless the machine slept.** The steady clock stands still then, and the
//! calls on either side cannot be put together: when the wall clock has gone
//! on without it, the night is dropped and the state says so. A wall clock
//! set by hand looks the same.

use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver as Feed, Sender};
use monas_dsp::fir::{design_lowpass_to_spec, StreamingDecimator};
use monas_dsp::{nco::Nco, resample::Resampler, stream::plan_block};
use num_complex::Complex;

use super::{solve, Call, Receiver, Search, Solution, Span, Where, RING_CHANNEL_HZ};
use crate::geo::ellipsoid::Watcher;
use crate::hardware::{AcquisitionKind, DeviceCapabilities, SampleGeometry, StreamBlock};
use crate::state::castaway::{Answer, Early, Readiness, Rise, EARLY_MAX};
use crate::state::SdrMetrics;

/// Where the radio is tuned for it.
pub const CENTRE_HZ: u64 = 1_626_020_833;
/// The least it is run at: the DC, the channel and room for the filter.
pub const RATE_MIN_HZ: f64 = 1_000_000.0;

/// How far from the channel a call is looked for: 36 kHz for a satellite
/// coming straight on, the rest for a crystal 15 ppm off.
const HALF_WIDTH_HZ: f64 = 60_000.0;
/// What the filter must keep: that and half a call's own width.
const KEPT_HZ: f64 = HALF_WIDTH_HZ + 17_500.0;
const REJECTION_DB: f64 = 70.0;
/// The time a run takes to follow the steady clock.
const FOLLOW_S: f64 = 60.0;
/// A hole shorter than this does not end a stretch of listening: a satellite
/// is looked for ten seconds at a time.
const SHORT_S: f64 = 1.0;
/// The wall clock may leave the steady one by this, and by a ten-thousandth.
const JUMP_S: f64 = 2.0;
/// Calls older than this are let go.
pub const KEEP_S: f64 = 48.0 * 3600.0;
/// The least time between two answers, and at most a twentieth of the time is
/// spent on them.
const REST_S: f64 = 10.0;
const REST: f64 = 20.0;
/// How far ahead risings are looked for.
const AHEAD_S: f64 = 3.0 * 3600.0;
/// How much one block moves the load reading, as the pager's.
const LOAD_ALPHA: f64 = 0.05;

/// Whether a block captured at this tuning has the channel in it.
pub fn readiness(centre_hz: u64, rate_hz: f64) -> Readiness {
    let aside = (RING_CHANNEL_HZ - centre_hz as f64).abs();
    if rate_hz.is_nan() || rate_hz < RATE_MIN_HZ {
        Readiness::TooSlow { rate_hz }
    } else if aside + KEPT_HZ > 0.45 * rate_hz {
        Readiness::Beside { centre_hz, rate_hz }
    } else {
        Readiness::Listening
    }
}

/// Whether this radio can run the screen, and if not, the one sentence that
/// says why.
pub fn verdict(caps: &DeviceCapabilities) -> Result<(), String> {
    if caps.acquisition != AcquisitionKind::IqSamples {
        return Err(
            "this radio gives spectrum traces, and Iridium's calls are read from IQ samples".into(),
        );
    }
    if !caps.tunes(CENTRE_HZ) {
        return Err(format!(
            "this radio tunes {}, and Iridium calls at 1626.27 MHz",
            caps.bands_text()
        ));
    }
    let fastest = caps
        .sample_rates
        .iter()
        .copied()
        .fold(caps.sample_rate_max_hz, f64::max);
    if fastest < RATE_MIN_HZ {
        return Err(format!(
            "this radio runs at up to {:.3} MS/s, and Castaway needs 1 MS/s",
            fastest / 1e6
        ));
    }
    Ok(())
}

pub struct CastawayWorker {
    rx: Feed<StreamBlock>,
    state: Arc<Mutex<SdrMetrics>>,
    geometry: SampleGeometry,
}

impl CastawayWorker {
    pub fn new(
        rx: Feed<StreamBlock>,
        state: Arc<Mutex<SdrMetrics>>,
        geometry: SampleGeometry,
    ) -> Self {
        Self {
            rx,
            state,
            geometry,
        }
    }

    /// Until the feed's sender is gone.
    pub fn run(self) {
        let origin = Instant::now();
        let (jobs, todo) = crossbeam_channel::bounded(1);
        let answers = Arc::clone(&self.state);
        let solver = std::thread::Builder::new()
            .name("castaway-solver".into())
            .spawn(move || todo.iter().for_each(|job: Job| job.work(&answers)));
        let mut session = Session::new(self.geometry, jobs);
        while let Ok(block) = self.rx.recv() {
            let wall = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64());
            let now = Arrival {
                origin,
                steady: origin.elapsed().as_secs_f64(),
                wall,
            };
            session.block(&block, now, &self.state);
        }
        drop(session);
        if let Ok(solver) = solver {
            let _ = solver.join();
        }
    }
}

/// When a block was taken up, on both clocks.
#[derive(Clone, Copy)]
struct Arrival {
    origin: Instant,
    /// Seconds since `origin`.
    steady: f64,
    /// Seconds since the Unix epoch.
    wall: f64,
}

/// A night's calls on their way to be worked out.
struct Job {
    night: u64,
    t: f64,
    calls: Vec<Call>,
    spans: Vec<Span>,
}

impl Job {
    fn work(self, state: &Mutex<SdrMetrics>) {
        let begun = Instant::now();
        let solution = solve(&self.calls, &self.spans);
        let rises = rises(&solution, self.t);
        let answer = Answer::new(solution, self.t, begun.elapsed().as_secs_f64(), rises);
        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        // Forgotten while it was being worked out.
        if m.castaway.night == self.night {
            m.castaway.answered(answer);
        }
    }
}

/// The satellites that come up next, each once.
fn rises(solution: &Solution, t: f64) -> Vec<Rise> {
    const STEP_S: f64 = 10.0;
    let Where::Found(place) = &solution.place else {
        return Vec::new();
    };
    let watcher = Watcher::new(place.at);
    let mut out: Vec<Rise> = solution
        .orbits
        .iter()
        .filter_map(|(satellite, orbit)| {
            let look = |i: usize| watcher.look(orbit.at(t + i as f64 * STEP_S));
            let steps = (AHEAD_S / STEP_S) as usize;
            // One that is up has to set first.
            let down = (0..steps).find(|i| look(*i).elevation_deg <= 0.0)?;
            let up = (down..steps).find(|i| look(*i).elevation_deg > 0.0)?;
            let top_deg = (up..up + 200)
                .map(|i| look(i).elevation_deg)
                .take_while(|e| *e > 0.0)
                .fold(0.0, f64::max);
            Some(Rise {
                satellite: *satellite,
                t: t + up as f64 * STEP_S,
                bearing_deg: look(up).bearing_deg,
                top_deg,
            })
        })
        .collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// Brings the channel from where it lies in the band to the decoder.
///
/// In two filters: a short one to a megahertz or two, then the steep one,
/// which would be forty times as long at a fast radio's own rate.
struct Channel {
    nco: Nco,
    first: StreamingDecimator,
    resampler: Resampler,
    receiver: Receiver,
    /// Input samples for each one the decoder gets.
    step: f64,
    /// Input samples both filters hold everything back by.
    late: f64,
    /// Samples the decoder has been given.
    given: u64,
    /// The stream's pair this began at.
    first_pair: u64,
    mixed: Vec<Complex<f32>>,
    halfway: Vec<Complex<f32>>,
    low: Vec<Complex<f32>>,
}

impl Channel {
    fn new(centre_hz: u64, rate_hz: f64, first_pair: u64) -> Option<Self> {
        let by = ((rate_hz / RATE_MIN_HZ) as usize).max(1);
        let between = rate_hz / by as f64;
        // What folds onto the part that is kept lies from here up.
        let folds = between - KEPT_HZ;
        let taps = if by == 1 {
            vec![1.0]
        } else {
            design_lowpass_to_spec(
                between / 2.0 / rate_hz,
                (folds - KEPT_HZ) / rate_hz,
                REJECTION_DB,
            )
        };
        let first = StreamingDecimator::new(taps, by);
        let (up, down) = ratio(between);
        let nyquist = monas_iridium::RATE_HZ / 2.0;
        let resampler = Resampler::new(up, down, 1.0 - KEPT_HZ / nyquist, REJECTION_DB);
        Some(Self {
            nco: Nco::new(centre_hz as f64 - RING_CHANNEL_HZ, rate_hz),
            late: first.delay() + by as f64 * resampler.delay_input_samples(),
            first,
            resampler,
            receiver: Receiver::new(Search {
                centre_hz: 0.0,
                half_width_hz: HALF_WIDTH_HZ,
            })
            .ok()?,
            step: by as f64 * down as f64 / up as f64,
            given: 0,
            first_pair,
            mixed: Vec::new(),
            halfway: Vec::new(),
            low: Vec::new(),
        })
    }

    /// The calls in `iq`, each with the pair it was at.
    fn push(&mut self, iq: &[Complex<f32>], heard: &mut Vec<(f64, super::Heard)>) {
        self.nco.mix_into(iq, &mut self.mixed);
        self.first.process(&self.mixed, &mut self.halfway);
        self.resampler.process(&self.halfway, &mut self.low);
        let (first, step) = (self.first_pair as f64, self.step);
        let late = self.late;
        self.receiver.push(self.given, &self.low, &mut |h| {
            heard.push((first + late + h.evidence.word_at * step, h));
        });
        self.given += self.low.len() as u64;
    }

    fn finish(&mut self, heard: &mut Vec<(f64, super::Heard)>) {
        let (first, step) = (self.first_pair as f64, self.step);
        let late = self.late;
        self.receiver.finish(&mut |h| {
            heard.push((first + late + h.evidence.word_at * step, h));
        });
    }
}

/// Up by and down by, from `rate_hz` to the decoder's: exact where that takes
/// a filter of under a thousand branches, else as near as that gets, which is
/// within a millionth.
fn ratio(rate_hz: f64) -> (usize, usize) {
    let by = rate_hz / monas_iridium::RATE_HZ;
    let off = |up: usize| {
        let down = up as f64 * by;
        ((down - down.round()) / down).abs()
    };
    let mut best = 1;
    for up in 2..1000 {
        if off(best) < 1e-12 {
            break;
        }
        if off(up) < off(best) {
            best = up;
        }
    }
    (best, (best as f64 * by).round() as usize)
}

/// A stream at one tuning, and where its pairs lie on the steady clock.
#[derive(Clone, Copy)]
struct Run {
    centre_hz: u64,
    rate_hz: f64,
    /// The steady clock at pair 0, were there one.
    zero: f64,
    /// The pair the next block should begin with.
    next_pair: u64,
}

impl Run {
    fn time(&self, pair: f64) -> f64 {
        self.zero + pair / self.rate_hz
    }
}

struct Session {
    geometry: SampleGeometry,
    jobs: Sender<Job>,
    last_seq: u64,
    drop_ref: Option<u64>,
    run: Option<Run>,
    channel: Option<Channel>,
    /// Both clocks at the last block.
    clocks: Option<(f64, f64)>,
    night: u64,
    calls: Vec<Call>,
    spans: Vec<Span>,
    /// Calls that were there when the last job was sent.
    sent: usize,
    /// When its answer was first seen.
    answered: Option<f64>,
    iq: Vec<Complex<f32>>,
    load: Option<f64>,
}

impl Session {
    fn new(geometry: SampleGeometry, jobs: Sender<Job>) -> Self {
        Self {
            geometry,
            jobs,
            last_seq: 0,
            drop_ref: None,
            run: None,
            channel: None,
            clocks: None,
            night: 0,
            calls: Vec::new(),
            spans: Vec::new(),
            sent: 0,
            answered: None,
            iq: Vec::new(),
            load: None,
        }
    }

    /// Let the night go.
    fn drop_night(&mut self) {
        self.calls.clear();
        self.spans.clear();
        self.sent = 0;
        self.answered = None;
        // What it still holds was heard before.
        self.channel = None;
    }

    fn block(&mut self, b: &StreamBlock, now: Arrival, state: &Mutex<SdrMetrics>) {
        let started = self.drop_ref.is_some();
        let plan = plan_block(b.seq, b.gap_before, self.last_seq, self.drop_ref);
        self.last_seq = b.seq;
        self.drop_ref = Some(b.seq);
        let broke = started && !plan.contiguous;
        let jumped = self.clocks.is_some_and(|(steady, wall)| {
            let gone = now.steady - steady;
            (now.wall - wall - gone).abs() > JUMP_S + 1e-4 * gone
        });
        self.clocks = Some((now.steady, now.wall));
        let night = {
            let m = state.lock().unwrap_or_else(|e| e.into_inner());
            m.castaway.night
        };
        if night != self.night || jumped {
            self.drop_night();
            self.night = night;
        }
        if jumped {
            self.run = None;
        }

        crate::signal::demod::decode(&b.bytes, self.geometry, usize::MAX, &mut self.iq);
        let pairs = self.iq.len() as u64;
        let ready = readiness(b.centre_hz, b.rate_hz);
        let t0 = Instant::now();
        let mut heard = Vec::new();
        // The calls of before a break are timed by the run they were in.
        let mut found = Vec::new();
        let same = self.run.is_some_and(|r| {
            (r.centre_hz, r.rate_hz) == (b.centre_hz, b.rate_hz) && b.first_pair >= r.next_pair
        });
        let follows = same && self.run.is_some_and(|r| b.first_pair == r.next_pair);
        if !follows || ready != Readiness::Listening {
            if let (Some(mut channel), Some(run)) = (self.channel.take(), self.run) {
                channel.finish(&mut heard);
                found.extend(heard.drain(..).map(|h| call(&run, h)));
            }
        }
        if ready == Readiness::Listening {
            let arrived = now.steady - (b.first_pair + pairs) as f64 / b.rate_hz;
            let run = match self.run.filter(|_| same) {
                Some(mut run) => {
                    let part = (pairs as f64 / b.rate_hz / FOLLOW_S).min(1.0);
                    run.zero += part * (arrived - run.zero);
                    run
                }
                None => Run {
                    centre_hz: b.centre_hz,
                    rate_hz: b.rate_hz,
                    zero: arrived,
                    next_pair: 0,
                },
            };
            let run = Run {
                next_pair: b.first_pair + pairs,
                ..run
            };
            self.run = Some(run);
            if self.channel.is_none() {
                self.channel = Channel::new(b.centre_hz, b.rate_hz, b.first_pair);
            }
            if let Some(channel) = &mut self.channel {
                channel.push(&self.iq, &mut heard);
            }
            found.extend(heard.drain(..).map(|h| call(&run, h)));
            self.listened(
                run.time(b.first_pair as f64),
                run.time(run.next_pair as f64),
            );
        } else {
            self.run = None;
        }
        let spent = t0.elapsed().as_secs_f64();
        if b.rate_hz > 0.0 && pairs > 0 {
            let share = spent / (pairs as f64 / b.rate_hz);
            self.load = Some(match self.load {
                Some(l) => l + LOAD_ALPHA * (share - l),
                None => share,
            });
        }
        self.calls.extend(&found);
        self.let_go(now.steady);

        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        let c = &mut m.castaway;
        if jumped {
            c.forget();
            c.jumped = true;
            self.night = c.night;
        }
        let at = Instant::now();
        c.origin = Some(now.origin);
        c.feed.blocks_in = c.feed.blocks_in.saturating_add(1);
        c.feed.gaps = c.feed.gaps.saturating_add(u64::from(broke));
        c.feed.blocks_lost = c.feed.blocks_lost.saturating_add(plan.dropped);
        c.feed.last_block = Some(at);
        if broke || plan.dropped > 0 {
            c.feed.last_loss = Some(at);
        }
        c.feed.load = self.load;
        c.readiness = ready;
        // Forgotten since the block was begun: the next one sees to it.
        if c.night != self.night {
            return;
        }
        c.begun = self.spans.first().map(|s| s.from);
        c.listened_s = self.spans.iter().map(|s| s.to - s.from).sum();
        c.calls = self.calls.len() as u64;
        for call in &found {
            c.last_heard.insert(call.satellite, call.t);
        }
        let placed = c
            .answer
            .as_ref()
            .is_some_and(|a| matches!(a.solution.place, Where::Found(_)));
        if placed && !c.early.is_empty() {
            c.early = Arc::default();
        } else if !placed && !found.is_empty() && c.early.len() < EARLY_MAX {
            Arc::make_mut(&mut c.early).extend(found.iter().map(|call| Early {
                t: call.t,
                satellite: call.satellite,
                offset_hz: call.offset_hz,
            }));
        }
        if c.solving {
            self.answered = None;
            return;
        }
        let done = *self.answered.get_or_insert(now.steady);
        let rest = c
            .answer
            .as_ref()
            .map_or(0.0, |a| (REST * a.took_s).max(REST_S));
        if self.calls.len() != self.sent && now.steady - done >= rest {
            c.solving = true;
            drop(m);
            self.sent = self.calls.len();
            let job = Job {
                night: self.night,
                t: now.steady,
                calls: self.calls.clone(),
                spans: self.spans.clone(),
            };
            // The solver takes one at a time, and has none now.
            if self.jobs.try_send(job).is_err() {
                let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
                m.castaway.solving = false;
            }
        }
    }

    /// Listened from `from` to `to`, with nothing missing.
    fn listened(&mut self, from: f64, to: f64) {
        match self.spans.last_mut() {
            Some(s) if from - s.to < SHORT_S => s.to = s.to.max(to),
            _ => self.spans.push(Span { from, to }),
        }
    }

    /// Calls and stretches from before [`KEEP_S`], once there are some
    /// minutes of them.
    fn let_go(&mut self, now: f64) {
        let oldest = now - KEEP_S;
        if self.spans.first().is_none_or(|s| s.from >= oldest - 600.0) {
            return;
        }
        self.calls.retain(|c| c.t >= oldest);
        self.spans.retain(|s| s.to > oldest);
        if let Some(s) = self.spans.first_mut() {
            s.from = s.from.max(oldest);
        }
        self.sent = self.sent.min(self.calls.len());
    }
}

/// What was heard at a pair, on the night's clock.
fn call(run: &Run, (pair, heard): (f64, super::Heard)) -> Call {
    Call::new(&heard, run.time(pair), RING_CHANNEL_HZ)
}

/// Nights already worked out, for other crates' tests.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::*;

    /// The state after `calls`, by time, heard while `spans`, worked out at
    /// each of `at`, the last of which is now.
    pub fn night(calls: &[Call], spans: &[Span], at: &[f64]) -> crate::state::CastawayState {
        let mut c = crate::state::CastawayState {
            origin: Some(Instant::now()),
            readiness: Readiness::Listening,
            begun: spans.first().map(|s| s.from),
            ..Default::default()
        };
        for &t in at {
            let heard = &calls[..calls.partition_point(|c| c.t <= t)];
            let spans: Vec<Span> = spans
                .iter()
                .filter(|s| s.from < t)
                .map(|s| Span {
                    to: s.to.min(t),
                    ..*s
                })
                .collect();
            let solution = solve(heard, &spans);
            let rises = rises(&solution, t);
            c.answered(Answer::new(solution, t, 0.1, rises));
            c.calls = heard.len() as u64;
            c.listened_s = spans.iter().map(|s| s.to - s.from).sum();
            c.last_heard = heard.iter().map(|c| (c.satellite, c.t)).collect();
            c.early = Arc::new(
                heard
                    .iter()
                    .take(EARLY_MAX)
                    .map(|c| Early {
                        t: c.t,
                        satellite: c.satellite,
                        offset_hz: c.offset_hz,
                    })
                    .collect(),
            );
        }
        c
    }
}

#[cfg(test)]
mod tests;

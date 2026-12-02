// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The listening worker: blocks off its feed, through the channel, the
//! demodulator, the squelch and the rate converter, into the ring.
//!
//! **Every other worker shrugs off a lost block; an ear does not.** A block
//! that does not continue the one before is a counted gap: the chain starts
//! a fresh run, the sound already out fades to silence over a few
//! milliseconds rather than stopping in a click, the time the lost samples
//! would have played is filled with silence (up to the ring's target, so a
//! long break does not pile up latency), and the sound after it fades in.
//! A new channel (another frequency, mode or bandwidth, or the radio
//! retuned) is joined the same way, with nothing lost.
//!
//! **The sink's clock is followed only while a sink takes the sound.**
//! With nobody pulling, the ring's fill says nothing about any clock.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crossbeam_channel::Receiver;
use rustfft::num_complex::Complex;

use super::clock::ClockFollower;
use super::ring::{SoundRing, RATE_HZ, TARGET_S};
use super::{Channel, Demodulator, RateConverter, Sound, Squelch, SquelchKind};
use crate::audio::tcp::{TcpSink, TcpTarget};
use crate::audio::udp::{UdpSink, UdpTarget};
use crate::audio::wav::{Label, SoundTap};
use crate::hardware::{SampleGeometry, StreamBlock};
use crate::signal::stream::plan_block;
use crate::state::listen::{Heard, ListenTuning};
use crate::state::SdrMetrics;

/// How long a fade out of the sound, or into it, takes, seconds.
const FADE_S: f64 = 0.005;
/// How long a change of volume takes, seconds: a step would click.
const VOLUME_S: f64 = 0.01;
/// The name the UDP sink goes by among the sinks.
pub const UDP_SINK: &str = "udp";
/// The name the TCP server goes by among the sinks.
pub const TCP_SINK: &str = "tcp";
/// How much one block moves the load reading, as the pager's.
const LOAD_ALPHA: f64 = 0.05;
/// The feed's depth, blocks: a quarter of a second at a fast radio's rate
/// (a HackRF's 131 072-pair blocks at 20 MS/s are 6.5 ms each), and more at
/// a slow one's, so a stall of the machine is absorbed, not faded over.
pub const FEED_BLOCKS: usize = 40;

pub struct ListenWorker {
    rx: Receiver<StreamBlock>,
    state: Arc<Mutex<SdrMetrics>>,
    geometry: SampleGeometry,
    ring: Arc<SoundRing>,
    tap: Arc<SoundTap>,
}

impl ListenWorker {
    pub fn new(
        rx: Receiver<StreamBlock>,
        state: Arc<Mutex<SdrMetrics>>,
        geometry: SampleGeometry,
        ring: Arc<SoundRing>,
        tap: Arc<SoundTap>,
    ) -> Self {
        Self {
            rx,
            state,
            geometry,
            ring,
            tap,
        }
    }

    /// Until the feed's sender is gone.
    pub fn run(self) {
        let mut session = Session::new(self.geometry);
        session.tap = Some(self.tap);
        while let Ok(block) = self.rx.recv() {
            session.block(&block, &self.state, &self.ring);
        }
    }
}

/// The chain for one channel at one tuning.
struct Chain {
    channel: Channel,
    demod: Demodulator,
    squelch: Squelch,
    rate: RateConverter,
    narrow: Vec<Complex<f32>>,
    sound: Sound,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Chain {
    fn new(
        t: &ListenTuning,
        squelch: SquelchKind,
        centre_hz: u64,
        rate_hz: f64,
    ) -> Result<Self, String> {
        let offset = t.hz as f64 - centre_hz as f64;
        let channel = Channel::new(rate_hz, offset, t.mode, t.bandwidth_hz)?;
        let demod = Demodulator::new(t.mode, channel.rate_hz(), t.bandwidth_hz, t.deemphasis)?;
        let audio_hz = demod.audio_rate_hz();
        Ok(Self {
            channel,
            demod,
            squelch: Squelch::new(squelch, audio_hz),
            rate: RateConverter::new(audio_hz, RATE_HZ)?,
            narrow: Vec::new(),
            sound: Sound::default(),
            left: Vec::new(),
            right: Vec::new(),
        })
    }

    fn reset(&mut self) {
        self.channel.reset();
        self.demod.reset();
        self.rate.reset();
    }
}

/// The sound's edges: out to silence at a break, in again after it.
struct Fade {
    last: [f32; 2],
    gain: f32,
    step: f32,
}

impl Fade {
    fn new() -> Self {
        Self {
            last: [0.0; 2],
            gain: 1.0,
            step: (1.0 / (FADE_S * RATE_HZ)) as f32,
        }
    }

    /// A break: the last sound out ramps to silence, then `silence` frames
    /// of nothing, into `left` and `right`; what comes next fades in.
    fn bridge(&mut self, silence: usize, left: &mut Vec<f32>, right: &mut Vec<f32>) {
        let n = (FADE_S * RATE_HZ).round() as usize;
        for i in 1..=n {
            let g = 1.0 - i as f32 / n as f32;
            left.push(self.last[0] * g);
            right.push(self.last[1] * g);
        }
        left.extend(std::iter::repeat_n(0.0, silence));
        right.extend(std::iter::repeat_n(0.0, silence));
        self.last = [0.0; 2];
        self.gain = 0.0;
    }

    fn apply(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if self.gain < 1.0 {
                self.gain = (self.gain + self.step).min(1.0);
                *l *= self.gain;
                *r *= self.gain;
            }
            self.last = [*l, *r];
        }
    }
}

/// What is carried from one block to the next.
struct Session {
    geometry: SampleGeometry,
    iq: Vec<Complex<f32>>,
    last_seq: u64,
    drop_ref: Option<u64>,
    next_pair: Option<u64>,
    built_for: Option<(ListenTuning, u64, f64)>,
    chain: Result<Chain, String>,
    fade: Fade,
    volume: f32,
    clock: ClockFollower,
    /// The ring's underruns and overruns when last looked at.
    runs_seen: (u64, u64),
    left: Vec<f32>,
    right: Vec<f32>,
    load: Option<f64>,
    /// The UDP sink, or why it could not be opened, with what was asked.
    udp: Option<Result<UdpSink, (UdpTarget, String)>>,
    /// The TCP server, or why it could not listen, with what was asked.
    tcp: Option<Result<TcpSink, (TcpTarget, String)>>,
    /// Where a recording takes the sound, while one runs.
    tap: Option<Arc<SoundTap>>,
}

impl Session {
    fn new(geometry: SampleGeometry) -> Self {
        Self {
            geometry,
            iq: Vec::new(),
            last_seq: 0,
            drop_ref: None,
            next_pair: None,
            built_for: None,
            chain: Err("nothing to listen to".into()),
            fade: Fade::new(),
            volume: 0.0,
            clock: ClockFollower::new(TARGET_S),
            runs_seen: (0, 0),
            left: Vec::new(),
            right: Vec::new(),
            load: None,
            udp: None,
            tcp: None,
            tap: None,
        }
    }

    fn block(&mut self, b: &StreamBlock, state: &Mutex<SdrMetrics>, ring: &SoundRing) {
        let (tuning, squelch, volume, udp, tcp) = {
            let m = state.lock().unwrap_or_else(|e| e.into_inner());
            let l = &m.listen;
            (
                l.tuning,
                l.squelch,
                if l.muted { 0.0 } else { l.volume },
                l.udp,
                l.tcp,
            )
        };
        // And the TCP server, the same way.
        if self
            .tcp
            .as_ref()
            .map(|u| u.as_ref().map_or_else(|(t, _)| *t, |s| s.target()))
            != tcp
        {
            // The old server lets its port go before a new one takes it.
            self.tcp = None;
            self.tcp = tcp.map(|t| TcpSink::open(t).map_err(|why| (t, why)));
        }
        // The UDP socket follows what is asked: opened, moved or closed.
        if self
            .udp
            .as_ref()
            .map(|u| u.as_ref().map_or_else(|(t, _)| *t, |s| s.target()))
            != udp
        {
            self.udp = udp.map(|t| UdpSink::open(t).map_err(|why| (t, why)));
        }
        let started = self.drop_ref.is_some();
        let plan = plan_block(b.seq, b.gap_before, self.last_seq, self.drop_ref);
        self.last_seq = b.seq;
        self.drop_ref = Some(b.seq);
        crate::signal::demod::decode(&b.bytes, self.geometry, usize::MAX, &mut self.iq);
        let pairs = self.iq.len() as u64;
        let lost_pairs = match self.next_pair {
            Some(next) if next != b.first_pair => Some(b.first_pair.saturating_sub(next)),
            _ => None,
        };
        self.next_pair = Some(b.first_pair + pairs);
        let Some(tuning) = tuning else {
            self.built_for = None;
            self.chain = Err("nothing to listen to".into());
            return;
        };

        self.left.clear();
        self.right.clear();
        let key = (tuning, b.centre_hz, b.rate_hz);
        let rebuilt = self.built_for != Some(key);
        if rebuilt {
            self.chain = Chain::new(&tuning, squelch, b.centre_hz, b.rate_hz);
            self.built_for = Some(key);
        }
        // A break, or a new channel joined: out to silence, then in again.
        let broke = lost_pairs.is_some();
        if broke || rebuilt {
            if broke && !rebuilt {
                if let Ok(chain) = &mut self.chain {
                    chain.reset();
                }
            }
            let lost_s = lost_pairs.map_or(0.0, |p| p as f64 / b.rate_hz);
            let silence = (lost_s.min(TARGET_S) * RATE_HZ).round() as usize;
            if started {
                self.fade.bridge(silence, &mut self.left, &mut self.right);
            }
        }

        let t0 = Instant::now();
        let mut heard = None;
        match &mut self.chain {
            Ok(chain) => {
                if chain.squelch.kind() != squelch {
                    chain.squelch.set_kind(squelch);
                }
                chain.channel.process(&self.iq, &mut chain.narrow);
                chain.demod.process(&chain.narrow, &mut chain.sound);
                let level = chain.channel.level();
                let state = chain
                    .squelch
                    .gate(level.map(|l| l.snr_db), &mut chain.sound);
                let s = &chain.sound;
                let peak = s
                    .left
                    .iter()
                    .chain(&s.right)
                    .fold(0.0f32, |p, &x| p.max(x.abs()));
                heard = Some(Heard {
                    at: Instant::now(),
                    level,
                    squelch: state,
                    stereo: s.stereo,
                    pilot_hz: s.pilot_hz,
                    gain_db: s.gain_db,
                    tone_hz: s.tone_hz,
                    peak_dbfs: (peak > 0.0).then(|| 20.0 * f64::from(peak).log10()),
                });
                chain
                    .rate
                    .process(&s.left, &s.right, &mut chain.left, &mut chain.right);
                let from = self.left.len();
                self.left.extend_from_slice(&chain.left);
                self.right.extend_from_slice(&chain.right);
                self.fade
                    .apply(&mut self.left[from..], &mut self.right[from..]);
            }
            Err(_) => {
                // Nothing can be heard: the block's time, in silence, so a
                // sink keeps its pace and the panel says why.
                let n = (pairs as f64 / b.rate_hz * RATE_HZ).round() as usize;
                self.left.extend(std::iter::repeat_n(0.0, n));
                self.right.extend(std::iter::repeat_n(0.0, n));
                self.fade.last = [0.0; 2];
            }
        }
        // A decoder takes the sound before the volume, which is the ear's.
        if let Some(Ok(udp)) = &mut self.udp {
            udp.send(&self.left, &self.right);
        }
        if let Some(Ok(tcp)) = &mut self.tcp {
            tcp.send(&self.left, &self.right);
        }
        if let Some(tap) = &self.tap {
            tap.offer(
                &self.left,
                &self.right,
                Label {
                    mode: tuning.mode.into(),
                    hz: tuning.hz,
                    bandwidth_hz: tuning.bandwidth_hz,
                    centre_hz: b.centre_hz,
                },
            );
        }
        let alpha = 1.0 - (-1.0 / (VOLUME_S * RATE_HZ)).exp() as f32;
        for (l, r) in self.left.iter_mut().zip(self.right.iter_mut()) {
            self.volume += alpha * (volume - self.volume);
            *l *= self.volume;
            *r *= self.volume;
        }

        let count = ring.push(&self.left, &self.right, Instant::now());
        let block_s = pairs as f64 / b.rate_hz;
        // While the ring fills to its target the sink drains nothing, and
        // the fill's climb says nothing of its clock: the adjustment holds.
        // The sink's count cannot see silence it played for want of sound,
        // or sound dropped unplayed: its measurement starts again.
        let runs = (count.underruns, count.overruns);
        if runs != self.runs_seen {
            self.runs_seen = runs;
            self.clock.restart_window();
        }
        let adjust = match (count.taken, count.primed) {
            (true, true) => {
                let mean = count.mean_fill.unwrap_or(count.fill as f64);
                self.clock.update(mean / RATE_HZ, self.left.len(), block_s)
            }
            (true, false) => self.clock.ppm(),
            (false, _) => {
                self.clock.reset();
                0.0
            }
        };
        if let Ok(chain) = &mut self.chain {
            chain.rate.set_adjust_ppm(adjust);
        }
        let spent = t0.elapsed().as_secs_f64();
        if block_s > 0.0 {
            let share = spent / block_s;
            self.load = Some(match self.load {
                Some(l) => l + LOAD_ALPHA * (share - l),
                None => share,
            });
        }

        let now = Instant::now();
        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        let l = &mut m.listen;
        let gap = started && !plan.contiguous;
        l.feed.blocks_in = l.feed.blocks_in.saturating_add(1);
        l.feed.gaps = l.feed.gaps.saturating_add(u64::from(gap));
        l.feed.blocks_lost = l.feed.blocks_lost.saturating_add(plan.dropped);
        l.feed.last_block = Some(now);
        if gap || plan.dropped > 0 {
            l.feed.last_loss = Some(now);
        }
        l.feed.load = self.load;
        l.silent_why = self.chain.as_ref().err().cloned();
        l.heard = heard;
        l.output.taken = count.taken;
        l.output.latency_s = count.taken.then(|| count.fill as f64 / RATE_HZ);
        l.output.clock = self.clock.clock().filter(|_| count.taken);
        l.output.underruns = count.underruns;
        l.output.overruns = count.overruns;
        match &self.udp {
            Some(Ok(u)) => {
                let dropped = match u.dropped {
                    0 => String::new(),
                    n => format!("; {n} datagrams the socket could not take"),
                };
                l.sinks.insert(
                    UDP_SINK.into(),
                    Ok(format!("{}{dropped}", u.target().words())),
                );
            }
            Some(Err((_, why))) => {
                l.sinks.insert(UDP_SINK.into(), Err(why.clone()));
            }
            None => {
                l.sinks.remove(UDP_SINK);
            }
        }
        match &self.tcp {
            Some(Ok(t)) => {
                let (clients, lost) = t.clients();
                l.sinks
                    .insert(TCP_SINK.into(), Ok(t.target().words(clients, lost)));
            }
            Some(Err((_, why))) => {
                l.sinks.insert(TCP_SINK.into(), Err(why.clone()));
            }
            None => {
                l.sinks.remove(TCP_SINK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::SampleFormat;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use std::f64::consts::TAU;

    const RATE: f64 = 240_000.0;
    const CENTRE: u64 = 145_500_000;
    const PAIRS: usize = 12_000;

    fn geometry() -> SampleGeometry {
        SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 32768.0,
            converter_bits: None,
        }
    }

    /// An NFM channel `offset_hz` from the centre, a 1 kHz tone at 1.5 kHz
    /// deviation, at a tenth of full scale.
    fn nfm(offset_hz: f64, seconds: f64) -> Vec<Complex<f32>> {
        let mut phase = 0.0f64;
        (0..(seconds * RATE) as usize)
            .map(|i| {
                let t = i as f64 / RATE;
                let hz = offset_hz + 1_500.0 * (TAU * 1_000.0 * t).sin();
                phase += TAU * hz / RATE;
                Complex::from_polar(0.1, phase as f32)
            })
            .collect()
    }

    fn bytes(iq: &[Complex<f32>]) -> Vec<u8> {
        iq.iter()
            .flat_map(|z| {
                let q = |v: f32| ((v * 32767.0).round() as i16).to_le_bytes();
                let (i, q2) = (q(z.re), q(z.im));
                [i[0], i[1], q2[0], q2[1]]
            })
            .collect()
    }

    fn blocks(iq: &[Complex<f32>]) -> Vec<StreamBlock> {
        iq.chunks(PAIRS)
            .enumerate()
            .map(|(n, c)| StreamBlock {
                seq: n as u64,
                gap_before: false,
                bytes: bytes(c),
                first_pair: (n * PAIRS) as u64,
                centre_hz: CENTRE,
                rate_hz: RATE,
            })
            .collect()
    }

    fn listening(hz: u64) -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Nfm,
            hz,
            bandwidth_hz: 12_500.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    /// Every block through a session, with a sink that takes everything the
    /// ring holds after each one: what it heard, and the state after.
    fn run(m: SdrMetrics, bs: &[StreamBlock]) -> (Vec<f32>, SdrMetrics) {
        let state = Mutex::new(m);
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        let mut heard = Vec::new();
        let mut out = vec![0.0f32; 2];
        ring.pull(&mut out, Instant::now());
        for b in bs {
            session.block(b, &state, &ring);
            let fill = ring.count(Instant::now()).fill;
            if fill >= ring.target_frames() || !heard.is_empty() {
                let mut out = vec![0.0f32; 2 * fill];
                ring.pull(&mut out, Instant::now());
                heard.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
            }
        }
        let m = state.into_inner().unwrap();
        (heard, m)
    }

    fn largest_step(sound: &[f32]) -> f32 {
        sound
            .windows(2)
            .fold(0.0f32, |s, w| s.max((w[1] - w[0]).abs()))
    }

    #[test]
    fn a_channel_off_the_centre_is_heard_with_nothing_lost() {
        let (heard, m) = run(listening(CENTRE - 50_000), &blocks(&nfm(-50_000.0, 1.0)));
        // The tone, at 1.5 kHz of NFM's rated 2.5: about 0.6 of full scale.
        let tail = &heard[heard.len() / 2..];
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        assert!((rms * 2f32.sqrt() - 0.6).abs() < 0.1, "rms {rms}");
        let zero_crossings = tail
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        let hz = zero_crossings as f64 / (tail.len() as f64 / RATE_HZ);
        assert!((hz - 1_000.0).abs() < 20.0, "{hz} Hz");
        assert_eq!(m.listen.feed.gaps, 0);
        assert_eq!(m.listen.feed.blocks_in, 20);
        assert!(m.listen.feed.load.is_some());
        assert_eq!(m.listen.silent_why, None);
        let h = m.listen.heard.expect("heard");
        assert!(h.level.is_some_and(|l| l.snr_db > 20.0), "{:?}", h.level);
        assert!(m.listen.output.taken);
        assert_eq!(m.listen.output.underruns, 0);
    }

    #[test]
    fn a_lost_block_is_a_counted_gap_and_a_fade_never_a_click() {
        let iq = nfm(-50_000.0, 1.0);
        let (clean, _) = run(listening(CENTRE - 50_000), &blocks(&iq));
        let mut torn = blocks(&iq);
        torn.remove(10);
        torn.remove(14);
        let (heard, m) = run(listening(CENTRE - 50_000), &torn);
        assert_eq!(m.listen.feed.gaps, 2);
        assert_eq!(m.listen.feed.blocks_lost, 2);
        let (steady, torn_step) = (
            largest_step(&clean[clean.len() / 4..]),
            largest_step(&heard),
        );
        assert!(
            torn_step < 1.2 * steady,
            "the largest step was {torn_step} against {steady} with nothing lost"
        );
        // The lost time is played as silence, so the sound is as long.
        let diff = clean.len() as f64 - heard.len() as f64;
        assert!(diff.abs() < 0.01 * RATE_HZ, "{} frames shorter", diff);
    }

    #[test]
    fn a_new_frequency_in_the_span_is_joined_with_a_fade_and_no_gap() {
        let mut iq = nfm(-50_000.0, 0.5);
        iq.extend(nfm(30_000.0, 0.5));
        let bs = blocks(&iq);
        let state = Mutex::new(listening(CENTRE - 50_000));
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        let mut heard = Vec::new();
        let mut out = vec![0.0f32; 2];
        ring.pull(&mut out, Instant::now());
        for (n, b) in bs.iter().enumerate() {
            if n == 10 {
                let mut m = state.lock().unwrap();
                m.listen.tuning.as_mut().unwrap().hz = CENTRE + 30_000;
            }
            session.block(b, &state, &ring);
            let fill = ring.count(Instant::now()).fill;
            let mut out = vec![0.0f32; 2 * fill];
            ring.pull(&mut out, Instant::now());
            heard.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        let m = state.into_inner().unwrap();
        assert_eq!(m.listen.feed.gaps, 0);
        assert_eq!(m.listen.silent_why, None);
        let steady = largest_step(&heard[heard.len() / 8..heard.len() / 3]);
        assert!(largest_step(&heard) < 1.2 * steady);
        let tail = &heard[heard.len() * 3 / 4..];
        assert!(
            tail.iter().any(|x| x.abs() > 0.4),
            "the new channel is not heard"
        );
    }

    #[test]
    fn a_channel_outside_the_span_is_silence_with_its_reason() {
        let (heard, m) = run(listening(CENTRE + 200_000), &blocks(&nfm(-50_000.0, 0.5)));
        assert!(m
            .listen
            .silent_why
            .as_deref()
            .is_some_and(|w| w.contains("captured span")));
        assert!(m.listen.heard.is_none());
        assert!(heard.iter().all(|&x| x == 0.0));
        // Its time is still played, so a sink keeps its pace.
        assert!(heard.len() as f64 > 0.3 * RATE_HZ, "{} frames", heard.len());
    }

    #[test]
    fn mute_fades_the_sound_away_without_a_step() {
        let bs = blocks(&nfm(-50_000.0, 1.0));
        let state = Mutex::new(listening(CENTRE - 50_000));
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        let mut heard = Vec::new();
        let mut out = vec![0.0f32; 2];
        ring.pull(&mut out, Instant::now());
        for (n, b) in bs.iter().enumerate() {
            if n == 12 {
                state.lock().unwrap().listen.muted = true;
            }
            session.block(b, &state, &ring);
            let fill = ring.count(Instant::now()).fill;
            let mut out = vec![0.0f32; 2 * fill];
            ring.pull(&mut out, Instant::now());
            heard.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        let steady = largest_step(&heard[heard.len() / 4..heard.len() / 2]);
        assert!(largest_step(&heard) < 1.2 * steady);
        assert!(heard[heard.len() - 4800..].iter().all(|x| x.abs() < 1e-3));
    }

    /// Everything a UDP listener got, as samples.
    fn received(listener: &std::net::UdpSocket) -> Vec<i16> {
        listener.set_nonblocking(true).unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 2048];
        while let Ok(n) = listener.recv(&mut buf) {
            got.extend(
                buf[..n]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b)),
            );
        }
        got
    }

    /// The decoder over UDP gets the sound the worker made, every sample,
    /// before the volume: a mute is for the ear and not for it. No sink
    /// pulls while the blocks go through, so no clock is followed and two
    /// runs make the same samples.
    #[test]
    fn udp_carries_every_sample_made_whatever_the_volume() {
        let bs = blocks(&nfm(-50_000.0, 1.0));
        let mut sent = Vec::new();
        let mut last = Vec::new();
        for muted in [false, true] {
            let listener = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let mut m = listening(CENTRE - 50_000);
            m.listen.muted = muted;
            m.listen.udp = Some(UdpTarget {
                to: listener.local_addr().unwrap(),
                stereo: false,
            });
            let state = Mutex::new(m);
            let ring = SoundRing::new();
            let mut session = Session::new(geometry());
            for b in &bs {
                session.block(b, &state, &ring);
            }
            let sinks = state.into_inner().unwrap().listen.sinks;
            assert!(
                sinks
                    .get(UDP_SINK)
                    .is_some_and(|s| s.as_ref().is_ok_and(|w| {
                        w.starts_with("127.0.0.1:") && w.ends_with("mono 16-bit at 48 kHz")
                    })),
                "{sinks:?}"
            );
            // What the ring kept with no sink: its newest target's worth.
            let mut kept = vec![0.0f32; 2 * ring.count(Instant::now()).fill];
            ring.pull(&mut kept, Instant::now());
            last.push(
                kept.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|f| f[0])
                    .collect::<Vec<_>>(),
            );
            sent.push(received(&listener));
        }
        assert!(
            sent[0].len() as f64 > 0.95 * RATE_HZ,
            "{} samples",
            sent[0].len()
        );
        assert!(sent[0] == sent[1], "the mute reached the decoder");
        // The speakers' newest sound is the same samples, at full volume.
        let (udp, ring) = (&sent[0], &last[0]);
        for (u, r) in udp[udp.len() - ring.len()..].iter().zip(ring) {
            assert!(
                (f32::from(*u) / 32767.0 - r).abs() < 1e-4,
                "{u} against {r}"
            );
        }
        assert!(last[1].iter().all(|x| x.abs() < 1e-3), "muted, yet heard");
    }

    /// A recording takes what UDP sends, labelled with the listening
    /// frequency and the radio's centre.
    #[test]
    fn a_recording_takes_the_sound_udp_sends_with_its_tuning() {
        let listener = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut m = listening(CENTRE - 50_000);
        m.listen.udp = Some(UdpTarget {
            to: listener.local_addr().unwrap(),
            stereo: false,
        });
        let state = Mutex::new(m);
        let tap = Arc::new(SoundTap::new());
        let (tx, rx) = crossbeam_channel::unbounded();
        tap.arm(tx);
        let mut session = Session::new(geometry());
        session.tap = Some(Arc::clone(&tap));
        let ring = SoundRing::new();
        for b in &blocks(&nfm(-50_000.0, 0.5)) {
            session.block(b, &state, &ring);
        }
        let chunks: Vec<_> = rx.try_iter().collect();
        assert!(chunks.iter().all(|c| c.lost_before == 0
            && c.label.hz == CENTRE - 50_000
            && c.label.centre_hz == CENTRE));
        let mut recorded = Vec::new();
        for c in &chunks {
            let mut bytes = Vec::new();
            crate::audio::udp::encode(&c.left, &c.right, false, &mut bytes);
            recorded.extend(
                bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b)),
            );
        }
        assert_eq!(recorded, received(&listener));
    }

    /// A TCP client gets what UDP sends; an address already taken is said
    /// among the sinks, and the rest keeps working.
    #[test]
    fn tcp_serves_what_udp_sends_and_says_when_it_cannot_listen() {
        use std::io::Read;
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let at: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let mut m = listening(CENTRE - 50_000);
        m.listen.udp = Some(UdpTarget {
            to: udp.local_addr().unwrap(),
            stereo: false,
        });
        m.listen.tcp = Some(TcpTarget {
            listen: at,
            stereo: false,
        });
        let state = Mutex::new(m);
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        let bs = blocks(&nfm(-50_000.0, 0.5));
        session.block(&bs[0], &state, &ring);
        let mut client = std::net::TcpStream::connect(at).unwrap();
        // Until the server has taken the client, nothing is sent to it.
        let t = Instant::now();
        while session.tcp.as_ref().unwrap().as_ref().unwrap().clients().0 == 0 {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(2),
                "never accepted"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let before = received(&udp).len();
        for b in &bs[1..] {
            session.block(b, &state, &ring);
        }
        let sent: Vec<i16> = received(&udp);
        let sinks = state.lock().unwrap().listen.sinks.clone();
        assert!(
            sinks
                .get(TCP_SINK)
                .is_some_and(|s| s.as_ref().is_ok_and(|w| w.ends_with("1 client"))),
            "{sinks:?}"
        );
        session.tcp = None;
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).unwrap();
        let got: Vec<i16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        assert!(before > 0);
        assert_eq!(got, sent);

        // Taken by someone else: said, and listening goes on.
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        state.lock().unwrap().listen.tcp = Some(TcpTarget {
            listen: taken.local_addr().unwrap(),
            stereo: false,
        });
        session.block(&bs[1], &state, &ring);
        let m = state.into_inner().unwrap();
        assert!(
            m.listen.sinks.get(TCP_SINK).is_some_and(|s| s
                .as_ref()
                .is_err_and(|w| w.starts_with("cannot serve the sound"))),
            "{:?}",
            m.listen.sinks
        );
        assert_eq!(m.listen.silent_why, None);
    }

    #[test]
    fn nothing_to_listen_to_writes_nothing() {
        let mut m = SdrMetrics::fixture();
        m.listen.tuning = None;
        let (heard, m) = run(m, &blocks(&nfm(-50_000.0, 0.2)));
        assert!(heard.is_empty());
        assert_eq!(m.listen.feed.blocks_in, 0);
    }
}

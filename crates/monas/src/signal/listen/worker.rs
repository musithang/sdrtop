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
use super::{Channel, Demodulator, Limiter, RateConverter, Sound, Squelch, SquelchKind};
use crate::audio::tcp::{TcpSink, TcpTarget};
use crate::audio::udp::{UdpSink, UdpTarget};
use crate::audio::wav::{Label, SoundTap};
use crate::hardware::{SampleGeometry, StreamBlock};
use crate::signal::rds::RdsDecoder;
use crate::signal::rds_demod::RdsDemod;
use crate::signal::stream::plan_block;
use crate::signal::watch::LANE_AUDIO_HZ;
use crate::state::alerts::AlertStore;
use crate::state::earlier::EarlierRing;
use crate::state::listen::{
    Heard, HeardSpectrum, ListenRds, ListenTuning, PlayKind, StationName, MAX_NAMES,
};
use crate::state::overs::OverStore;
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
    /// Last, so that every output gets what is inside full scale.
    limiter: Limiter,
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
        // A mode that keeps a carrier on has ended its transmission when
        // the carrier goes, and is shut then rather than after a hang.
        let squelch = match t.mode.keeps_a_carrier() {
            true => Squelch::new(squelch, audio_hz).with_carrier(),
            false => Squelch::new(squelch, audio_hz),
        };
        Ok(Self {
            channel,
            demod,
            squelch,
            rate: RateConverter::new(audio_hz, RATE_HZ)?,
            limiter: Limiter::new(RATE_HZ),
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
        self.limiter.reset();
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

/// Which playback a sound is, by its id: the three are counted apart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlayKey {
    Over(u64),
    Earlier(u64),
    Alert(u64),
}

fn play_key(id: u64, kind: PlayKind) -> PlayKey {
    match kind {
        PlayKind::Over => PlayKey::Over(id),
        PlayKind::Earlier { .. } => PlayKey::Earlier(id),
        PlayKind::Alert => PlayKey::Alert(id),
    }
}

/// The sound a playback plays.
fn play_audio(
    key: PlayKey,
    overs: &OverStore,
    earlier: &EarlierRing,
    alerts: &AlertStore,
) -> Option<Arc<[i16]>> {
    match key {
        PlayKey::Over(id) => overs.audio(id),
        PlayKey::Earlier(id) => earlier.clip(id),
        PlayKey::Alert(id) => alerts.audio(id),
    }
}

/// Something heard before being played in place of live: its sound, how
/// far it has been fed, and what the converter made of it not yet played.
struct Playing {
    key: PlayKey,
    audio: Arc<[i16]>,
    at: usize,
    /// The samples played before `audio`'s first.
    before: usize,
    /// More of it may come: past its end is a wait, not the end.
    growing: bool,
    flushed: bool,
    rate: RateConverter,
    /// What stays inside full scale at the kept sound's samples can pass it
    /// between them.
    limiter: Limiter,
    input: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    pending: std::collections::VecDeque<f32>,
}

impl Playing {
    fn new(key: PlayKey, audio: Arc<[i16]>) -> Option<Self> {
        Some(Self {
            key,
            audio,
            at: 0,
            before: 0,
            growing: false,
            flushed: false,
            rate: RateConverter::new(LANE_AUDIO_HZ, RATE_HZ).ok()?,
            limiter: Limiter::new(RATE_HZ),
            input: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
            pending: std::collections::VecDeque::new(),
        })
    }

    /// An alert's sound goes on coming while it is played: take what has
    /// come once little is left. How long it is by now, seconds.
    fn follow(&mut self, alerts: &AlertStore) -> Option<f64> {
        let PlayKey::Alert(id) = self.key else {
            return None;
        };
        let Some((length_s, growing)) = alerts.length(id) else {
            self.growing = false;
            return None;
        };
        // The last of it may have come since it was last looked at.
        let left = self.audio.len() - self.at;
        if (growing || self.growing) && (left < LANE_AUDIO_HZ as usize / 2 || !growing) {
            let at = self.before + self.at;
            if let Some(rest) = alerts.audio_from(id, at) {
                (self.audio, self.at, self.before) = (rest, 0, at);
            }
        }
        self.growing = growing;
        Some(length_s)
    }

    /// The next `left.len()` frames of the over, written over `left` and
    /// `right`, silence past its end; whether it has ended.
    fn fill(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len();
        let per_input = RATE_HZ / LANE_AUDIO_HZ;
        while self.pending.len() < n && !self.flushed {
            let want = ((n - self.pending.len()) as f64 / per_input).ceil() as usize + 64;
            self.input.clear();
            if self.at < self.audio.len() {
                let to = (self.at + want).min(self.audio.len());
                self.input
                    .extend(self.audio[self.at..to].iter().map(|&v| v as f32 / 32767.0));
                self.at = to;
            } else if self.growing {
                break;
            } else {
                // What the converter still holds of the end.
                self.input.extend(std::iter::repeat_n(0.0, 64));
                self.flushed = true;
            }
            self.rate
                .process(&self.input, &self.input, &mut self.left, &mut self.right);
            self.limiter.process(&mut self.left, &mut self.right);
            self.pending.extend(self.left.iter().copied());
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let v = self.pending.pop_front().unwrap_or(0.0);
            *l = v;
            *r = v;
        }
        self.flushed && self.pending.is_empty()
    }

    /// How much of the over has been played, seconds.
    fn played_s(&self) -> f64 {
        let held = self.pending.len() as f64 / RATE_HZ;
        ((self.before + self.at) as f64 / LANE_AUDIO_HZ - held).max(0.0)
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
    /// RDS on a broadcast channel: its subcarrier demodulator and decoder,
    /// and when the last good group arrived.
    rds: Option<(RdsDemod, RdsDecoder)>,
    rds_last_group: Option<Instant>,
    /// The listening frequency the decoder was started for: a station is
    /// itself whatever the radio's centre, so only another frequency (or
    /// mode) starts it again.
    rds_for: Option<u64>,
    /// What you hear, drawn, and the mono sound it is drawn from.
    spectrogram: Option<super::Spectrogram>,
    mono: Vec<f32>,
    /// An over played back in place of live, while one is.
    playing: Option<Playing>,
    /// Seconds of the feed since it began, lost pairs included: what the
    /// last two minutes are dated by.
    clock_s: f64,
    /// What takes the sound heard to the last two minutes' rate, built for
    /// the sound's rate, and its output.
    to_earlier: Option<(f64, RateConverter, Limiter)>,
    earlier_sound: Vec<f32>,
    earlier_spare: Vec<f32>,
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
            rds: None,
            rds_last_group: None,
            rds_for: None,
            spectrogram: None,
            mono: Vec::new(),
            playing: None,
            clock_s: 0.0,
            to_earlier: None,
            earlier_sound: Vec::new(),
            earlier_spare: Vec::new(),
        }
    }

    fn block(&mut self, b: &StreamBlock, state: &Mutex<SdrMetrics>, ring: &SoundRing) {
        let (tuning, squelch, volume, udp, tcp, playback, overs, alerts, earlier, denoise) = {
            let m = state.lock().unwrap_or_else(|e| e.into_inner());
            let l = &m.listen;
            (
                l.tuning,
                l.squelch,
                if l.muted { 0.0 } else { l.volume },
                l.udp,
                l.tcp,
                l.playback,
                m.overs.clone(),
                m.alerts.clone(),
                m.earlier.clone(),
                l.denoise,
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
        if b.rate_hz.is_finite() && b.rate_hz > 0.0 {
            self.clock_s += (lost_pairs.unwrap_or(0) + pairs) as f64 / b.rate_hz;
        }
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
        // RDS starts again on another station; on the same station a retune
        // of the radio or a break only costs it its sync, never the name.
        let wfm = tuning.mode == super::ListenMode::Wfm;
        if !wfm || self.rds_for != Some(tuning.hz) {
            self.rds = None;
            self.rds_last_group = None;
            self.rds_for = wfm.then_some(tuning.hz);
        } else if rebuilt || lost_pairs.is_some() {
            if let Some((demod, decoder)) = &mut self.rds {
                demod.reset();
                decoder.resync();
            }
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
                if chain.demod.denoising() != denoise {
                    chain.demod.set_denoise(denoise);
                }
                chain.channel.process(&self.iq, &mut chain.narrow);
                // The noise the channel's meter last read, for a
                // sideband's gain to hold the pauses under.
                chain.demod.set_noise_power(
                    chain
                        .channel
                        .level()
                        .map(|l| 10f64.powf(l.noise_dbfs / 10.0)),
                );
                chain.demod.process(&chain.narrow, &mut chain.sound);
                let blanked = chain.channel.take_blanked_share();
                if !chain.sound.mpx.is_empty() {
                    let rate = chain.sound.mpx_rate_hz;
                    if self.rds.as_ref().is_some_and(|(d, _)| d.rate() != rate) {
                        self.rds = None;
                    }
                    let (demod, decoder) = self
                        .rds
                        .get_or_insert_with(|| (RdsDemod::new(rate), RdsDecoder::new()));
                    let before = decoder.data().groups_session;
                    demod.process(&chain.sound.mpx, decoder);
                    if decoder.data().groups_session != before {
                        self.rds_last_group = Some(Instant::now());
                    }
                }
                let level = chain.channel.level();
                let state = chain
                    .squelch
                    .gate(level.map(|l| l.snr_db), &mut chain.sound);
                let s = &chain.sound;
                // Drawn from what the squelch let through, before the volume.
                if self
                    .spectrogram
                    .as_ref()
                    .is_none_or(|g| g.rate_hz() != s.rate_hz)
                {
                    self.spectrogram = Some(super::Spectrogram::new(s.rate_hz));
                }
                self.mono.clear();
                self.mono
                    .extend(s.left.iter().zip(&s.right).map(|(l, r)| 0.5 * (l + r)));
                if let Some(g) = &mut self.spectrogram {
                    g.take(&self.mono);
                }
                // The last two minutes keep what the squelch let through,
                // played back or not.
                if self
                    .to_earlier
                    .as_ref()
                    .is_none_or(|(r, _, _)| *r != s.rate_hz)
                {
                    self.to_earlier = RateConverter::new(s.rate_hz, LANE_AUDIO_HZ)
                        .ok()
                        .map(|c| (s.rate_hz, c, Limiter::new(LANE_AUDIO_HZ)));
                }
                if let Some((_, c, limiter)) = &mut self.to_earlier {
                    c.process(
                        &self.mono,
                        &self.mono,
                        &mut self.earlier_sound,
                        &mut self.earlier_spare,
                    );
                    limiter.process(&mut self.earlier_sound, &mut self.earlier_spare);
                    earlier.push(self.clock_s, tuning.hz, &self.earlier_sound);
                }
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
                    sync: s.sync,
                    notched_hz: s.notched_hz.clone(),
                    blanked,
                    peak_dbfs: (peak > 0.0).then(|| 20.0 * f64::from(peak).log10()),
                });
                chain
                    .rate
                    .process(&s.left, &s.right, &mut chain.left, &mut chain.right);
                chain.limiter.process(&mut chain.left, &mut chain.right);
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
        // An over played back takes the place of live, which goes on being
        // worked out beneath it; it fades in, and live fades in after it.
        let live_open = matches!(
            heard.as_ref().map(|h| &h.squelch),
            Some(super::SquelchState::Open(_))
        );
        let mut played = None;
        let mut length_s = None;
        match playback {
            Some(p) => {
                let key = play_key(p.id, p.kind);
                if self.playing.as_ref().map(|q| q.key) != Some(key) {
                    self.playing = play_audio(key, &overs, &earlier, &alerts)
                        .and_then(|a| Playing::new(key, a));
                    self.fade.gain = 0.0;
                }
                let ended = match &mut self.playing {
                    Some(q) => {
                        length_s = q.follow(&alerts);
                        q.fill(&mut self.left, &mut self.right)
                    }
                    None => true,
                };
                self.fade.apply(&mut self.left, &mut self.right);
                if ended {
                    self.playing = None;
                    self.fade.gain = 0.0;
                }
                played = Some((key, self.playing.as_ref().map(Playing::played_s)));
            }
            None => self.playing = None,
        }
        // A decoder takes the sound before the volume, which is the ear's.
        if let Some(Ok(udp)) = &mut self.udp {
            udp.send(&self.left, &self.right);
        }
        if let Some(Ok(tcp)) = &mut self.tcp {
            tcp.send(&self.left, &self.right);
        }
        if let (Some(tap), None) = (&self.tap, played) {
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
        if let Some((key, played_s)) = played {
            // Only the playback this block was played for: another may have
            // been asked for meanwhile.
            if l.playback.is_some_and(|p| play_key(p.id, p.kind) == key) {
                match played_s {
                    None => l.playback = None,
                    Some(s) => {
                        if let Some(p) = &mut l.playback {
                            p.length_s = length_s.unwrap_or(p.length_s);
                            p.played_s = s.min(p.length_s);
                            if live_open {
                                p.missed_s += block_s;
                            }
                        }
                    }
                }
            }
        }
        l.silent_why = self.chain.as_ref().err().cloned();
        l.heard_spectrum = self.spectrogram.as_ref().map(|g| HeardSpectrum {
            edges_hz: g.edges_hz(),
            columns: std::sync::Arc::new(g.columns().iter().cloned().collect()),
            column_s: super::heard::COLUMN_S,
            fine: std::sync::Arc::new(g.fine().iter().cloned().collect()),
        });
        l.rds = self.rds.as_ref().map(|(_, decoder)| ListenRds {
            data: decoder.data().clone(),
            sync: decoder.locked(),
            last_group: self.rds_last_group,
        });
        // A name read whole is remembered by where it was heard, for the dial.
        if let Some(d) = self.rds.as_ref().map(|(_, decoder)| decoder.data()) {
            if let (true, Some(ps)) = (d.ps_whole, d.ps.as_ref()) {
                l.names.insert(
                    tuning.hz,
                    StationName {
                        ps: ps.clone(),
                        pty: d.pty,
                        pi: d.pi,
                        heard: now,
                    },
                );
                while l.names.len() > MAX_NAMES {
                    let oldest = l
                        .names
                        .iter()
                        .min_by_key(|(_, n)| n.heard)
                        .map(|(hz, _)| *hz);
                    if let Some(hz) = oldest {
                        l.names.remove(&hz);
                    }
                }
            }
        }
        l.heard = heard;
        l.output.taken = count.taken;
        l.output.latency_s = count.taken.then_some(count.fill as f64 / RATE_HZ);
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

    /// A state listening as [`listening`] does, playing back an over of
    /// `secs` of a `hz` tone at half scale.
    fn playing(secs: f64, hz: f64) -> SdrMetrics {
        let mut m = listening(CENTRE - 50_000);
        let tone: Vec<f32> = (0..(secs * 8_000.0) as usize)
            .map(|i| 0.5 * (std::f64::consts::TAU * hz * i as f64 / 8_000.0).sin() as f32)
            .collect();
        let id = m.overs.begin("XXAA", 0, 119_400_000, 0.0, &tone);
        m.overs.end(id, secs, 20.0, false, false);
        m.listen.playback = Some(crate::state::listen::Playback {
            id,
            kind: crate::state::listen::PlayKind::Over,
            played_s: 0.0,
            length_s: secs,
            back: 1,
            missed_s: 0.0,
        });
        m
    }

    fn crossings_hz(sound: &[f32]) -> f64 {
        let n = sound
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        n as f64 / (sound.len() as f64 / RATE_HZ)
    }

    /// A state listening as [`listening`] does, its last two minutes
    /// holding `secs` of a `hz` tone at half scale, the whole of it cut
    /// and playing.
    fn playing_earlier(secs: f64, hz: f64) -> SdrMetrics {
        let mut m = listening(CENTRE - 50_000);
        let tone: Vec<f32> = (0..(secs * 8_000.0) as usize)
            .map(|i| 0.5 * (std::f64::consts::TAU * hz * i as f64 / 8_000.0).sin() as f32)
            .collect();
        m.earlier.push(secs, CENTRE - 50_000, &tone);
        let (id, audio) = m.earlier.cut(0.0, secs).unwrap();
        m.listen.playback = Some(crate::state::listen::Playback {
            id,
            kind: PlayKind::Earlier {
                from_s: 0.0,
                to_s: secs,
            },
            played_s: 0.0,
            length_s: audio.len() as f64 / 8_000.0,
            back: 0,
            missed_s: 0.0,
        });
        m
    }

    #[test]
    fn what_is_heard_fills_the_last_two_minutes() {
        let (_, m) = run(listening(CENTRE - 50_000), &blocks(&nfm(-50_000.0, 1.0)));
        let (from, to) = m.earlier.span().expect("kept");
        assert!(
            (to - 1.0).abs() < 0.01 && (to - from - 1.0).abs() < 0.06,
            "{from}..{to}"
        );
        let (_, clip) = m.earlier.cut(to - 0.5, to).unwrap();
        let sound: Vec<f32> = clip.iter().map(|&v| f32::from(v) / 32767.0).collect();
        let hz = sound
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count() as f64
            / 0.5;
        assert!((hz - 1_000.0).abs() < 20.0, "{hz} Hz kept");
    }

    #[test]
    fn a_played_clip_ends_and_live_returns() {
        let (heard, m) = run(playing_earlier(0.4, 500.0), &blocks(&nfm(-50_000.0, 1.0)));
        assert_eq!(m.listen.playback, None);
        let s = RATE_HZ as usize;
        let played = crossings_hz(&heard[s / 20..s * 3 / 10]);
        assert!((played - 500.0).abs() < 20.0, "{played} Hz played back");
        let live = crossings_hz(&heard[s * 6 / 10..]);
        assert!((live - 1_000.0).abs() < 20.0, "{live} Hz live after");
    }

    /// An alert asked for while it is still read out is played to its end,
    /// not to where it was when asked.
    #[test]
    fn an_alert_still_coming_is_played_to_its_end() {
        let mut m = listening(CENTRE - 50_000);
        let tone = |from: usize, n: usize| -> Vec<f32> {
            (from..from + n)
                .map(|i| 0.5 * (std::f64::consts::TAU * 500.0 * i as f64 / 8_000.0).sin() as f32)
                .collect()
        };
        let id = m.alerts.begin(3, 162_475_000, 0.0, None, 1);
        m.alerts.append(id, &tone(0, 800));
        m.listen.playback = Some(crate::state::listen::Playback {
            id,
            kind: PlayKind::Alert,
            played_s: 0.0,
            length_s: 0.1,
            back: 0,
            missed_s: 0.0,
        });
        let alerts = m.alerts.clone();
        let (state, ring) = (Mutex::new(m), SoundRing::new());
        let mut session = Session::new(geometry());
        let (mut fed, mut heard_s, mut ended_s) = (800usize, 0.0, None);
        for b in &blocks(&nfm(-50_000.0, 1.5)) {
            session.block(b, &state, &ring);
            heard_s += PAIRS as f64 / b.rate_hz;
            let more = ((heard_s * 8_000.0) as usize + 800).min(6_400) - fed;
            alerts.append(id, &tone(fed, more));
            fed += more;
            if fed == 6_400 {
                alerts.end(id, crate::state::alerts::AlertEnd::Heard, 0);
            }
            match state.lock().unwrap().listen.playback {
                Some(p) => assert!(p.played_s <= p.length_s, "{p:?}"),
                None => {
                    ended_s.get_or_insert(heard_s);
                }
            }
        }
        let ended = ended_s.expect("it ends");
        assert!((ended - 0.8).abs() < 0.15, "ended at {ended} s");
    }

    /// A clip and an over of the same id are not the same sound.
    #[test]
    fn a_clip_is_not_taken_for_the_over_of_its_id() {
        let m = playing_earlier(0.4, 500.0);
        let tone: Vec<f32> = vec![0.0; 3_200];
        let id = m.overs.begin("XXAA", 0, 119_400_000, 0.0, &tone);
        m.overs.end(id, 0.4, 20.0, false, false);
        assert_eq!(Some(id), m.listen.playback.map(|p| p.id));
        let (heard, _) = run(m, &blocks(&nfm(-50_000.0, 0.5)));
        let s = RATE_HZ as usize;
        let played = crossings_hz(&heard[s / 20..s * 3 / 10]);
        assert!((played - 500.0).abs() < 20.0, "{played} Hz played back");
    }

    #[test]
    fn a_played_clip_survives_a_retune() {
        let mut iq = nfm(-50_000.0, 0.5);
        iq.extend(nfm(30_000.0, 0.5));
        let state = Mutex::new(playing_earlier(0.6, 500.0));
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        for (n, b) in blocks(&iq).iter().enumerate() {
            if n == 5 {
                let mut m = state.lock().unwrap();
                m.listen.tuning.as_mut().unwrap().hz = CENTRE + 30_000;
            }
            session.block(b, &state, &ring);
            if n == 8 {
                let p = state.lock().unwrap().listen.playback.expect("playing on");
                assert!((p.played_s - 0.45).abs() < 0.06, "{} s", p.played_s);
            }
        }
        let m = state.lock().unwrap();
        assert_eq!(m.listen.playback, None);
        let (from, _) = m.earlier.span().unwrap();
        let retuned_s = 5.0 * PAIRS as f64 / RATE;
        assert!(
            from >= retuned_s - 0.01,
            "the ring began again at the retune, {retuned_s} s: {from}"
        );
    }

    /// The state is copied for every frame: the two minutes are shared,
    /// never copied with it.
    #[test]
    fn the_ring_is_not_in_the_cloned_state() {
        let m = listening(CENTRE);
        m.earlier.push(120.0, CENTRE, &vec![0.5; 960_000]);
        let copy = m.clone();
        assert!(Arc::ptr_eq(&m.earlier, &copy.earlier));
        assert_eq!(copy.earlier.bytes(), 1_920_000);
    }

    #[test]
    fn a_played_over_ends_and_live_returns() {
        let (heard, m) = run(playing(0.4, 500.0), &blocks(&nfm(-50_000.0, 1.0)));
        assert_eq!(m.listen.playback, None);
        let s = RATE_HZ as usize;
        let played = crossings_hz(&heard[s / 20..s * 3 / 10]);
        assert!((played - 500.0).abs() < 20.0, "{played} Hz played back");
        let live = crossings_hz(&heard[s * 6 / 10..]);
        assert!((live - 1_000.0).abs() < 20.0, "{live} Hz live after");
    }

    #[test]
    fn live_goes_on_being_recorded_during_playback() {
        let (_, m) = run(playing(3.0, 500.0), &blocks(&nfm(-50_000.0, 1.0)));
        let p = m.listen.playback.expect("still playing");
        assert!((p.played_s - 1.0).abs() < 0.06, "{} s played", p.played_s);
        assert!((p.missed_s - 1.0).abs() < 0.06, "{} s missed", p.missed_s);
        assert!(m.listen.heard.is_some());
    }

    #[test]
    fn playback_runs_to_its_end_across_a_retune() {
        let mut iq = nfm(-50_000.0, 0.5);
        iq.extend(nfm(30_000.0, 0.5));
        let state = Mutex::new(playing(0.6, 500.0));
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        for (n, b) in blocks(&iq).iter().enumerate() {
            if n == 5 {
                let mut m = state.lock().unwrap();
                m.listen.tuning.as_mut().unwrap().hz = CENTRE + 30_000;
            }
            session.block(b, &state, &ring);
            if n == 8 {
                let p = state.lock().unwrap().listen.playback.expect("playing on");
                assert!((p.played_s - 0.45).abs() < 0.06, "{} s", p.played_s);
            }
        }
        assert_eq!(state.lock().unwrap().listen.playback, None);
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

    /// A broadcast stream at 1.536 MS/s: a station `offset_hz` from the
    /// centre with a stereo pilot and RDS naming it, as a transmitter builds
    /// it, PI B206, programme type 7.
    const BROADCAST: f64 = 1_536_000.0;

    fn station(offset_hz: f64, seconds: f64, name: &[u8; 8]) -> Vec<Complex<f32>> {
        use monas_rds::testing::{mpx_with_rds, name_groups};
        let mut bits = Vec::new();
        while (bits.len() as f64) < seconds * 1_187.5 + 104.0 {
            bits.extend(name_groups(0xB206, 7, name));
        }
        let mpx = mpx_with_rds(BROADCAST, &bits, 6_750.0, 2_000.0);
        let mut phase = 0.0f64;
        mpx.iter()
            .take((seconds * BROADCAST) as usize)
            .map(|&dev| {
                phase += TAU * (offset_hz + dev as f64) / BROADCAST;
                Complex::from_polar(0.1, phase as f32)
            })
            .collect()
    }

    /// `iq` as 50 ms blocks at `centre`, numbered on from `first`.
    fn broadcast_blocks(iq: &[Complex<f32>], centre: u64, first: usize) -> Vec<StreamBlock> {
        let pairs = (0.05 * BROADCAST) as usize;
        iq.chunks(pairs)
            .enumerate()
            .map(|(n, c)| StreamBlock {
                seq: (first + n) as u64,
                gap_before: false,
                bytes: bytes(c),
                first_pair: ((first + n) * pairs) as u64,
                centre_hz: centre,
                rate_hz: BROADCAST,
            })
            .collect()
    }

    fn wfm_at(hz: u64) -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Wfm,
            hz,
            bandwidth_hz: 200_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    /// The listened channel's RDS names its station, the dial remembers the
    /// name where it was heard, the radio retuning under the same station
    /// keeps it, and another frequency starts again but forgets no name.
    #[test]
    fn a_station_names_itself_and_the_dial_remembers_it() {
        let hz = CENTRE + 300_000;
        let state = Mutex::new(wfm_at(hz));
        let ring = SoundRing::new();
        let mut session = Session::new(geometry());
        let first = broadcast_blocks(&station(300_000.0, 3.0, b"DANKO   "), CENTRE, 0);
        let n = first.len();
        for b in &first {
            session.block(b, &state, &ring);
        }
        {
            let m = state.lock().unwrap();
            let r = m.listen.rds.as_ref().expect("no RDS");
            assert_eq!(r.data.ps.as_deref(), Some("DANKO"), "{:?}", r.data);
            assert!(r.data.ps_whole);
            assert_eq!((r.data.pty, r.data.pi), (Some(7), Some(0xB206)));
            assert!(r.sync && r.last_group.is_some());
            assert_eq!(
                m.listen.names.get(&hz).map(|s| s.ps.as_str()),
                Some("DANKO")
            );
        }

        // The radio retuned 100 kHz down, the station is the same: its name stays.
        let moved = broadcast_blocks(&station(400_000.0, 0.2, b"DANKO   "), CENTRE - 100_000, n);
        session.block(&moved[0], &state, &ring);
        assert_eq!(
            state
                .lock()
                .unwrap()
                .listen
                .rds
                .as_ref()
                .and_then(|r| r.data.ps.clone())
                .as_deref(),
            Some("DANKO")
        );

        // Another frequency: a decoder of its own, and the dial still knows DANKO.
        state.lock().unwrap().listen.tuning.as_mut().unwrap().hz = CENTRE - 200_000;
        session.block(&moved[1], &state, &ring);
        let m = state.into_inner().unwrap();
        assert!(m.listen.rds.as_ref().is_none_or(|r| r.data.ps.is_none()));
        assert_eq!(
            m.listen.names.get(&hz).map(|s| s.ps.as_str()),
            Some("DANKO")
        );
    }

    /// What you hear is drawn: a 1 kHz tone lights the band 1 kHz falls in,
    /// the loudest of the column.
    #[test]
    fn what_you_hear_is_drawn() {
        let (_, m) = run(listening(CENTRE - 50_000), &blocks(&nfm(-50_000.0, 1.0)));
        let h = m.listen.heard_spectrum.expect("nothing drawn");
        let col = h.columns.last().unwrap();
        let loudest = (0..col.len())
            .max_by(|&i, &j| col[i].total_cmp(&col[j]))
            .unwrap();
        assert!(
            (h.edges_hz[loudest]..h.edges_hz[loudest + 1]).contains(&1_000.0),
            "the loudest band is {}..{} Hz",
            h.edges_hz[loudest],
            h.edges_hz[loudest + 1]
        );
        assert!(
            h.columns.len() >= 15,
            "{} columns in a second",
            h.columns.len()
        );
    }

    #[test]
    fn nothing_to_listen_to_writes_nothing() {
        let mut m = SdrMetrics::fixture();
        m.listen.tuning = None;
        let (heard, m) = run(m, &blocks(&nfm(-50_000.0, 0.2)));
        assert!(heard.is_empty());
        assert_eq!(m.listen.feed.blocks_in, 0);
    }
    /// `iq` in `g`'s format, rounded and clamped as a converter would.
    fn bytes_in(iq: &[Complex<f32>], g: SampleGeometry) -> Vec<u8> {
        let fs = g.full_scale;
        iq.iter()
            .flat_map(|z| [z.re, z.im])
            .flat_map(|v| -> Vec<u8> {
                match g.format {
                    SampleFormat::Uint8 => {
                        let c = (v * (fs - 0.5) + fs - 0.5).round().clamp(0.0, 255.0);
                        vec![c as u8]
                    }
                    SampleFormat::Int8 => vec![(v * fs).round().clamp(-128.0, 127.0) as i8 as u8],
                    SampleFormat::Int16 => ((v * fs).round().clamp(-32768.0, 32767.0) as i16)
                        .to_le_bytes()
                        .to_vec(),
                    SampleFormat::Int32 => ((f64::from(v) * f64::from(fs)).round() as i32)
                        .to_le_bytes()
                        .to_vec(),
                }
            })
            .collect()
    }

    fn run_in(g: SampleGeometry, m: SdrMetrics, iq: &[Complex<f32>]) -> (Vec<f32>, SdrMetrics) {
        run_at(RATE, g, m, iq)
    }

    /// The same from a radio at `rate_hz`.
    fn run_at(
        rate_hz: f64,
        g: SampleGeometry,
        m: SdrMetrics,
        iq: &[Complex<f32>],
    ) -> (Vec<f32>, SdrMetrics) {
        let state = Mutex::new(m);
        let ring = SoundRing::new();
        let mut session = Session::new(g);
        let mut heard = Vec::new();
        for (n, c) in iq.chunks(PAIRS).enumerate() {
            let b = StreamBlock {
                seq: n as u64,
                gap_before: false,
                bytes: bytes_in(c, g),
                first_pair: (n * PAIRS) as u64,
                centre_hz: CENTRE,
                rate_hz,
            };
            session.block(&b, &state, &ring);
            let fill = ring.count(Instant::now()).fill;
            let mut out = vec![0.0f32; 2 * fill];
            ring.pull(&mut out, Instant::now());
            heard.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        (heard, state.into_inner().unwrap())
    }

    /// A radio's rate the mode can be heard at: a broadcast needs more than
    /// the rest.
    fn rate_for(mode: ListenMode) -> f64 {
        if mode == ListenMode::Wfm {
            BROADCAST
        } else {
            RATE
        }
    }

    fn formats() -> [SampleGeometry; 4] {
        let g = |format, full_scale| SampleGeometry {
            format,
            full_scale,
            converter_bits: None,
        };
        [
            g(SampleFormat::Uint8, 128.0),
            g(SampleFormat::Int8, 128.0),
            g(SampleFormat::Int16, 32768.0),
            g(SampleFormat::Int32, 2_147_483_648.0),
        ]
    }

    /// A tone at -6 dBFS reads the same whatever the radio's sample format:
    /// -6.000 dBFS in every one but eight-bit signed, whose full scale is a
    /// count further from zero on one side than the other (-6.006).
    #[test]
    fn every_format_reads_a_tone_at_the_same_level() {
        let a = 10f32.powf(-6.0 / 20.0);
        let iq: Vec<Complex<f32>> = (0..(RATE as usize))
            .map(|n| Complex::from_polar(a, (TAU * 21_000.0 * n as f64 / RATE) as f32))
            .collect();
        for g in formats() {
            let (_, m) = run_in(g, listening(CENTRE + 20_000), &iq);
            let l = m.listen.heard.and_then(|h| h.level).unwrap();
            assert!(
                (l.channel_dbfs + 6.0).abs() < 0.05,
                "{:?}: {:.3} dBFS",
                g.format,
                l.channel_dbfs
            );
        }
    }

    /// Nothing at all, and a station four times over full scale flattened
    /// on the rails, in every format and every kind of mode: never a sample
    /// that is not a number, never one past full scale by more than the
    /// filters' overshoot on a station's arrival (1.11 measured, sync AM).
    /// AM came up at 853 times full scale, the gain the empty channel had
    /// left it.
    #[test]
    fn silence_and_the_rails_never_make_nan_or_a_burst() {
        for g in formats() {
            for (mode, width) in [
                (ListenMode::Am, 9_000.0),
                (ListenMode::Sam, 9_000.0),
                (ListenMode::Nfm, 12_500.0),
                (ListenMode::Usb, 2_700.0),
                (ListenMode::Cw, 500.0),
                (ListenMode::Wfm, 200_000.0),
            ] {
                for v in [0.0f32, 4.0] {
                    let rate = rate_for(mode);
                    let iq: Vec<Complex<f32>> = (0..rate as usize)
                        .map(|n| Complex::from_polar(v, (TAU * 20_700.0 * n as f64 / rate) as f32))
                        .collect();
                    let mut m = listening(CENTRE + 20_000);
                    if let Some(t) = &mut m.listen.tuning {
                        t.mode = mode;
                        t.bandwidth_hz = width;
                    }
                    let (sound, m) = run_at(rate, g, m, &iq);
                    assert!(!sound.is_empty(), "{:?} {mode:?}: no sound", g.format);
                    assert_eq!(m.listen.silent_why, None, "{mode:?}");
                    assert!(
                        sound.iter().all(|v| v.is_finite()),
                        "{:?} {mode:?}",
                        g.format
                    );
                    let peak = sound.iter().fold(0.0f32, |p, v| p.max(v.abs()));
                    assert!(peak < 1.0001, "{:?} {mode:?} at {v}: {peak:.2}", g.format);
                }
            }
        }
    }

    /// An FM over ends with its last word and not with the empty
    /// channel's noise: the squelch shuts as the carrier goes. It let 300
    /// ms of noise through first, at 1.3 RMS against the voice's 0.42.
    #[test]
    fn an_over_ends_without_a_burst_of_noise() {
        use crate::signal::listen::SquelchKind;
        let noise =
            monas_dsp::testkit::Rng::new(2).noise((4.0 * RATE) as usize, 1e-8 * RATE / 12_500.0);
        let mut phase = 0.0f64;
        let iq: Vec<Complex<f32>> = noise
            .iter()
            .enumerate()
            .map(|(n, z)| {
                let t = n as f64 / RATE;
                phase += TAU * (20_000.0 + 1_500.0 * (TAU * 1_000.0 * t).sin()) / RATE;
                let a = if t < 2.0 { 0.0032 } else { 0.0 };
                z + Complex::from_polar(a, phase as f32)
            })
            .collect();
        let mut m = listening(CENTRE + 20_000);
        m.listen.squelch = SquelchKind::Snr { open_db: 10.0 };
        let (sound, _) = run_in(formats()[2], m, &iq);
        let rms: Vec<f32> = sound
            .chunks(2_400)
            .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
            .collect();
        // The over is 2 s, 40 of these from its first; 0.2 s past its last,
        // where a fade would have come back, nothing.
        let first = rms
            .iter()
            .position(|&r| r > 0.3)
            .expect("the over was heard");
        let after = rms[first + 45..first + 50]
            .iter()
            .fold(0f32, |m, &r| m.max(r));
        assert!(
            after < 0.05,
            "{after:.2} RMS after the over, per 50 ms: {rms:.2?}"
        );
    }

    /// A channel with nobody on it stays inside full scale: NFM's was 1.3
    /// RMS with peaks over five times full scale, 44 % of it cut off.
    #[test]
    fn an_empty_channel_is_not_cut_off() {
        for (mode, width) in [
            (ListenMode::Nfm, 12_500.0),
            (ListenMode::Am, 8_000.0),
            (ListenMode::Wfm, 200_000.0),
        ] {
            let rate = rate_for(mode);
            let noise = monas_dsp::testkit::Rng::new(3).noise((2.0 * rate) as usize, 1e-4);
            let mut m = listening(CENTRE);
            if let Some(t) = &mut m.listen.tuning {
                t.mode = mode;
                t.bandwidth_hz = width;
            }
            let (sound, m) = run_at(rate, formats()[2], m, &noise);
            assert_eq!(m.listen.silent_why, None, "{mode:?}");
            let peak = sound.iter().fold(0.0f32, |p, v| p.max(v.abs()));
            assert!((0.3..1.0001).contains(&peak), "{mode:?}: {peak:.2}");
        }
    }

    /// The last two minutes are kept inside full scale too: an empty NFM
    /// channel's were cut off as they were stored.
    #[test]
    fn what_is_kept_to_replay_is_not_cut_off() {
        let m = listening(CENTRE);
        let earlier = Arc::clone(&m.earlier);
        let noise = monas_dsp::testkit::Rng::new(3).noise((2.0 * RATE) as usize, 1e-4);
        run_in(formats()[2], m, &noise);
        let (from, to) = earlier.span().unwrap();
        let (_, clip) = earlier.cut(from, to).unwrap();
        // A peak may touch full scale; a stretch lying on it was cut off.
        let flat = clip.windows(2).filter(|w| w[0] == w[1]).count();
        let cut_off = clip
            .windows(2)
            .filter(|w| w[0] == w[1] && w[0].unsigned_abs() == 32_767)
            .count();
        assert!(flat < clip.len() / 10, "the replay is silent");
        assert!(cut_off < 5, "{cut_off} of {} cut off", clip.len());
    }

    /// A clip kept at 8 kHz and full of peaks stays inside full scale as it
    /// is played: between its samples it went 13 % over.
    #[test]
    fn a_replay_is_not_cut_off_as_it_is_played() {
        let mut m = playing_earlier(2.0, 500.0);
        let loud: Vec<f32> = monas_dsp::testkit::Rng::new(3)
            .noise(16_000, 1.0)
            .iter()
            .map(|z| z.re.clamp(-1.0, 1.0))
            .collect();
        m.earlier.push(4.0, CENTRE - 50_000, &loud);
        let (id, _) = m.earlier.cut(2.0, 4.0).unwrap();
        m.listen.playback.as_mut().unwrap().id = id;
        let (heard, _) = run(m, &blocks(&nfm(-50_000.0, 1.0)));
        let peak = heard.iter().fold(0.0f32, |p, v| p.max(v.abs()));
        assert!((0.7..1.0001).contains(&peak), "{peak:.3}");
    }
}

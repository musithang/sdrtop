// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The demodulators: a channel's samples in, sound out.

use num_complex::Complex;

use monas_dsp::fir::{design_lowpass_to_spec, StreamingDecimator};
use monas_dsp::nco::Nco;

use super::denoise::Denoiser;
use super::notch::AutoNotch;
use super::sides::Sides;
use super::{ListenMode, CW_PITCH_HZ};
use crate::{ctcss_detect, CTCSS_WINDOW_S};

/// The time constant broadcast FM's pre-emphasis used on the way out, undone
/// here on the way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deemphasis {
    /// 50 µs, Europe and most of the world.
    Us50,
    /// 75 µs, the Americas and South Korea.
    Us75,
}

/// A block of sound: left and right at [`Sound::rate_hz`], the same samples
/// in both for a mono mode or a mono broadcast. Full scale is the mode's
/// rated swing (an AM depth of 100 %, an FM channel's rated deviation).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub rate_hz: f64,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// Whether left and right differ: a broadcast whose pilot is locked.
    pub stereo: bool,
    /// The broadcast pilot's deviation, Hz, while it is followed; WFM only.
    pub pilot_hz: Option<f32>,
    /// How much the demodulator amplified the channel to reach full scale,
    /// dB: AM's carrier brought up to its depth. None where nothing was
    /// added, as FM, whose level does not depend on the signal's strength.
    pub gain_db: Option<f32>,
    /// The CTCSS tone on the channel, Hz, from the last half second; NFM only.
    pub tone_hz: Option<f32>,
    /// The broadcast's whole baseband, pilot and subcarriers included, in Hz
    /// of deviation at [`Self::mpx_rate_hz`], before any filter: what an RDS
    /// decoder reads. WFM only; empty otherwise.
    pub mpx: Vec<f32>,
    pub mpx_rate_hz: f64,
    /// Sync AM's carrier lock; None in every other mode.
    pub sync: Option<SyncLock>,
    /// The steady carriers a sideband's notch takes out, Hz of the sound;
    /// empty in every other mode.
    pub notched_hz: Vec<f32>,
}

/// Where sync AM's loop stands on the carrier.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SyncLock {
    /// Whether the loop holds the carrier in phase; when it does not, the
    /// sound is the envelope's.
    pub locked: bool,
    /// How far the carrier is off the channel's centre, Hz, as the loop
    /// follows it.
    pub offset_hz: f64,
    /// The upper sideband's share of the sound since the last block, while
    /// locked: a half with both sides heard alike, toward nothing with the
    /// upper left out for a neighbour on it, toward one with the lower.
    pub upper_share: Option<f64>,
}

/// Broadcast FM's peak deviation, the swing full scale stands for (ITU-R
/// Recommendation BS.450, the FM broadcasting standard).
const WFM_PEAK_HZ: f64 = 75_000.0;
/// The stereo pilot (BS.450).
const PILOT_HZ: f64 = 19_000.0;
/// The pilot's deviation from which a broadcast counts as stereo: 4 % of the
/// peak, half the nominal 8 to 10 %, the same line the demodulator's pilot
/// measurement draws, so the sound and the panel never disagree.
const PILOT_STEREO_HZ: f64 = 0.04 * WFM_PEAK_HZ;
/// Below this the pilot is not followed at all (the measurement's
/// "marginal" line, 1.5 %).
const PILOT_FOLLOWED_HZ: f64 = 0.015 * WFM_PEAK_HZ;
/// The loudest hiss the difference between left and right may bring into a
/// broadcast, RMS against full scale, as read in the band under it: what a
/// station 30 dB over the noise in its channel brings.
const STEREO_HISS: f64 = 0.005;
/// The hiss is read this far to each side of the subcarrier, and the filter
/// that reads it stops where the decoder's nearest neighbour, RDS, starts.
const BLEND_BAND_HZ: f64 = 4_000.0;
const BLEND_STOP_HZ: f64 = 16_000.0;
/// How many samples of the baseband are read at a time, over how long the
/// hiss is followed, and how fast the stereo opens and closes.
const BLEND_RUN: usize = 1_024;
const BLEND_FOLLOW_S: f64 = 0.2;
const BLEND_FADE_S: f64 = 0.05;
/// How long the pilot's loop takes to come to rest once it has been found.
const BLEND_SETTLE_S: f64 = 0.1;
/// Broadcast audio ends at 15 kHz and the pilot sits at 19: the audio filter
/// passes the first and stops before the second.
const WFM_AUDIO_HZ: f64 = 15_000.0;
const WFM_AUDIO_STOP_HZ: f64 = 18_500.0;
/// The rate broadcast sound is brought down to, roughly; the exact rate is
/// the channel's over a whole factor, and the output stage resamples it.
const WFM_SOUND_HZ: f64 = 48_000.0;
/// Land-mobile voice: 300 Hz to 3 kHz. Under 300 Hz sits the tone squelch
/// (CTCSS), which is for the receiver and not for the ear.
const VOICE_LOW_HZ: f64 = 300.0;
const VOICE_HIGH_HZ: f64 = 3_000.0;
/// Land-mobile and amateur FM transmitters lift their voice 6 dB an octave
/// across it (TIA-603, ETSI EN 300 086); a one-pole low-pass this slow,
/// its corner at 212 Hz, lowers it again by as much all the way from
/// 300 Hz to 3 kHz.
const NFM_DEEMPHASIS_S: f64 = 750e-6;
/// The most AM's carrier is ever amplified: a carrier further down is noise
/// as much as signal, and is heard as quiet as it is rather than made loud.
const AM_MAX_GAIN_DB: f64 = 60.0;
/// The tone squelch is read from the discriminator brought down to about
/// this rate (the highest standard tone is 254.1 Hz), after a low-pass that
/// keeps voice from folding onto the tones.
const TONE_RATE_HZ: f64 = 3_000.0;
const TONE_LOWPASS_HZ: f64 = 300.0;
/// How often the tone is decided.
const TONE_EVERY_S: f64 = 0.25;
/// Where a sideband's AGC puts a voice's peaks, and Morse its tone: as loud
/// as the same voice is on AM and FM, with room left for a syllable louder
/// than the last before it clips.
const SSB_PEAK: f64 = 0.7;
/// A sideband's own filter, run on the channel before the sound is taken
/// from it: how far past each edge of the passband it reaches its stop, and
/// how deep that stop is. The channel filter's edge is a quarter of the
/// width, cheap at the radio's rate but so soft that some 300 Hz of the
/// other sideband came through beside the carrier and folded into the
/// sound; this one, at the sideband's slow rate, stops it all.
const SSB_EDGE_HZ: f64 = 150.0;
const SSB_STOPBAND_DB: f64 = 70.0;
/// How fast the AGC comes down on a louder signal: a few milliseconds, so a
/// word's first syllable is not heard too loud for long.
const SSB_ATTACK_S: f64 = 0.002;
/// How long the AGC holds its gain once the signal drops: the pause between
/// two words, so the noise is not brought up in every gap.
const SSB_HANG_S: f64 = 1.0;
/// Where a sideband's AGC holds the noise between words, RMS of full
/// scale (-26 dBFS): 23 dB under a voice's peaks. A voice that stands
/// less than that over the noise is heard quieter than a strong one,
/// rather than the hiss in every pause brought up to meet it.
const SSB_NOISE_RMS: f64 = 0.05;
/// How far ahead the AGC hears: the sound comes out this much later than
/// the gain is set from it, so a word after silence starts at its level
/// instead of bursting in at the silence's gain.
const SSB_LOOKAHEAD_S: f64 = 0.005;
/// How fast the gain comes back up after the hang, dB a second.
const SSB_RECOVER_DB_S: f64 = 20.0;
/// How slowly AM's carrier level is followed: slow enough to leave a 50 Hz
/// voice alone, fast enough to follow a fade.
const AM_CARRIER_HZ: f64 = 5.0;
/// How long AM's gain holds once its signal falls, seconds, and how fast it
/// then follows it down, dB a second: a selective fade's dip is over within
/// the hold, a signal really gone quieter is followed after it.
const AM_HANG_S: f64 = 0.5;
/// How long the envelope stays over twice its carrier before AM takes it
/// for a station that has come up, seconds: long against noise reaching
/// that far (a few tens of microseconds in a broadcast channel), short
/// against the ear.
const AM_ARRIVAL_S: f64 = 0.001;
/// Where AM's sound is cut underneath, Hz: the carrier, taken off at
/// [`AM_CARRIER_HZ`], leaves its fades in the sound as pushes of a few
/// hertz that nobody hears and that take the headroom of what they do.
/// Fourth order, so 50 Hz is let through within 0.1 dB of what the
/// detector gives it, and 10 Hz is 40 dB down.
const AM_LOW_CUT_HZ: f64 = 30.0;
const AM_FALL_DB_S: f64 = 20.0;
/// How far under the held level a signal falls to be let go of at once,
/// amplitude: 20 dB. A fade of the carrier leaves the sidebands and takes
/// the channel's magnitude down some 10 dB; an over ending takes it to the
/// noise, and the next station's, a weaker one, is heard at its level from
/// its first word.
const AM_GONE: f64 = 0.1;
/// The pilot loop's natural frequency and damping: narrow enough to ignore
/// the programme around the pilot, wide enough to lock in a tenth of a second.
const PILOT_LOOP_HZ: f64 = 10.0;
const PILOT_LOOP_DAMPING: f64 = 0.707;
/// Sync AM's loop: wide enough to pull in a carrier some 40 Hz off (a
/// broadcaster's drift and a receiver's error together) in a fraction of a
/// second, narrow enough that the programme around the carrier does not
/// move it.
const SAM_LOOP_HZ: f64 = 30.0;
const SAM_LOOP_DAMPING: f64 = 0.707;
/// How fast the lock is read: over about a tenth of a second.
const SAM_LOCK_HZ: f64 = 10.0;
/// The lock's limits: the carrier's phase within atan(0.25), about 14
/// degrees, and its share of the channel's magnitude.
const SAM_LOCK_TAN: f64 = 0.25;
const SAM_CARRIER_SHARE: f64 = 0.2;
/// How fast the pilot's level is followed.
const PILOT_LEVEL_HZ: f64 = 5.0;

/// A second-order section, transposed direct form II, by the coefficients of
/// R. Bristow-Johnson's audio EQ cookbook.
#[derive(Clone, Debug)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn new(rate: f64, hz: f64, q: f64, high: bool) -> Self {
        let w = std::f64::consts::TAU * hz / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b = if high {
            [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0]
        } else {
            [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0]
        };
        Self {
            b: b.map(|v| v / a0),
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    fn reset(&mut self) {
        self.z = [0.0; 2];
    }
}

/// A fourth-order Butterworth section pair: the Q of its two halves.
const BUTTERWORTH_4: [f64; 2] = [0.541_196_100_146_197, 1.306_562_964_876_376_7];
/// A sixth-order Butterworth: the Q of its three sections, 1 / (2 sin(k pi
/// / 12)) for k = 5, 3, 1.
const BUTTERWORTH_6: [f64; 3] = [
    0.517_638_090_205_041_5,
    std::f64::consts::FRAC_1_SQRT_2,
    1.931_851_652_578_136_6,
];

/// A one-pole low-pass at `hz`, as the share of the step each sample takes.
fn one_pole(rate: f64, hz: f64) -> f64 {
    1.0 - (-std::f64::consts::TAU * hz / rate).exp()
}

/// The frequency between two samples, Hz.
fn turn_hz(z: Complex<f32>, previous: Complex<f32>, rate: f64) -> f64 {
    let p = z * previous.conj();
    (p.im as f64).atan2(p.re as f64) * rate / std::f64::consts::TAU
}

/// The level an AM gain is set from, held a while when it falls: a
/// selective fade takes the carrier out for a moment, and the programme
/// around it is not brought up meanwhile; a signal that has really gone
/// quieter is followed once [`AM_HANG_S`] has passed, at
/// [`AM_FALL_DB_S`]. A louder one is followed at once, and so is one that
/// has gone, [`AM_GONE`] under it.
#[derive(Clone, Debug)]
struct Hold {
    level: Option<f64>,
    held: usize,
    hang: usize,
    fall: f64,
}

impl Hold {
    fn new(rate: f64) -> Self {
        Self {
            level: None,
            held: 0,
            hang: (AM_HANG_S * rate).round() as usize,
            fall: 10f64.powf(-AM_FALL_DB_S / 20.0 / rate),
        }
    }

    /// The held level, `now` being the level as it is.
    fn follow(&mut self, now: f64) -> f64 {
        let level = self.level.get_or_insert(now);
        if now >= *level {
            *level = now;
            self.held = self.hang;
        } else if now < AM_GONE * *level {
            *level = now;
            self.held = 0;
        } else if self.held > 0 {
            self.held -= 1;
        } else {
            *level = (*level * self.fall).max(now);
        }
        *level
    }
}

pub(crate) struct Am {
    carrier: Option<f64>,
    follow: f64,
    /// How long the envelope has been over twice the carrier, samples,
    /// and how long that has to last before a station is taken to have
    /// come up.
    above: usize,
    arrival: usize,
    /// The level the gain is set from, held through a fade; none where the
    /// gain is to follow the carrier as it is.
    hold: Option<Hold>,
}

impl Am {
    /// An envelope detector for a channel at `rate`, as AM listens.
    pub(crate) fn envelope(rate: f64) -> Self {
        Self {
            carrier: None,
            follow: one_pole(rate, AM_CARRIER_HZ),
            above: 0,
            arrival: (AM_ARRIVAL_S * rate).ceil() as usize,
            hold: None,
        }
    }

    /// An envelope detector as the listener hears AM: its gain held
    /// through a fade.
    fn held(rate: f64) -> Self {
        Self {
            hold: Some(Hold::new(rate)),
            ..Self::envelope(rate)
        }
    }

    /// The most the carrier is amplified, as a ratio.
    fn ceiling() -> f64 {
        10f64.powf(AM_MAX_GAIN_DB / 20.0)
    }

    /// The gain that brings a carrier of `carrier` up to full scale.
    fn gain(carrier: f64) -> f64 {
        if carrier > 0.0 {
            (1.0 / carrier).min(Self::ceiling())
        } else {
            Self::ceiling()
        }
    }

    /// One sample of the channel, detected on its envelope.
    pub(crate) fn sample(&mut self, z: Complex<f32>) -> f64 {
        let envelope = z.norm() as f64;
        let carrier = self.carrier.get_or_insert(envelope);
        *carrier += self.follow * (envelope - *carrier);
        // No modulation takes the envelope over twice its carrier, and noise
        // does not stay there: a station that has just come up does, and
        // its carrier is taken from where its envelope now is, off by no
        // more than the modulation.
        self.above = if envelope > 2.0 * *carrier {
            self.above + 1
        } else {
            0
        };
        if self.above >= self.arrival {
            *carrier = envelope;
            self.above = 0;
        }
        let carrier = *carrier;
        let scale = match &mut self.hold {
            Some(hold) => hold.follow(carrier),
            None => carrier,
        };
        // Until then, set from the envelope over the carrier, so the
        // station is not brought up by the gain the noise had.
        (envelope - carrier) * Self::gain(scale.max(envelope - carrier))
    }

    fn gain_db(&self) -> Option<f32> {
        let scale = match &self.hold {
            Some(hold) => hold.level,
            None => self.carrier,
        };
        scale.map(|c| (20.0 * Self::gain(c).log10()) as f32)
    }
}

/// Sync AM: a phase-locked loop on the carrier, the channel turned so the
/// carrier lies on the real axis, and the real part heard. Both sidebands of
/// AM lie on the carrier's axis, so the real part is the programme whatever
/// the carrier's own level does; the envelope, by contrast, folds the
/// programme over itself once a fade takes the carrier under its sidebands.
/// And the two sidebands are weighed against each other frequency by
/// frequency, so a neighbour spilling onto one of them is left out (see
/// [`Sides`]).
struct Sam {
    /// The envelope detector, run beside the loop: what is heard while the
    /// loop does not hold the carrier.
    envelope: Am,
    phase: f64,
    /// The loop's frequency, radians a sample: how far the carrier is off.
    step: f64,
    kp: f64,
    ki: f64,
    /// The channel's mean magnitude: the phase detector is divided by it, so
    /// the loop's gain does not change as the signal fades.
    level: Option<f64>,
    /// The carrier on the real axis, followed as the envelope's carrier is.
    carrier: Option<f64>,
    follow: f64,
    /// The turned channel's mean, in phase and in quadrature: what the lock
    /// is read from.
    i: f64,
    q: f64,
    mean: f64,
    /// The level the loop's sound is set from, held through a fade.
    hold: Hold,
    /// The sidebands weighed against each other, and the envelope's sound
    /// held back as long, so either is heard as late.
    sides: Sides,
    envelope_late: std::collections::VecDeque<f64>,
    /// How long the loop has held the carrier, samples: its sound is heard
    /// once what the sidebands' weighing holds back was all taken while it
    /// held.
    held_for: usize,
}

impl Sam {
    fn new(rate: f64) -> Self {
        let wn = std::f64::consts::TAU * SAM_LOOP_HZ / rate;
        let sides = Sides::new(rate);
        let envelope_late = std::collections::VecDeque::from(vec![0.0; sides.latency()]);
        Self {
            envelope: Am::held(rate),
            phase: 0.0,
            step: 0.0,
            kp: 2.0 * SAM_LOOP_DAMPING * wn,
            ki: wn * wn,
            level: None,
            carrier: None,
            follow: one_pole(rate, AM_CARRIER_HZ),
            i: 0.0,
            q: 0.0,
            mean: one_pole(rate, SAM_LOCK_HZ),
            hold: Hold::new(rate),
            sides,
            envelope_late,
            held_for: 0,
        }
    }

    /// The level the sound is set from: the carrier on its axis, or the
    /// channel's mean magnitude when that is more. A selective fade takes
    /// the carrier down and leaves the sidebands: the carrier alone would
    /// bring them up as far as it fell, 30 dB for a 30 dB fade, where the
    /// whole of the signal hardly moves.
    fn scale(&self, carrier: f64) -> f64 {
        carrier.max(self.envelope.carrier.unwrap_or(0.0))
    }

    /// Whether the loop holds the carrier: the turned channel's mean lies
    /// on the real axis, within about 14 degrees, and is a carrier and not
    /// the noise's drift (a fifth of the channel's mean magnitude or more).
    fn locked(&self) -> bool {
        let level = self.level.unwrap_or(0.0);
        self.i > 0.0 && self.q.abs() < SAM_LOCK_TAN * self.i && self.i > SAM_CARRIER_SHARE * level
    }

    fn sample(&mut self, z: Complex<f32>) -> f64 {
        let heard = self.envelope.sample(z);
        let (sin, cos) = self.phase.sin_cos();
        let (re, im) = (z.re as f64, z.im as f64);
        let (yr, yi) = (re * cos + im * sin, im * cos - re * sin);
        let level = self.level.get_or_insert(z.norm() as f64);
        *level += self.mean * (z.norm() as f64 - *level);
        let error = if *level > 0.0 { yi / *level } else { 0.0 };
        self.step += self.ki * error;
        self.phase = (self.phase + self.step + self.kp * error).rem_euclid(std::f64::consts::TAU);
        self.i += self.mean * (yr - self.i);
        self.q += self.mean * (yi - self.q);
        let locked = self.locked();
        self.held_for = if locked { self.held_for + 1 } else { 0 };
        let carrier = self.carrier.get_or_insert(yr);
        *carrier += self.follow * (yr - *carrier);
        // Turning, the real part has no carrier to follow; once held it is
        // the carrier's magnitude, which the envelope has been following
        // all along, and taken from there the loop's sound starts with no
        // step in it.
        if !locked {
            *carrier = self.envelope.carrier.unwrap_or(*carrier);
        }
        let carrier = *carrier;
        let scale = self.hold.follow(self.scale(carrier));
        // Both run all the time, so the switch from one to the other is
        // between two sounds as late.
        let mixed = self
            .sides
            .push(Complex::new((yr - carrier) as f32, yi as f32));
        self.envelope_late.push_back(heard);
        let heard = self.envelope_late.pop_front().unwrap_or(0.0);
        if self.held_for > self.sides.latency() {
            f64::from(mixed) * Am::gain(scale)
        } else {
            heard
        }
    }

    fn lock(&mut self, rate: f64) -> SyncLock {
        let share = self.sides.take_upper_share();
        let locked = self.locked();
        SyncLock {
            locked,
            offset_hz: self.step * rate / std::f64::consts::TAU,
            upper_share: share.filter(|_| locked),
        }
    }

    fn gain_db(&self) -> Option<f32> {
        if self.locked() {
            self.hold.level.map(|c| (20.0 * Am::gain(c).log10()) as f32)
        } else {
            self.envelope.gain_db()
        }
    }
}

struct Nfm {
    rated_hz: f64,
    previous: Option<Complex<f32>>,
    filters: [Biquad; 4],
    /// The transmitter's lift undone: a one-pole low-pass, its share of the
    /// step each sample, what it held, and the gain that leaves 1 kHz where
    /// it was.
    deemphasis: f64,
    lowered: f64,
    level_1k: f64,
    tone: Tone,
}

/// The CTCSS tone, read from the last half second of the discriminator.
struct Tone {
    lowpass: Biquad,
    every: usize,
    sum: f64,
    summed: usize,
    rate_hz: f64,
    ring: std::collections::VecDeque<f32>,
    window: Vec<f32>,
    decide_every: usize,
    since: usize,
    heard: Option<f32>,
}

impl Tone {
    fn new(rate: f64) -> Self {
        let every = (rate / TONE_RATE_HZ).floor().max(1.0) as usize;
        let rate_hz = rate / every as f64;
        let n = (CTCSS_WINDOW_S * rate_hz).round() as usize;
        Self {
            lowpass: Biquad::new(
                rate,
                TONE_LOWPASS_HZ,
                std::f64::consts::FRAC_1_SQRT_2,
                false,
            ),
            every,
            sum: 0.0,
            summed: 0,
            rate_hz,
            ring: std::collections::VecDeque::with_capacity(n),
            window: (0..n)
                .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32)
                .collect(),
            decide_every: (TONE_EVERY_S * rate_hz).round() as usize,
            since: 0,
            heard: None,
        }
    }

    /// Take one sample of the discriminator, Hz.
    fn take(&mut self, hz: f64) {
        self.sum += self.lowpass.run(hz);
        self.summed += 1;
        if self.summed < self.every {
            return;
        }
        if self.ring.len() == self.window.len() {
            self.ring.pop_front();
        }
        self.ring.push_back((self.sum / self.every as f64) as f32);
        (self.sum, self.summed) = (0.0, 0);
        self.since += 1;
        if self.ring.len() == self.window.len() && self.since >= self.decide_every {
            self.since = 0;
            let audio: Vec<f32> = self.ring.iter().copied().collect();
            self.heard = ctcss_detect(&audio, &self.window, self.rate_hz).map(|m| m.tone_hz);
        }
    }
}

/// The pilot, followed by a phase-locked loop.
struct Pilot {
    phase: f64,
    step: f64,
    integral: f64,
    kp: f64,
    ki: f64,
    /// The pilot's level in phase and in quadrature with the loop, smoothed.
    i: f64,
    q: f64,
    level: f64,
}

impl Pilot {
    fn new(rate: f64) -> Self {
        let wn = std::f64::consts::TAU * PILOT_LOOP_HZ / rate;
        // The detector's gain: half a nominal 9 % pilot, in full-scale units.
        let gain = 0.5 * 0.09;
        Self {
            phase: 0.0,
            step: std::f64::consts::TAU * PILOT_HZ / rate,
            integral: 0.0,
            kp: 2.0 * PILOT_LOOP_DAMPING * wn / gain,
            ki: wn * wn / gain,
            i: 0.0,
            q: 0.0,
            level: one_pole(rate, PILOT_LEVEL_HZ),
        }
    }

    /// Follow one sample of the baseband; the subcarrier at twice the pilot,
    /// in phase with it and a quarter turn off.
    fn follow(&mut self, mpx: f64) -> (f64, f64) {
        let (sin, cos) = self.phase.sin_cos();
        let error = mpx * cos;
        self.integral += self.ki * error;
        self.i += self.level * (mpx * sin - self.i);
        self.q += self.level * (error - self.q);
        let subcarrier = (2.0 * sin * cos, 1.0 - 2.0 * sin * sin);
        self.phase = (self.phase + self.step + self.kp * error + self.integral)
            .rem_euclid(std::f64::consts::TAU);
        subcarrier
    }

    /// The pilot's deviation, Hz, while the loop holds it in phase.
    fn locked_hz(&self) -> Option<f64> {
        let hz = 2.0 * self.i * WFM_PEAK_HZ;
        (self.i > 0.0 && self.q.abs() < 0.5 * self.i && hz >= PILOT_FOLLOWED_HZ).then_some(hz)
    }
}

/// How much of a broadcast's stereo is let in.
///
/// FM's noise rises with pitch, and the difference between left and right
/// rides up at 38 kHz: a station hears some 20 dB more hiss in stereo than
/// in mono. A quarter turn off that subcarrier the broadcast puts nothing,
/// so what is found there is the hiss the difference brings with it (or,
/// with echoes or a filter too narrow for the station, its distortion), and
/// the difference is turned down until that is no louder than
/// [`STEREO_HISS`]: a strong station keeps its stereo whole, a weak one
/// narrows toward mono.
struct Blend {
    /// The baseband turned down by the subcarrier, in phase (the
    /// difference) and a quarter turn off, not yet filtered: whole runs of
    /// [`BLEND_RUN`], so blocks of any size are measured alike.
    run: Vec<Complex<f32>>,
    low: StreamingDecimator,
    filtered: Vec<Complex<f32>>,
    /// The powers of the difference and of what is beside it, and what the
    /// two have in common, followed.
    powers: Option<[f64; 3]>,
    follow: f64,
    /// Samples since the pilot was last found, and how many it takes the
    /// loop to come to rest on it: until then the difference itself lies
    /// beside the subcarrier, and would be read as hiss.
    held: usize,
    settle: usize,
    wanted: f64,
    gain: f64,
    fade: f64,
}

impl Blend {
    fn new(rate: f64) -> Self {
        let (pass, stop) = (BLEND_BAND_HZ, BLEND_STOP_HZ);
        Self {
            run: Vec::with_capacity(BLEND_RUN),
            low: StreamingDecimator::new(
                design_lowpass_to_spec((pass + stop) / 2.0 / rate, (stop - pass) / rate, 60.0),
                ((rate / (2.0 * BLEND_STOP_HZ)).floor() as usize).max(1),
            ),
            filtered: Vec::new(),
            powers: None,
            follow: 1.0 - (-(BLEND_RUN as f64) / (BLEND_FOLLOW_S * rate)).exp(),
            held: 0,
            settle: (BLEND_SETTLE_S * rate) as usize,
            wanted: 0.0,
            gain: 0.0,
            fade: 1.0 - (-1.0 / (BLEND_FADE_S * rate)).exp(),
        }
    }

    /// The share of the difference to let in for this sample: `difference`
    /// and `beside` are the baseband on the subcarrier and a quarter turn
    /// off it.
    fn share(&mut self, difference: f64, beside: f64, stereo: bool) -> f64 {
        if stereo {
            self.held += 1;
        } else {
            (self.held, self.powers, self.wanted) = (0, None, 0.0);
        }
        self.run
            .push(Complex::new(difference as f32, beside as f32));
        if self.run.len() == BLEND_RUN {
            self.measure();
        }
        let wanted = if stereo { self.wanted } else { 0.0 };
        self.gain += self.fade * (wanted - self.gain);
        if wanted == 0.0 && self.gain < 1e-5 {
            self.gain = 0.0;
        }
        self.gain
    }

    fn measure(&mut self) {
        self.low.process(&self.run, &mut self.filtered);
        self.run.clear();
        if self.filtered.is_empty() || self.held < self.settle {
            return;
        }
        let mut now = [0.0; 3];
        for z in &self.filtered {
            let (d, b) = (f64::from(z.re), f64::from(z.im));
            now[0] += d * d;
            now[1] += b * b;
            now[2] += d * b;
        }
        let n = self.filtered.len() as f64;
        let now = now.map(|v| v / n);
        let powers = self.powers.get_or_insert(now);
        for (p, v) in powers.iter_mut().zip(now) {
            *p += self.follow * (v - *p);
        }
        // A pilot sent or followed a little out of phase leans the
        // difference over: what moves with it is programme, the rest hiss.
        let [d, b, both] = *powers;
        let leaned = if d > 0.0 { both * both / d } else { 0.0 };
        let hiss = (b - leaned).max(0.0).sqrt();
        self.wanted = if hiss > STEREO_HISS {
            STEREO_HISS / hiss
        } else {
            1.0
        };
    }
}

/// The transmitter's lift undone for one ear: the standard's one-pole
/// circuit, with a zero beside the pole. Sampled at some 50 kHz the pole
/// alone stops falling toward the top of the sound and leaves 15 kHz 1.3 dB
/// bright; the zero is placed so 15 kHz comes out as the circuit has it.
#[derive(Clone, Copy)]
struct Lowering {
    step: f64,
    zero: f64,
    before: f64,
    held: f64,
}

impl Lowering {
    fn new(tau: f64, rate: f64) -> Self {
        let pole = (-1.0 / (tau * rate)).exp();
        let w = std::f64::consts::TAU * WFM_AUDIO_HZ / rate;
        let circuit = 1.0 / (1.0 + (std::f64::consts::TAU * WFM_AUDIO_HZ * tau).powi(2));
        let alone = (1.0 - pole).powi(2) / (1.0 + pole * pole - 2.0 * pole * w.cos());
        // What the zero has to bring at 15 kHz, power, and the zero that
        // does: (1 + z^2 + 2 z cos w) / (1 + z)^2 = wanted.
        let wanted = circuit / alone;
        let (a, b) = (1.0 - wanted, wanted - w.cos());
        let root = b * b - a * a;
        let zero = if a > 0.0 && root >= 0.0 {
            (b - root.sqrt()) / a
        } else {
            0.0
        };
        Self {
            step: (1.0 - pole) / (1.0 + zero),
            zero,
            before: 0.0,
            held: 0.0,
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let pole = 1.0 - self.step * (1.0 + self.zero);
        self.held = pole * self.held + self.step * (x + self.zero * self.before);
        self.before = x;
        self.held
    }

    fn reset(&mut self) {
        (self.before, self.held) = (0.0, 0.0);
    }
}

struct Wfm {
    previous: Option<Complex<f32>>,
    pilot: Pilot,
    blend: Blend,
    /// Sum in the real part, difference in the imaginary: one filter for
    /// both keeps them in phase, which is what keeps left and right apart.
    /// A mono broadcast's difference is zero, so its left and right come out
    /// the same, and a change between the two passes through the filter
    /// rather than switching.
    audio: StreamingDecimator,
    packed: Vec<Complex<f32>>,
    filtered: Vec<Complex<f32>>,
    lowering: [Lowering; 2],
}

/// A product detector, for a sideband and for Morse: the channel shifted so
/// its carrier sits where it is to be heard, and the real part.
///
/// A sideband's channel is cut out around its passband, and shifted back so
/// the carrier sits at zero: the real part is the voice. The other sideband
/// never reached here, the channel filter stopped it, so the real part has
/// no image to fold in. A Morse channel is cut out around the carrier and
/// shifted up to [`CW_PITCH_HZ`]: the real part is the tone, keyed as the
/// carrier is, and the narrow filter keeps its image as far down as the
/// neighbours.
struct Product {
    /// The sideband's steep filter (none for Morse, whose channel filter is
    /// narrow already), and what it gave.
    passband: Option<StreamingDecimator>,
    filtered: Vec<Complex<f32>>,
    shift: Nco,
    shifted: Vec<Complex<f32>>,
    /// The steady carriers in the passband taken out; a sideband's only,
    /// over its passband, Hz from the carrier.
    notch: Option<AutoNotch>,
    passband_hz: Option<(f64, f64)>,
    /// The channel's noise in its passband, power, from the channel's
    /// meter: what the gain is held under.
    noise: Option<f64>,
    /// The sound not yet given out, [`SSB_LOOKAHEAD_S`] of it.
    ahead: std::collections::VecDeque<f32>,
    lookahead: usize,
    /// The peak level the gain is set from, and how many samples more it
    /// is held before it may fall.
    peak: Option<f64>,
    held: usize,
    hang: usize,
    attack: f64,
    recover: f64,
}

enum Kind {
    Am(Am),
    Sam(Box<Sam>),
    Product(Box<Product>),
    Nfm(Box<Nfm>),
    Wfm(Box<Wfm>),
}

/// Turns a channel's samples into sound, block after block.
/// Whether `mode` carries a voice the noise reduction is for: its sound is
/// the channel's spectrum heard as it is, where FM's is not, and Morse's
/// narrow filter leaves little noise to take.
fn denoised(mode: ListenMode) -> bool {
    matches!(
        mode,
        ListenMode::Am | ListenMode::Sam | ListenMode::Lsb | ListenMode::Usb
    )
}

pub struct Demodulator {
    rate_hz: f64,
    audio_hz: f64,
    kind: Kind,
    /// The noise reduction, ahead of the detector; the voice modes' only
    /// (AM, sync AM, the sidebands), and what it gave. Switched off it
    /// still runs, so the switch costs no time and no relearning.
    denoise: Option<Denoiser>,
    denoised: Vec<Complex<f32>>,
    bandwidth_hz: f64,
    /// AM's and sync AM's cut under [`AM_LOW_CUT_HZ`].
    low_cut: Option<[Biquad; 2]>,
}

impl Demodulator {
    /// A demodulator for `mode` on a channel at `channel_rate_hz`,
    /// `bandwidth_hz` wide, or why it cannot be.
    pub fn new(
        mode: ListenMode,
        channel_rate_hz: f64,
        bandwidth_hz: f64,
        deemphasis: Deemphasis,
    ) -> Result<Self, String> {
        if !channel_rate_hz.is_finite() || channel_rate_hz < mode.channel_rate_hz() {
            return Err(format!(
                "{mode:?} needs a channel of at least {} kS/s, not {} kS/s",
                mode.channel_rate_hz() / 1e3,
                channel_rate_hz / 1e3
            ));
        }
        Self::at_rate(mode, channel_rate_hz, bandwidth_hz, deemphasis)
    }

    /// AM as it is listened to, for a channel `bandwidth_hz` wide already
    /// cut at `rate_hz`, which may be slower than [`Self::new`] asks for: a
    /// desk's lanes are filtered to their own width first.
    pub(crate) fn am_lane(rate_hz: f64, bandwidth_hz: f64) -> Self {
        Self::at_rate(ListenMode::Am, rate_hz, bandwidth_hz, Deemphasis::Us50)
            .expect("AM is made at any rate")
    }

    /// Narrow FM as it is listened to, for a channel already cut as
    /// [`Self::am_lane`]'s is.
    pub(crate) fn fm_lane(rate_hz: f64, bandwidth_hz: f64) -> Self {
        Self::at_rate(ListenMode::Nfm, rate_hz, bandwidth_hz, Deemphasis::Us50)
            .expect("narrow FM is made at any rate")
    }

    fn at_rate(
        mode: ListenMode,
        channel_rate_hz: f64,
        bandwidth_hz: f64,
        deemphasis: Deemphasis,
    ) -> Result<Self, String> {
        let rate = channel_rate_hz;
        let (kind, audio_hz) = match mode {
            ListenMode::Sam => (Kind::Sam(Box::new(Sam::new(rate))), rate),
            ListenMode::Am => (Kind::Am(Am::held(rate)), rate),
            ListenMode::Lsb | ListenMode::Usb | ListenMode::Cw => (
                Kind::Product(Box::new(Product {
                    passband: (mode != ListenMode::Cw).then(|| {
                        let cutoff = (bandwidth_hz / 2.0 + SSB_EDGE_HZ / 2.0) / rate;
                        StreamingDecimator::new(
                            design_lowpass_to_spec(cutoff, SSB_EDGE_HZ / rate, SSB_STOPBAND_DB),
                            1,
                        )
                    }),
                    filtered: Vec::new(),
                    shift: Nco::new(
                        if mode == ListenMode::Cw {
                            CW_PITCH_HZ
                        } else {
                            mode.passband_centre_hz(bandwidth_hz)
                        },
                        rate,
                    ),
                    shifted: Vec::new(),
                    notch: (mode != ListenMode::Cw).then(|| {
                        let (lo, hi) = mode.passband_hz(bandwidth_hz);
                        AutoNotch::new(rate, lo, hi)
                    }),
                    passband_hz: (mode != ListenMode::Cw).then(|| mode.passband_hz(bandwidth_hz)),
                    noise: None,
                    ahead: std::collections::VecDeque::new(),
                    lookahead: (SSB_LOOKAHEAD_S * rate).round() as usize,
                    peak: None,
                    held: 0,
                    hang: (SSB_HANG_S * rate) as usize,
                    attack: 1.0 - (-1.0 / (SSB_ATTACK_S * rate)).exp(),
                    recover: 10f64.powf(-SSB_RECOVER_DB_S / 20.0 / rate),
                })),
                rate,
            ),
            ListenMode::Nfm => (
                Kind::Nfm(Box::new(Nfm {
                    // The rated deviation is a fifth of the channel: 2.5 kHz in
                    // 12.5, 5 kHz in 25 (ETSI EN 300 086).
                    rated_hz: bandwidth_hz / 5.0,
                    previous: None,
                    filters: [
                        // Sixth order: the tone squelch's tones are lifted
                        // with the voice's lows, and stay 60 dB under it.
                        Biquad::new(rate, VOICE_LOW_HZ, BUTTERWORTH_6[0], true),
                        Biquad::new(rate, VOICE_LOW_HZ, BUTTERWORTH_6[1], true),
                        Biquad::new(rate, VOICE_LOW_HZ, BUTTERWORTH_6[2], true),
                        Biquad::new(rate, VOICE_HIGH_HZ, std::f64::consts::FRAC_1_SQRT_2, false),
                    ],
                    deemphasis: one_pole(rate, 1.0 / (std::f64::consts::TAU * NFM_DEEMPHASIS_S)),
                    lowered: 0.0,
                    level_1k: {
                        let a = one_pole(rate, 1.0 / (std::f64::consts::TAU * NFM_DEEMPHASIS_S));
                        let w = std::f64::consts::TAU * 1_000.0 / rate;
                        let back = Complex::from_polar(1.0 - a, -w);
                        (Complex::new(1.0, 0.0) - back).norm() / a
                    },
                    tone: Tone::new(rate),
                })),
                rate,
            ),
            ListenMode::Wfm => {
                let d = (rate / WFM_SOUND_HZ).floor().max(1.0) as usize;
                let edge = (WFM_AUDIO_STOP_HZ - WFM_AUDIO_HZ) / rate;
                let cutoff = (WFM_AUDIO_HZ + WFM_AUDIO_STOP_HZ) / 2.0 / rate;
                let audio_hz = rate / d as f64;
                let tau = match deemphasis {
                    Deemphasis::Us50 => 50e-6,
                    Deemphasis::Us75 => 75e-6,
                };
                (
                    Kind::Wfm(Box::new(Wfm {
                        previous: None,
                        pilot: Pilot::new(rate),
                        blend: Blend::new(rate),
                        audio: StreamingDecimator::new(
                            design_lowpass_to_spec(cutoff, edge, 60.0),
                            d,
                        ),
                        packed: Vec::new(),
                        filtered: Vec::new(),
                        lowering: [Lowering::new(tau, audio_hz); 2],
                    })),
                    audio_hz,
                )
            }
        };
        Ok(Self {
            rate_hz: rate,
            audio_hz,
            kind,
            denoise: denoised(mode).then(|| Denoiser::new(rate)),
            denoised: Vec::new(),
            bandwidth_hz,
            low_cut: matches!(mode, ListenMode::Am | ListenMode::Sam)
                .then(|| BUTTERWORTH_4.map(|q| Biquad::new(rate, AM_LOW_CUT_HZ, q, true))),
        })
    }

    /// The noise reduction on or off, faded in or out over 50 ms; on when
    /// made, in the voice modes (AM, sync AM, the sidebands). Morse and FM
    /// have none.
    pub fn set_denoise(&mut self, on: bool) {
        if let Some(denoise) = &mut self.denoise {
            denoise.set_on(on);
        }
    }

    /// Whether the noise reduction is on.
    pub fn denoising(&self) -> bool {
        self.denoise.as_ref().is_some_and(Denoiser::is_on)
    }

    /// The rate of the sound it makes.
    pub fn audio_rate_hz(&self) -> f64 {
        self.audio_hz
    }

    /// The channel's noise in its passband, power on the channel's scale
    /// (its meter's `noise_dbfs`), or None while it is not known: a
    /// sideband's gain is held where that noise sounds at
    /// [`SSB_NOISE_RMS`], however long a pause runs; and the noise
    /// reduction takes no more than about that for noise, so a programme
    /// with no pause in it is not taken for it.
    pub fn set_noise_power(&mut self, power: Option<f64>) {
        let power = power.filter(|p| p.is_finite() && *p > 0.0);
        if let Some(denoise) = &mut self.denoise {
            denoise.set_noise_power(power, self.bandwidth_hz);
        }
        if let Kind::Product(ssb) = &mut self.kind {
            ssb.noise = power;
        }
    }

    /// A sideband's automatic notch on or off; on when made. Other modes
    /// have none.
    pub fn set_notch(&mut self, on: bool) {
        if let Kind::Product(ssb) = &mut self.kind {
            match (on, ssb.notch.is_some(), ssb.passband_hz) {
                (false, true, _) => ssb.notch = None,
                (true, false, Some((lo, hi))) => {
                    ssb.notch = Some(AutoNotch::new(self.rate_hz, lo, hi))
                }
                _ => {}
            }
        }
    }

    /// The next block of the channel, as sound in `sound`.
    pub fn process(&mut self, iq: &[Complex<f32>], sound: &mut Sound) {
        sound.left.clear();
        sound.right.clear();
        sound.rate_hz = self.audio_hz;
        sound.stereo = false;
        sound.pilot_hz = None;
        sound.gain_db = None;
        sound.tone_hz = None;
        sound.mpx.clear();
        sound.mpx_rate_hz = self.rate_hz;
        sound.sync = None;
        sound.notched_hz.clear();
        let iq = match &mut self.denoise {
            Some(denoise) => {
                self.denoised.clear();
                self.denoised.extend_from_slice(iq);
                denoise.process(&mut self.denoised);
                &self.denoised[..]
            }
            None => iq,
        };
        let rate = self.rate_hz;
        match &mut self.kind {
            Kind::Am(am) => {
                sound.left.extend(iq.iter().map(|&z| am.sample(z) as f32));
                sound.gain_db = am.gain_db();
            }
            Kind::Sam(sam) => {
                sound.left.extend(iq.iter().map(|&z| sam.sample(z) as f32));
                sound.gain_db = sam.gain_db();
                sound.sync = Some(sam.lock(rate));
            }
            Kind::Product(ssb) => {
                let ceiling = 10f64.powf(AM_MAX_GAIN_DB / 20.0);
                let iq = match &mut ssb.passband {
                    Some(filter) => {
                        filter.process(iq, &mut ssb.filtered);
                        &ssb.filtered[..]
                    }
                    None => iq,
                };
                ssb.shift.mix_into(iq, &mut ssb.shifted);
                if let Some(notch) = &mut ssb.notch {
                    notch.process(&mut ssb.shifted);
                    sound.notched_hz = notch.notched_hz().iter().map(|&f| f.abs() as f32).collect();
                }
                // The noise's own RMS in the sound: half its power is in
                // the real part.
                let ceiling = match ssb.noise {
                    Some(p) if p > 0.0 => ceiling.min(SSB_NOISE_RMS / (p / 2.0).sqrt()),
                    _ => ceiling,
                };
                for z in &ssb.shifted {
                    ssb.ahead.push_back(z.re);
                    let envelope = z.norm() as f64;
                    let peak = ssb.peak.get_or_insert(envelope);
                    if envelope > *peak {
                        *peak += ssb.attack * (envelope - *peak);
                        ssb.held = ssb.hang;
                    } else if ssb.held > 0 {
                        ssb.held -= 1;
                    } else {
                        *peak = (*peak * ssb.recover).max(envelope);
                    }
                    let gain = if *peak > 0.0 {
                        (SSB_PEAK / *peak).min(ceiling)
                    } else {
                        ceiling
                    };
                    if ssb.ahead.len() > ssb.lookahead {
                        let x = ssb.ahead.pop_front().unwrap_or(0.0);
                        sound.left.push((f64::from(x) * gain) as f32);
                    }
                }
                sound.gain_db = ssb.peak.map(|p| {
                    let gain = if p > 0.0 {
                        (SSB_PEAK / p).min(ceiling)
                    } else {
                        ceiling
                    };
                    (20.0 * gain.log10()) as f32
                });
            }
            Kind::Nfm(nfm) => {
                for &z in iq {
                    let Some(previous) = nfm.previous.replace(z) else {
                        continue;
                    };
                    let hz = turn_hz(z, previous, rate);
                    nfm.tone.take(hz);
                    nfm.lowered += nfm.deemphasis * (hz / nfm.rated_hz - nfm.lowered);
                    let mut x = nfm.lowered * nfm.level_1k;
                    for filter in &mut nfm.filters {
                        x = filter.run(x);
                    }
                    sound.left.push(x as f32);
                }
                sound.tone_hz = nfm.tone.heard;
            }
            Kind::Wfm(wfm) => {
                wfm.packed.clear();
                for &z in iq {
                    let Some(previous) = wfm.previous.replace(z) else {
                        continue;
                    };
                    let hz = turn_hz(z, previous, rate);
                    sound.mpx.push(hz as f32);
                    let mpx = hz / WFM_PEAK_HZ;
                    let (on, beside) = wfm.pilot.follow(mpx);
                    let difference = 2.0 * mpx * on;
                    let stereo = wfm
                        .pilot
                        .locked_hz()
                        .is_some_and(|hz| hz >= PILOT_STEREO_HZ);
                    let share = wfm.blend.share(difference, 2.0 * mpx * beside, stereo);
                    wfm.packed
                        .push(Complex::new(mpx as f32, (share * difference) as f32));
                }
                wfm.audio.process(&wfm.packed, &mut wfm.filtered);
                for z in &wfm.filtered {
                    let (sum, difference) = (z.re as f64, z.im as f64);
                    let [left, right] = &mut wfm.lowering;
                    sound.left.push(left.run(sum + difference) as f32);
                    sound.right.push(right.run(sum - difference) as f32);
                }
                sound.pilot_hz = wfm.pilot.locked_hz().map(|hz| hz as f32);
                sound.stereo = sound
                    .pilot_hz
                    .is_some_and(|hz| hz as f64 >= PILOT_STEREO_HZ);
            }
        }
        if let Some(cut) = &mut self.low_cut {
            for v in &mut sound.left {
                *v = cut.iter_mut().fold(f64::from(*v), |x, f| f.run(x)) as f32;
            }
        }
        if !matches!(self.kind, Kind::Wfm(_)) {
            sound.right.extend_from_slice(&sound.left);
        }
    }

    /// Forget the stream so far.
    pub fn reset(&mut self) {
        if let Some(denoise) = &mut self.denoise {
            denoise.reset();
        }
        if let Some(cut) = &mut self.low_cut {
            cut.iter_mut().for_each(Biquad::reset);
        }
        let rate = self.rate_hz;
        match &mut self.kind {
            Kind::Am(am) => *am = Am::held(rate),
            Kind::Sam(sam) => **sam = Sam::new(rate),
            Kind::Product(ssb) => {
                if let Some(filter) = &mut ssb.passband {
                    filter.reset();
                }
                if let Some(notch) = &mut ssb.notch {
                    notch.reset();
                }
                ssb.ahead.clear();
                ssb.shift.reset();
                ssb.peak = None;
                ssb.held = 0;
            }
            Kind::Nfm(nfm) => {
                nfm.previous = None;
                nfm.lowered = 0.0;
                nfm.filters.iter_mut().for_each(Biquad::reset);
                nfm.tone = Tone::new(rate);
            }
            Kind::Wfm(wfm) => {
                wfm.previous = None;
                wfm.pilot = Pilot::new(rate);
                wfm.blend = Blend::new(rate);
                wfm.audio.reset();
                wfm.lowering.iter_mut().for_each(Lowering::reset);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{PI, TAU};

    /// An FM signal at `rate` whose deviation in Hz at each sample is `dev(t)`.
    fn fm(rate: f64, seconds: f64, dev: impl Fn(f64) -> f64) -> Vec<Complex<f32>> {
        let mut phase = 0.0_f64;
        (0..(rate * seconds) as usize)
            .map(|n| {
                let z = Complex::new(phase.cos() as f32, phase.sin() as f32);
                phase += TAU * dev(n as f64 / rate) / rate;
                z
            })
            .collect()
    }

    /// Amplitude of the `hz` component of `x`, over its second half.
    fn level(x: &[f32], rate: f64, hz: f64) -> f64 {
        let x = &x[x.len() / 2..];
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &v) in x.iter().enumerate() {
            let p = TAU * hz * n as f64 / rate;
            re += v as f64 * p.cos();
            im += v as f64 * p.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    fn db(ratio: f64) -> f64 {
        20.0 * ratio.max(1e-12).log10()
    }

    fn sound_of(mode: ListenMode, rate: f64, bw: f64, iq: &[Complex<f32>]) -> Sound {
        let mut demod = Demodulator::new(mode, rate, bw, Deemphasis::Us50).unwrap();
        let mut sound = Sound::default();
        demod.process(iq, &mut sound);
        assert!(!sound.left.is_empty(), "no sound");
        assert_eq!(sound.left.len(), sound.right.len());
        assert_eq!(sound.rate_hz, demod.audio_rate_hz());
        sound
    }

    #[test]
    fn am_gives_back_its_tone_at_its_depth() {
        let rate = 24_000.0;
        let iq: Vec<_> = (0..(rate as usize))
            .map(|n| {
                let a = 0.3 * (1.0 + 0.5 * (TAU * 1_000.0 * n as f64 / rate).sin());
                Complex::new(a as f32, 0.0)
            })
            .collect();
        let sound = sound_of(ListenMode::Am, rate, 8_000.0, &iq);
        let at = level(&sound.left, sound.rate_hz, 1_000.0);
        assert!((db(at / 0.5)).abs() < 0.5, "{at}");
        let tail = &sound.left[sound.left.len() / 2..];
        let mean = tail.iter().map(|&v| v as f64).sum::<f64>() / tail.len() as f64;
        assert!(mean.abs() < 0.01, "the carrier is left in: {mean}");
    }

    #[test]
    fn nfm_reads_its_rated_deviation_as_full_scale_and_drops_the_tone_squelch() {
        let rate = 48_000.0;
        // 1 kHz voice at the 12.5 kHz channel's rated 2.5 kHz, under a 100 Hz
        // CTCSS tone at 500 Hz.
        let iq = fm(rate, 1.0, |t| {
            2_500.0 * (TAU * 1_000.0 * t).sin() + 500.0 * (TAU * 100.0 * t).sin()
        });
        let sound = sound_of(ListenMode::Nfm, rate, 12_500.0, &iq);
        let voice = level(&sound.left, sound.rate_hz, 1_000.0);
        assert!(db(voice).abs() < 1.0, "{voice}");
        let tone = level(&sound.left, sound.rate_hz, 100.0);
        assert!(db(tone / 0.2) < -20.0, "the tone squelch is heard: {tone}");
    }

    #[test]
    fn wfm_mono_is_de_emphasised_and_the_same_in_both_ears() {
        let rate = 384_000.0;
        let tau = 50e-6;
        let mut heard = Vec::new();
        for hz in [1_000.0, 5_000.0] {
            let iq = fm(rate, 0.5, |t| 37_500.0 * (TAU * hz * t).sin());
            let sound = sound_of(ListenMode::Wfm, rate, 200_000.0, &iq);
            assert!(!sound.stereo && sound.pilot_hz.is_none());
            assert_eq!(sound.left, sound.right);
            heard.push(level(&sound.left, sound.rate_hz, hz));
        }
        let response = |hz: f64| 1.0 / (1.0 + (TAU * hz * tau).powi(2)).sqrt();
        let expected = db(response(5_000.0) / response(1_000.0));
        let measured = db(heard[1] / heard[0]);
        assert!(
            (measured - expected).abs() < 0.7,
            "{measured} dB against {expected} dB"
        );
        assert!(
            (db(heard[0] / (0.5 * response(1_000.0)))).abs() < 0.7,
            "{}",
            heard[0]
        );
    }

    /// A stereo broadcast: `left` and `right` in Hz of deviation, a pilot at
    /// `pilot` Hz, the difference on the 38 kHz subcarrier.
    fn stereo(
        rate: f64,
        seconds: f64,
        pilot: f64,
        left: impl Fn(f64) -> f64,
        right: impl Fn(f64) -> f64,
    ) -> Vec<Complex<f32>> {
        fm(rate, seconds, |t| {
            let (l, r) = (left(t), right(t));
            let w = TAU * 19_000.0 * t;
            (l + r) / 2.0 + pilot * w.sin() + (l - r) / 2.0 * (2.0 * w).sin()
        })
    }

    #[test]
    fn wfm_stereo_keeps_left_and_right_apart() {
        let rate = 384_000.0;
        let iq = stereo(
            rate,
            1.0,
            6_750.0,
            |t| 30_000.0 * (TAU * 1_000.0 * t).sin(),
            |_| 0.0,
        );
        let sound = sound_of(ListenMode::Wfm, rate, 200_000.0, &iq);
        assert!(sound.stereo);
        let pilot = sound.pilot_hz.unwrap();
        assert!((pilot - 6_750.0).abs() < 400.0, "{pilot}");
        let left = level(&sound.left, sound.rate_hz, 1_000.0);
        let right = level(&sound.right, sound.rate_hz, 1_000.0);
        assert!(db(left / right) > 30.0, "{} dB apart", db(left / right));
    }

    /// The baseband an RDS decoder reads is the deviation itself, in Hz, at
    /// the channel's rate, one sample per channel sample after the first.
    #[test]
    fn wfm_hands_out_its_baseband_in_hz_of_deviation() {
        let rate = 384_000.0;
        let iq = stereo(
            rate,
            0.25,
            6_750.0,
            |t| 30_000.0 * (TAU * 1_000.0 * t).sin(),
            |t| 30_000.0 * (TAU * 1_000.0 * t).sin(),
        );
        let sound = sound_of(ListenMode::Wfm, rate, 200_000.0, &iq);
        assert_eq!(sound.mpx_rate_hz, rate);
        assert_eq!(sound.mpx.len(), iq.len() - 1);
        let tail = &sound.mpx[sound.mpx.len() / 2..];
        let peak = tail.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        // The 30 kHz sum and the 6.75 kHz pilot, at their crests together.
        assert!((peak - 36_750.0).abs() < 1_000.0, "{peak}");
        let nfm = sound_of(
            ListenMode::Nfm,
            48_000.0,
            12_500.0,
            &fm(48_000.0, 0.1, |_| 1_000.0),
        );
        assert!(nfm.mpx.is_empty());
    }

    #[test]
    fn a_weak_pilot_is_mono() {
        let rate = 384_000.0;
        // 1 % injection: half the 4 % a stereo pilot needs, and then some.
        let iq = stereo(
            rate,
            0.5,
            750.0,
            |t| 30_000.0 * (TAU * 1_000.0 * t).sin(),
            |_| 0.0,
        );
        let sound = sound_of(ListenMode::Wfm, rate, 200_000.0, &iq);
        assert!(!sound.stereo);
        assert_eq!(sound.left, sound.right);
    }

    #[test]
    fn wfm_sound_comes_out_near_48_khz_whatever_the_channel_rate() {
        for rate in [384_000.0, 400_000.0, 416_666.0] {
            let demod =
                Demodulator::new(ListenMode::Wfm, rate, 200_000.0, Deemphasis::Us75).unwrap();
            assert!(
                (48_000.0..=52_100.0).contains(&demod.audio_rate_hz()),
                "{}",
                demod.audio_rate_hz()
            );
        }
    }

    #[test]
    fn blocks_of_any_size_make_the_same_sound_as_one() {
        let rate = 384_000.0;
        let iq = stereo(
            rate,
            0.3,
            6_750.0,
            |t| 20_000.0 * (TAU * 700.0 * t).sin(),
            |t| 10_000.0 * (TAU * 1_300.0 * t).sin(),
        );
        let mut whole =
            Demodulator::new(ListenMode::Wfm, rate, 200_000.0, Deemphasis::Us50).unwrap();
        let mut once = Sound::default();
        whole.process(&iq, &mut once);
        let mut parts =
            Demodulator::new(ListenMode::Wfm, rate, 200_000.0, Deemphasis::Us50).unwrap();
        let (mut left, mut right, mut sound) = (Vec::new(), Vec::new(), Sound::default());
        for chunk in iq.chunks(9_999) {
            parts.process(chunk, &mut sound);
            left.extend_from_slice(&sound.left);
            right.extend_from_slice(&sound.right);
        }
        assert!(!once.left.is_empty());
        assert_eq!(once.left.len(), left.len());
        for (a, b) in once
            .left
            .iter()
            .zip(&left)
            .chain(once.right.iter().zip(&right))
        {
            assert!((a - b).abs() < 1e-4);
        }
    }

    fn am(rate: f64, carrier: f64, depth: f64) -> Vec<Complex<f32>> {
        (0..(rate as usize))
            .map(|n| {
                let a = carrier * (1.0 + depth * (TAU * 1_000.0 * n as f64 / rate).sin());
                Complex::new(a as f32, 0.0)
            })
            .collect()
    }

    #[test]
    fn am_says_how_much_it_amplified_the_carrier() {
        let sound = sound_of(ListenMode::Am, 24_000.0, 8_000.0, &am(24_000.0, 0.01, 0.5));
        let gain = sound.gain_db.unwrap();
        assert!((gain - 40.0).abs() < 0.5, "{gain} dB");
        assert!(db(level(&sound.left, sound.rate_hz, 1_000.0) / 0.5).abs() < 0.5);
    }

    #[test]
    fn am_never_amplifies_by_more_than_its_ceiling() {
        let sound = sound_of(ListenMode::Am, 24_000.0, 8_000.0, &am(24_000.0, 1e-5, 0.5));
        let gain = sound.gain_db.unwrap();
        assert!((gain - 60.0).abs() < 0.1, "{gain} dB");
        // A carrier 100 dB down comes out 40 dB under its depth, as quiet as it is.
        let heard = level(&sound.left, sound.rate_hz, 1_000.0);
        assert!(db(heard / 0.5) < -35.0, "{heard}");
    }

    #[test]
    fn fm_adds_no_gain() {
        let iq = fm(48_000.0, 0.2, |t| 2_500.0 * (TAU * 1_000.0 * t).sin());
        assert_eq!(
            sound_of(ListenMode::Nfm, 48_000.0, 12_500.0, &iq).gain_db,
            None
        );
    }

    #[test]
    fn nfm_names_the_tone_squelch_it_hears() {
        let rate = 48_000.0;
        let with = fm(rate, 1.0, |t| {
            2_000.0 * (TAU * 1_000.0 * t).sin() + 500.0 * (TAU * 100.0 * t).sin()
        });
        assert_eq!(
            sound_of(ListenMode::Nfm, rate, 12_500.0, &with).tone_hz,
            Some(100.0)
        );
        let without = fm(rate, 1.0, |t| 2_000.0 * (TAU * 1_000.0 * t).sin());
        assert_eq!(
            sound_of(ListenMode::Nfm, rate, 12_500.0, &without).tone_hz,
            None
        );
    }

    /// A sideband's channel as the channel stage hands it over: a tone
    /// `audio` Hz from the carrier, at `amplitude`, moved so the passband's
    /// centre is at zero.
    fn sideband(
        mode: ListenMode,
        rate: f64,
        seconds: f64,
        amplitude: impl Fn(f64) -> f64,
    ) -> Vec<Complex<f32>> {
        let at = 1_000.0 - mode.passband_centre_hz(2_700.0).abs();
        let at = if mode == ListenMode::Usb { at } else { -at };
        (0..(rate * seconds) as usize)
            .map(|n| {
                let t = n as f64 / rate;
                let p = TAU * at * t;
                let a = amplitude(t);
                Complex::new((a * p.cos()) as f32, (a * p.sin()) as f32)
            })
            .collect()
    }

    /// Either sideband gives its voice back where it was, 1 kHz up, and the
    /// AGC brings it to its peak level and says by how much.
    #[test]
    fn a_sideband_is_heard_at_its_own_pitch_and_brought_up() {
        for mode in [ListenMode::Usb, ListenMode::Lsb] {
            let rate = 12_000.0;
            let sound = sound_of(mode, rate, 2_700.0, &sideband(mode, rate, 1.0, |_| 0.01));
            let heard = level(&sound.left, rate, 1_000.0);
            assert!(db(heard / SSB_PEAK).abs() < 0.5, "{mode:?}: {heard}");
            let gain = sound.gain_db.unwrap();
            let wanted = db(SSB_PEAK / 0.01) as f32;
            assert!((gain - wanted).abs() < 0.5, "{mode:?}: {gain} dB");
        }
    }

    /// **The other sideband is not heard**: as loud as the voice, a tone
    /// 150 Hz past the carrier, and one at 3.4 kHz over it, come out at
    /// least 60 dB under the voice, so neither the other sideband's
    /// voices nor the hiss over the passband fold into the sound.
    #[test]
    fn what_is_outside_the_passband_is_not_heard() {
        let rate = 12_000.0;
        for mode in [ListenMode::Usb, ListenMode::Lsb] {
            let middle = mode.passband_centre_hz(2_700.0);
            let side = if mode == ListenMode::Usb { 1.0 } else { -1.0 };
            // Hz from the carrier, on the side the voice is on.
            let tones = [1_000.0, -150.0, 3_400.0];
            let iq: Vec<Complex<f32>> = (0..(rate * 2.0) as usize)
                .map(|n| {
                    let t = n as f64 / rate;
                    tones
                        .iter()
                        .map(|&f| {
                            let p = TAU * (side * f - middle) * t;
                            Complex::new((0.01 * p.cos()) as f32, (0.01 * p.sin()) as f32)
                        })
                        .sum()
                })
                .collect();
            let sound = sound_of(mode, rate, 2_700.0, &iq);
            let voice = level(&sound.left, rate, 1_000.0);
            for f in [150.0, 3_400.0] {
                let leak = db(level(&sound.left, rate, f) / voice);
                assert!(leak < -60.0, "{mode:?} at {f} Hz: {leak:.1} dB");
            }
        }
    }

    /// **Through the whole chain too**: from a stream at the HF+'s rate,
    /// cut out by the channel filter and heard, the other sideband 50, 150
    /// and 300 Hz past the carrier and a tone at 3.4 kHz come out at least
    /// 60 dB under a voice as loud. The channel filter alone let the one
    /// 50 Hz past the carrier through at -7 dB.
    #[test]
    fn the_whole_chain_stops_the_other_sideband() {
        use crate::listen::channel::Channel;
        let input = 768_000.0;
        let carrier = 100_000.0;
        for mode in [ListenMode::Usb, ListenMode::Lsb] {
            let side = if mode == ListenMode::Usb { 1.0 } else { -1.0 };
            let mut channel = Channel::new(input, carrier, mode, 2_700.0).unwrap();
            let rate = channel.rate_hz();
            let tones = [1_000.0, -50.0, -150.0, -300.0, 3_400.0];
            let iq: Vec<Complex<f32>> = (0..(input * 1.2) as usize)
                .map(|n| {
                    let t = n as f64 / input;
                    tones
                        .iter()
                        .map(|&f| {
                            let p = TAU * (carrier + side * f) * t;
                            Complex::new((0.01 * p.cos()) as f32, (0.01 * p.sin()) as f32)
                        })
                        .sum()
                })
                .collect();
            let mut cut = Vec::new();
            channel.process(&iq, &mut cut);
            let sound = sound_of(mode, rate, 2_700.0, &cut);
            let voice = level(&sound.left, rate, 1_000.0);
            for f in [50.0, 150.0, 300.0, 3_400.0] {
                let leak = db(level(&sound.left, rate, f) / voice);
                assert!(leak < -60.0, "{mode:?} at {f} Hz: {leak:.1} dB");
            }
        }
    }

    /// **The noise between words stays where the noise belongs**: with the
    /// channel's noise known, a sideband of noise alone sounds at -26 dBFS
    /// however long the pause, where the peak-following gain alone brought
    /// it up to some -15 dBFS; and the noise reduction takes it to -38.
    #[test]
    fn the_noise_between_words_is_held_at_its_level() {
        let rate = 12_000.0;
        let mode = ListenMode::Usb;
        let power = 1e-6;
        let iq = monas_dsp::testkit::Rng::new(5).noise((4.0 * rate) as usize, power);
        // The noise in the passband: its share of the channel's width.
        let in_passband = power * 2_700.0 / rate;
        let rms = |held: bool, denoised: bool| {
            let mut demod = Demodulator::new(mode, rate, 2_700.0, Deemphasis::Us50).unwrap();
            demod.set_denoise(denoised);
            if held {
                demod.set_noise_power(Some(in_passband));
            }
            let mut sound = Sound::default();
            demod.process(&iq, &mut sound);
            let tail = &sound.left[sound.left.len() / 2..];
            (tail
                .iter()
                .map(|&v| f64::from(v) * f64::from(v))
                .sum::<f64>()
                / tail.len() as f64)
                .sqrt()
        };
        let held = db(rms(true, false) / SSB_NOISE_RMS);
        assert!(held.abs() < 1.5, "held at {held:.1} dB from its level");
        assert!(db(rms(false, false) / SSB_NOISE_RMS) > 6.0);
        // The noise reduction takes it a further 12 dB down.
        let reduced = db(rms(true, true) / SSB_NOISE_RMS);
        assert!((reduced + 12.0).abs() < 1.5, "reduced to {reduced:.1} dB");
    }

    /// **A weak voice stands out of its noise**: a sideband's voice 10 dB
    /// over the noise in its passband, heard through the whole
    /// demodulator, AGC and all, comes out with its syllables standing at
    /// least 8 dB further over its pauses with the noise reduction on.
    #[test]
    fn a_weak_voice_stands_further_out_of_its_noise() {
        let rate = 12_000.0;
        let secs = 8.0;
        let middle = ListenMode::Usb.passband_centre_hz(2_700.0);
        let voice: Vec<Complex<f32>> = (0..(secs * rate) as usize)
            .map(|n| {
                let t = n as f64 / rate;
                if t % 0.6 >= 0.35 {
                    return Complex::new(0.0, 0.0);
                }
                let pitch = 140.0 + 15.0 * (TAU * 1.3 * t).sin();
                let z: Complex<f64> = (2..=18)
                    .map(|h| {
                        let p = TAU * (pitch * h as f64 - middle) * t;
                        Complex::from_polar(0.01 / h as f64, p)
                    })
                    .sum();
                Complex::new(z.re as f32, z.im as f32)
            })
            .collect();
        let on: f64 = voice.iter().map(|z| f64::from(z.norm_sqr())).sum::<f64>()
            / (voice.iter().filter(|z| z.norm() > 0.0).count() as f64);
        let hiss = monas_dsp::testkit::Rng::new(8).noise(voice.len(), on / 10.0 * rate / 2_700.0);
        let iq: Vec<Complex<f32>> = voice.iter().zip(&hiss).map(|(v, h)| v + h).collect();
        let contrast = |denoised: bool| {
            let mut demod =
                Demodulator::new(ListenMode::Usb, rate, 2_700.0, Deemphasis::Us50).unwrap();
            demod.set_denoise(denoised);
            demod.set_notch(false);
            demod.set_noise_power(Some(on / 10.0));
            let mut sound = Sound::default();
            demod.process(&iq, &mut sound);
            let (mut loud, mut quiet) = ((0.0, 0usize), (0.0, 0usize));
            for (n, &v) in sound.left.iter().enumerate().skip((4.0 * rate) as usize) {
                // Judged well inside each syllable and pause, whatever the
                // chain's delay.
                let t = n as f64 / rate % 0.6;
                let p = f64::from(v) * f64::from(v);
                if (0.12..0.30).contains(&t) {
                    loud = (loud.0 + p, loud.1 + 1);
                } else if (0.45..0.55).contains(&t) {
                    quiet = (quiet.0 + p, quiet.1 + 1);
                }
            }
            10.0 * ((loud.0 / loud.1 as f64) / (quiet.0 / quiet.1 as f64)).log10()
        };
        let (plain, reduced) = (contrast(false), contrast(true));
        assert!(reduced - plain > 8.0, "{plain:.1} dB, then {reduced:.1} dB");
    }

    /// **A word after silence starts at its level**: the gain the silence
    /// left would have brought its first milliseconds up 60 dB; heard
    /// 5 ms ahead, it never goes past the AGC's peak by much.
    #[test]
    fn a_word_after_silence_does_not_burst_in() {
        let rate = 12_000.0;
        let mode = ListenMode::Usb;
        let iq = sideband(mode, rate, 1.0, |t| if t < 0.5 { 0.0 } else { 0.1 });
        let sound = sound_of(mode, rate, 2_700.0, &iq);
        let loudest = sound.left.iter().fold(0f32, |a, &v| a.max(v.abs()));
        assert!(f64::from(loudest) < 1.2 * SSB_PEAK, "{loudest}");
    }

    /// The notch says which carrier it takes out, in Hz of the sound.
    #[test]
    fn a_sideband_names_the_carrier_it_notches() {
        let rate = 12_000.0;
        for mode in [ListenMode::Usb, ListenMode::Lsb] {
            let middle = mode.passband_centre_hz(2_700.0);
            let side = if mode == ListenMode::Usb { 1.0 } else { -1.0 };
            let iq: Vec<Complex<f32>> = (0..(3.0 * rate) as usize)
                .map(|n| {
                    let p = TAU * (side * 1_537.3 - middle) * n as f64 / rate;
                    Complex::new((0.01 * p.cos()) as f32, (0.01 * p.sin()) as f32)
                })
                .collect();
            let sound = sound_of(mode, rate, 2_700.0, &iq);
            let at = &sound.notched_hz;
            assert!(
                at.len() == 1 && (at[0] - 1_537.3).abs() < 1.0,
                "{mode:?}: {at:?}"
            );
        }
    }

    /// After a loud word the gain is held through the pause, so a weak
    /// signal in the gap stays as quiet as it is; once the hang is over the
    /// gain comes back up.
    #[test]
    fn the_agc_holds_through_a_pause_then_lets_go() {
        let rate = 12_000.0;
        let mode = ListenMode::Usb;
        let iq = sideband(mode, rate, 4.0, |t| if t < 0.5 { 0.1 } else { 0.001 });
        let mut demod = Demodulator::new(mode, rate, 2_700.0, Deemphasis::Us50).unwrap();
        // The test's voice is a steady tone, which the notch would take
        // for a carrier.
        demod.set_notch(false);
        let mut sound = Sound::default();
        let mut gains = Vec::new();
        for block in iq.chunks(1_200) {
            demod.process(block, &mut sound);
            gains.push(sound.gain_db.unwrap());
        }
        // 0.1 s blocks: during the loud word, in the hang, and well after.
        let loud = db(SSB_PEAK / 0.1) as f32;
        assert!((gains[4] - loud).abs() < 0.5, "{gains:?}");
        assert!((gains[12] - loud).abs() < 0.5, "held at {}", gains[12]);
        assert!(
            (gains[39] - loud - 40.0).abs() < 0.5,
            "back up to {}",
            gains[39]
        );
    }

    /// A Morse carrier keyed on and off is heard as a tone at the pitch,
    /// keyed the same way, and brought up to the AGC's level.
    #[test]
    fn morse_is_heard_as_its_pitch_keyed_as_sent() {
        let rate = 6_000.0;
        // A dot every 0.2 s: on for 0.1 s, off for 0.1 s, the carrier 40 dB down.
        let iq: Vec<Complex<f32>> = (0..(2.0 * rate) as usize)
            .map(|n| {
                let on = ((n as f64 / rate * 10.0) as usize).is_multiple_of(2);
                Complex::new(if on { 0.01 } else { 0.0 }, 0.0)
            })
            .collect();
        let sound = sound_of(ListenMode::Cw, rate, 500.0, &iq);
        let heard = level(&sound.left, rate, CW_PITCH_HZ);
        // Keyed half the time: the tone's level is half of the peak's.
        assert!(db(heard / (SSB_PEAK / 2.0)).abs() < 1.0, "{heard}");
        // In a gap, silence: the keying is kept, not smeared.
        let gap = &sound.left[(1.15 * rate) as usize..(1.2 * rate) as usize];
        let loudest = gap.iter().fold(0f32, |a, &v| a.max(v.abs()));
        assert!(loudest < 0.01, "{loudest} in a gap");
        assert!((sound.gain_db.unwrap() - db(SSB_PEAK / 0.01) as f32).abs() < 0.5);
    }

    #[test]
    fn a_channel_too_slow_for_its_mode_is_refused() {
        assert!(Demodulator::new(ListenMode::Wfm, 100_000.0, 200_000.0, Deemphasis::Us50).is_err());
        assert!(Demodulator::new(ListenMode::Nfm, 8_000.0, 12_500.0, Deemphasis::Us50).is_err());
    }

    /// An AM signal at 24 kS/s: a carrier `offset_hz` off the channel's
    /// centre at `carrier(t)` times full level, and a 1 kHz tone on both
    /// sidebands at `depth` of the full carrier.
    fn am_signal(
        seconds: f64,
        offset_hz: f64,
        depth: f64,
        carrier: impl Fn(f64) -> f64,
    ) -> Vec<Complex<f32>> {
        let rate = 24_000.0;
        (0..(rate * seconds) as usize)
            .map(|n| {
                let t = n as f64 / rate;
                let a = 0.3 * (carrier(t) + depth * (TAU * 1_000.0 * t).cos());
                let p = TAU * offset_hz * t + 0.7;
                Complex::new((a * p.cos()) as f32, (a * p.sin()) as f32)
            })
            .collect()
    }

    /// The second and third harmonics of the 1 kHz tone against it.
    fn distortion(x: &[f32], rate: f64) -> f64 {
        let h = |k: f64| level(x, rate, 1_000.0 * k);
        (h(2.0).powi(2) + h(3.0).powi(2)).sqrt() / h(1.0)
    }

    #[test]
    fn sam_gives_back_its_tone() {
        let iq = am_signal(1.0, 0.0, 0.3, |_| 1.0);
        let am = sound_of(ListenMode::Am, 24_000.0, 9_000.0, &iq);
        let sam = sound_of(ListenMode::Sam, 24_000.0, 9_000.0, &iq);
        let (a, s) = (
            level(&am.left, am.rate_hz, 1_000.0),
            level(&sam.left, sam.rate_hz, 1_000.0),
        );
        assert!(db(s / a).abs() < 1.0, "AM {a}, SAM {s}");
        assert_eq!(am.sync, None, "only sync AM reports a lock");
    }

    #[test]
    fn sam_locks_to_an_offset_carrier_and_says_how_far() {
        let iq = am_signal(1.0, 40.0, 0.3, |_| 1.0);
        let mut demod =
            Demodulator::new(ListenMode::Sam, 24_000.0, 9_000.0, Deemphasis::Us50).unwrap();
        let mut sound = Sound::default();
        let half = iq.len() / 2;
        demod.process(&iq[..half], &mut sound);
        let lock = sound.sync.expect("sync AM reports its lock");
        assert!(lock.locked, "not locked within half a second");
        demod.process(&iq[half..], &mut sound);
        let lock = sound.sync.unwrap();
        assert!(lock.locked);
        assert!((lock.offset_hz - 40.0).abs() < 2.0, "{}", lock.offset_hz);
    }

    #[test]
    fn sam_holds_through_selective_fading() {
        // The carrier fades 20 dB for 300 ms of every second while the
        // sidebands stay: an envelope detector overmodulates and distorts,
        // a detector locked to the carrier does not.
        let iq = am_signal(4.0, 15.0, 0.3, |t| if t.fract() < 0.3 { 0.1 } else { 1.0 });
        let am = sound_of(ListenMode::Am, 24_000.0, 9_000.0, &iq);
        let sam = sound_of(ListenMode::Sam, 24_000.0, 9_000.0, &iq);
        let (a, s) = (
            distortion(&am.left, am.rate_hz),
            distortion(&sam.left, sam.rate_hz),
        );
        assert!(
            db(a / s) >= 10.0,
            "envelope {:.1} dB, sync {:.1} dB",
            db(a),
            db(s)
        );
        assert!(sam.sync.unwrap().locked, "the lock held through the fades");
    }

    #[test]
    fn sam_unlocked_falls_back_to_the_envelope() {
        // No carrier: noise only.
        let mut seed = 12_345u64;
        let mut noise = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5) as f32 * 0.01
        };
        let iq: Vec<Complex<f32>> = (0..24_000)
            .map(|_| Complex::new(noise(), noise()))
            .collect();
        let am = sound_of(ListenMode::Am, 24_000.0, 9_000.0, &iq);
        let sam = sound_of(ListenMode::Sam, 24_000.0, 9_000.0, &iq);
        assert!(!sam.sync.unwrap().locked);
        // As late as the sidebands' weighing, so the two sounds a switch
        // goes between are in step.
        let late = Sides::new(24_000.0).latency();
        let half = am.left.len() / 2;
        assert_eq!(
            sam.left[half..],
            am.left[half - late..am.left.len() - late],
            "unlocked, the sound is the envelope's"
        );
    }

    #[test]
    fn sam_resets_on_a_new_channel() {
        let mut demod =
            Demodulator::new(ListenMode::Sam, 24_000.0, 9_000.0, Deemphasis::Us50).unwrap();
        let mut sound = Sound::default();
        demod.process(&am_signal(1.0, 40.0, 0.3, |_| 1.0), &mut sound);
        assert!(sound.sync.unwrap().locked);
        demod.reset();
        demod.process(&am_signal(0.01, -300.0, 0.3, |_| 1.0), &mut sound);
        let lock = sound.sync.unwrap();
        assert!(!lock.locked && lock.offset_hz.abs() < 50.0, "{lock:?}");
    }

    /// **A selective fade does not blow the programme up**: the carrier
    /// fading 30 dB under steady sidebands, sync AM's sound peaks under 2
    /// (1.5 measured) where a programme of 0.5 normally does, and still
    /// with at least 5 dB less distortion than the envelope's (6.7
    /// measured). Set from the carrier alone, its gain followed the fade
    /// and the sound peaked at 5.4, clipped hard.
    #[test]
    fn a_selective_fade_does_not_blow_the_programme_up() {
        let rate = 24_000.0;
        let n = (20.0 * rate) as usize;
        let hiss = monas_dsp::testkit::Rng::new(3).noise(n, 1e-9);
        let floor = 10f64.powf(-30.0 / 20.0);
        let mut sam = Sam::new(rate);
        let mut am = Am::envelope(rate);
        // Sync AM's sound comes out as late as its sidebands are weighed.
        let late = sam.sides.latency();
        let (mut heard, mut envelope, mut sent) = (Vec::new(), Vec::new(), Vec::new());
        let mut programme = Vec::new();
        for (k, h) in hiss.iter().enumerate() {
            let t = k as f64 / rate;
            let fade = floor + (1.0 - floor) * (std::f64::consts::PI * 0.4 * t).sin().abs();
            let m = 0.5 * (TAU * 1_000.0 * t).sin();
            programme.push(m);
            let a = 0.01 * (fade + m);
            let phase = TAU * 13.0 * t;
            let z = Complex::new((a * phase.cos()) as f32, (a * phase.sin()) as f32) + h;
            let (s, e) = (sam.sample(z), am.sample(z));
            if k > n / 4 {
                heard.push(s);
                envelope.push(e);
                sent.push(m);
            }
        }
        let sent_late: Vec<f64> = (n / 4 + 1..n).map(|k| programme[k - late]).collect();
        let peak = heard.iter().fold(0f64, |a, v| a.max(v.abs()));
        assert!(peak < 2.0, "peaked at {peak:.2}");
        // Distortion: in each 20 ms, what is not the programme at that
        // moment's gain.
        let distortion = |y: &[f64], sent: &[f64]| {
            let (mut programme, mut rest) = (0.0, 0.0);
            for (y, m) in y.chunks(480).zip(sent.chunks(480)) {
                let along: f64 = y.iter().zip(m).map(|(a, b)| a * b).sum();
                let along = along * along / m.iter().map(|b| b * b).sum::<f64>();
                programme += along;
                rest += y.iter().map(|a| a * a).sum::<f64>() - along;
            }
            10.0 * (rest / programme).log10()
        };
        let (sync, plain) = (distortion(&heard, &sent_late), distortion(&envelope, &sent));
        assert!(sync < plain - 5.0, "{sync:.1} dB against {plain:.1} dB");
    }

    /// **A short dip of the carrier leaves the programme at its level**:
    /// the carrier 30 dB down for 0.3 s of every second, its edges 50 ms
    /// long, the sidebands steady. AM and sync AM hold their gain through
    /// it, and the programme stays within 1 dB of its level (0.1 measured);
    /// their gain following the carrier, it came up 6.4 dB in every dip.
    #[test]
    fn a_short_dip_of_the_carrier_leaves_the_programme_at_its_level() {
        let rate = 24_000.0;
        let floor = 10f64.powf(-30.0 / 20.0);
        let (mut sam, mut am) = (Sam::new(rate), Am::held(rate));
        let (mut heard, mut envelope) = (Vec::new(), Vec::new());
        for k in 0..(8.0 * rate) as usize {
            let t = k as f64 / rate;
            let (u, edge, dip) = (t.fract(), 0.05, 0.3);
            let down = if u < edge {
                0.5 - 0.5 * (PI * u / edge).cos()
            } else if u < edge + dip {
                1.0
            } else if u < 2.0 * edge + dip {
                0.5 + 0.5 * (PI * (u - edge - dip) / edge).cos()
            } else {
                0.0
            };
            let a = 0.01 * (1.0 - (1.0 - floor) * down + 0.5 * (TAU * 1_000.0 * t).sin());
            let phase = TAU * 13.0 * t;
            let z = Complex::new((a * phase.cos()) as f32, (a * phase.sin()) as f32);
            let (s, e) = (sam.sample(z), am.sample(z));
            if t > 3.0 {
                heard.push((t, s));
                envelope.push((t, e));
            }
        }
        // The tone's amplitude in each 20 ms, at its loudest.
        let loudest = |x: &[(f64, f64)]| {
            x.chunks(480)
                .map(|w| {
                    let z: Complex<f64> = w
                        .iter()
                        .map(|&(t, v)| Complex::from_polar(v, -TAU * 1_000.0 * t))
                        .sum();
                    2.0 * z.norm() / w.len() as f64
                })
                .fold(0f64, f64::max)
        };
        for (name, x) in [("sync AM", &heard), ("AM", &envelope)] {
            let over = db(loudest(x) / 0.5);
            assert!(over < 1.0, "{name}: the programme {over:.1} dB up");
        }
    }

    /// **The next over is heard at its level from its first word**: a
    /// strong station's over ends, and after 0.3 s of noise one 30 dB
    /// weaker answers; within 0.1 s of its carrier its tone is within 1 dB
    /// of where it belongs. The gain held through a fade is let go of as
    /// the first over ends.
    #[test]
    fn the_next_over_is_heard_at_its_level_from_its_first_word() {
        let rate = 24_000.0;
        let hiss = monas_dsp::testkit::Rng::new(4).noise((3.0 * rate) as usize, 1e-11);
        let mut am = Am::held(rate);
        let mut heard = Vec::new();
        for (k, h) in hiss.iter().enumerate() {
            let t = k as f64 / rate;
            let carrier = if t < 1.0 {
                0.3
            } else if t < 1.3 {
                0.0
            } else {
                0.3 * 10f64.powf(-30.0 / 20.0)
            };
            let a = carrier * (1.0 + 0.5 * (TAU * 1_000.0 * t).sin());
            let z = Complex::new(a as f32, 0.0) + h;
            let v = am.sample(z);
            if (1.4..1.6).contains(&t) {
                heard.push(Complex::from_polar(v, -TAU * 1_000.0 * t));
            }
        }
        let tone = 2.0 * heard.iter().sum::<Complex<f64>>().norm() / heard.len() as f64;
        let off = db(tone / 0.5);
        assert!(off.abs() < 1.0, "{off:.1} dB off its level");
    }

    /// **A neighbour 5 kHz up is left out**: as strong as the station
    /// listened to, its carrier whistling at 5 kHz and its own 1.7 kHz
    /// programme falling at 3.3 kHz on our upper side, sync AM hears the
    /// lower side alone there: both come out at least 25 dB under our 1 kHz
    /// programme (47 and 33 dB measured), where the plain sync AM sound
    /// had the programme 6 dB under, and it says it hears the lower side.
    #[test]
    fn a_neighbour_five_kilohertz_up_is_left_out() {
        let rate = 24_000.0;
        let ours = am_signal(4.0, 0.0, 0.3, |_| 1.0);
        let iq: Vec<Complex<f32>> = ours
            .iter()
            .enumerate()
            .map(|(n, z)| {
                let t = n as f64 / rate;
                let a = 0.3 * (1.0 + 0.3 * (TAU * 1_700.0 * t).cos());
                z + Complex::from_polar(a as f32, (TAU * 5_000.0 * t) as f32)
            })
            .collect();
        let mut demod = Demodulator::new(ListenMode::Sam, rate, 9_000.0, Deemphasis::Us50).unwrap();
        let mut sound = Sound::default();
        demod.process(&iq[..iq.len() / 2], &mut sound);
        demod.process(&iq[iq.len() / 2..], &mut sound);
        let ours = level(&sound.left, rate, 1_000.0);
        for hz in [3_300.0, 5_000.0] {
            let theirs = db(level(&sound.left, rate, hz) / ours);
            assert!(theirs < -25.0, "{hz} Hz at {theirs:.1} dB");
        }
        let lock = sound.sync.unwrap();
        assert!(lock.locked);
        assert!(lock.upper_share.is_some_and(|s| s < 1.0 / 3.0), "{lock:?}");
    }

    /// **A dip of the carrier is not heard as a thump**: the carrier 30 dB
    /// down for 0.3 s of every second, its edges 50 ms long, the
    /// sidebands steady. The carrier taken off at its slow pace left each
    /// edge in the sound as a push of a few hertz, AM's sound peaking at
    /// 1.07 and sync AM's at 1.27 around a programme of 0.5; cut under
    /// 30 Hz, both peak under 0.7 (0.64 and 0.63 measured, what is left
    /// being the edges' own few tens of hertz).
    #[test]
    fn a_dip_of_the_carrier_is_not_heard_as_a_thump() {
        let rate = 24_000.0;
        let floor = 10f64.powf(-30.0 / 20.0);
        let iq: Vec<Complex<f32>> = (0..(8.0 * rate) as usize)
            .map(|k| {
                let t = k as f64 / rate;
                let (u, edge, dip) = (t.fract(), 0.05, 0.3);
                let down = if u < edge {
                    0.5 - 0.5 * (PI * u / edge).cos()
                } else if u < edge + dip {
                    1.0
                } else if u < 2.0 * edge + dip {
                    0.5 + 0.5 * (PI * (u - edge - dip) / edge).cos()
                } else {
                    0.0
                };
                let a = 0.01 * (1.0 - (1.0 - floor) * down + 0.5 * (TAU * 1_000.0 * t).sin());
                let phase = TAU * 13.0 * t;
                Complex::new((a * phase.cos()) as f32, (a * phase.sin()) as f32)
            })
            .collect();
        for mode in [ListenMode::Am, ListenMode::Sam] {
            let sound = sound_of(mode, rate, 9_000.0, &iq);
            let peak = sound.left[(3.0 * rate) as usize..]
                .iter()
                .fold(0f32, |a, v| a.max(v.abs()));
            assert!(peak < 0.7, "{mode:?} peaked at {peak:.2}");
        }
    }

    /// **The bass is left alone**: with AM's cut under 30 Hz a 50 Hz tone
    /// comes out within 0.5 dB of its level (0.38 dB down measured, 0.30
    /// of it the carrier's own following, there before the cut), and a
    /// 10 Hz push over 30 dB down (40 measured).
    #[test]
    fn am_cuts_under_the_bass_and_not_into_it() {
        let rate = 24_000.0;
        for (hz, lo, hi) in [(50.0, -0.5, 0.5), (10.0, -100.0, -30.0)] {
            let iq = (0..(4.0 * rate) as usize)
                .map(|n| {
                    let t = n as f64 / rate;
                    Complex::new((0.3 * (1.0 + 0.3 * (TAU * hz * t).cos())) as f32, 0.0)
                })
                .collect::<Vec<_>>();
            let mut demod =
                Demodulator::new(ListenMode::Am, rate, 9_000.0, Deemphasis::Us50).unwrap();
            demod.set_denoise(false);
            let mut sound = Sound::default();
            demod.process(&iq, &mut sound);
            let heard = db(level(&sound.left, rate, hz) / 0.3);
            assert!((lo..hi).contains(&heard), "{hz} Hz at {heard:.2} dB");
        }
    }
    /// A station coming up out of the noise, as it does when it is tuned
    /// in or starts to send: its first moments are no louder than the
    /// programme that follows. The gain had been set by the noise, and the
    /// carrier it is set from follows at a few hertz, so the station's
    /// first tenth of a second came out at up to 853 times full scale
    /// through the worker, 494 here; caught, the programme is at its level
    /// (0.30) from its first millisecond.
    #[test]
    fn a_station_coming_up_out_of_the_noise_does_not_crack() {
        let rate = 24_000.0;
        let mut rng = monas_dsp::testkit::Rng::new(5);
        let noise = rng.noise((3.0 * rate) as usize, 1e-7);
        let iq: Vec<Complex<f32>> = noise
            .iter()
            .enumerate()
            .map(|(n, z)| {
                let t = n as f64 / rate;
                let on = if t < 1.0 {
                    0.0
                } else {
                    0.5 * (1.0 + 0.3 * (TAU * 1_000.0 * t).sin())
                };
                z + Complex::from_polar(on as f32, (TAU * 900.0 * t) as f32)
            })
            .collect();
        for (mode, denoise) in [ListenMode::Am, ListenMode::Sam]
            .into_iter()
            .flat_map(|m| [(m, false), (m, true)])
        {
            let mut demod = Demodulator::new(mode, rate, 9_000.0, Deemphasis::Us50).unwrap();
            demod.set_denoise(denoise);
            demod.set_noise_power(Some(1e-7));
            let mut sound = Sound::default();
            demod.process(&iq, &mut sound);
            let peak = sound.left.iter().fold(0f32, |p, v| p.max(v.abs()));
            let settled = sound.left[(2.5 * rate) as usize..]
                .iter()
                .fold(0f32, |p, v| p.max(v.abs()));
            assert!(
                peak < 1.02,
                "{mode:?}, noise reduction {denoise}: {peak:.1} at the start, {settled:.2} settled"
            );
        }
    }
    /// A carrier with nothing on it is silence in sync AM, through the
    /// moment the loop takes hold of it as much as before and after: 0.008
    /// of full scale. The loop's sound used to start from a carrier it had
    /// not been following, and with what the sidebands' weighing had held
    /// back from before it held: a thump at 0.45 of full scale, every time
    /// a station was tuned.
    #[test]
    fn sync_am_takes_hold_without_a_thump() {
        let rate = 24_000.0;
        let noise = monas_dsp::testkit::Rng::new(6).noise((4.0 * rate) as usize, 1e-7);
        let iq: Vec<Complex<f32>> = noise
            .iter()
            .enumerate()
            .map(|(n, z)| z + Complex::from_polar(0.5, (TAU * 700.0 * n as f64 / rate) as f32))
            .collect();
        let mut demod = Demodulator::new(ListenMode::Sam, rate, 9_000.0, Deemphasis::Us50).unwrap();
        demod.set_denoise(false);
        let mut sound = Sound::default();
        let mut locked_at = None;
        let mut heard = Vec::new();
        for (k, block) in iq.chunks(240).enumerate() {
            demod.process(block, &mut sound);
            if locked_at.is_none() && sound.sync.is_some_and(|s| s.locked) {
                locked_at = Some(k as f64 * 0.01);
            }
            heard.extend_from_slice(&sound.left);
        }
        let locked_at = locked_at.expect("the loop never took hold");
        let peak = heard[(0.1 * rate) as usize..]
            .iter()
            .fold(0f32, |p, v| p.max(v.abs()));
        assert!(
            peak < 0.05,
            "{peak:.2} of full scale, locked at {locked_at:.2} s"
        );
    }

    /// A 240 kS/s stream with an NFM station 20 kHz up, deviating `dev(t)`,
    /// and noise putting it `cnr_db` over the noise in 12.5 kHz; through the
    /// channel and the demodulator.
    fn nfm_heard(
        seconds: f64,
        cnr_db: Option<f64>,
        dev: impl Fn(f64) -> f64,
        carrier: bool,
        blocks: Option<u64>,
    ) -> Sound {
        use super::super::Channel;
        let rate = 240_000.0;
        let n = (rate * seconds) as usize;
        let noise_power = cnr_db.map_or(0.0, |c| 10f64.powf(-c / 10.0) * rate / 12_500.0);
        let noise = monas_dsp::testkit::Rng::new(11).noise(n, noise_power.max(1e-30));
        let mut phase = 0.0f64;
        let iq: Vec<Complex<f32>> = noise
            .iter()
            .enumerate()
            .map(|(k, z)| {
                let t = k as f64 / rate;
                phase += TAU * (20_000.0 + dev(t)) / rate;
                let a = if carrier { 1.0 } else { 0.0 };
                z + Complex::from_polar(a, phase as f32)
            })
            .collect();
        let mut channel = Channel::new(rate, 20_000.0, ListenMode::Nfm, 12_500.0).unwrap();
        let mut demod = Demodulator::new(
            ListenMode::Nfm,
            channel.rate_hz(),
            12_500.0,
            Deemphasis::Us50,
        )
        .unwrap();
        let (mut narrow, mut out, mut all) = (Vec::new(), Sound::default(), Sound::default());
        let sizes = match blocks {
            Some(seed) => monas_dsp::testkit::ragged(n, seed),
            None => vec![4_800; n / 4_800],
        };
        let mut at = 0;
        for size in sizes {
            channel.process(&iq[at..at + size], &mut narrow);
            demod.process(&narrow, &mut out);
            all.left.extend_from_slice(&out.left);
            all.rate_hz = out.rate_hz;
            all.tone_hz = out.tone_hz;
            at += size;
        }
        all
    }

    /// Fed in blocks of any size, through the channel and all, NFM gives
    /// the very sound it gives fed in even ones.
    #[test]
    fn nfm_is_the_same_in_any_blocks() {
        let tone = |t: f64| 1_500.0 * (TAU * 1_000.0 * t).sin();
        let even = nfm_heard(1.0, Some(20.0), tone, true, None);
        let ragged = nfm_heard(1.0, Some(20.0), tone, true, Some(3));
        assert_eq!(even.left, ragged.left);
    }

    /// A land-mobile or amateur FM transmitter lifts its voice 6 dB an
    /// octave from 300 Hz to 3 kHz (TIA-603, ETSI EN 300 086) and the
    /// receiver lowers it again: a voice so sent is heard flat (-0.5 dB at
    /// 500 Hz and 2 kHz, -3 at 3 kHz, -4.5 at 300 Hz, three of them the
    /// tone squelch's high-pass) and 1 kHz at the level it had. FM's hiss
    /// rises with pitch and goes down with it: 7 to 8 dB more SINAD from 9
    /// dB over the noise up (18.7 dB at 12, was 10.8). Heard without, 300
    /// Hz came out 13.4 dB under 1 kHz and 3 kHz 6.4 over. The tone
    /// squelch's tone, lifted with the lows, is 64 dB under the voice (was
    /// 55), its high-pass now of the sixth order.
    #[test]
    fn nfm_undoes_the_transmitters_pre_emphasis() {
        let at_1k = |s: &Sound| level(&s.left, s.rate_hz, 1_000.0);
        let one = nfm_heard(
            1.0,
            None,
            |t| 1_500.0 * (TAU * 1_000.0 * t).sin(),
            true,
            None,
        );
        assert!(
            (db(at_1k(&one) / 0.6)).abs() < 0.2,
            "1 kHz at {:.2} dB",
            db(at_1k(&one) / 0.6)
        );
        for (f, lo, hi) in [
            (300.0, -5.0, 2.0),
            (500.0, -2.0, 2.0),
            (2_000.0, -2.0, 2.0),
            (3_000.0, -5.0, 2.0),
        ] {
            let s = nfm_heard(
                1.0,
                None,
                |t| 1_500.0 * f / 1_000.0 * (TAU * f * t).sin(),
                true,
                None,
            );
            let heard = db(level(&s.left, s.rate_hz, f) / at_1k(&one));
            assert!((lo..hi).contains(&heard), "{f} Hz at {heard:+.1} dB");
        }
        // The tone squelch's tone, under the voice it rides with, is lifted
        // by the lowering as much as the voice's lows are, and stays out.
        let both = nfm_heard(
            2.0,
            None,
            |t| 1_500.0 * (TAU * 1_000.0 * t).sin() + 375.0 * (TAU * 88.5 * t).sin(),
            true,
            None,
        );
        let hum =
            db(level(&both.left, both.rate_hz, 88.5) / level(&both.left, both.rate_hz, 1_000.0));
        assert!(hum < -50.0, "the 88.5 Hz tone {hum:.1} dB under the voice");
        for cnr in [9.0, 12.0, 15.0, 20.0] {
            let s = nfm_heard(
                2.0,
                Some(cnr),
                |t| 1_500.0 * (TAU * 1_000.0 * t).sin(),
                true,
                None,
            );
            let h = &s.left[s.left.len() / 2..];
            let sinad = monas_dsp::testkit::sinad_db(h, s.rate_hz, 1_000.0);
            assert!(
                sinad > cnr + 5.0,
                "{sinad:.1} dB SINAD at {cnr} dB over the noise"
            );
        }
    }

    /// A broadcast through the channel and the demodulator: `mpx(t)` is its
    /// baseband in Hz of deviation, `cnr_db` its carrier over the noise in
    /// 200 kHz.
    fn wfm_heard(
        rate: f64,
        seconds: f64,
        cnr_db: Option<f64>,
        de: Deemphasis,
        blocks: Option<u64>,
        mpx: impl Fn(f64) -> f64,
    ) -> (Sound, Vec<bool>) {
        use super::super::Channel;
        let mut iq = fm(rate, seconds, |t| 200_000.0 + mpx(t));
        if let Some(c) = cnr_db {
            let p = 10f64.powf(-c / 10.0) * rate / 200_000.0;
            for (z, n) in iq
                .iter_mut()
                .zip(monas_dsp::testkit::Rng::new(11).noise((rate * seconds) as usize, p))
            {
                *z += n;
            }
        }
        let mut channel = Channel::new(rate, 200_000.0, ListenMode::Wfm, 200_000.0).unwrap();
        let mut demod =
            Demodulator::new(ListenMode::Wfm, channel.rate_hz(), 200_000.0, de).unwrap();
        let (mut narrow, mut out, mut all, mut st) =
            (Vec::new(), Sound::default(), Sound::default(), Vec::new());
        let sizes = blocks.map_or_else(
            || vec![24_000; iq.len() / 24_000],
            |s| monas_dsp::testkit::ragged(iq.len(), s),
        );
        let mut at = 0;
        for n in sizes {
            channel.process(&iq[at..at + n], &mut narrow);
            demod.process(&narrow, &mut out);
            all.left.extend_from_slice(&out.left);
            all.right.extend_from_slice(&out.right);
            all.mpx.extend_from_slice(&out.mpx);
            (all.rate_hz, all.mpx_rate_hz, all.stereo, all.pilot_hz) =
                (out.rate_hz, out.mpx_rate_hz, out.stereo, out.pilot_hz);
            st.push(out.stereo);
            at += n;
        }
        (all, st)
    }
    fn mpx_of(t: f64, l: f64, r: f64, pilot: f64) -> f64 {
        let w = TAU * 19_000.0 * t;
        (l + r) / 2.0 + pilot * w.sin() + (l - r) / 2.0 * (2.0 * w).sin()
    }

    /// The pilot and its subcarrier stay out of the sound: -115 dBFS.
    #[test]
    fn the_pilot_is_not_heard() {
        let (s, _) = wfm_heard(2_400_000.0, 0.5, None, Deemphasis::Us50, None, |t| {
            mpx_of(t, 0.0, 0.0, 6_750.0)
        });
        assert!(s.stereo);
        let peak = s.left[s.left.len() / 2..]
            .iter()
            .fold(0f32, |m, v| m.max(v.abs()));
        assert!(
            db(f64::from(peak)) < -80.0,
            "{:.1} dBFS",
            db(f64::from(peak))
        );
    }

    /// Stereo brings the hiss around its subcarrier into the sound, and a
    /// weak station's is turned down to where the hiss is a 30 dB one's:
    /// 36.8 dB SINAD at 10 dB over the noise and 39.6 at 20, where it was
    /// 20 and 30. A strong station stays 41 dB apart, its pilot sent three
    /// degrees off or not.
    #[test]
    fn a_weak_stereo_station_is_blended_toward_mono() {
        use monas_dsp::testkit::{sinad_db, tone_level};
        let half = |x: &[f32]| x[x.len() / 2..].to_vec();
        let heard = |cnr, both: bool| {
            wfm_heard(2_400_000.0, 2.0, cnr, Deemphasis::Us50, None, |t| {
                let a = 40_000.0 * (TAU * 1_000.0 * t).sin();
                mpx_of(t, a, if both { a } else { 0.0 }, 6_750.0)
            })
            .0
        };
        for (cnr, bar) in [(10.0, 35.0), (20.0, 38.0), (30.0, 38.0)] {
            let s = heard(Some(cnr), true);
            let sinad = sinad_db(&half(&s.left), s.rate_hz, 1_000.0);
            assert!(
                sinad > bar,
                "{sinad:.1} dB SINAD at {cnr} dB over the noise"
            );
        }
        for (cnr, bar) in [(None, 35.0), (Some(40.0), 35.0)] {
            let s = heard(cnr, false);
            let of = |x: &[f32]| tone_level(&half(x), s.rate_hz, 1_000.0);
            let apart = db(of(&s.left) / of(&s.right));
            assert!(apart > bar, "{apart:.1} dB apart at {cnr:?}");
        }
        let (s, _) = wfm_heard(2_400_000.0, 2.0, None, Deemphasis::Us50, None, |t| {
            let side = |hz: f64| 12_000.0 * (TAU * hz * t).sin();
            let w = TAU * 19_000.0 * t;
            let left = side(400.0) + side(1_000.0) + side(7_300.0);
            left / 2.0 + 6_750.0 * (w + 3f64.to_radians()).sin() + left / 2.0 * (2.0 * w).sin()
        });
        let of = |x: &[f32]| tone_level(&half(x), s.rate_hz, 1_000.0);
        let apart = db(of(&s.left) / of(&s.right));
        assert!(apart > 35.0, "{apart:.1} dB apart with the pilot leaning");
    }

    /// A broadcast lifted by either standard's time constant is heard flat
    /// to the top of its 15 kHz: within 0.13 dB, where it was 0.6 dB bright
    /// at 10 kHz and 1.3 at 15.
    #[test]
    fn wfm_de_emphasis_is_flat_to_15_khz() {
        for (de, tau) in [(Deemphasis::Us50, 50e-6), (Deemphasis::Us75, 75e-6)] {
            for rate in [768_000.0, 2_400_000.0, 2_500_000.0] {
                for hz in [100.0, 1_000.0, 5_000.0, 10_000.0, 12_000.0, 15_000.0] {
                    let lift = (1.0 + (TAU * hz * tau).powi(2)).sqrt();
                    let (s, _) = wfm_heard(rate, 0.2, None, de, None, |t| {
                        5_000.0 * lift * (TAU * hz * t).sin()
                    });
                    let heard = db(level(&s.left, s.rate_hz, hz) / (5.0 / 75.0));
                    assert!(heard.abs() < 0.3, "{tau} s, {hz} Hz at {heard:+.2} dB");
                }
            }
        }
    }

    /// A keyed carrier as the listener hears it: the channel, the meter's
    /// noise handed on block by block, the demodulator and the squelch.
    /// `key(t)` is its amplitude, `snr_db` its power over the noise in the
    /// mode's own bandwidth.
    fn keyed_heard(
        mode: ListenMode,
        seconds: f64,
        snr_db: f64,
        open_db: Option<f64>,
        blocks: Option<u64>,
        key: impl Fn(f64) -> f64,
    ) -> Sound {
        use super::super::{Channel, Squelch, SquelchKind};
        let (rate, bw) = (768_000.0, mode.default_bandwidth_hz());
        let n = (rate * seconds) as usize;
        let a = 0.01;
        let p = a * a * 10f64.powf(-snr_db / 10.0) * rate / bw;
        let at_hz = 100_000.0 + mode.passband_centre_hz(bw);
        let iq: Vec<Complex<f32>> = monas_dsp::testkit::Rng::new(5)
            .noise(n, p)
            .iter()
            .enumerate()
            .map(|(k, z)| {
                let t = k as f64 / rate;
                z + Complex::from_polar((a * key(t)) as f32, (TAU * (at_hz * t).fract()) as f32)
            })
            .collect();
        let mut channel = Channel::new(rate, 100_000.0, mode, bw).unwrap();
        let mut demod = Demodulator::new(mode, channel.rate_hz(), bw, Deemphasis::Us50).unwrap();
        demod.set_notch(false);
        let kind = open_db.map_or(SquelchKind::Off, |open_db| SquelchKind::Snr { open_db });
        let mut squelch = Squelch::new(kind, demod.audio_rate_hz());
        let (mut narrow, mut out, mut all) = (Vec::new(), Sound::default(), Sound::default());
        let mut at = 0;
        for size in blocks.map_or_else(
            || vec![15_360; n / 15_360],
            |s| monas_dsp::testkit::ragged(n, s),
        ) {
            channel.process(&iq[at..at + size], &mut narrow);
            demod.set_noise_power(channel.level().map(|l| 10f64.powf(l.noise_dbfs / 10.0)));
            demod.process(&narrow, &mut out);
            squelch.gate(channel.level().map(|l| l.snr_db), &mut out);
            all.left.extend_from_slice(&out.left);
            all.rate_hz = out.rate_hz;
            at += size;
        }
        all
    }
    /// Dots at 20 words a minute, 60 ms on and off with 5 ms edges, from `from`.
    fn dots(t: f64, from: f64) -> f64 {
        if t < from {
            return 0.0;
        }
        let u = (t - from) % 0.12;
        let edge = |x: f64| 0.5 - 0.5 * (PI * (x / 0.005).clamp(0.0, 1.0)).cos();
        edge(u) * edge(0.06 - u)
    }

    /// Morse opens the squelch as it starts, wherever it starts: with its
    /// first dot from 20 dB over the noise, where up to 0.6 s of it was
    /// lost. At 10 dB, keyed half the time, it stands barely over the 6 dB
    /// the squelch opens at and takes up to half a second, where it took one.
    #[test]
    fn morse_opens_the_squelch_as_it_starts() {
        for (snr, bar) in [(10.0, 0.6), (20.0, 0.06), (30.0, 0.06)] {
            for from in [2.0, 2.2, 2.4, 2.6] {
                let s = keyed_heard(ListenMode::Cw, 4.5, snr, Some(6.0), None, |t| dots(t, from));
                let first = s.left.iter().position(|v| v.abs() > 0.1);
                let late = first.map_or(f64::INFINITY, |k| k as f64 / s.rate_hz - from);
                assert!(
                    late < bar,
                    "{snr} dB, dots from {from} s heard {late:.3} s late"
                );
            }
        }
    }

    /// The hiss of an empty channel is at its level a quarter of a second
    /// after tuning in; on Morse it was 9 dB louder than that for 0.7 s.
    #[test]
    fn the_hiss_settles_soon_after_tuning_in() {
        for mode in [ListenMode::Cw, ListenMode::Usb] {
            let s = keyed_heard(mode, 3.0, 20.0, None, None, |_| 0.0);
            let rms = |from: f64, to: f64| {
                let x = &s.left[(from * s.rate_hz) as usize..(to * s.rate_hz) as usize];
                (x.iter().map(|v| f64::from(v * v)).sum::<f64>() / x.len() as f64).sqrt()
            };
            let over = db(rms(0.25, 0.65) / rms(1.5, 2.9));
            assert!(over < 3.0, "{mode:?}: {over:+.1} dB over the settled hiss");
        }
    }

    /// Morse keyed with 5 ms edges stays at its pitch, 44 dB over what is
    /// heard a kilohertz up, and the first dot after a silence is as loud
    /// as the tenth.
    #[test]
    fn morse_neither_clicks_nor_starts_loud() {
        use monas_dsp::testkit::tone_level;
        let s = keyed_heard(ListenMode::Cw, 5.0, 30.0, None, None, |t| dots(t, 2.0));
        let at = |t: f64| (t * s.rate_hz) as usize;
        let peak = |k: f64| {
            s.left[at(2.0 + 0.12 * k)..at(2.12 + 0.12 * k)]
                .iter()
                .fold(0f32, |m, v| m.max(v.abs()))
        };
        let first = db(f64::from(peak(0.0) / peak(9.0)));
        assert!(
            first.abs() < 1.0,
            "the first dot {first:+.1} dB off the tenth"
        );
        let power = |from_hz: f64| -> f64 {
            (0..1_000)
                .map(|k| {
                    let hz = from_hz + 0.5 * f64::from(k);
                    tone_level(&s.left[at(3.0)..at(4.92)], s.rate_hz, hz).powi(2)
                })
                .sum()
        };
        let click = 10.0 * (power(CW_PITCH_HZ + 1_000.0) / power(CW_PITCH_HZ - 250.0)).log10();
        assert!(click < -40.0, "{click:.1} dB a kilohertz up");
    }

    #[test]
    fn morse_is_the_same_in_any_blocks() {
        let iq = monas_dsp::testkit::Rng::new(1).noise(20_000, 1e-4);
        let heard = |sizes: Vec<usize>| {
            let mut demod =
                Demodulator::new(ListenMode::Cw, 6_000.0, 500.0, Deemphasis::Us50).unwrap();
            let (mut at, mut out, mut all) = (0, Sound::default(), Vec::new());
            for n in sizes {
                demod.process(&iq[at..at + n], &mut out);
                all.extend_from_slice(&out.left);
                at += n;
            }
            all
        };
        assert!(heard(vec![iq.len()]) == heard(monas_dsp::testkit::ragged(iq.len(), 3)));
    }

    /// Every mode with all it has switched on gives the same sound however
    /// its stream is cut up, and after a break starts as a new one would that
    /// has been told the channel's noise, sample for sample.
    #[test]
    fn every_mode_is_the_same_in_any_blocks_and_after_a_break() {
        use monas_dsp::testkit::{ragged, Rng};
        let run = |demod: &mut Demodulator, iq: &[Complex<f32>], sizes: &[usize]| {
            let (mut at, mut out, mut all) = (0, Sound::default(), [Vec::new(), Vec::new()]);
            for &n in sizes {
                demod.process(&iq[at..at + n], &mut out);
                all[0].extend_from_slice(&out.left);
                all[1].extend_from_slice(&out.right);
                at += n;
            }
            all
        };
        for mode in [
            ListenMode::Am,
            ListenMode::Sam,
            ListenMode::Lsb,
            ListenMode::Usb,
            ListenMode::Nfm,
            ListenMode::Wfm,
            ListenMode::Cw,
        ] {
            let (rate, bw) = (mode.channel_rate_hz(), mode.default_bandwidth_hz());
            let new = || {
                let mut demod = Demodulator::new(mode, rate, bw, Deemphasis::Us50).unwrap();
                demod.set_noise_power(Some(1e-4));
                demod
            };
            let n = (2.0 * rate) as usize;
            let noise = Rng::new(2).noise(n, 1e-4);
            let strong: Vec<Complex<f32>> = noise
                .iter()
                .enumerate()
                .map(|(k, z)| {
                    let t = k as f64 / rate;
                    let a = 0.3 * (1.0 + 0.8 * (TAU * 400.0 * t).sin());
                    z + Complex::from_polar(a as f32, (TAU * (10.0 * t).fract()) as f32)
                })
                .collect();
            let mut used = new();
            let whole = run(&mut used, &strong, &[n]);
            assert!(
                whole == run(&mut new(), &strong, &ragged(n, 3)),
                "{mode:?} in blocks"
            );
            used.reset();
            assert!(
                run(&mut used, &noise, &[n]) == run(&mut new(), &noise, &[n]),
                "{mode:?} after a break"
            );
        }
    }

    /// Syllables of a buzzing voice: harmonics of 130 Hz under two formants,
    /// four syllables a second, its highest peak at one.
    fn syllables(seconds: f64, rate: f64) -> Vec<f64> {
        let mut x: Vec<f64> = (0..(seconds * rate) as usize)
            .map(|k| {
                let t = k as f64 / rate;
                let syllable = (0.5 - 0.5 * (TAU * 4.0 * t).cos()).powf(1.5)
                    * (0.6 + 0.4 * (TAU * 0.7 * t).sin());
                let buzz: f64 = (3..24)
                    .map(|h| {
                        let hz = 130.0 * f64::from(h);
                        let near = |at: f64, wide: f64| (-((hz - at) / wide).powi(2)).exp();
                        (near(600.0, 300.0) + 0.4 * near(1_700.0, 500.0) + 0.03)
                            * (TAU * hz * t + f64::from(h * h)).sin()
                    })
                    .sum();
                buzz * syllable
            })
            .collect();
        let peak = x.iter().fold(0f64, |m, v| m.max(v.abs()));
        x.iter_mut().for_each(|v| *v /= peak);
        x
    }

    /// One voice, sent as each mode sends it, is heard about as loud in all
    /// of them, so changing the mode does not change the volume: within
    /// 2 dB, where a sideband was 5 dB under NFM.
    #[test]
    fn a_voice_is_as_loud_in_every_mode() {
        let mut heard = Vec::new();
        for mode in [
            ListenMode::Am,
            ListenMode::Sam,
            ListenMode::Usb,
            ListenMode::Lsb,
            ListenMode::Nfm,
            ListenMode::Wfm,
        ] {
            let (rate, bw) = (mode.channel_rate_hz(), mode.default_bandwidth_hz());
            let voice = syllables(6.0, rate);
            let n = voice.len();
            let mut iq = monas_dsp::testkit::Rng::new(4).noise(n, 1e-6);
            match mode {
                // 90 % of the carrier at the peaks.
                ListenMode::Am | ListenMode::Sam => {
                    for (z, v) in iq.iter_mut().zip(&voice) {
                        *z += Complex::new((0.1 * (1.0 + 0.9 * v)) as f32, 0.0);
                    }
                }
                // Pre-emphasised, then to the rated deviation at the peaks.
                ListenMode::Nfm | ListenMode::Wfm => {
                    let (dev, tau) = if mode == ListenMode::Nfm {
                        (2_500.0, NFM_DEEMPHASIS_S)
                    } else {
                        (0.9 * WFM_PEAK_HZ, 50e-6)
                    };
                    let mut before = 0.0;
                    let lifted: Vec<f64> = voice
                        .iter()
                        .map(|&v| v + tau * rate * (v - std::mem::replace(&mut before, v)))
                        .collect();
                    let peak = lifted.iter().fold(0f64, |m, v| m.max(v.abs()));
                    let mut turn = 0.0;
                    for (z, v) in iq.iter_mut().zip(&lifted) {
                        turn = (turn + TAU * dev * v / peak / rate) % TAU;
                        *z += Complex::from_polar(0.1, turn as f32);
                    }
                }
                // One side of its spectrum, around the passband's middle.
                _ => {
                    let mut side: Vec<Complex<f32>> = voice
                        .iter()
                        .map(|&v| Complex::new(0.1 * v as f32, 0.0))
                        .collect();
                    let mut planner = rustfft::FftPlanner::new();
                    planner.plan_fft_forward(n).process(&mut side);
                    for (k, z) in side.iter_mut().enumerate() {
                        let kept = (k < n / 2) == (mode == ListenMode::Usb);
                        *z *= if kept { 2.0 / n as f32 } else { 0.0 };
                    }
                    planner.plan_fft_inverse(n).process(&mut side);
                    let middle = mode.passband_centre_hz(bw);
                    for (k, (z, v)) in iq.iter_mut().zip(&side).enumerate() {
                        let turn = -TAU * (middle * k as f64 / rate).fract();
                        *z += v * Complex::from_polar(1.0, turn as f32);
                    }
                }
            }
            let sound = sound_of(mode, rate, bw, &iq);
            let settled = &sound.left[sound.left.len() / 2..];
            let power = settled.iter().map(|v| f64::from(v * v)).sum::<f64>();
            let peak = settled.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(peak < 1.1, "{mode:?} peaks at {peak:.2}");
            heard.push((mode, db((power / settled.len() as f64).sqrt())));
        }
        let of = |pick: fn(f64, f64) -> f64, from| heard.iter().map(|h| h.1).fold(from, pick);
        let apart = of(f64::max, f64::MIN) - of(f64::min, f64::MAX);
        assert!(apart < 3.0, "{apart:.1} dB apart: {heard:.1?}");
    }
}

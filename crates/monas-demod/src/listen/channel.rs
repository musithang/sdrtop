// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The channel itself, cut out of the radio's stream.

use num_complex::Complex;

use std::collections::VecDeque;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner};

use super::blanker::Blanker;
use monas_dsp::fir::{design_lowpass_to_spec, StreamingDecimator};
use monas_dsp::nco::Nco;

/// How deep the channel filter stops what is beyond its edge: a neighbour as
/// loud as the station is heard 60 dB down, under any receiver's own noise.
const CHANNEL_STOPBAND_DB: f64 = 60.0;
/// How deep the first, coarse decimation stops what would fold onto the
/// channel. Deeper than the channel's, since everything in the stream lands
/// somewhere.
const COARSE_STOPBAND_DB: f64 = 70.0;
/// The channel filter's edge, as a share of the bandwidth: wide enough to
/// keep the filter short, narrow enough that a neighbour one channel away is
/// past it.
const EDGE_SHARE: f64 = 0.25;
/// The last decimation, done by the channel filter itself. The rest of the
/// way down is the coarse stage's, whose wide edge makes it cheap at a fast
/// radio's full rate.
const FINAL_FACTOR: usize = 4;
/// Bins across the channel's bandwidth in the spectrum its level is read
/// from: enough that the floor beside it is many bins wide.
const METER_BINS_PER_BANDWIDTH: f64 = 16.0;
/// Spectra averaged into one reading of the level.
const METER_FRAMES: usize = 16;
/// A new reading comes at least this often where the spectra are that quick,
/// and with every spectrum where one alone takes longer: on Morse the
/// sixteen take 0.7 s.
const METER_EVERY_S: f64 = 0.05;
/// The fewest spectra a first reading is made of.
const METER_FIRST_FRAMES: usize = 4;
/// The floor beside the channel is this quantile of its bins, low enough
/// that stations next to the channel (a full broadcast band, say) do not lift
/// it, and corrected for its bias on pure noise.
const NOISE_QUANTILE: f64 = 0.3;
/// The standard normal's quantile at [`NOISE_QUANTILE`].
const NOISE_QUANTILE_Z: f64 = -0.524_400_512_708_041_2;
/// The share of the captured span a channel may use: the radio's own
/// anti-alias filter rolls off in the outer tenth on each side.
const USABLE_SPAN: f64 = 0.8;
/// How far beyond its own edge a channel keeps from the centre, as a share
/// of the captured span: the DC spike and the slow drift of a zero-IF radio's
/// offset sit there.
const DC_GUARD_SHARE: f64 = 0.005;

/// Where to tune the radio so a channel at `listen_hz`, `bandwidth_hz` wide,
/// can be heard, or None while it can be heard where the radio is.
///
/// A channel is heard where it lies inside the usable span and clear of the
/// centre. Once it is not, the radio moves so the channel sits a quarter of
/// the span from the centre, on the side that leaves it the most room to
/// keep going the way it went: one that left by an edge lands across the
/// centre from it, one that came onto the centre lands back on its own side.
/// Nothing is asked when no tuning would help: a channel wider than the
/// usable span.
pub fn centre_for(listen_hz: f64, centre_hz: f64, rate_hz: f64, bandwidth_hz: f64) -> Option<f64> {
    let edge = USABLE_SPAN * rate_hz / 2.0 - bandwidth_hz / 2.0;
    if !(edge >= 0.0 && listen_hz.is_finite() && centre_hz.is_finite()) {
        return None;
    }
    let dc = bandwidth_hz / 2.0 + DC_GUARD_SHARE * rate_hz;
    // A span too narrow to keep the channel off the centre puts it on it.
    let avoids_dc = edge >= dc;
    let offset = listen_hz - centre_hz;
    if offset.abs() <= edge && (!avoids_dc || offset.abs() >= dc) {
        return None;
    }
    let place = if avoids_dc {
        (rate_hz / 4.0).clamp(dc, edge)
    } else {
        0.0
    };
    let side = if offset < 0.0 { -1.0 } else { 1.0 };
    let side = if offset.abs() > edge { -side } else { side };
    Some(listen_hz - side * place)
}

/// A way of turning a channel into sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenMode {
    /// Envelope AM, as aviation and the short-wave broadcasters send it.
    Am,
    /// Narrow FM: voice on land mobile, marine, amateur and walkie-talkies.
    Nfm,
    /// Broadcast FM, stereo when the station sends its pilot.
    Wfm,
    /// The lower sideband, carrier suppressed: amateur voice under 10 MHz.
    Lsb,
    /// The upper sideband, carrier suppressed: amateur voice from 10 MHz up,
    /// aviation and marine on short wave.
    Usb,
    /// Morse: a carrier keyed on and off, heard as a tone of [`CW_PITCH_HZ`].
    Cw,
    /// Sync AM: AM detected against its own carrier, followed by a
    /// phase-locked loop, so a carrier that fades under its sidebands does
    /// not distort the sound as the envelope does.
    Sam,
}

/// The pitch a Morse carrier is heard at: the beat between the carrier and
/// the receiver's own oscillator, put where the ear picks a tone out of the
/// hiss most easily. A listener's choice, not a standard; 700 Hz is in the
/// middle of where operators set theirs.
pub const CW_PITCH_HZ: f64 = 700.0;

/// Where a sideband's passband starts, Hz from the suppressed carrier: a
/// voice's lowest formant is over it, and the hum of what fed the
/// transmitter is under it.
pub const SSB_LOW_EDGE_HZ: f64 = 300.0;

impl ListenMode {
    /// Whether the noise blanker runs: in the amplitude modes, where a
    /// click is heard as loud as it came; FM's limiter flattens it.
    fn blanked(self) -> bool {
        !matches!(self, Self::Nfm | Self::Wfm)
    }

    /// Whether a transmission keeps a carrier on throughout, its pauses
    /// included: AM and FM do, a sideband and Morse do not.
    pub fn keeps_a_carrier(self) -> bool {
        matches!(self, Self::Am | Self::Sam | Self::Nfm | Self::Wfm)
    }

    /// The passband the channel filter keeps, as its lower and upper edges
    /// in Hz from the listening frequency, for a channel `bandwidth_hz`
    /// wide: centred for AM and FM, one-sided for a sideband, which starts
    /// [`SSB_LOW_EDGE_HZ`] off the carrier and goes away from it.
    pub fn passband_hz(self, bandwidth_hz: f64) -> (f64, f64) {
        match self {
            Self::Usb => (SSB_LOW_EDGE_HZ, SSB_LOW_EDGE_HZ + bandwidth_hz),
            Self::Lsb => (-SSB_LOW_EDGE_HZ - bandwidth_hz, -SSB_LOW_EDGE_HZ),
            _ => (-bandwidth_hz / 2.0, bandwidth_hz / 2.0),
        }
    }

    /// The middle of [`Self::passband_hz`]: where the channel is cut out
    /// around, Hz from the listening frequency.
    pub fn passband_centre_hz(self, bandwidth_hz: f64) -> f64 {
        let (low, high) = self.passband_hz(bandwidth_hz);
        (low + high) / 2.0
    }

    /// The rate the channel is brought down to before demodulation. Each
    /// leaves room for the mode's widest bandwidth and a filter edge a
    /// quarter of it wide.
    pub fn channel_rate_hz(self) -> f64 {
        match self {
            Self::Am | Self::Sam => 24_000.0,
            Self::Nfm => 48_000.0,
            Self::Wfm => 384_000.0,
            Self::Lsb | Self::Usb => 12_000.0,
            Self::Cw => 6_000.0,
        }
    }

    /// The bandwidth a mode starts at, in Hz, edge to edge: an aviation AM
    /// channel's voice, a 12.5 kHz land-mobile channel, a broadcast
    /// station's swing with its stereo subcarrier, a sideband's voice, a
    /// Morse signal with room for its drift.
    pub fn default_bandwidth_hz(self) -> f64 {
        match self {
            Self::Am | Self::Sam => 8_000.0,
            Self::Nfm => 12_500.0,
            Self::Wfm => 200_000.0,
            Self::Lsb | Self::Usb => 2_700.0,
            Self::Cw => 500.0,
        }
    }

    /// The narrowest and widest bandwidth the mode takes, in Hz.
    pub fn bandwidth_range_hz(self) -> (f64, f64) {
        match self {
            Self::Am | Self::Sam => (3_000.0, 10_000.0),
            Self::Nfm => (5_000.0, 25_000.0),
            Self::Wfm => (100_000.0, 250_000.0),
            Self::Lsb | Self::Usb => (1_800.0, 3_600.0),
            Self::Cw => (200.0, 1_000.0),
        }
    }

    fn check_bandwidth(self, bandwidth_hz: f64) -> Result<(), String> {
        let (low, high) = self.bandwidth_range_hz();
        if bandwidth_hz.is_finite() && (low..=high).contains(&bandwidth_hz) {
            Ok(())
        } else {
            Err(format!(
                "{self:?} takes a bandwidth from {} to {} kHz, not {bandwidth_hz} Hz",
                low / 1e3,
                high / 1e3
            ))
        }
    }
}

/// How strong the channel is, and how far over its own noise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// Everything inside the channel, dB under full scale.
    pub channel_dbfs: f64,
    /// The noise the channel would hold with nothing on it, from the floor
    /// beside it, dB under full scale.
    pub noise_dbfs: f64,
    /// What is on the channel over that noise, dB.
    pub snr_db: f64,
}

/// One channel cut out of the radio's stream.
///
/// **Two stages, because one would cost too much.** A channel filter sharp
/// enough to stop a neighbour 12.5 kHz away, run at a fast radio's full rate,
/// needs thousands of taps. So the stream is first mixed to zero and brought
/// down by a coarse filter whose edge is wide (it only has to stop what would
/// fold onto the channel), and the sharp channel filter runs at that lower
/// rate and does the last, small decimation itself.
pub struct Channel {
    mode: ListenMode,
    nco: Nco,
    /// None when the stream is already slow enough for the channel filter.
    coarse: Option<StreamingDecimator>,
    filter: StreamingDecimator,
    /// The rate the channel filter runs at.
    middle_hz: f64,
    rate_hz: f64,
    mixed: Vec<Complex<f32>>,
    narrowed: Vec<Complex<f32>>,
    meter: Meter,
    /// The clicks cut out of the whole stream before anything else; the
    /// amplitude modes' only, FM's limiter takes them already.
    blanker: Option<Blanker>,
    blanked: Vec<Complex<f32>>,
    input_rate_hz: f64,
}

/// The level inside the channel against the floor beside it, both read from
/// one averaged spectrum of the stream before the channel filter, so the two
/// are measured alike and their ratio needs no calibration.
struct Meter {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// Turns `|X|^2` into the power the bin holds, so white noise of power
    /// `P` sums to `P` across the spectrum and a tone sums to its own power.
    scale: f64,
    rate_hz: f64,
    bandwidth_hz: f64,
    frame: Vec<Complex<f32>>,
    /// The spectra since the last reading, summed, and how many.
    sum: Vec<f64>,
    frames: usize,
    /// How many spectra there are from one reading to the next, and the sums
    /// of the runs before, which a reading still averages over.
    every: usize,
    runs: VecDeque<Vec<f64>>,
    level: Option<Level>,
}

impl Meter {
    fn new(rate_hz: f64, bandwidth_hz: f64) -> Self {
        let size = ((METER_BINS_PER_BANDWIDTH * rate_hz / bandwidth_hz).ceil() as usize)
            .next_power_of_two()
            .clamp(256, 65_536);
        let window: Vec<f32> = (0..size)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / size as f64).cos()) as f32)
            .collect();
        let mut every = METER_FRAMES;
        while every > 1 && (every * size) as f64 / rate_hz > METER_EVERY_S {
            every /= 2;
        }
        let energy: f64 = window.iter().map(|&w| (w * w) as f64).sum();
        Self {
            fft: FftPlanner::new().plan_fft_forward(size),
            scale: 1.0 / (size as f64 * energy),
            window,
            rate_hz,
            bandwidth_hz,
            frame: Vec::with_capacity(size),
            sum: vec![0.0; size],
            frames: 0,
            every,
            runs: VecDeque::with_capacity(METER_FRAMES / every),
            level: None,
        }
    }

    fn take(&mut self, x: &[Complex<f32>]) {
        for &z in x {
            self.frame.push(z);
            if self.frame.len() == self.window.len() {
                self.transform();
            }
        }
    }

    fn transform(&mut self) {
        for (z, &w) in self.frame.iter_mut().zip(&self.window) {
            *z *= w;
        }
        self.fft.process(&mut self.frame);
        for (s, z) in self.sum.iter_mut().zip(&self.frame) {
            *s += z.norm_sqr() as f64 * self.scale;
        }
        self.frame.clear();
        self.frames += 1;
        if self.frames == self.every {
            self.frames = 0;
            // The oldest run makes room, and its storage takes the next.
            let next = if self.runs.len() == METER_FRAMES / self.every {
                self.runs.pop_front()
            } else {
                None
            };
            let mut next = next.unwrap_or_else(|| vec![0.0; self.sum.len()]);
            next.iter_mut().for_each(|s| *s = 0.0);
            self.runs.push_back(std::mem::replace(&mut self.sum, next));
            if self.runs.len() * self.every >= METER_FIRST_FRAMES {
                self.level = self.read();
            }
        }
    }

    fn read(&self) -> Option<Level> {
        let n = self.sum.len();
        let frames = (self.runs.len() * self.every) as f64;
        let bin = self.rate_hz / n as f64;
        let half = self.bandwidth_hz / 2.0;
        let beside = half + EDGE_SHARE * self.bandwidth_hz;
        let (mut inside, mut inside_bins, mut floor) = (0.0, 0usize, Vec::new());
        for k in 0..n {
            let f = if k < n / 2 {
                k as f64
            } else {
                k as f64 - n as f64
            } * bin;
            let p = self.runs.iter().map(|run| run[k]).sum::<f64>() / frames;
            if f.abs() <= half {
                inside += p;
                inside_bins += 1;
            } else if f.abs() > beside && f.abs() < USABLE_SPAN * self.rate_hz / 2.0 {
                floor.push(p);
            }
        }
        if inside_bins == 0 || floor.len() < 8 {
            return None;
        }
        floor.sort_by(f64::total_cmp);
        let quantile = floor[((floor.len() - 1) as f64 * NOISE_QUANTILE) as usize];
        // An average of K spectra of noise is Gamma-distributed with shape K;
        // its quantile over its mean, by Wilson and Hilferty.
        let k = frames;
        let bias = (1.0 - 1.0 / (9.0 * k) + NOISE_QUANTILE_Z * (1.0 / (9.0 * k)).sqrt()).powi(3);
        let noise = quantile / bias * inside_bins as f64;
        if inside <= 0.0 || noise <= 0.0 {
            return None;
        }
        let over = (inside - noise).max(noise * 1e-3);
        Some(Level {
            channel_dbfs: 10.0 * inside.log10(),
            noise_dbfs: 10.0 * noise.log10(),
            snr_db: 10.0 * (over / noise).log10(),
        })
    }

    fn reset(&mut self) {
        self.frame.clear();
        self.sum.iter_mut().for_each(|s| *s = 0.0);
        self.frames = 0;
        self.runs.clear();
    }
}

impl Channel {
    /// A channel `offset_hz` from the centre of a stream at `input_rate_hz`,
    /// `bandwidth_hz` wide, at the rate `mode` asks for, or why it cannot be.
    pub fn new(
        input_rate_hz: f64,
        offset_hz: f64,
        mode: ListenMode,
        bandwidth_hz: f64,
    ) -> Result<Self, String> {
        mode.check_bandwidth(bandwidth_hz)?;
        let target = mode.channel_rate_hz();
        if !input_rate_hz.is_finite() || input_rate_hz < target {
            return Err(format!(
                "{mode:?} needs a stream of at least {} kS/s, and this one runs at {} kS/s",
                target / 1e3,
                input_rate_hz / 1e3
            ));
        }
        // A sideband is cut out around its passband, not its carrier.
        let offset_hz = offset_hz + mode.passband_centre_hz(bandwidth_hz);
        if !offset_hz.is_finite()
            || offset_hz.abs() + bandwidth_hz / 2.0 > USABLE_SPAN * input_rate_hz / 2.0
        {
            return Err(format!(
                "a channel {} kHz from the centre and {} kHz wide leaves the captured span",
                offset_hz / 1e3,
                bandwidth_hz / 1e3
            ));
        }
        let whole = (input_rate_hz / target).floor() as usize;
        let last = if whole >= 2 * FINAL_FACTOR {
            FINAL_FACTOR
        } else {
            whole
        };
        let first = whole / last;
        let middle_hz = input_rate_hz / first as f64;
        // The coarse stage passes the widest channel the mode takes, with its
        // edge, and stops everything that would fold onto it.
        let coarse = (first > 1).then(|| {
            let (_, widest) = mode.bandwidth_range_hz();
            let kept = widest / 2.0 + EDGE_SHARE * widest;
            let edge = (middle_hz - kept - widest / 2.0) / input_rate_hz;
            let cutoff = (widest / 2.0 + edge * input_rate_hz / 2.0) / input_rate_hz;
            StreamingDecimator::new(
                design_lowpass_to_spec(cutoff, edge, COARSE_STOPBAND_DB),
                first,
            )
        });
        let rate_hz = middle_hz / last as f64;
        Ok(Self {
            mode,
            nco: Nco::new(-offset_hz, input_rate_hz),
            coarse,
            filter: channel_filter(bandwidth_hz, middle_hz, rate_hz, last),
            middle_hz,
            rate_hz,
            mixed: Vec::new(),
            narrowed: Vec::new(),
            meter: Meter::new(middle_hz, bandwidth_hz),
            blanker: mode.blanked().then(|| Blanker::new(input_rate_hz)),
            blanked: Vec::new(),
            input_rate_hz,
        })
    }

    /// The rate of what [`Self::process`] produces.
    pub fn rate_hz(&self) -> f64 {
        self.rate_hz
    }

    /// Take the next block of the stream, and put the channel's samples in
    /// `out`, continuing where the last block left off.
    pub fn process(&mut self, input: &[Complex<f32>], out: &mut Vec<Complex<f32>>) {
        let input = match &mut self.blanker {
            Some(blanker) => {
                blanker.process(input, &mut self.blanked);
                &self.blanked[..]
            }
            None => input,
        };
        self.nco.mix_into(input, &mut self.mixed);
        match &mut self.coarse {
            Some(coarse) => {
                coarse.process(&self.mixed, &mut self.narrowed);
                self.meter.take(&self.narrowed);
                self.filter.process(&self.narrowed, out);
            }
            None => {
                self.meter.take(&self.mixed);
                self.filter.process(&self.mixed, out);
            }
        }
    }

    /// A new bandwidth, or why the mode does not take it. The filter starts
    /// a fresh run, as after [`Self::reset`].
    pub fn set_bandwidth_hz(&mut self, bandwidth_hz: f64) -> Result<(), String> {
        self.mode.check_bandwidth(bandwidth_hz)?;
        let last = self.filter.factor();
        self.filter = channel_filter(bandwidth_hz, self.middle_hz, self.rate_hz, last);
        self.meter = Meter::new(self.middle_hz, bandwidth_hz);
        Ok(())
    }

    /// The noise blanker on or off; on when made in an amplitude mode
    /// (AM, sync AM, the sidebands, Morse), and never in FM.
    pub fn set_blanker(&mut self, on: bool) {
        if !on {
            self.blanker = None;
        } else if self.blanker.is_none() && self.mode.blanked() {
            self.blanker = Some(Blanker::new(self.input_rate_hz));
        }
    }

    /// The share of the stream the blanker cut out since the last call:
    /// None while it is off or has seen nothing.
    pub fn take_blanked_share(&mut self) -> Option<f64> {
        self.blanker.as_mut().and_then(Blanker::take_share)
    }

    /// The channel's level and its noise, once enough of the stream has
    /// been seen to measure them. They are of the stream as the blanker
    /// left it: what is heard.
    pub fn level(&self) -> Option<Level> {
        self.meter.level
    }

    /// Forget the stream so far: after a dropped block, the next one starts
    /// a fresh run.
    pub fn reset(&mut self) {
        if let Some(coarse) = &mut self.coarse {
            coarse.reset();
        }
        self.filter.reset();
        self.meter.reset();
        if let Some(blanker) = &mut self.blanker {
            blanker.reset();
        }
    }
}

/// The channel filter: flat to half the bandwidth, stopped from half the
/// bandwidth plus its edge, which stays under the output's Nyquist so
/// nothing in the edge folds back.
fn channel_filter(
    bandwidth_hz: f64,
    middle_hz: f64,
    rate_hz: f64,
    last: usize,
) -> StreamingDecimator {
    let edge_hz = (EDGE_SHARE * bandwidth_hz).min(rate_hz / 2.0 - bandwidth_hz / 2.0);
    let cutoff = (bandwidth_hz / 2.0 + edge_hz / 2.0) / middle_hz;
    StreamingDecimator::new(
        design_lowpass_to_spec(cutoff, edge_hz / middle_hz, CHANNEL_STOPBAND_DB),
        last,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// **The meter's noise is the noise the channel gives out**: band noise
    /// alone, read beside the channel, comes to what the channel's own
    /// samples carry in its width, within 1 dB. The noise reduction holds
    /// its estimate under it.
    #[test]
    fn the_meter_reads_the_noise_the_channel_gives_out() {
        let input = 768_000.0;
        for (mode, width) in [(ListenMode::Usb, 2_700.0), (ListenMode::Am, 9_000.0)] {
            let mut c = Channel::new(input, 100_000.0, mode, width).unwrap();
            let x = monas_dsp::testkit::Rng::new(21).noise(input as usize * 2, 1e-6);
            let mut out = Vec::new();
            c.process(&x, &mut out);
            let level = c.level().expect("a reading");
            // The noise's density in the middle of the passband (the
            // channel is cut out centred on it), where the filter is flat,
            // over the channel's width.
            let size = 1_024;
            let fft = rustfft::FftPlanner::new().plan_fft_forward(size);
            let mut density = vec![0.0f64; size];
            let frames = out[out.len() / 2..].as_chunks::<1_024>().0;
            for frame in frames {
                let mut f = frame.to_vec();
                fft.process(&mut f);
                for (d, z) in density.iter_mut().zip(&f) {
                    *d += f64::from(z.norm_sqr()) / (size * frames.len()) as f64;
                }
            }
            let bin = c.rate_hz() / size as f64;
            let middle: Vec<f64> = (0..size)
                .filter(|&k| {
                    let f = if k < size / 2 {
                        k as f64
                    } else {
                        k as f64 - size as f64
                    } * bin;
                    f.abs() < width / 4.0
                })
                .map(|k| density[k])
                .collect();
            let per_bin = middle.iter().sum::<f64>() / middle.len() as f64;
            let in_width = per_bin / size as f64 * width / bin;
            let off = level.noise_dbfs - 10.0 * in_width.log10();
            assert!(off.abs() < 1.0, "{mode:?}: the meter {off:.2} dB off");
        }
    }

    #[test]
    fn a_channel_inside_the_span_and_off_the_centre_needs_no_retune() {
        assert_eq!(centre_for(100.3e6, 100e6, 2.4e6, 200e3), None);
        assert_eq!(centre_for(145.4e6, 145.5e6, 2.4e6, 12.5e3), None);
    }

    #[test]
    fn a_channel_walked_past_the_edge_asks_for_one_retune_and_lands_a_quarter_span_in() {
        let (rate, bw) = (2.4e6, 200e3);
        let mut centre = 100e6;
        let mut retunes = Vec::new();
        let mut hz = centre + 0.2 * rate;
        while hz <= 100e6 + 0.5 * rate {
            if let Some(c) = centre_for(hz, centre, rate, bw) {
                retunes.push((hz, c));
                centre = c;
            }
            // Wherever the radio sits, the channel can be built there.
            assert!(Channel::new(rate, hz - centre, ListenMode::Wfm, bw).is_ok());
            hz += 10e3;
        }
        assert_eq!(retunes.len(), 1, "{retunes:?}");
        let (at, to) = retunes[0];
        assert!(
            at - 100e6 > USABLE_SPAN * rate / 2.0 - bw / 2.0,
            "too early: {at}"
        );
        assert!(
            (to - at - rate / 4.0).abs() < 1.0,
            "landed {} Hz off",
            at - to
        );
    }

    #[test]
    fn a_channel_leaving_by_the_lower_edge_lands_above_the_centre() {
        let (rate, bw) = (2.4e6, 12.5e3);
        let to = centre_for(100e6 - 1.2e6, 100e6, rate, bw).unwrap();
        assert!((to - (100e6 - 1.2e6 - rate / 4.0)).abs() < 1.0);
    }

    #[test]
    fn a_channel_on_the_spike_is_moved_off_it_and_stays_off() {
        let (rate, bw) = (2.4e6, 12.5e3);
        let to = centre_for(100e6 + 1e3, 100e6, rate, bw).unwrap();
        assert!((100e6 + 1e3 - to - rate / 4.0).abs() < 1.0);
        assert_eq!(centre_for(100e6 + 1e3, to, rate, bw), None);
    }

    #[test]
    fn a_span_with_no_room_beside_the_centre_keeps_the_channel_on_it() {
        // 250 kHz of broadcast in 384 kS/s: no place clear of the centre.
        let (rate, bw) = (384e3, 250e3);
        assert_eq!(centre_for(100e6, 100e6, rate, bw), None);
        assert_eq!(centre_for(100.1e6, 100e6, rate, bw), Some(100.1e6));
        // Wider than the usable span: no tuning helps, nothing is asked.
        assert_eq!(centre_for(100.1e6, 100e6, 250e3, 250e3), None);
    }

    const MODES: [ListenMode; 7] = [
        ListenMode::Am,
        ListenMode::Nfm,
        ListenMode::Wfm,
        ListenMode::Lsb,
        ListenMode::Usb,
        ListenMode::Cw,
        ListenMode::Sam,
    ];

    fn tone(rate: f64, hz: f64, seconds: f64) -> Vec<Complex<f32>> {
        (0..(rate * seconds) as usize)
            .map(|n| {
                let p = TAU * hz * n as f64 / rate;
                Complex::new(p.cos() as f32, p.sin() as f32)
            })
            .collect()
    }

    /// The channel's output for a tone, past the filters' start-up.
    fn through(channel: &mut Channel, input: &[Complex<f32>]) -> Vec<Complex<f32>> {
        let mut out = Vec::new();
        channel.process(input, &mut out);
        let skip = out.len() / 4;
        out.split_off(skip)
    }

    fn gain_db(out: &[Complex<f32>]) -> f64 {
        assert!(!out.is_empty(), "the channel produced nothing");
        let power = out.iter().map(|z| z.norm_sqr() as f64).sum::<f64>() / out.len() as f64;
        10.0 * power.max(1e-30).log10()
    }

    /// **Clicks are cut before the channel filter can smear them**: a
    /// sideband's tone beside clicks 100 times a second, 60 dB over the
    /// noise, comes out of the channel with what the clicks left at least
    /// 15 dB under what they leave with the blanker off (some 20 measured:
    /// the rest is the hole cut in the tone itself), and the tone kept
    /// within half a dB.
    #[test]
    fn clicks_are_cut_out_and_the_voice_kept() {
        let rate = 768_000.0;
        let offset = 100_000.0;
        let n = (0.5 * rate) as usize;
        let mut clean = monas_dsp::testkit::Rng::new(11).noise(n, 1e-8);
        for (k, z) in clean.iter_mut().enumerate() {
            let p = TAU * (offset + 1_000.0) * k as f64 / rate;
            *z += Complex::from_polar(1e-3, p as f32);
        }
        let mut clicky = clean.clone();
        for start in (3_840..n).step_by(7_680) {
            for z in &mut clicky[start..start + 3] {
                *z += Complex::new(0.1, 0.07);
            }
        }
        let out = |input: &[Complex<f32>], blanked: bool| {
            let mut c = Channel::new(rate, offset, ListenMode::Usb, 2_700.0).unwrap();
            c.set_blanker(blanked);
            through(&mut c, input)
        };
        let residue = |a: &[Complex<f32>], b: &[Complex<f32>]| {
            let half = a.len() / 2;
            a[half..]
                .iter()
                .zip(&b[half..])
                .map(|(x, y)| f64::from((x - y).norm_sqr()))
                .sum::<f64>()
        };
        let power = |a: &[Complex<f32>]| {
            let half = a.len() / 2;
            a[half..]
                .iter()
                .map(|x| f64::from(x.norm_sqr()))
                .sum::<f64>()
        };
        // The same stream unclicked, through the blanker too: as late, and
        // nothing in it cut.
        let reference = out(&clean, true);
        let left = residue(&out(&clicky, true), &reference);
        let unblanked = residue(&out(&clicky, false), &reference);
        let cut_db = 10.0 * (left / unblanked).log10();
        assert!(cut_db < -15.0, "the clicks only {cut_db:.1} dB down");
        let kept_db = 10.0 * (power(&out(&clicky, true)) / power(&reference)).log10();
        assert!(kept_db.abs() < 0.5, "the tone {kept_db:.2} dB");
    }

    #[test]
    fn each_mode_has_room_for_its_widest_bandwidth() {
        for mode in MODES {
            let (low, high) = mode.bandwidth_range_hz();
            let default = mode.default_bandwidth_hz();
            assert!(low <= default && default <= high, "{mode:?}");
            // The widest, plus an edge a quarter of it, fits under Nyquist.
            assert!(
                high / 2.0 + high / 4.0 <= mode.channel_rate_hz() / 2.0,
                "{mode:?}"
            );
        }
    }

    /// A sideband keeps its own side of the carrier and stops the other:
    /// a tone 1 kHz above the carrier is in USB's passband and not LSB's.
    #[test]
    fn a_sideband_keeps_its_side_of_the_carrier() {
        let rate = 2_400_000.0;
        let offset = 100_000.0;
        let above = tone(rate, offset + 1_000.0, 0.3);
        let mut usb = Channel::new(rate, offset, ListenMode::Usb, 2_700.0).unwrap();
        let mut lsb = Channel::new(rate, offset, ListenMode::Lsb, 2_700.0).unwrap();
        let kept = gain_db(&through(&mut usb, &above));
        let stopped = gain_db(&through(&mut lsb, &above));
        assert!(kept.abs() < 0.5, "USB kept {kept} dB");
        assert!(stopped < -55.0, "LSB let {stopped} dB through");
    }

    /// A Morse signal 500 Hz wide stops another one a kilohertz away.
    #[test]
    fn a_morse_channel_stops_its_neighbour() {
        let rate = 2_400_000.0;
        let mut channel = Channel::new(rate, 0.0, ListenMode::Cw, 500.0).unwrap();
        let out = through(&mut channel, &tone(rate, 1_000.0, 0.5));
        assert!(gain_db(&out) < -55.0, "{} dB", gain_db(&out));
    }

    #[test]
    fn a_sideband_passband_starts_off_the_carrier_and_goes_away_from_it() {
        assert_eq!(ListenMode::Usb.passband_hz(2_700.0), (300.0, 3_000.0));
        assert_eq!(ListenMode::Lsb.passband_hz(2_700.0), (-3_000.0, -300.0));
        assert_eq!(ListenMode::Am.passband_hz(8_000.0), (-4_000.0, 4_000.0));
    }

    #[test]
    fn a_channel_off_centre_is_brought_to_zero() {
        let rate = 2_400_000.0;
        let offset = 300_000.0;
        let mut channel = Channel::new(rate, offset, ListenMode::Nfm, 12_500.0).unwrap();
        let out = through(&mut channel, &tone(rate, offset + 1_000.0, 0.2));
        assert!(!out.is_empty());
        // The tone 1 kHz above the channel comes out turning at 1 kHz.
        let turns: f64 = out
            .windows(2)
            .map(|w| ((w[1] * w[0].conj()).arg() as f64) / TAU)
            .sum::<f64>()
            / (out.len() - 1) as f64;
        assert!(
            (turns * channel.rate_hz() - 1_000.0).abs() < 1.0,
            "{}",
            turns * channel.rate_hz()
        );
        assert!(gain_db(&out).abs() < 0.5, "{} dB", gain_db(&out));
    }

    #[test]
    fn the_output_rate_is_the_input_over_a_whole_decimation() {
        for rate in [1_024_000.0, 2_400_000.0, 10_000_000.0, 20_000_000.0] {
            for mode in MODES {
                let channel = Channel::new(rate, 0.0, mode, mode.default_bandwidth_hz()).unwrap();
                let d = rate / channel.rate_hz();
                assert!((d - d.round()).abs() < 1e-9, "{rate} {mode:?}: {d}");
                assert!(
                    channel.rate_hz() >= mode.channel_rate_hz(),
                    "{rate} {mode:?}"
                );
            }
        }
    }

    #[test]
    fn the_filter_passes_its_bandwidth_and_stops_beyond_its_edge() {
        for rate in [2_400_000.0, 20_000_000.0] {
            for mode in MODES {
                let bw = mode.default_bandwidth_hz();
                let offset = 150_000.0;
                for (at, inside) in [(0.4, true), (-0.4, true), (0.75, false), (-0.75, false)] {
                    let mut channel = Channel::new(rate, offset, mode, bw).unwrap();
                    // Around the passband's middle: a sideband's is off the carrier.
                    let hz = offset + mode.passband_centre_hz(bw) + at * bw;
                    let out = through(&mut channel, &tone(rate, hz, 0.1));
                    let g = gain_db(&out);
                    if inside {
                        assert!(g.abs() < 1.0, "{rate} {mode:?} {at}: {g} dB inside");
                    } else {
                        assert!(g < -55.0, "{rate} {mode:?} {at}: {g} dB outside");
                    }
                }
            }
        }
    }

    #[test]
    fn a_neighbour_one_channel_away_is_stopped() {
        let rate = 2_400_000.0;
        let mut channel = Channel::new(rate, 0.0, ListenMode::Nfm, 12_500.0).unwrap();
        let out = through(&mut channel, &tone(rate, 12_500.0, 0.2));
        assert!(gain_db(&out) < -55.0, "{} dB", gain_db(&out));
    }

    #[test]
    fn a_new_bandwidth_moves_the_edges() {
        let rate = 2_400_000.0;
        let mut channel = Channel::new(rate, 0.0, ListenMode::Nfm, 12_500.0).unwrap();
        // Inside a 12.5 kHz channel, past the edge of a 6.25 kHz one.
        let input = tone(rate, 5_500.0, 0.2);
        assert!(gain_db(&through(&mut channel, &input)).abs() < 1.0);
        channel.set_bandwidth_hz(6_250.0).unwrap();
        channel.reset();
        assert!(gain_db(&through(&mut channel, &input)) < -55.0);
    }

    /// Fed in blocks of one sample, seven, 257, 4096 and any other size,
    /// every mode's channel gives out the very samples it gives fed whole.
    #[test]
    fn blocks_of_any_size_make_the_same_stream_as_one() {
        let rate = 768_000.0;
        let mut x = monas_dsp::testkit::Rng::new(3).noise((rate * 0.2) as usize, 1e-4);
        for (z, t) in x.iter_mut().zip(tone(rate, 151_000.0, 0.2)) {
            *z += t * 0.3;
        }
        for mode in MODES {
            let bw = mode.default_bandwidth_hz();
            let mut whole = Channel::new(rate, 150_000.0, mode, bw).unwrap();
            let mut once = Vec::new();
            whole.process(&x, &mut once);
            let mut pieces = Channel::new(rate, 150_000.0, mode, bw).unwrap();
            let (mut joined, mut out, mut at) = (Vec::new(), Vec::new(), 0);
            for n in monas_dsp::testkit::ragged(x.len(), 3) {
                pieces.process(&x[at..at + n], &mut out);
                joined.extend_from_slice(&out);
                at += n;
            }
            assert!(!once.is_empty(), "{mode:?}");
            assert_eq!(once, joined, "{mode:?}");
        }
    }

    /// Nothing folds onto the channel from where either decimation folds
    /// from: the coarse stage's nearest folds 70 dB down at the worst (70.0
    /// in Morse, 71 to 77 elsewhere, on every radio rate from 768 kS/s to
    /// 20 MS/s), the channel filter's own 80 to 100.
    #[test]
    fn nothing_folds_onto_the_channel() {
        for rate in [768_000.0, 2_500_000.0] {
            for mode in [
                ListenMode::Am,
                ListenMode::Nfm,
                ListenMode::Usb,
                ListenMode::Cw,
            ] {
                let bw = mode.default_bandwidth_hz();
                let made = Channel::new(rate, 150_000.0, mode, bw).unwrap();
                let centre = 150_000.0 + mode.passband_centre_hz(bw);
                for (step, bar) in [(made.middle_hz, -68.0), (made.rate_hz, -75.0)] {
                    for k in [-1.0, 1.0] {
                        let hz = centre + k * step + 0.3 * bw;
                        let mut c = Channel::new(rate, 150_000.0, mode, bw).unwrap();
                        let g = gain_db(&through(&mut c, &tone(rate, hz, 0.02f64.max(40.0 / bw))));
                        assert!(
                            g < bar,
                            "{rate} {mode:?}: {g:.1} dB from {:+.0} Hz",
                            hz - centre
                        );
                    }
                }
            }
        }
    }

    /// Flat across the whole of the bandwidth: 0.013 dB from end to end at
    /// the most, 0.01 down at its very edges.
    #[test]
    fn the_passband_is_flat_to_its_edges() {
        let rate = 2_400_000.0;
        for mode in MODES {
            let bw = mode.default_bandwidth_hz();
            let centre = 150_000.0 + mode.passband_centre_hz(bw);
            let gains: Vec<f64> = (0..=20)
                .map(|i| {
                    let mut c = Channel::new(rate, 150_000.0, mode, bw).unwrap();
                    let hz = centre + (-0.5 + i as f64 / 20.0) * bw;
                    gain_db(&through(&mut c, &tone(rate, hz, 0.1)))
                })
                .collect();
            let (lo, hi) = gains
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &g| {
                    (l.min(g), h.max(g))
                });
            assert!(
                hi - lo < 0.05 && lo > -0.1,
                "{mode:?}: {lo:.3} to {hi:.3} dB"
            );
        }
    }

    /// After a reset the channel is a new one: what came before leaves
    /// nothing in its samples or its meter (the oscillator's phase goes on,
    /// which no mode hears).
    #[test]
    fn a_reset_channel_is_a_new_channel() {
        let rate = 768_000.0;
        let x = monas_dsp::testkit::Rng::new(4).noise((rate * 0.3) as usize, 1e-4);
        for mode in [ListenMode::Am, ListenMode::Usb, ListenMode::Nfm] {
            let bw = mode.default_bandwidth_hz();
            let (mut used, mut fresh) = (
                Channel::new(rate, 150_000.0, mode, bw).unwrap(),
                Channel::new(rate, 150_000.0, mode, bw).unwrap(),
            );
            let mut out = Vec::new();
            used.process(&tone(rate, 150_000.0, 0.2), &mut out);
            used.reset();
            let (mut a, mut b) = (Vec::new(), Vec::new());
            used.process(&x, &mut a);
            fresh.process(&x, &mut b);
            assert_eq!(a.len(), b.len(), "{mode:?}");
            for (u, v) in a.iter().zip(&b) {
                assert!((u.norm() - v.norm()).abs() < 1e-6, "{mode:?}");
            }
            let level = |c: &Channel| c.level().map(|l| l.channel_dbfs).unwrap();
            assert!((level(&used) - level(&fresh)).abs() < 1e-6, "{mode:?}");
        }
    }

    /// A carrier of power 1 at `offset`, in noise that puts it `snr_db` over
    /// the noise inside `bw`, with a neighbour `neighbour` Hz away at power 10.
    fn scene(
        rate: f64,
        offset: f64,
        bw: f64,
        snr_db: f64,
        neighbour: Option<f64>,
    ) -> Vec<Complex<f32>> {
        let mut rng = monas_dsp::testkit::Rng::new(7);
        let noise_in_bw = 10f64.powf(-snr_db / 10.0);
        let mut x = rng.noise((rate * 0.5) as usize, noise_in_bw * rate / bw);
        let carrier = tone(rate, offset, 0.5);
        let other = neighbour.map(|n| tone(rate, offset + n, 0.5));
        for (k, z) in x.iter_mut().enumerate() {
            *z += carrier[k];
            if let Some(o) = &other {
                *z += o[k] * 10f32.sqrt();
            }
        }
        x
    }

    fn level_of(rate: f64, offset: f64, mode: ListenMode, input: &[Complex<f32>]) -> Level {
        let mut channel = Channel::new(rate, offset, mode, mode.default_bandwidth_hz()).unwrap();
        let mut out = Vec::new();
        for block in input.chunks(65_536) {
            channel.process(block, &mut out);
        }
        channel.level().expect("a level after half a second")
    }

    #[test]
    fn the_channel_is_measured_over_its_own_noise() {
        for (rate, mode) in [
            (2_400_000.0, ListenMode::Nfm),
            (2_400_000.0, ListenMode::Am),
            (20_000_000.0, ListenMode::Wfm),
        ] {
            let bw = mode.default_bandwidth_hz();
            let level = level_of(
                rate,
                200_000.0,
                mode,
                &scene(rate, 200_000.0, bw, 20.0, None),
            );
            assert!(
                (level.snr_db - 20.0).abs() < 1.5,
                "{rate} {mode:?}: {level:?}"
            );
            assert!(
                (level.channel_dbfs - 0.0).abs() < 0.5,
                "{rate} {mode:?}: {level:?}"
            );
        }
    }

    #[test]
    fn a_loud_neighbour_does_not_raise_the_noise() {
        let rate = 2_400_000.0;
        let bw = 12_500.0;
        let alone = level_of(
            rate,
            0.0,
            ListenMode::Nfm,
            &scene(rate, 0.0, bw, 20.0, None),
        );
        let beside = level_of(
            rate,
            0.0,
            ListenMode::Nfm,
            &scene(rate, 0.0, bw, 20.0, Some(3.0 * bw)),
        );
        assert!(
            (alone.snr_db - beside.snr_db).abs() < 1.0,
            "{alone:?} {beside:?}"
        );
    }

    #[test]
    fn noise_alone_stands_nowhere_over_itself() {
        let rate = 2_400_000.0;
        let mut rng = monas_dsp::testkit::Rng::new(3);
        let level = level_of(rate, 0.0, ListenMode::Nfm, &rng.noise(1_200_000, 1.0));
        assert!(level.snr_db < 3.0, "{level:?}");
    }

    #[test]
    fn there_is_no_level_before_there_is_enough_to_measure() {
        let channel = Channel::new(2_400_000.0, 0.0, ListenMode::Nfm, 12_500.0).unwrap();
        assert_eq!(channel.level(), None);
    }

    #[test]
    fn what_cannot_be_listened_to_is_refused_with_its_reason() {
        // A stream slower than the mode's channel.
        assert!(Channel::new(200_000.0, 0.0, ListenMode::Wfm, 200_000.0).is_err());
        // A bandwidth the mode does not take.
        assert!(Channel::new(2_400_000.0, 0.0, ListenMode::Nfm, 100_000.0).is_err());
        assert!(Channel::new(2_400_000.0, 0.0, ListenMode::Am, 0.0).is_err());
        // A channel that leaves the captured span.
        assert!(Channel::new(2_400_000.0, 1_190_000.0, ListenMode::Nfm, 12_500.0).is_err());
        let mut fine = Channel::new(2_400_000.0, 0.0, ListenMode::Nfm, 12_500.0).unwrap();
        assert!(fine.set_bandwidth_hz(f64::NAN).is_err());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Listening: the chain that turns one channel of the radio's stream into
//! sound. This part is the channel itself, cut out of the stream.

use num_complex::Complex;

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
/// The share of the captured span a channel may use: the radio's own
/// anti-alias filter rolls off in the outer tenth on each side.
const USABLE_SPAN: f64 = 0.8;

/// A way of turning a channel into sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenMode {
    /// Envelope AM, as aviation and the short-wave broadcasters send it.
    Am,
    /// Narrow FM: voice on land mobile, marine, amateur and walkie-talkies.
    Nfm,
    /// Broadcast FM, stereo when the station sends its pilot.
    Wfm,
}

impl ListenMode {
    /// The rate the channel is brought down to before demodulation. Each
    /// leaves room for the mode's widest bandwidth and a filter edge a
    /// quarter of it wide.
    pub fn channel_rate_hz(self) -> f64 {
        match self {
            Self::Am => 24_000.0,
            Self::Nfm => 48_000.0,
            Self::Wfm => 384_000.0,
        }
    }

    /// The bandwidth a mode starts at, in Hz, edge to edge: an aviation AM
    /// channel's voice, a 12.5 kHz land-mobile channel, a broadcast
    /// station's swing with its stereo subcarrier.
    pub fn default_bandwidth_hz(self) -> f64 {
        match self {
            Self::Am => 8_000.0,
            Self::Nfm => 12_500.0,
            Self::Wfm => 200_000.0,
        }
    }

    /// The narrowest and widest bandwidth the mode takes, in Hz.
    pub fn bandwidth_range_hz(self) -> (f64, f64) {
        match self {
            Self::Am => (3_000.0, 10_000.0),
            Self::Nfm => (5_000.0, 25_000.0),
            Self::Wfm => (100_000.0, 250_000.0),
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
        })
    }

    /// The rate of what [`Self::process`] produces.
    pub fn rate_hz(&self) -> f64 {
        self.rate_hz
    }

    /// Take the next block of the stream, and put the channel's samples in
    /// `out`, continuing where the last block left off.
    pub fn process(&mut self, input: &[Complex<f32>], out: &mut Vec<Complex<f32>>) {
        self.nco.mix_into(input, &mut self.mixed);
        match &mut self.coarse {
            Some(coarse) => {
                coarse.process(&self.mixed, &mut self.narrowed);
                self.filter.process(&self.narrowed, out);
            }
            None => self.filter.process(&self.mixed, out),
        }
    }

    /// A new bandwidth, or why the mode does not take it. The filter starts
    /// a fresh run, as after [`Self::reset`].
    pub fn set_bandwidth_hz(&mut self, bandwidth_hz: f64) -> Result<(), String> {
        self.mode.check_bandwidth(bandwidth_hz)?;
        let last = self.filter.factor();
        self.filter = channel_filter(bandwidth_hz, self.middle_hz, self.rate_hz, last);
        Ok(())
    }

    /// Forget the stream so far: after a dropped block, the next one starts
    /// a fresh run.
    pub fn reset(&mut self) {
        if let Some(coarse) = &mut self.coarse {
            coarse.reset();
        }
        self.filter.reset();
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

    const MODES: [ListenMode; 3] = [ListenMode::Am, ListenMode::Nfm, ListenMode::Wfm];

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
                    let out = through(&mut channel, &tone(rate, offset + at * bw, 0.1));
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

    #[test]
    fn blocks_of_any_size_make_the_same_stream_as_one() {
        let rate = 2_400_000.0;
        let input = tone(rate, 23_000.0, 0.05);
        let mut whole = Channel::new(rate, 20_000.0, ListenMode::Am, 8_000.0).unwrap();
        let mut once = Vec::new();
        whole.process(&input, &mut once);
        let mut pieces = Channel::new(rate, 20_000.0, ListenMode::Am, 8_000.0).unwrap();
        let (mut joined, mut out) = (Vec::new(), Vec::new());
        for chunk in input.chunks(7_777) {
            pieces.process(chunk, &mut out);
            joined.extend_from_slice(&out);
        }
        assert!(!once.is_empty());
        assert_eq!(once.len(), joined.len());
        for (a, b) in once.iter().zip(&joined) {
            assert!((a - b).norm() < 1e-5);
        }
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

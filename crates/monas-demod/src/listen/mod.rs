// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Listening: the chain that turns one channel of the radio's stream into
//! sound. [`Channel`] cuts the channel out, [`Demodulator`] makes it audible,
//! and [`Squelch`] keeps it quiet between transmissions.

mod blanker;
mod channel;
mod demod;
mod denoise;
pub mod heard;
mod limit;
mod notch;
mod rate;
mod sides;
mod squelch;

pub use channel::{centre_for, Channel, Level, ListenMode, CW_PITCH_HZ, SSB_LOW_EDGE_HZ};
pub(crate) use demod::Am;
pub use demod::{Deemphasis, Demodulator, Sound, SyncLock};
pub use heard::Spectrogram;
pub use limit::Limiter;
pub use rate::RateConverter;
pub use squelch::{Squelch, SquelchKind, SquelchState};

#[cfg(test)]
mod tests {
    use super::*;
    use num_complex::Complex;
    use std::f64::consts::TAU;

    /// A radio's stream at `rate` holding one FM station `offset` from its
    /// centre, deviating `dev(t)` Hz.
    fn station(
        rate: f64,
        offset: f64,
        seconds: f64,
        dev: impl Fn(f64) -> f64,
    ) -> Vec<Complex<f32>> {
        let mut phase = 0.0_f64;
        (0..(rate * seconds) as usize)
            .map(|n| {
                let t = n as f64 / rate;
                let z = Complex::new(phase.cos() as f32, phase.sin() as f32);
                phase = (phase + TAU * (offset + dev(t)) / rate).rem_euclid(TAU);
                z
            })
            .collect()
    }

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

    /// The whole chain on one stream: the channel cut out, then heard.
    fn listen(stream: &[Complex<f32>], rate: f64, offset: f64, mode: ListenMode) -> Sound {
        let bw = mode.default_bandwidth_hz();
        let mut channel = Channel::new(rate, offset, mode, bw).unwrap();
        let mut demod = Demodulator::new(mode, channel.rate_hz(), bw, Deemphasis::Us50).unwrap();
        let (mut iq, mut sound, mut all) = (Vec::new(), Sound::default(), Sound::default());
        for block in stream.chunks(65_536) {
            channel.process(block, &mut iq);
            demod.process(&iq, &mut sound);
            all.left.extend_from_slice(&sound.left);
            all.right.extend_from_slice(&sound.right);
            (all.rate_hz, all.stereo, all.pilot_hz) = (sound.rate_hz, sound.stereo, sound.pilot_hz);
        }
        all
    }

    #[test]
    fn a_stereo_station_off_centre_is_heard_in_stereo() {
        let rate = 2_400_000.0;
        let stream = station(rate, 300_000.0, 1.0, |t| {
            let w = TAU * 19_000.0 * t;
            let left = 30_000.0 * (TAU * 1_000.0 * t).sin();
            left / 2.0 + 6_750.0 * w.sin() + left / 2.0 * (2.0 * w).sin()
        });
        let sound = listen(&stream, rate, 300_000.0, ListenMode::Wfm);
        assert!(sound.stereo, "pilot {:?}", sound.pilot_hz);
        let (l, r) = (
            level(&sound.left, sound.rate_hz, 1_000.0),
            level(&sound.right, sound.rate_hz, 1_000.0),
        );
        let apart = 20.0 * (l / r).log10();
        assert!(apart > 25.0, "{apart} dB apart");
    }

    /// A sideband voice off the centre: a tone 1 kHz over a USB carrier is
    /// heard at 1 kHz, brought up to the AGC's level.
    #[test]
    fn a_sideband_off_centre_is_heard_at_its_pitch() {
        let rate = 2_400_000.0;
        let carrier = 250_000.0;
        let stream: Vec<Complex<f32>> = (0..rate as usize)
            .map(|n| {
                let p = TAU * (carrier + 1_000.0) * n as f64 / rate;
                Complex::new((0.01 * p.cos()) as f32, (0.01 * p.sin()) as f32)
            })
            .collect();
        let sound = listen(&stream, rate, carrier, ListenMode::Usb);
        let heard = level(&sound.left, sound.rate_hz, 1_000.0);
        assert!((20.0 * (heard / 0.7).log10()).abs() < 1.0, "{heard}");
    }

    /// A Morse carrier off the centre is heard at the pitch.
    #[test]
    fn a_morse_carrier_off_centre_is_heard_at_its_pitch() {
        let rate = 2_400_000.0;
        let carrier = -180_000.0;
        let stream: Vec<Complex<f32>> = (0..rate as usize)
            .map(|n| {
                let p = TAU * carrier * n as f64 / rate;
                Complex::new((0.01 * p.cos()) as f32, (0.01 * p.sin()) as f32)
            })
            .collect();
        let sound = listen(&stream, rate, carrier, ListenMode::Cw);
        let heard = level(&sound.left, sound.rate_hz, CW_PITCH_HZ);
        assert!((20.0 * (heard / 0.7).log10()).abs() < 1.0, "{heard}");
    }

    #[test]
    fn a_voice_channel_off_centre_is_heard_at_its_level() {
        let rate = 2_400_000.0;
        let stream = station(rate, -125_000.0, 1.0, |t| {
            2_500.0 * (TAU * 1_000.0 * t).sin()
        });
        let sound = listen(&stream, rate, -125_000.0, ListenMode::Nfm);
        let heard = level(&sound.left, sound.rate_hz, 1_000.0);
        assert!((20.0 * heard.log10()).abs() < 1.0, "{heard}");
    }

    /// What a second of the radio costs each mode, channel and demodulator
    /// with everything on, as a share of one core: what a change to either
    /// is held to. Run with `--release --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_second_of_the_radio_costs_each_mode_this_much() {
        for rate in [2_400_000.0, 20_000_000.0] {
            let x = monas_dsp::testkit::Rng::new(1).noise(rate as usize, 1e-6);
            for mode in [
                ListenMode::Am,
                ListenMode::Sam,
                ListenMode::Nfm,
                ListenMode::Wfm,
                ListenMode::Usb,
                ListenMode::Cw,
            ] {
                let bw = mode.default_bandwidth_hz();
                let mut channel = Channel::new(rate, 150_000.0, mode, bw).unwrap();
                let mut demod =
                    Demodulator::new(mode, channel.rate_hz(), bw, Deemphasis::Us50).unwrap();
                let (mut narrow, mut sound) = (Vec::new(), Sound::default());
                let start = std::time::Instant::now();
                for block in x.chunks(65_536) {
                    channel.process(block, &mut narrow);
                    demod.set_noise_power(channel.level().map(|l| 10f64.powf(l.noise_dbfs / 10.0)));
                    demod.process(&narrow, &mut sound);
                }
                eprintln!(
                    "{:>5.1} MS/s {mode:?}: {:.1} % of one core",
                    rate / 1e6,
                    100.0 * start.elapsed().as_secs_f64()
                );
            }
        }
    }
}

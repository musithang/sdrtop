// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The squelch: silence between transmissions, open while one is on.

use super::Sound;

/// What opens the squelch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SquelchKind {
    /// Always open.
    Off,
    /// Open while the channel stands this many dB over its own noise.
    Snr { open_db: f64 },
    /// Open while this CTCSS tone, Hz, is on the channel.
    Tone { hz: f64 },
}

/// Whether the squelch lets the sound through, and why.
#[derive(Clone, Debug, PartialEq)]
pub enum SquelchState {
    Open(String),
    Closed(String),
}

/// How far under its threshold an open squelch holds, dB, so a signal on the
/// edge does not chop the sound.
const HYSTERESIS_DB: f64 = 3.0;
/// How long a closing squelch waits, so a word's pause or a short fade does
/// not cut the end off a sentence.
const HANG_S: f64 = 0.3;
/// How long opening or closing takes: a ramp, not a click.
const RAMP_S: f64 = 0.005;
/// Under this, dB over the noise, a channel holds nothing a carrier would:
/// on a mode with one, the transmission has ended.
const GONE_DB: f64 = 3.0;
/// How long it has to stay there for that: a signal fading to something
/// that moves dips under it many times a second and is back in less.
const GONE_S: f64 = 0.15;
/// How far over the noise a transmission stood, dB, for its carrier to be
/// missed on a tone squelch: one that never rose out of the noise is the
/// tone's to judge.
const STOOD_DB: f64 = 6.0;

/// The gate itself, block after block.
pub struct Squelch {
    kind: SquelchKind,
    open: bool,
    gain: f32,
    step: f32,
    hang: usize,
    quiet_for: usize,
    /// Whether the mode keeps a carrier on through a transmission, so the
    /// carrier gone is the transmission ended.
    carrier: bool,
    /// Samples for which that has been missing, and after which it has gone.
    missing_for: usize,
    gone_after: usize,
    /// Whether the carrier has stood clear of the noise since it opened.
    stood: bool,
    /// Samples in which a signal that comes back after closing need only
    /// reach the level it would have been held open at.
    back_within: usize,
}

impl Squelch {
    /// A squelch of `kind` for sound at `rate_hz`, closed until something
    /// opens it.
    pub fn new(kind: SquelchKind, rate_hz: f64) -> Self {
        let off = kind == SquelchKind::Off;
        Self {
            kind,
            open: off,
            gain: if off { 1.0 } else { 0.0 },
            step: (1.0 / (RAMP_S * rate_hz)).min(1.0) as f32,
            hang: (HANG_S * rate_hz).round() as usize,
            quiet_for: 0,
            carrier: false,
            missing_for: 0,
            gone_after: (GONE_S * rate_hz).round() as usize,
            stood: false,
            back_within: 0,
        }
    }

    /// The same squelch for a mode whose transmissions keep a carrier on
    /// (AM and FM): it closes [`GONE_S`] after the carrier has gone, rather
    /// than waiting out the hang a sideband's pauses between words need, or
    /// the half second a tone squelch takes to miss its tone.
    pub fn with_carrier(self) -> Self {
        Self {
            carrier: true,
            ..self
        }
    }

    /// What opens it.
    pub fn kind(&self) -> SquelchKind {
        self.kind
    }

    /// A new threshold or a new kind, taken over while it runs: whether it
    /// is open and where its ramp stands carry on, so moving it never clicks.
    pub fn set_kind(&mut self, kind: SquelchKind) {
        self.kind = kind;
    }

    /// Let `sound` through or silence it. `snr_db` is the channel over its
    /// own noise, when the noise could be measured.
    pub fn gate(&mut self, snr_db: Option<f64>, sound: &mut Sound) -> SquelchState {
        let (wanted, why) = self.judge(snr_db, sound.tone_hz);
        let n = sound.left.len();
        self.stood |= snr_db.is_some_and(|snr| snr >= STOOD_DB);
        self.missing_for = match snr_db {
            Some(snr) if self.carrier && snr < GONE_DB => self.missing_for + n,
            _ => 0,
        };
        let missed = self.missing_for >= self.gone_after;
        // A threshold set this low wants what is under it; a tone is still
        // read for half a second after it stopped.
        let gone = missed
            && match self.kind {
                SquelchKind::Off => false,
                SquelchKind::Snr { .. } => !wanted,
                SquelchKind::Tone { .. } => self.stood,
            };
        self.back_within = self.back_within.saturating_sub(n);
        if gone {
            if self.open {
                self.back_within = self.hang;
            }
            self.open = false;
        } else if wanted {
            (self.open, self.quiet_for) = (true, 0);
        } else if self.open {
            self.quiet_for += n;
            self.open = self.quiet_for < self.hang;
        }
        if !self.open && !wanted {
            self.stood = false;
        }
        let target = if self.open { 1.0 } else { 0.0 };
        for k in 0..n {
            self.gain = if self.gain < target {
                (self.gain + self.step).min(target)
            } else {
                (self.gain - self.step).max(target)
            };
            sound.left[k] *= self.gain;
            if let Some(r) = sound.right.get_mut(k) {
                *r *= self.gain;
            }
        }
        match (self.open, wanted && !gone) {
            (true, true) => SquelchState::Open(why),
            (true, false) => SquelchState::Open(format!("{why}; closing after {HANG_S} s")),
            (false, _) => SquelchState::Closed(why),
        }
    }

    /// Whether this block asks to be heard, and why.
    fn judge(&self, snr_db: Option<f64>, tone_hz: Option<f32>) -> (bool, String) {
        match self.kind {
            SquelchKind::Off => (true, "the squelch is off".to_string()),
            SquelchKind::Snr { open_db } => match snr_db {
                None => (
                    false,
                    "no noise measured beside the channel to judge it by".to_string(),
                ),
                Some(snr) if snr >= open_db => (
                    true,
                    format!("{snr:.1} dB over the noise, open from {open_db:.1}"),
                ),
                Some(snr)
                    if (self.open || self.back_within > 0) && snr >= open_db - HYSTERESIS_DB =>
                {
                    (
                        true,
                        format!(
                            "{snr:.1} dB over the noise, held open down to {:.1}",
                            open_db - HYSTERESIS_DB
                        ),
                    )
                }
                Some(snr) => (
                    false,
                    format!("{snr:.1} dB over the noise, under the {open_db:.1} it opens at"),
                ),
            },
            SquelchKind::Tone { hz } => match tone_hz {
                Some(tone) if (tone as f64 - hz).abs() < 0.5 => {
                    (true, format!("the {hz} Hz tone is on"))
                }
                Some(tone) => (false, format!("a {tone} Hz tone, not {hz} Hz")),
                None => (false, format!("no {hz} Hz tone")),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Channel, Deemphasis, Demodulator, ListenMode};
    use super::*;
    use num_complex::Complex;
    use std::f64::consts::TAU;

    const RATE: f64 = 48_000.0;

    /// A tenth of a second of steady sound at `level`.
    fn block(level: f32) -> Sound {
        let n = (RATE / 10.0) as usize;
        Sound {
            rate_hz: RATE,
            left: vec![level; n],
            right: vec![level; n],
            ..Sound::default()
        }
    }

    fn open(state: &SquelchState) -> bool {
        matches!(state, SquelchState::Open(_))
    }

    #[test]
    fn off_always_lets_the_sound_through() {
        let mut squelch = Squelch::new(SquelchKind::Off, RATE);
        let mut sound = block(0.5);
        assert!(open(&squelch.gate(None, &mut sound)));
        assert!(sound.left.iter().all(|&v| v == 0.5));
    }

    #[test]
    fn it_opens_over_its_threshold_and_holds_inside_its_hysteresis() {
        let mut squelch = Squelch::new(SquelchKind::Snr { open_db: 12.0 }, RATE);
        let mut quiet = block(0.5);
        assert!(!open(&squelch.gate(Some(5.0), &mut quiet)));
        assert!(
            quiet.left.iter().all(|&v| v == 0.0),
            "a closed squelch lets sound out"
        );
        for _ in 0..3 {
            let mut sound = block(0.5);
            assert!(open(&squelch.gate(Some(15.0), &mut sound)));
        }
        let mut last = block(0.5);
        assert!(open(&squelch.gate(Some(15.0), &mut last)));
        assert!(last.left.iter().all(|&v| v == 0.5));
        // 2 dB under the threshold: inside the hysteresis, still open.
        for _ in 0..10 {
            let mut sound = block(0.5);
            assert!(open(&squelch.gate(Some(10.0), &mut sound)));
        }
    }

    #[test]
    fn it_closes_only_after_its_hang_time() {
        let mut squelch = Squelch::new(SquelchKind::Snr { open_db: 12.0 }, RATE);
        squelch.gate(Some(20.0), &mut block(0.5));
        // A tenth of a second of fade does not close it...
        assert!(open(&squelch.gate(Some(0.0), &mut block(0.5))));
        // ...but half a second does.
        let states: Vec<_> = (0..5)
            .map(|_| squelch.gate(Some(0.0), &mut block(0.5)))
            .collect();
        assert!(!open(states.last().unwrap()));
        let mut after = block(0.5);
        squelch.gate(Some(0.0), &mut after);
        assert!(after.left.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn opening_and_closing_ramp_rather_than_click() {
        let mut squelch = Squelch::new(SquelchKind::Snr { open_db: 12.0 }, RATE);
        let mut heard = Vec::new();
        for snr in [0.0, 20.0, 20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
            let mut sound = block(0.5);
            squelch.gate(Some(snr), &mut sound);
            heard.extend_from_slice(&sound.left);
        }
        assert!(heard.contains(&0.5) && heard.last() == Some(&0.0));
        let step = heard
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        // A full swing spread over at least 5 ms.
        assert!(
            step <= 0.5 / (0.005 * RATE as f32) + 1e-6,
            "a step of {step}"
        );
    }

    #[test]
    fn with_no_noise_measured_it_stays_shut_and_says_why() {
        let mut squelch = Squelch::new(SquelchKind::Snr { open_db: 12.0 }, RATE);
        match squelch.gate(None, &mut block(0.5)) {
            SquelchState::Closed(why) => assert!(why.contains("noise"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn moving_the_threshold_while_it_runs_neither_clicks_nor_forgets() {
        let mut squelch = Squelch::new(SquelchKind::Snr { open_db: 12.0 }, RATE);
        let mut heard = Vec::new();
        let mut take = |squelch: &mut Squelch, snr: f64| {
            let mut sound = block(0.5);
            let state = squelch.gate(Some(snr), &mut sound);
            heard.extend_from_slice(&sound.left);
            state
        };
        assert!(open(&take(&mut squelch, 15.0)));
        // Raised over the signal: still open through the hang, then shut.
        squelch.set_kind(SquelchKind::Snr { open_db: 25.0 });
        assert_eq!(squelch.kind(), SquelchKind::Snr { open_db: 25.0 });
        assert!(open(&take(&mut squelch, 15.0)));
        let states: Vec<_> = (0..5).map(|_| take(&mut squelch, 15.0)).collect();
        assert!(!open(states.last().unwrap()));
        // Lowered under it again: open.
        squelch.set_kind(SquelchKind::Snr { open_db: 6.0 });
        assert!(open(&take(&mut squelch, 15.0)));
        // Turned off: open whatever the channel does.
        squelch.set_kind(SquelchKind::Off);
        assert!(open(&take(&mut squelch, -10.0)));
        let step = heard
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            step <= 0.5 / (0.005 * RATE as f32) + 1e-6,
            "a step of {step}"
        );
    }

    #[test]
    fn a_tone_squelch_opens_on_its_own_tone_only() {
        let mut ours = Squelch::new(SquelchKind::Tone { hz: 100.0 }, RATE);
        let mut theirs = Squelch::new(SquelchKind::Tone { hz: 88.5 }, RATE);
        let mut sound = block(0.5);
        sound.tone_hz = Some(100.0);
        assert!(open(&ours.gate(Some(30.0), &mut sound.clone())));
        assert!(!open(&theirs.gate(Some(30.0), &mut sound)));
        let mut silent = block(0.5);
        assert!(!open(
            &Squelch::new(SquelchKind::Tone { hz: 100.0 }, RATE).gate(Some(30.0), &mut silent)
        ));
    }

    /// On a mode with a carrier, the carrier gone is the over ended: the
    /// squelch closes on it, where waiting its hang out let 300 ms of the
    /// empty channel's noise through after every over. A dip that leaves
    /// the signal over the noise is still waited out.
    #[test]
    fn a_carrier_gone_closes_early_and_a_dip_still_hangs() {
        let kind = SquelchKind::Snr { open_db: 12.0 };
        let mut squelch = Squelch::new(kind, RATE).with_carrier();
        squelch.gate(Some(20.0), &mut block(0.5));
        assert!(open(&squelch.gate(Some(6.0), &mut block(0.5))));
        squelch.gate(Some(20.0), &mut block(0.5));
        assert!(open(&squelch.gate(Some(0.5), &mut block(0.5))));
        let mut gone = block(0.5);
        assert!(!open(&squelch.gate(Some(0.5), &mut gone)));
        let ramp = (RAMP_S * RATE).ceil() as usize;
        assert!(gone.left[ramp..].iter().all(|&v| v == 0.0));
        // Without a carrier, a pause in the words is noise alone too.
        let mut words = Squelch::new(kind, RATE);
        words.gate(Some(20.0), &mut block(0.5));
        assert!(open(&words.gate(Some(0.5), &mut block(0.5))));
    }

    /// A carrier fading as it does to something that moves (Rayleigh, `hz`
    /// its rate), `snr_db` over the noise on average and gone after
    /// `seconds`, through `mode`'s chain 13 ms at a time: the share of the
    /// over that is shut out once it has opened, how many times the squelch
    /// closed on it, and how long it stayed open after, seconds.
    fn faded(
        mode: ListenMode,
        hz: f64,
        snr_db: f64,
        seconds: f64,
        squelch: Squelch,
    ) -> (f64, usize, f64) {
        let (rate, width) = (240_000.0, mode.default_bandwidth_hz());
        let n = (rate * (seconds + 1.0)) as usize;
        let noise = 1e-4 * 10f64.powf(-snr_db / 10.0) * rate / width;
        let mut iq = monas_dsp::testkit::Rng::new(8).noise(n, noise);
        // Waves from all round it, each with its own Doppler shift.
        for (k, z) in iq.iter_mut().take((seconds * rate) as usize).enumerate() {
            let t = k as f64 / rate;
            let mut path = Complex::new(0.0f64, 0.0);
            for w in 0..8 {
                let w = f64::from(w);
                let doppler = hz * (TAU * (w + 0.37) / 8.0).cos();
                path += Complex::from_polar(1.0 / 8f64.sqrt(), TAU * doppler * t + w * w * 1.9);
            }
            let path = if hz > 0.0 {
                path
            } else {
                Complex::new(1.0, 0.0)
            };
            let at = path * Complex::from_polar(0.01, TAU * (20_000.0 * t).fract());
            *z += Complex::new(at.re as f32, at.im as f32);
        }
        let mut channel = Channel::new(rate, 20_000.0, mode, width).unwrap();
        let mut demod = Demodulator::new(mode, channel.rate_hz(), width, Deemphasis::Us50).unwrap();
        let (mut squelch, mut narrow, mut sound) = (squelch, Vec::new(), Sound::default());
        let (mut opened, mut was, mut closed, mut shut, mut of, mut tail) =
            (false, false, 0, 0, 0, 0.0);
        let block = 3_120;
        for (b, iq) in iq.chunks(block).enumerate() {
            channel.process(iq, &mut narrow);
            demod.process(&narrow, &mut sound);
            let now = open(&squelch.gate(channel.level().map(|l| l.snr_db), &mut sound));
            let end = ((b + 1) * block) as f64 / rate;
            if end <= seconds {
                opened |= now;
                of += usize::from(opened);
                shut += usize::from(opened && !now);
                closed += usize::from(was && !now);
            } else if now {
                tail = end - seconds;
            }
            was = now;
        }
        (shut as f64 / of.max(1) as f64, closed, tail)
    }

    /// A fading signal is not chopped: closing on the first reading under
    /// 3 dB shut out 12 % of the first over here and 32 % of the second,
    /// which the hang alone heard whole. Gone for good, it still closes in
    /// well under the hang's 300 ms.
    #[test]
    fn a_fading_carrier_is_not_chopped() {
        for (mode, hz, snr_db) in [
            (ListenMode::Nfm, 3.0, 15.0),
            (ListenMode::Nfm, 8.0, 10.0),
            (ListenMode::Am, 3.0, 20.0),
        ] {
            let rate = mode.channel_rate_hz();
            let squelch = Squelch::new(SquelchKind::Snr { open_db: 12.0 }, rate).with_carrier();
            let (shut, closed, tail) = faded(mode, hz, snr_db, 12.0, squelch);
            let what = format!("{mode:?} {hz} Hz {snr_db} dB");
            assert!(
                shut < 0.01,
                "{what}: {:.1} % shut, {closed} times",
                100.0 * shut
            );
            assert!(tail < 0.2, "{what}: open {tail:.2} s after the over");
        }
    }

    /// A tone is still read for half a second after it stopped; the carrier
    /// gone closes a tone squelch before that. A signal whose carrier never
    /// stood clear of the noise is left to its tone.
    #[test]
    fn a_tone_squelch_closes_with_the_carrier_too() {
        let toned = || Sound {
            tone_hz: Some(88.5),
            ..block(0.5)
        };
        let new = || Squelch::new(SquelchKind::Tone { hz: 88.5 }, RATE).with_carrier();
        let mut squelch = new();
        assert!(open(&squelch.gate(Some(20.0), &mut toned())));
        assert!(open(&squelch.gate(Some(0.0), &mut toned())));
        assert!(!open(&squelch.gate(Some(0.0), &mut toned())));
        assert!(!open(&squelch.gate(Some(0.0), &mut toned())));
        // Back on the air: open at once.
        assert!(open(&squelch.gate(Some(20.0), &mut toned())));
        // Ended, the tone no longer read, and a weak one with the tone on.
        for _ in 0..8 {
            squelch.gate(Some(0.0), &mut block(0.5));
        }
        for _ in 0..8 {
            assert!(open(&squelch.gate(Some(2.0), &mut toned())));
        }
    }
}

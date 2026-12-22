// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The path a checked DSSS frame came through, across the band, and how far
//! one such path is from another.
//!
//! **Every symbol is a sounding.** A frame whose FCS passed says exactly
//! which symbols were sent, each the same eleven chips turned by a known
//! quarter turn. Taken off two thousand of them, what is left is one pulse:
//! the chips through the transmitter's filter, the path and ours. The air
//! cannot tell the three apart, so the response is all three, and only what
//! changes between two frames of one transmitter can be the path's.
//!
//! **A symbol's tail lies in the next.** Averaged alone, a symbol takes its
//! neighbours' tails for its own, by an amount that depends on the data. So
//! each part of a frame is solved for three symbols at once: 60 samples of
//! pulse, 3 us.
//!
//! **The two clocks drift apart through the frame**, and the pulse with
//! them. The drift is taken from the carrier, which needs the transmitter's
//! chips and carrier to come from one crystal, as SERVICE says (16.2.3.5),
//! and our radio's tuning and sampling to do so as well. That holds for the
//! HackRF it was tried on (with the drift's sign turned, the parts of a
//! frame agree 15 dB worse); it has not been checked on other radios.
//!
//! **The noise is the frame's own**, from how far its parts disagree. A
//! carrier that wavers within the frame counts as noise too: a transmitter
//! with a poor one has its changes understated, not invented.
//!
//! What 14 MHz of tones cannot do: echoes less than about 70 ns apart are
//! one here.
//! No delay is read from a response.

use num_complex::Complex;

use super::chips::{BARKER, SYMBOL};
use super::payload::{self, Data};
use super::receive::{despread, Read};
use monas_dsp::uncertainty::Uncertain;

/// Tones a third of a megahertz apart from -7 to +7 MHz, without DC, where
/// the radio's own is. Past 7 MHz the chips' spectrum falls away and the
/// channel filters begin.
pub const TONES: usize = 42;

/// Samples of pulse solved for: a symbol and one either side.
const PULSE: usize = 3 * SYMBOL;

/// Symbols a part has: 64 us, in which 50 ppm drifts a sixteenth of a
/// sample. The drift inside a part is not taken off, and passes for noise:
/// at 256 symbols and 50 ppm that was twice the noise of a strong frame.
const PART: usize = 64;

/// The fewest parts whose disagreement is taken for the noise.
const PARTS_MIN: usize = 16;

/// The least share of its symbols a part's equations may stand on. Where
/// every symbol turns alike, as a scrambler stuck in a run of like octets
/// makes them, the three neighbours cannot be told apart and it is zero.
const PIVOT_MIN: f64 = 0.5;

/// Symbols in a piece the carrier's phase is read over. A carrier up to 31
/// kHz off is followed from one to the next, far more than a SYNC's reading
/// of it is off by; and that however long the frame is.
const PIECE: usize = 16;

/// A tone with more than this left on it by noise, in dB, has no level.
const LEVEL_SIGMA_MAX: f64 = 3.0;

/// Tone `i`'s place against the channel's centre, in hertz.
pub fn tone_hz(i: usize) -> f64 {
    let k = i as i32 - TONES as i32 / 2;
    f64::from(if k < 0 { k } else { k + 1 }) * 20e6 / PULSE as f64
}

/// What a frame came through.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// The transmitter's filter, the path and ours, as one, with the chips'
    /// own spectrum still in it; up to a phase and a delay no receiver can
    /// know.
    pub tones: [Complex<f64>; TONES],
    /// The variance noise leaves on each tone, the same for all.
    pub variance: f64,
}

/// Why a frame gives no response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its carrier and its chips come from two oscillators, so its drift
    /// cannot be taken from its carrier.
    ClocksNotLocked,
    /// Too few parts that could be solved to know its noise by: a short
    /// frame, or one whose symbols hardly vary.
    TooFewParts,
    /// What came of it is no number, or has no power or no noise: no signal
    /// was there, or the tuning given is none.
    Unusable,
}

/// The response `frame`, read as `data`, came through, our tuning at
/// `centre_hz`. `None` unless `samples`, which start at stream pair
/// `first_pair`, hold the stretch [`payload::needs`] gives and `data` has as
/// many symbols as `frame`.
pub fn estimate(
    samples: &[Complex<f32>],
    first_pair: u64,
    frame: &Read,
    data: &Data,
    centre_hz: f64,
) -> Option<Result<Response, Refused>> {
    let (from, len) = payload::needs(frame)?;
    let held = usize::try_from(from.checked_sub(first_pair)?).ok()?;
    let x = samples.get(held..held.checked_add(len)?)?;
    if !frame.header.ok()?.locked {
        return Some(Err(Refused::ClocksNotLocked));
    }
    if !(centre_hz.is_finite() && centre_hz > 0.0) {
        return Some(Err(Refused::Unusable));
    }
    let (symbols, margin) = payload::lead_and_psdu(frame)?;
    if data.quarters.len() != symbols {
        return None;
    }
    // The first symbol and the last have only one neighbour each.
    let parts = symbols.saturating_sub(2) / PART;
    if parts < PARTS_MIN {
        return Some(Err(Refused::TooFewParts));
    }

    // Where symbol k starts, and how far its true start is past that whole
    // sample: a fast clock's symbols come early.
    let fast = frame.offset_hz.value() / centre_hz;
    let walked = |k: f64| -fast * SYMBOL as f64 * k;
    let start = |k: usize, walk: f64| {
        let at = (margin + SYMBOL * k) as f64 + walk.round();
        (at.max(0.0) as usize).min(x.len() - SYMBOL)
    };
    let sent = |k: usize| QUARTER[data.quarters[k] as usize & 3];

    // The carrier over the whole frame: the SYNC's own reading is off
    // by tens of hertz in a strong one and by a kilohertz in a weak one,
    // which over 2 ms is up to two turns.
    // Each symbol at the time its samples were taken: 25 ppm off, a
    // microsecond a symbol would be wrong by 1.5 Hz.
    let bare: Vec<(f64, Complex<f64>)> = (0..symbols)
        .map(|k| {
            let at = start(k, walked(k as f64));
            (at as f64 / 20e6, despread(x, at, 0).0 * sent(k).conj())
        })
        .collect();
    let mut offset_hz = frame.offset_hz.value();
    for _ in 0..3 {
        offset_hz += carrier_left(&bare, offset_hz);
    }
    let step = -std::f64::consts::TAU * offset_hz / 20e6;

    let fft = rustfft::FftPlanner::new().plan_fft_forward(PULSE);
    let mut heard = Vec::with_capacity(parts);
    for p in 0..parts {
        let first = 1 + p * (symbols - 2) / parts;
        let last = 1 + (p + 1) * (symbols - 2) / parts;
        let walk = walked((first + last) as f64 / 2.0);
        // The normal equations of `sample = sum over the three symbols of
        // symbol x its piece of the pulse`.
        let mut normal = [[Complex::default(); 3]; 3];
        let mut right = [[Complex::default(); SYMBOL]; 3];
        for k in first..last {
            // The next symbol's lead, this one, the last one's tail: the
            // pulse in the order of time.
            let row = [sent(k + 1), sent(k), sent(k - 1)];
            let at = start(k, walk);
            for (i, a) in row.iter().enumerate() {
                for (j, b) in row.iter().enumerate() {
                    normal[i][j] += a.conj() * b;
                }
            }
            for (n, z) in x[at..at + SYMBOL].iter().enumerate() {
                let z = Complex::new(z.re as f64, z.im as f64)
                    * Complex::from_polar(1.0, step * (at + n) as f64);
                for (r, a) in right.iter_mut().zip(&row) {
                    r[n] += a.conj() * z;
                }
            }
        }
        if !solve(&mut normal, &mut right, PIVOT_MIN * (last - first) as f64) {
            continue;
        }
        let mut pulse: Vec<Complex<f64>> = right.into_iter().flatten().collect();
        fft.process(&mut pulse);
        // Back by what of the drift the whole samples left.
        let late = (walk - walk.round()) / 20e6;
        heard.push(std::array::from_fn::<_, TONES, _>(|i| {
            let k = (tone_hz(i) * PULSE as f64 / 20e6).round() as i32;
            pulse[k.rem_euclid(PULSE as i32) as usize]
                * Complex::from_polar(1.0, std::f64::consts::TAU * tone_hz(i) * late)
        }));
    }
    if heard.len() < PARTS_MIN {
        return Some(Err(Refused::TooFewParts));
    }
    let n = heard.len() as f64;
    let tones: [Complex<f64>; TONES] =
        std::array::from_fn(|i| heard.iter().map(|h| h[i]).sum::<Complex<f64>>() / n);
    let apart: f64 = heard
        .iter()
        .flat_map(|h| h.iter().zip(&tones))
        .map(|(z, mean)| (z - mean).norm_sqr())
        .sum();
    let response = Response {
        tones,
        variance: apart / (n - 1.0) / n / TONES as f64,
    };
    let sound = |x: f64| x.is_finite() && x > 0.0;
    Some(if sound(response.power()) && sound(response.variance) {
        Ok(response)
    } else {
        Err(Refused::Unusable)
    })
}

/// A symbol's phase, by its quarter turns.
const QUARTER: [Complex<f64>; 4] = [
    Complex::new(1.0, 0.0),
    Complex::new(0.0, 1.0),
    Complex::new(-1.0, 0.0),
    Complex::new(0.0, -1.0),
];

/// What is left of the carrier, in hertz, in symbols whose own phases are
/// off, each with its time in seconds, once `offset_hz` is taken off too:
/// the slope of their phase, a line through sums of [`PIECE`] of them.
fn carrier_left(bare: &[(f64, Complex<f64>)], offset_hz: f64) -> f64 {
    let turn = -std::f64::consts::TAU * offset_hz;
    let (mut last, mut phase) = (0.0, 0.0);
    let points: Vec<(f64, f64)> = bare
        .chunks(PIECE)
        .map(|piece| {
            let sum: Complex<f64> = piece
                .iter()
                .map(|(t, z)| z * Complex::from_polar(1.0, turn * t))
                .sum();
            let now = sum.arg();
            let by = now - last;
            phase += by - std::f64::consts::TAU * (by / std::f64::consts::TAU).round();
            last = now;
            let mid = piece.iter().map(|(t, _)| t).sum::<f64>() / piece.len() as f64;
            (mid, phase)
        })
        .collect();
    let n = points.len() as f64;
    let (t, a) = points
        .iter()
        .fold((0.0, 0.0), |(t, a), p| (t + p.0 / n, a + p.1 / n));
    let (up, across) = points.iter().fold((0.0, 0.0), |(up, across), p| {
        (up + (p.0 - t) * (p.1 - a), across + (p.0 - t).powi(2))
    });
    up / across / std::f64::consts::TAU
}

/// `right` turned into the solution of `normal x = right`; false, and
/// `right` spoilt, if a pivot is under `least`: the unknowns cannot be told
/// apart, whichever is taken first.
fn solve(
    normal: &mut [[Complex<f64>; 3]; 3],
    right: &mut [[Complex<f64>; SYMBOL]; 3],
    least: f64,
) -> bool {
    for i in 0..3 {
        let (row, known) = (normal[i], right[i]);
        if row[i].re < least {
            return false;
        }
        for j in (0..3).filter(|&j| j != i) {
            let by = normal[j][i] / row[i];
            for (z, a) in normal[j].iter_mut().zip(&row) {
                *z -= by * a;
            }
            for (z, a) in right[j].iter_mut().zip(&known) {
                *z -= by * a;
            }
        }
    }
    for i in 0..3 {
        let by = normal[i][i];
        right[i].iter_mut().for_each(|z| *z /= by);
    }
    true
}

/// The amplitude the chips themselves have at `hz`: eleven of them in the
/// Barker order (15.4.4.4), each a square 1/11 us long.
fn chips_at(hz: f64) -> f64 {
    let turn = -std::f64::consts::TAU * hz / 11e6;
    let order: Complex<f64> = BARKER
        .iter()
        .enumerate()
        .map(|(c, chip)| Complex::from_polar(*chip, turn * c as f64))
        .sum();
    let half = turn / 2.0;
    order.norm() * if half == 0.0 { 1.0 } else { half.sin() / half }
}

impl Response {
    /// The mean of `all`, each laid on `on` first, as [`change`] lays it: two
    /// frames' phase and delay are never comparable. `None` where there is
    /// none, or one that is no number.
    pub fn mean(on: &Response, all: &[Response]) -> Option<Response> {
        let mut tones = [Complex::default(); TONES];
        let mut variance = 0.0;
        for r in all {
            let (laid, gain) = lay(on, r);
            for (sum, z) in tones.iter_mut().zip(laid) {
                *sum += z;
            }
            variance += gain * r.variance;
        }
        let n = all.len() as f64;
        let mean = Response {
            tones: tones.map(|z| z / n),
            variance: variance / (n * n),
        };
        (mean.power().is_finite() && mean.variance.is_finite()).then_some(mean)
    }

    fn power(&self) -> f64 {
        self.tones.iter().map(|z| z.norm_sqr()).sum()
    }

    /// The tones' mean power over the noise on them, in dB.
    pub fn tone_snr_db(&self) -> f64 {
        10.0 * (self.power() / TONES as f64 / self.variance).log10()
    }

    /// Each tone's level in dB against the mean of them, the chips' own
    /// spectrum divided out: the two filters and the path. `None` where
    /// noise leaves more than 3 dB on it.
    pub fn levels(&self) -> [Option<Uncertain>; TONES] {
        let read: [Option<(f64, f64)>; TONES] = std::array::from_fn(|i| {
            let level = self.tones[i].norm();
            // Half a complex tone's variance lies along it.
            let sigma = 20.0 / std::f64::consts::LN_10 * (self.variance / 2.0).sqrt() / level;
            (sigma <= LEVEL_SIGMA_MAX).then(|| (level / chips_at(tone_hz(i)), sigma))
        });
        let count = read.iter().flatten().count() as f64;
        let mean = read.iter().flatten().map(|(a, _)| a * a).sum::<f64>() / count;
        read.map(|r| {
            r.map(|(a, sigma)| Uncertain::from_sigma(10.0 * (a * a / mean).log10(), sigma))
        })
    }
}

/// How far one response is from another, both as shares of the first one's
/// power.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub power: f64,
    /// What the noise of the two alone would give, on average.
    pub noise: f64,
}

impl Change {
    /// The change in units of what noise alone would give: about one for a
    /// path that stayed.
    pub fn over_noise(&self) -> f64 {
        self.power / self.noise
    }
}

/// How far `to` is from `from`, once it is laid on it by the one gain, phase
/// and delay that fit best. A path that only grew weaker is therefore no
/// change, and neither is a frame begun a little later: two frames'
/// phase and delay are never comparable, and their level is another reading.
/// `None` where either has no power, no noise is known, or a tone is no
/// number.
pub fn change(from: &Response, to: &Response) -> Option<Change> {
    let (laid, gain) = lay(from, to);
    let power = from.power();
    let apart: f64 = from
        .tones
        .iter()
        .zip(&laid)
        .map(|(a, b)| (a - b).norm_sqr())
        .sum();
    // The gain and phase take one complex freedom of the tones', the delay
    // half of one.
    let free = TONES as f64 - 1.5;
    let change = Change {
        power: apart / power,
        noise: free * (from.variance + gain * to.variance) / power,
    };
    (change.power.is_finite() && change.noise.is_finite() && change.noise > 0.0).then_some(change)
}

/// How much stronger or weaker `to` is than `from` on each tone, in dB, once
/// laid on it as [`change`] lays it. `None` where noise leaves more than 3 dB.
pub fn difference(from: &Response, to: &Response) -> [Option<Uncertain>; TONES] {
    let (laid, gain) = lay(from, to);
    std::array::from_fn(|i| {
        let (a, b) = (from.tones[i].norm_sqr(), laid[i].norm_sqr());
        // Half of each complex tone's variance lies along it.
        let share = (from.variance / a + gain * to.variance / b) / 2.0;
        let sigma = 20.0 / std::f64::consts::LN_10 * share.sqrt();
        let level = 10.0 * (b / a).log10();
        (level.is_finite() && sigma <= LEVEL_SIGMA_MAX).then(|| Uncertain::from_sigma(level, sigma))
    })
}

/// `to`'s tones laid on `from`'s by the best gain, phase and delay, and the
/// power gain that took.
fn lay(from: &Response, to: &Response) -> ([Complex<f64>; TONES], f64) {
    let both: [Complex<f64>; TONES] = std::array::from_fn(|i| to.tones[i].conj() * from.tones[i]);
    // Tone i turned by a delay of `ns`: the match is the sum of them.
    let turned = |ns: f64, i: usize| {
        Complex::from_polar(1.0, std::f64::consts::TAU * tone_hz(i) * ns * 1e-9)
    };
    let fit = |ns: f64| -> Complex<f64> {
        both.iter()
            .enumerate()
            .map(|(i, z)| z * turned(ns, i).conj())
            .sum()
    };
    // Over 600 ns either way, twelve samples, then finer about the best.
    let mut best = (0.0, f64::NEG_INFINITY);
    let mut look = |centre: f64, step: f64, steps: i32| {
        for k in -steps..=steps {
            let ns = centre + step * f64::from(k);
            let score = fit(ns).norm_sqr();
            if score > best.1 {
                best = (ns, score);
            }
        }
        best.0
    };
    let mut ns = look(0.0, 5.0, 120);
    for step in [1.0, 0.2, 0.04, 0.01] {
        ns = look(ns, step, 5);
    }
    let own: f64 = to.tones.iter().map(|z| z.norm_sqr()).sum();
    let gain = fit(ns) / own;
    let laid = std::array::from_fn(|i| to.tones[i] * turned(ns, i) * gain);
    (laid, gain.norm_sqr())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsss::header::{Header, Preamble, Rate};
    use crate::dsss::payload;
    use crate::dsss::receive::{examine, SyncDetector, Verdict};
    use crate::dsss::transmit::{frame_of, quarters_of, with_fcs};
    use monas_dsp::testkit::Rng;

    const CENTRE: f64 = 2.462e9;

    /// A clean frame of `n` octets, a sample a mean power of one.
    fn clean(n: usize, rate: Rate, seed: u64) -> Vec<Complex<f64>> {
        let mut rng = Rng::new(seed);
        let mpdu: Vec<u8> = (0..n - 4).map(|_| rng.next_u64() as u8).collect();
        let f = frame_of(Preamble::Long, rate, &with_fcs(&mpdu), 4);
        let power = f.iter().map(|z| z.norm_sqr()).sum::<f64>() / f.len() as f64;
        f.iter().map(|z| z / power.sqrt()).collect()
    }

    /// `f` and an echo of it `late` samples after.
    fn echoed(f: &[Complex<f64>], late: usize, echo: Complex<f64>) -> Vec<Complex<f64>> {
        (0..f.len() + late)
            .map(|n| {
                let direct = f.get(n).copied().unwrap_or_default();
                let after = n.checked_sub(late).and_then(|m| f.get(m)).copied();
                direct + echo * after.unwrap_or_default()
            })
            .collect()
    }

    /// `f` from a transmitter whose one crystal is `ppm` fast: its chips
    /// come sooner and its carrier sits higher, by the same share.
    fn from_a_clock(f: &[Complex<f64>], ppm: f64) -> Vec<Complex<f64>> {
        let turn = std::f64::consts::TAU * CENTRE * ppm * 1e-6 / 20e6;
        // Between samples by a windowed sinc 48 long: flat to a hundredth
        // of a decibel over the tones, where a straight line would not be.
        let half = 24i64;
        (0..f.len())
            .map(|n| {
                let at = n as f64 * (1.0 + ppm * 1e-6);
                let near = at.floor() as i64;
                let z: Complex<f64> = (near - half + 1..=near + half)
                    .filter_map(|i| {
                        let u = at - i as f64;
                        let pi = std::f64::consts::PI;
                        let sinc = if u == 0.0 {
                            1.0
                        } else {
                            (pi * u).sin() / (pi * u)
                        };
                        let window = (pi * u / (2.0 * half as f64)).cos().powi(2);
                        Some(f.get(usize::try_from(i).ok()?)? * sinc * window)
                    })
                    .sum();
                z * Complex::from_polar(1.0, turn * n as f64)
            })
            .collect()
    }

    /// On the air, 700 samples into noise `snr_db` below it a sample.
    fn sent(f: &[Complex<f64>], snr_db: f64, seed: u64) -> Vec<Complex<f32>> {
        let mut x = Rng::new(seed).noise(f.len() + 6_000, 10f64.powf(-snr_db / 10.0));
        for (o, z) in x[700..].iter_mut().zip(f) {
            *o += Complex::new(z.re as f32, z.im as f32);
        }
        x
    }

    fn read(x: &[Complex<f32>]) -> (Read, Data) {
        let mut d = SyncDetector::new();
        let found = x
            .chunks(4096)
            .enumerate()
            .flat_map(|(i, b)| d.push((i * 4096) as u64, b))
            .next()
            .expect("a SYNC");
        let Some(Verdict::Frame(r)) = examine(x, 0, &found) else {
            panic!("no header");
        };
        let data = payload::read(x, 0, &r).expect("held").expect("FCS");
        (r, data)
    }

    /// Received whole, as the chain does it.
    fn heard(f: &[Complex<f64>], snr_db: f64, seed: u64) -> Response {
        let x = sent(f, snr_db, seed);
        let (r, data) = read(&x);
        estimate(&x, 0, &r, &data, CENTRE)
            .expect("held")
            .expect("not refused")
    }

    /// `r` as a further tap `late_ns` after the first would make it.
    fn with_tap(r: &Response, late_ns: f64, echo: Complex<f64>) -> Response {
        let tones = std::array::from_fn(|i| {
            let turn = -std::f64::consts::TAU * tone_hz(i) * late_ns * 1e-9;
            r.tones[i] * (1.0 + echo * Complex::from_polar(1.0, turn))
        });
        Response { tones, ..*r }
    }

    fn median(mut v: Vec<f64>) -> f64 {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    }

    /// An echo 250 ns late at half the amplitude: what it does to every
    /// tone is what it should, within what noise allows.
    #[test]
    fn an_echo_is_recovered_on_every_tone() {
        let f = clean(270, Rate::M1, 1);
        let echo = Complex::from_polar(0.5, 1.0);
        let want = with_tap(&heard(&f, 20.0, 2), 250.0, echo);
        let got = heard(&echoed(&f, 5, echo), 20.0, 3);
        let (laid, gain) = lay(&got, &want);
        let sigma = (got.variance + gain * want.variance * 2.25).sqrt();
        for i in 0..TONES {
            let off = (got.tones[i] - laid[i]).norm();
            assert!(off < 4.0 * sigma, "tone {i}: {off} against {sigma}");
        }
        // And the echo is there to be found: 9.5 dB between its best and worst.
        let c = change(&heard(&f, 20.0, 4), &got).unwrap();
        assert!(c.power > 0.05, "{c:?}");
    }

    /// The scatter of each tone over many frames is the variance each frame
    /// states of itself.
    #[test]
    fn the_variance_is_the_noises() {
        let f = clean(270, Rate::M1, 5);
        let first = heard(&f, 40.0, 6);
        let all: Vec<Response> = (0..60).map(|i| heard(&f, 10.0, 100 + i)).collect();
        let laid: Vec<_> = all.iter().map(|r| lay(&first, r)).collect();
        let n = all.len() as f64;
        let mut scatter = 0.0;
        for i in 0..TONES {
            let mean = laid.iter().map(|(t, _)| t[i]).sum::<Complex<f64>>() / n;
            let var = laid
                .iter()
                .map(|(t, _)| (t[i] - mean).norm_sqr())
                .sum::<f64>()
                / (n - 1.0);
            scatter += var / TONES as f64;
        }
        let stated = all
            .iter()
            .zip(&laid)
            .map(|(r, (_, gain))| r.variance * gain)
            .sum::<f64>()
            / n;
        let ratio = scatter / stated;
        assert!((0.8..1.25).contains(&ratio), "{ratio}");
    }

    /// A crystal 25 ppm off either way slides the chips four samples over a
    /// frame of 8 ms, and none of that is the path's; nor does it pass for
    /// noise, which would hide it.
    #[test]
    fn a_clocks_drift_is_not_the_path() {
        let f = clean(1_000, Rate::M1, 7);
        let still = heard(&from_a_clock(&f, 0.0), 25.0, 8);
        for (ppm, seed) in [(25.0, 9), (-25.0, 10)] {
            let moved = heard(&from_a_clock(&f, ppm), 25.0, seed);
            let noise = moved.variance / still.variance;
            assert!((0.7..1.4).contains(&noise), "{ppm} ppm: {noise}");
            for (i, pair) in still.levels().iter().zip(moved.levels()).enumerate() {
                let (Some(a), Some(b)) = pair else {
                    panic!("tone {i} not vouched for at 25 dB");
                };
                let sigma = a.sigma().hypot(b.sigma());
                let off = (a.value() - b.value()).abs();
                assert!(off < 4.0 * sigma, "{ppm} ppm, tone {i}: {off} dB, {sigma}");
            }
        }
    }

    #[test]
    fn a_flat_path_reads_flat() {
        let levels = heard(&clean(270, Rate::M1, 11), 30.0, 12).levels();
        for (i, l) in levels.iter().enumerate() {
            let l = l.expect("vouched for at 30 dB").value();
            assert!(l.abs() < 1.0, "tone {i}: {l} dB");
        }
        assert!((0..TONES).all(|i| tone_hz(i).abs() > 3e5));
        assert_eq!((tone_hz(0), tone_hz(TONES - 1)), (-7e6, 7e6));
    }

    /// Where the noise leaves more than 3 dB on a tone, there is no level.
    #[test]
    fn a_tone_lost_in_noise_has_no_level() {
        let mut r = heard(&clean(270, Rate::M1, 13), 20.0, 14);
        assert!(r.levels().iter().all(Option::is_some));
        r.tones[5] *= 1e-3;
        let levels = r.levels();
        assert!(levels[5].is_none());
        assert_eq!(levels.iter().flatten().count(), TONES - 1);
    }

    #[test]
    fn what_it_cannot_vouch_for_is_refused() {
        let x = sent(&clean(270, Rate::M1, 15), 20.0, 16);
        let (r, data) = read(&x);
        assert!(matches!(estimate(&x, 0, &r, &data, CENTRE), Some(Ok(_))));
        let loose = Read {
            header: r.header.map(|h| Header { locked: false, ..h }),
            ..r
        };
        assert_eq!(
            estimate(&x, 0, &loose, &data, CENTRE),
            Some(Err(Refused::ClocksNotLocked))
        );
        let (from, len) = payload::needs(&r).expect("read");
        let held = &x[from as usize..from as usize + len];
        assert!(estimate(held, from, &r, &data, CENTRE).is_some());
        assert_eq!(estimate(&held[..len - 1], from, &r, &data, CENTRE), None);

        let x = sent(&clean(60, Rate::M1, 17), 20.0, 18);
        let (r, data) = read(&x);
        assert_eq!(
            estimate(&x, 0, &r, &data, CENTRE),
            Some(Err(Refused::TooFewParts))
        );
    }

    #[test]
    fn noise_alone_reads_as_noise() {
        let f = clean(270, Rate::M1, 19);
        for snr in [5.0, 10.0, 20.0] {
            let over = (0..60)
                .map(|i| {
                    let (a, b) = (1_000 + 2 * i, 1_001 + 2 * i);
                    change(&heard(&f, snr, a), &heard(&f, snr, b))
                        .unwrap()
                        .over_noise()
                })
                .collect();
            let m = median(over);
            assert!((0.8..1.25).contains(&m), "{snr} dB: {m}");
        }
    }

    #[test]
    fn a_level_phase_or_delay_is_no_change() {
        let f = clean(270, Rate::M1, 20);
        let (a, b) = (heard(&f, 20.0, 21), heard(&f, 20.0, 22));
        for late_ns in [30.0, -430.0, 430.0] {
            let mut b = b.clone();
            for (i, z) in b.tones.iter_mut().enumerate() {
                let turn = 2.0 - std::f64::consts::TAU * tone_hz(i) * late_ns * 1e-9;
                *z *= Complex::from_polar(0.5, turn);
            }
            b.variance *= 0.25;
            let over = change(&a, &b).unwrap().over_noise();
            assert!(over < 1.5, "{late_ns} ns: {over}");
        }
    }

    #[test]
    fn two_lengths_and_rates_of_one_path_agree() {
        let echo = Complex::from_polar(0.4, 2.0);
        let through = |n, rate, seed| heard(&echoed(&clean(n, rate, seed), 3, echo), 20.0, seed);
        let one = through(270, Rate::M1, 23);
        for other in [through(1_000, Rate::M1, 24), through(270, Rate::M2, 25)] {
            let over = change(&one, &other).unwrap().over_noise();
            assert!(over < 1.5, "{over}");
        }
    }

    /// An echo a fifth as strong whose phase turns by a half, as a
    /// reflector moving a quarter wave away makes it.
    #[test]
    fn an_echo_that_turns_is_a_change() {
        let f = clean(270, Rate::M1, 26);
        let bare = heard(&f, 40.0, 27);
        let echo = Complex::from_polar(0.2, 0.7);
        let want = change(&with_tap(&bare, 50.0, echo), &with_tap(&bare, 50.0, -echo))
            .unwrap()
            .power;
        let got = change(
            &heard(&echoed(&f, 1, echo), 40.0, 28),
            &heard(&echoed(&f, 1, -echo), 40.0, 29),
        )
        .unwrap();
        assert!((got.power / want - 1.0).abs() < 0.2, "{got:?} for {want}");
        assert!(got.over_noise() > 10.0, "{got:?}");
    }

    /// A frame whose scrambler stood still through a run of zero octets:
    /// seven like bits before such a run keep every symbol after them the
    /// same. `zeros` octets of it, in a frame of 270.
    fn stuck(zeros: usize) -> Vec<Complex<f64>> {
        (0..4_000)
            .find_map(|seed| {
                let mut rng = Rng::new(seed);
                let mut mpdu: Vec<u8> = (0..266).map(|_| rng.next_u64() as u8).collect();
                mpdu[90..90 + zeros].fill(0);
                let psdu = with_fcs(&mpdu);
                let q = quarters_of(Preamble::Long, Rate::M1, &psdu);
                let turns: Vec<u8> = q.windows(2).map(|w| (w[1] + 4 - w[0]) & 3).collect();
                let run = turns.chunk_by(|a, b| a == b).map(<[u8]>::len).max();
                (run >= Some(8 * zeros - 8)).then(|| {
                    let f = frame_of(Preamble::Long, Rate::M1, &psdu, 4);
                    let power = f.iter().map(|z| z.norm_sqr()).sum::<f64>() / f.len() as f64;
                    f.iter().map(|z| z / power.sqrt()).collect()
                })
            })
            .expect("one seed in 64 does it")
    }

    /// Where every symbol turns alike, three neighbours cannot be told
    /// apart. Real beacons have such runs: the rest of the frame is used,
    /// and a frame with too little rest is refused.
    #[test]
    fn a_run_of_like_symbols_is_left_out() {
        let plain = heard(&clean(270, Rate::M1, 30), 20.0, 31);
        for zeros in [13, 16, 40] {
            let r = heard(&stuck(zeros), 20.0, 32);
            let noise = r.variance / plain.variance;
            assert!((0.7..1.5).contains(&noise), "{zeros} octets: {noise}");
            let over = change(&plain, &r).expect("numbers").over_noise();
            assert!(over < 1.5, "{zeros} octets: {over}");
        }
        let x = sent(&stuck(150), 20.0, 33);
        let (r, data) = read(&x);
        assert_eq!(
            estimate(&x, 0, &r, &data, CENTRE),
            Some(Err(Refused::TooFewParts))
        );
    }

    /// The SYNC's own reading of the carrier is off by hundreds of hertz in
    /// a weak frame, and a long one must not lose its place for that.
    #[test]
    fn a_weak_or_long_frame_keeps_its_carrier() {
        for (n, snr) in [(1_000, 1.0), (2_300, 5.0)] {
            let f = clean(n, Rate::M1, 34);
            let power = |r: &Response| r.tones.iter().map(|z| z.norm_sqr()).sum::<f64>();
            let whole = power(&heard(&f, 30.0, 35));
            for seed in 0..24 {
                let share = power(&heard(&f, snr, 200 + seed)) / whole;
                assert!(share > 0.9, "{n} octets, {snr} dB, {seed}: {share}");
            }
        }
    }

    #[test]
    fn what_is_no_number_is_no_response() {
        let x = sent(&clean(270, Rate::M1, 36), 20.0, 37);
        let (r, data) = read(&x);
        for centre in [0.0, -CENTRE, f64::NAN, f64::INFINITY] {
            assert_eq!(
                estimate(&x, 0, &r, &data, centre),
                Some(Err(Refused::Unusable)),
                "{centre}"
            );
        }
        let silence = vec![Complex::default(); x.len()];
        assert_eq!(
            estimate(&silence, 0, &r, &data, CENTRE),
            Some(Err(Refused::Unusable))
        );
        // Another frame's symbols.
        let mut short = data.clone();
        short.quarters.truncate(1_500);
        assert_eq!(estimate(&x, 0, &r, &short, CENTRE), None);

        let good = estimate(&x, 0, &r, &data, CENTRE).unwrap().unwrap();
        assert!(change(&good, &good).is_some());
        let mut bad = good.clone();
        bad.tones[3].re = f64::NAN;
        assert_eq!(change(&good, &bad), None);
        bad.tones = [Complex::default(); TONES];
        assert_eq!(change(&good, &bad), None);
        assert_eq!(change(&bad, &good), None);
        let exact = Response {
            variance: 0.0,
            ..good
        };
        assert_eq!(change(&exact, &exact), None);
    }

    #[test]
    fn the_tones_snr_is_their_power_over_the_noise() {
        let r = Response {
            tones: [Complex::new(3.0, 4.0); TONES],
            variance: 0.25,
        };
        assert!((r.tone_snr_db() - 20.0).abs() < 1e-9);
    }

    /// The mean of ten frames has the noise it states: a tenth of one's.
    #[test]
    fn ten_frames_have_a_tenth_of_ones_noise() {
        let f = clean(270, Rate::M1, 40);
        let on = heard(&f, 40.0, 41);
        let all: Vec<Response> = (0..100).map(|i| heard(&f, 10.0, 300 + i)).collect();
        let means: Vec<Response> = all
            .chunks(10)
            .map(|ten| Response::mean(&on, ten).expect("numbers"))
            .collect();
        let one = all.iter().map(|r| r.variance).sum::<f64>() / 100.0;
        let ten = means.iter().map(|r| r.variance).sum::<f64>() / 10.0;
        let share = ten / one;
        assert!((0.08..0.12).contains(&share), "{share}");
        let over: Vec<f64> = means
            .windows(2)
            .map(|p| change(&p[0], &p[1]).unwrap().over_noise())
            .collect();
        let over = over.iter().sum::<f64>() / over.len() as f64;
        assert!((0.8..1.2).contains(&over), "{over}");
    }

    #[test]
    fn a_mean_of_nothing_or_of_no_number_is_none() {
        let r = heard(&clean(270, Rate::M1, 42), 20.0, 43);
        assert_eq!(Response::mean(&r, &[]), None);
        assert!(Response::mean(&r, std::slice::from_ref(&r)).is_some());
        let mut bad = r.clone();
        bad.tones[7].im = f64::NAN;
        assert_eq!(Response::mean(&r, &[r.clone(), bad]), None);
    }

    #[test]
    fn a_level_phase_or_delay_is_no_difference() {
        let f = clean(270, Rate::M1, 44);
        let (a, mut b) = (heard(&f, 20.0, 45), heard(&f, 20.0, 46));
        for (i, z) in b.tones.iter_mut().enumerate() {
            let turn = 1.0 - std::f64::consts::TAU * tone_hz(i) * 120e-9;
            *z *= Complex::from_polar(3.0, turn);
        }
        b.variance *= 9.0;
        for (i, d) in difference(&a, &b).iter().enumerate() {
            let d = d.expect("vouched for at 20 dB");
            assert!(d.value().abs() < 4.0 * d.sigma(), "tone {i}: {d:?}");
        }
    }

    /// An echo raises the tones it meets in step and lowers the others, each
    /// by what the two paths' sum says, up to the one gain a level is.
    #[test]
    fn an_echo_differs_where_it_should() {
        let f = clean(270, Rate::M1, 47);
        let bare = heard(&f, 40.0, 48);
        let echo = Complex::from_polar(0.3, 0.7);
        let (laid, _) = lay(&bare, &with_tap(&bare, 100.0, echo));
        let got = difference(&bare, &heard(&echoed(&f, 2, echo), 25.0, 49));
        let (mut most, mut least) = (0.0f64, 0.0f64);
        for (i, d) in got.iter().enumerate() {
            let d = d.expect("vouched for at 25 dB");
            let want = 20.0 * (laid[i].norm() / bare.tones[i].norm()).log10();
            let off = (d.value() - want).abs();
            assert!(off < 4.0 * d.sigma() + 0.02, "tone {i}: {d:?} for {want}");
            (most, least) = (most.max(want), least.min(want));
        }
        assert!(most > 0.5 && least < -0.5, "{least} to {most}");
    }

    #[test]
    fn a_tone_lost_in_noise_has_no_difference() {
        let f = clean(270, Rate::M1, 50);
        let (a, b) = (heard(&f, 20.0, 51), heard(&f, 20.0, 52));
        for (mut from, mut to) in [(a.clone(), b.clone()), (b, a)] {
            assert!(difference(&from, &to).iter().all(Option::is_some));
            from.tones[5] *= 1e-3;
            assert!(difference(&from, &to)[5].is_none());
            from.tones[5] *= 1e3;
            to.tones[9] *= 1e-3;
            let d = difference(&from, &to);
            assert!(d[9].is_none() && d[5].is_some());
            to.variance = f64::NAN;
            assert!(difference(&from, &to).iter().all(Option::is_none));
        }
    }

    /// **How far a recording's paths change, by hand** (`SDRTOP_REPLAY=path`,
    /// ci8 at 20 Msps, `SDRTOP_REPLAY_HZ` its centre): each network's
    /// beacons, every 5 s the median of the change between a beacon and the
    /// third after it, over what noise alone would give; and what a response
    /// costs. `cargo test --release a_recordings_paths -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn a_recordings_paths() {
        let (Ok(path), Ok(hz)) = (
            std::env::var("SDRTOP_REPLAY"),
            std::env::var("SDRTOP_REPLAY_HZ"),
        ) else {
            return;
        };
        let centre_hz: f64 = hz.parse().unwrap();
        let mut networks = std::collections::BTreeMap::<_, Vec<(f64, Response)>>::new();
        let (mut cost, mut asked) = (std::time::Duration::ZERO, 0);
        crate::dsss::replay::frames(&path, |held, first, frame, read| {
            let Ok(data) = read else { return };
            let Some(b) = crate::dsss::beacon::parse(&data.octets) else {
                return;
            };
            let start = std::time::Instant::now();
            let response = estimate(held, first, frame, &data, centre_hz).expect("held");
            cost += start.elapsed();
            asked += 1;
            match response {
                Ok(r) => networks
                    .entry((b.bssid, b.ssid))
                    .or_default()
                    .push((frame.start as f64 / 20e6, r)),
                Err(e) => eprintln!("a beacon refused: {e:?}"),
            }
        });
        for ((_, name), all) in &networks {
            let name = name.as_deref().map(String::from_utf8_lossy);
            let mut windows = std::collections::BTreeMap::<u32, Vec<f64>>::new();
            for pair in all.windows(4) {
                let ((from, a), (to, b)) = (&pair[0], &pair[3]);
                // Three beacons on, none missing between.
                if to - from < 0.45 {
                    let over = change(a, b).expect("two responses").over_noise();
                    windows.entry((from / 5.0) as u32).or_default().push(over);
                }
            }
            let said: Vec<String> = windows
                .into_values()
                .map(|v| format!("{:.2}", median(v)))
                .collect();
            eprintln!("  {name:?}: {} beacons: {}", all.len(), said.join(" "));
        }
        let ms = cost.as_secs_f64() * 1e3 / f64::from(asked.max(1));
        eprintln!("{asked} responses, {ms:.2} ms each");
    }
}

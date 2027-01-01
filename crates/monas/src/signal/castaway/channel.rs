// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! From wherever a piece of the band lies to the 250 kHz the decoder takes,
//! and through it.

use monas_dsp::fir::{design_lowpass_to_spec, StreamingDecimator};
use monas_dsp::{nco::Nco, resample::Resampler};
use monas_iridium::{Heard, Message, Receiver, Search, Unread, RATE_HZ};
use num_complex::Complex;

/// The least rate between the two filters.
const BETWEEN_HZ: f64 = 1_000_000.0;
const REJECTION_DB: f64 = 70.0;

/// A piece of the band to look for bursts in.
#[derive(Clone, Copy)]
pub(super) struct Piece {
    pub middle_hz: f64,
    /// How far from there one is looked for.
    pub half_width_hz: f64,
}

impl Piece {
    /// What the filter must keep to each side: half a burst's own width more.
    pub const fn kept_hz(&self) -> f64 {
        self.half_width_hz + 17_500.0
    }

    fn receiver<M: Message>(&self) -> Option<Receiver<M>> {
        Receiver::new(Search {
            centre_hz: 0.0,
            half_width_hz: self.half_width_hz,
        })
        .ok()
    }
}

/// Brings a piece of the band from where it lies down to `to_hz`.
///
/// In two filters: a short one to a megahertz or two, then the steep one,
/// which would be forty times as long at a fast radio's own rate.
pub(super) struct Down {
    nco: Nco,
    first: StreamingDecimator,
    resampler: Resampler,
    /// Input samples for each one that comes out.
    step: f64,
    /// Input samples both filters hold everything back by.
    late: f64,
    /// The stream's pair this began at.
    first_pair: u64,
    mixed: Vec<Complex<f32>>,
    halfway: Vec<Complex<f32>>,
}

impl Down {
    /// `centre_hz` is what the radio is tuned to, and `first_pair` the first
    /// it will be given. `kept_hz` to each side of the middle come through.
    pub fn new(
        middle_hz: f64,
        kept_hz: f64,
        to_hz: f64,
        (centre_hz, rate_hz, first_pair): (u64, f64, u64),
    ) -> Self {
        let by = ((rate_hz / BETWEEN_HZ) as usize).max(1);
        let between = rate_hz / by as f64;
        // What folds onto the part that is kept lies from here up.
        let folds = between - kept_hz;
        let taps = if by == 1 {
            vec![1.0]
        } else {
            design_lowpass_to_spec(
                between / 2.0 / rate_hz,
                (folds - kept_hz) / rate_hz,
                REJECTION_DB,
            )
        };
        let first = StreamingDecimator::new(taps, by);
        let (up, down) = ratio(between, to_hz);
        let resampler = Resampler::new(up, down, 1.0 - kept_hz / (to_hz / 2.0), REJECTION_DB);
        Self {
            nco: Nco::new(centre_hz as f64 - middle_hz, rate_hz),
            late: first.delay() + by as f64 * resampler.delay_input_samples(),
            first,
            resampler,
            step: by as f64 * down as f64 / up as f64,
            first_pair,
            mixed: Vec::new(),
            halfway: Vec::new(),
        }
    }

    pub fn push(&mut self, iq: &[Complex<f32>], low: &mut Vec<Complex<f32>>) {
        self.nco.mix_into(iq, &mut self.mixed);
        self.first.process(&self.mixed, &mut self.halfway);
        self.resampler.process(&self.halfway, low);
    }

    /// The pair that sample `at` of all that came out stands for.
    pub fn pair(&self, at: f64) -> f64 {
        self.first_pair as f64 + self.late + at * self.step
    }
}

/// The ring channel, from the band to its calls.
pub(super) struct Channel {
    down: Down,
    receiver: Receiver,
    /// Samples the decoder has been given.
    given: u64,
    low: Vec<Complex<f32>>,
}

impl Channel {
    pub fn new(piece: Piece, tuned: (u64, f64, u64)) -> Option<Self> {
        Some(Self {
            down: Down::new(piece.middle_hz, piece.kept_hz(), RATE_HZ, tuned),
            receiver: piece.receiver()?,
            given: 0,
            low: Vec::new(),
        })
    }

    /// The calls in `iq`, each with the pair it was at.
    pub fn push(&mut self, iq: &[Complex<f32>], heard: &mut Vec<(f64, Heard)>) {
        self.down.push(iq, &mut self.low);
        let down = &self.down;
        self.receiver.push(self.given, &self.low, &mut |h| {
            heard.push((down.pair(h.evidence.word_at), h));
        });
        self.given += self.low.len() as u64;
    }

    /// The bursts that could not be read since this was last asked, as the
    /// calls are.
    pub fn take_unread(&mut self) -> Vec<(f64, Unread)> {
        let unread = self.receiver.take_unread().into_iter();
        unread.map(|u| (self.down.pair(u.word_at), u)).collect()
    }

    pub fn finish(&mut self, heard: &mut Vec<(f64, Heard)>) {
        let down = &self.down;
        self.receiver.finish(&mut |h| {
            heard.push((down.pair(h.evidence.word_at), h));
        });
    }
}

/// A band of twice the decoder's rate, from which a piece is taken: what two
/// pieces beside each other share is done once.
pub(super) const SHARED_HZ: f64 = 2.0 * RATE_HZ;

/// One such piece.
pub(super) struct Half<M> {
    nco: Nco,
    filter: StreamingDecimator,
    receiver: Receiver<M>,
    given: u64,
    mixed: Vec<Complex<f32>>,
    low: Vec<Complex<f32>>,
}

impl<M: Message> Half<M> {
    /// The piece's middle is counted from the shared band's.
    pub fn new(piece: Piece) -> Option<Self> {
        let taps = design_lowpass_to_spec(
            0.25,
            (RATE_HZ - 2.0 * piece.kept_hz()) / SHARED_HZ,
            REJECTION_DB,
        );
        Some(Self {
            nco: Nco::new(-piece.middle_hz, SHARED_HZ),
            filter: StreamingDecimator::new(taps, 2),
            receiver: piece.receiver()?,
            given: 0,
            mixed: Vec::new(),
            low: Vec::new(),
        })
    }

    /// The bursts in `shared`, each with the sample of it that it was at.
    pub fn push(&mut self, shared: &[Complex<f32>], heard: &mut Vec<(f64, Heard<M>)>) {
        self.nco.mix_into(shared, &mut self.mixed);
        self.filter.process(&self.mixed, &mut self.low);
        let late = self.filter.delay();
        self.receiver.push(self.given, &self.low, &mut |h| {
            heard.push((late + 2.0 * h.evidence.word_at, h));
        });
        self.given += self.low.len() as u64;
    }
}

/// Up by and down by, from `rate_hz` to `to_hz`: exact where that takes
/// a filter of under a thousand branches, else as near as that gets, which is
/// within a millionth.
pub(super) fn ratio(rate_hz: f64, to_hz: f64) -> (usize, usize) {
    let by = rate_hz / to_hz;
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

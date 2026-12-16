// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Who is talking in an amateur band's voice segment, from its spectrum
//! alone, and the overs on one frequency from its level.

/// Which side of its suppressed carrier a voice is sent on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sideband {
    Lower,
    Upper,
}

/// What a signal in the segment looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    /// Wide as a voice and coming and going at the rate speech does.
    Voice,
    /// Narrow: a carrier, Morse, a single digital signal.
    Carrier,
    /// Wide and unvarying: data.
    Steady,
}

/// A signal found in the segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    /// Where its carrier is (or would be), Hz, to 100 Hz.
    pub carrier_hz: f64,
    /// The strongest it has been lately, dB over the floor.
    pub snr_db: f64,
    pub kind: SignalKind,
    /// When it was first and last heard, seconds of the stream.
    pub first_s: f64,
    pub last_s: f64,
}

/// How far over the floor a voice or an over must rise, dB.
pub const VOICE_DB: f64 = 6.0;

/// How long a signal is held after it was last heard, seconds.
pub const HELD_S: f64 = 60.0;

/// The spectrum is read in cells of about this width, Hz: wide enough to
/// steady a bin's noise, narrow enough to place a voice's edge to 100 Hz.
const CELL_HZ: f64 = 100.0;

/// The floor's memory, seconds, and its neighbourhood each side, Hz: a
/// voice is 2.4 kHz wide, so in 25 kHz even three of them leave the 20th
/// percentile on the noise.
const FLOOR_TAU_S: f64 = 3.0;
const FLOOR_HALF_HZ: f64 = 12_500.0;
const FLOOR_PERCENTILE: f64 = 0.2;
/// The floor is worked out every kilohertz and drawn straight between.
const FLOOR_STEP_HZ: f64 = 1_000.0;

/// What marks a cell as occupied: its last second, on average, 3 dB over
/// the floor.
const OCCUPIED_TAU_S: f64 = 1.0;
const OCCUPIED_RATIO: f64 = 2.0;

/// Nothing is found before the floor has settled, seconds.
const SETTLE_S: f64 = 1.5;
/// A signal is listed once it has stood for this long, seconds.
const CONFIRM_S: f64 = 1.0;
/// The window its level and its variation are read over, seconds.
const HISTORY_S: f64 = 2.0;
/// Narrower than this, Hz, a signal is a carrier.
const NARROW_HZ: f64 = 200.0;
/// A voice's level swings this much between its 10th and 90th percentile
/// over [`HISTORY_S`], dB; data does not.
const SWING_DB: f64 = 4.0;
/// A single sideband voice begins this far from its suppressed carrier, Hz.
const VOICE_EDGE_HZ: f64 = 300.0;
/// The level is read over the strongest stretch of this width, Hz: where a
/// voice's energy is.
const LEVEL_SPAN_HZ: f64 = 1_000.0;

/// One signal being followed.
struct Track {
    lo_cell: usize,
    hi_cell: usize,
    /// When it began to stand without a break, seconds.
    since_s: f64,
    /// Whether it is listed.
    confirmed: bool,
    /// Whether this row found it.
    active: bool,
    /// Its level row by row, dB over the floor.
    history: std::collections::VecDeque<(f64, f64)>,
    signal: Signal,
}

/// Finds the signals of a segment, a spectrum row at a time.
///
/// **The floor** is each cell's power over the last few seconds, then the
/// 20th percentile of those across 25 kHz around it, so the voices of a
/// busy band, being a minority of any 25 kHz, do not raise it.
///
/// **A signal** is a run of cells whose last second stands 3 dB over the
/// floor, listed once it has stood for a second and its strongest kilohertz
/// has risen [`VOICE_DB`] over the floor. Narrower than 200 Hz it is a
/// carrier. Wider, it is a voice if its level swings the way speech does
/// (syllables and pauses: 4 dB or more between the 10th and 90th
/// percentile of its last two seconds), else steady data. A voice's carrier
/// is 300 Hz below its lowest cell in the upper sideband, 300 Hz above its
/// highest in the lower, rounded to 100 Hz. What a signal is, how strong
/// and where are read only in a row it is heard in: the fading tail of one
/// that stopped keeps what was last found.
pub struct VoiceFinder {
    lo_hz: f64,
    bins: usize,
    cell_bins: usize,
    cell_hz: f64,
    sideband: Sideband,
    slow: Vec<f64>,
    fast: Vec<f64>,
    now: Vec<f64>,
    floor_cell: Vec<f64>,
    floor: Vec<f32>,
    scratch: Vec<f64>,
    first_s: Option<f64>,
    last_s: Option<f64>,
    rows: u64,
    tracks: Vec<Track>,
    signals: Vec<Signal>,
}

impl VoiceFinder {
    /// A finder for `bins` bins of `bin_hz` from `lo_hz`.
    pub fn new(lo_hz: f64, bin_hz: f64, bins: usize, sideband: Sideband) -> Self {
        let cell_bins = ((CELL_HZ / bin_hz).round() as usize).max(1);
        let cells = bins.div_ceil(cell_bins);
        Self {
            lo_hz,
            bins,
            cell_bins,
            cell_hz: cell_bins as f64 * bin_hz,
            sideband,
            slow: vec![0.0; cells],
            fast: vec![0.0; cells],
            now: vec![0.0; cells],
            floor_cell: vec![1.0; cells],
            floor: vec![0.0; bins],
            scratch: Vec::new(),
            first_s: None,
            last_s: None,
            rows: 0,
            tracks: Vec::new(),
            signals: Vec::new(),
        }
    }

    /// The sideband voices are read in from now on.
    pub fn set_sideband(&mut self, sideband: Sideband) {
        self.sideband = sideband;
    }

    /// One spectrum row, dB, taken at `at_s` seconds of the stream. A row of
    /// another length is ignored.
    pub fn push(&mut self, row_db: &[f32], at_s: f64) {
        if row_db.len() != self.bins {
            return;
        }
        let cells = self.slow.len();
        for c in 0..cells {
            let a = c * self.cell_bins;
            let b = (a + self.cell_bins).min(self.bins);
            let sum: f64 = row_db[a..b]
                .iter()
                .map(|&v| 10f64.powf(f64::from(v) / 10.0))
                .sum();
            self.now[c] = sum / (b - a) as f64;
        }
        let dt = match self.last_s {
            None => {
                self.slow.copy_from_slice(&self.now);
                self.fast.copy_from_slice(&self.now);
                self.first_s = Some(at_s);
                0.0
            }
            Some(last) => (at_s - last).max(0.0),
        };
        self.last_s = Some(at_s);
        // The first rows are averaged plainly, so a single row does not
        // stand for its whole time constant.
        self.rows += 1;
        let plain = 1.0 / self.rows as f64;
        let (ks, kf) = (
            (1.0 - (-dt / FLOOR_TAU_S).exp()).max(plain),
            (1.0 - (-dt / OCCUPIED_TAU_S).exp()).max(plain),
        );
        for c in 0..cells {
            self.slow[c] += ks * (self.now[c] - self.slow[c]);
            self.fast[c] += kf * (self.now[c] - self.fast[c]);
        }
        self.update_floor();
        if at_s - self.first_s.unwrap_or(at_s) < SETTLE_S {
            return;
        }
        self.follow(at_s);
    }

    fn update_floor(&mut self) {
        let cells = self.slow.len();
        let half = (FLOOR_HALF_HZ / self.cell_hz).round() as usize;
        let step = ((FLOOR_STEP_HZ / self.cell_hz).round() as usize).max(1);
        let mut anchors: Vec<usize> = (0..cells).step_by(step).collect();
        if anchors.last() != Some(&(cells - 1)) {
            anchors.push(cells - 1);
        }
        let mut values = Vec::with_capacity(anchors.len());
        for &a in &anchors {
            let lo = a.saturating_sub(half);
            let hi = (a + half + 1).min(cells);
            self.scratch.clear();
            self.scratch.extend_from_slice(&self.slow[lo..hi]);
            let k = ((self.scratch.len() - 1) as f64 * FLOOR_PERCENTILE).round() as usize;
            let (_, v, _) = self.scratch.select_nth_unstable_by(k, f64::total_cmp);
            values.push(v.max(f64::MIN_POSITIVE));
        }
        for w in 0..anchors.len().saturating_sub(1) {
            let (a, b) = (anchors[w], anchors[w + 1]);
            for (j, cell) in self.floor_cell[a..=b].iter_mut().enumerate() {
                let u = if b > a {
                    j as f64 / (b - a) as f64
                } else {
                    0.0
                };
                *cell = values[w] + u * (values[w + 1] - values[w]);
            }
        }
        if anchors.len() == 1 {
            self.floor_cell[0] = values[0];
        }
        for (bin, f) in self.floor.iter_mut().enumerate() {
            *f = (10.0 * self.floor_cell[bin / self.cell_bins].log10()) as f32;
        }
    }

    /// The runs of occupied cells, a single empty cell bridged.
    fn runs(&self) -> Vec<(usize, usize)> {
        let occupied: Vec<bool> = self
            .fast
            .iter()
            .zip(&self.floor_cell)
            .map(|(f, fl)| f / fl >= OCCUPIED_RATIO)
            .collect();
        let mut out = Vec::new();
        let mut c = 0;
        while c < occupied.len() {
            if !occupied[c] {
                c += 1;
                continue;
            }
            let lo = c;
            let mut hi = c;
            let mut d = c + 1;
            while d < occupied.len() {
                if occupied[d] {
                    hi = d;
                    d += 1;
                } else if d + 1 < occupied.len() && occupied[d + 1] {
                    d += 1;
                } else {
                    break;
                }
            }
            out.push((lo, hi));
            c = hi + 1;
        }
        out
    }

    /// The run's level in this row, dB over the floor: its strongest
    /// [`LEVEL_SPAN_HZ`].
    fn level_db(&self, lo: usize, hi: usize) -> f64 {
        let span = ((LEVEL_SPAN_HZ / self.cell_hz).round() as usize).max(1);
        let ratio: Vec<f64> = (lo..=hi)
            .map(|c| self.now[c] / self.floor_cell[c])
            .collect();
        let w = span.min(ratio.len());
        let best = ratio
            .windows(w)
            .map(|x| x.iter().sum::<f64>() / w as f64)
            .fold(0.0, f64::max);
        10.0 * best.max(f64::MIN_POSITIVE).log10()
    }

    fn carrier_hz(&self, lo: usize, hi: usize, kind: SignalKind) -> f64 {
        let edge_lo = self.lo_hz + lo as f64 * self.cell_hz;
        let edge_hi = self.lo_hz + (hi + 1) as f64 * self.cell_hz;
        let hz = match (kind, self.sideband) {
            (SignalKind::Carrier, _) => (edge_lo + edge_hi) / 2.0,
            (_, Sideband::Upper) => edge_lo - VOICE_EDGE_HZ,
            (_, Sideband::Lower) => edge_hi + VOICE_EDGE_HZ,
        };
        (hz / 100.0).round() * 100.0
    }

    fn follow(&mut self, at_s: f64) {
        for t in &mut self.tracks {
            t.active = false;
        }
        for (lo, hi) in self.runs() {
            let level = self.level_db(lo, hi);
            let near = self
                .tracks
                .iter()
                .position(|t| !t.active && lo <= t.hi_cell + 3 && t.lo_cell <= hi + 3);
            let i = match near {
                Some(i) => i,
                None => {
                    self.tracks.push(Track {
                        lo_cell: lo,
                        hi_cell: hi,
                        since_s: at_s,
                        confirmed: false,
                        active: false,
                        history: Default::default(),
                        signal: Signal {
                            carrier_hz: 0.0,
                            snr_db: level,
                            kind: SignalKind::Steady,
                            first_s: at_s,
                            last_s: at_s,
                        },
                    });
                    self.tracks.len() - 1
                }
            };
            let t = &mut self.tracks[i];
            if !t.confirmed && t.history.back().is_some_and(|&(s, _)| at_s - s > 0.5) {
                t.since_s = at_s;
                t.history.clear();
            }
            t.active = true;
            t.lo_cell = lo;
            t.hi_cell = hi;
            t.history.push_back((at_s, level));
            while t
                .history
                .front()
                .is_some_and(|&(s, _)| at_s - s > HISTORY_S)
            {
                t.history.pop_front();
            }
            if level >= VOICE_DB {
                t.signal.last_s = at_s;
            }
        }
        let cell_hz = self.cell_hz;
        for i in 0..self.tracks.len() {
            let t = &self.tracks[i];
            if !t.active {
                continue;
            }
            let mut levels: Vec<f64> = t.history.iter().map(|h| h.1).collect();
            levels.sort_by(f64::total_cmp);
            let peak = levels.last().copied().unwrap_or(f64::MIN);
            let p = |q: f64| levels[((levels.len() - 1) as f64 * q).round() as usize];
            let width = (t.hi_cell - t.lo_cell + 1) as f64 * cell_hz;
            let kind = if width <= NARROW_HZ {
                SignalKind::Carrier
            } else if p(0.9) - p(0.1) >= SWING_DB {
                SignalKind::Voice
            } else {
                SignalKind::Steady
            };
            let stood = at_s - t.since_s >= CONFIRM_S;
            let (lo, hi) = (t.lo_cell, t.hi_cell);
            let carrier = self.carrier_hz(lo, hi, kind);
            let t = &mut self.tracks[i];
            if !t.confirmed && stood && peak >= VOICE_DB {
                t.confirmed = true;
                t.signal.first_s = t.since_s;
            }
            if t.confirmed && t.signal.last_s == at_s {
                t.signal.kind = kind;
                t.signal.snr_db = peak;
                t.signal.carrier_hz = carrier;
            }
        }
        self.tracks.retain(|t| {
            if t.confirmed {
                at_s - t.signal.last_s <= HELD_S
            } else {
                t.active
            }
        });
        self.signals = self
            .tracks
            .iter()
            .filter(|t| t.confirmed)
            .map(|t| t.signal)
            .collect();
        self.signals
            .sort_by(|a, b| a.carrier_hz.total_cmp(&b.carrier_hz));
    }

    /// The floor under each bin, dB, on the rows' scale.
    pub fn floor(&self) -> &[f32] {
        &self.floor
    }

    /// The signals found, lowest first; each held for [`HELD_S`] after it
    /// was last heard.
    pub fn signals(&self) -> &[Signal] {
        &self.signals
    }
}

/// An over on one frequency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverSpan {
    pub start_s: f64,
    pub end_s: f64,
    /// Its strongest, dB over the floor.
    pub peak_db: f64,
}

/// The shortest an over is, seconds, and the longest pause inside one.
const OVER_MIN_S: f64 = 0.5;
const OVER_JOIN_S: f64 = 0.8;

/// The overs in a frequency's level (seconds of the stream, dB over the
/// floor): [`VOICE_DB`] or more for half a second or longer, pauses under
/// 0.8 s joined. One still going ends at the series' end.
pub fn overs(series: &[(f64, f64)]) -> Vec<OverSpan> {
    let mut gaps: Vec<f64> = series.windows(2).map(|w| w[1].0 - w[0].0).collect();
    gaps.sort_by(f64::total_cmp);
    let step = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0);
    let mut raw: Vec<OverSpan> = Vec::new();
    let mut open: Option<OverSpan> = None;
    for &(t, db) in series {
        if db >= VOICE_DB {
            match &mut open {
                Some(o) => {
                    o.end_s = t + step;
                    o.peak_db = o.peak_db.max(db);
                }
                None => {
                    open = Some(OverSpan {
                        start_s: t,
                        end_s: t + step,
                        peak_db: db,
                    })
                }
            }
        } else if let Some(o) = open.take() {
            raw.push(o);
        }
    }
    if let Some(mut o) = open {
        o.end_s = series.last().map_or(o.end_s, |l| l.0);
        raw.push(o);
    }
    let mut joined: Vec<OverSpan> = Vec::new();
    for o in raw {
        match joined.last_mut() {
            Some(prev) if o.start_s - prev.end_s < OVER_JOIN_S => {
                prev.end_s = o.end_s;
                prev.peak_db = prev.peak_db.max(o.peak_db);
            }
            _ => joined.push(o),
        }
    }
    joined.retain(|o| o.end_s - o.start_s >= OVER_MIN_S);
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIN_HZ: f64 = 50.0;
    const ROW_S: f64 = 0.1;
    /// The examined stretch: 14 200 to 14 300 kHz.
    const LO_HZ: f64 = 14_200_000.0;
    const BINS: usize = 2_000;

    /// A fixed noise source: exponentially distributed power of mean 1, as
    /// one FFT bin of white noise has.
    struct Noise(u64);

    impl Noise {
        fn uniform(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn power(&mut self) -> f64 {
            -(1.0 - self.uniform()).ln()
        }
    }

    /// What is on the air: each returns its power (over the noise's mean)
    /// in bin `b` at time `t`.
    type Air = Box<dyn Fn(f64, f64) -> f64>;

    fn bin_hz(b: usize) -> f64 {
        LO_HZ + (b as f64 + 0.5) * BIN_HZ
    }

    /// Speech in single sideband: energy 300 to 2700 Hz off the carrier,
    /// most of it low, in syllables of about a fifth of a second and words
    /// with pauses between them.
    fn voice(carrier_hz: f64, sideband: Sideband, snr_db: f64, seed: f64) -> Air {
        let p = 10f64.powf(snr_db / 10.0);
        Box::new(move |hz, t| {
            let off = match sideband {
                Sideband::Upper => hz - carrier_hz,
                Sideband::Lower => carrier_hz - hz,
            };
            if !(300.0..=2700.0).contains(&off) {
                return 0.0;
            }
            let word = (t * 0.9 + seed).sin() + 0.6 * (t * 2.3 + seed * 1.7).sin();
            if word < -0.35 {
                return 0.0;
            }
            let syllable = 0.5 + 0.5 * (t * 2.0 * std::f64::consts::PI * 4.0 + seed).sin();
            let shape = (-((off - 700.0) / 600.0).powi(2)).exp() + 0.3;
            p * shape.min(1.0) * syllable
        })
    }

    fn carrier(hz0: f64, snr_db: f64) -> Air {
        let p = 10f64.powf(snr_db / 10.0);
        Box::new(move |hz, _| {
            if (hz - hz0).abs() < BIN_HZ / 2.0 {
                p
            } else {
                0.0
            }
        })
    }

    /// FT8 signals side by side across a couple of kilohertz, each 50 Hz
    /// wide (eight tones 6.25 Hz apart), sending for 12.6 s of each 15.
    fn ft8_group(lo: f64, n: usize, snr_db: f64) -> Air {
        let p = 10f64.powf(snr_db / 10.0);
        Box::new(move |hz, t| {
            let on = (t % 15.0) < 12.6;
            let inside = (0..n).any(|i| {
                let f = lo + i as f64 * 230.0;
                hz >= f && hz < f + 50.0
            });
            if on && inside {
                p
            } else {
                0.0
            }
        })
    }

    /// Rows from `t0` for `seconds`, pushed into `f`.
    fn run(f: &mut VoiceFinder, noise: &mut Noise, air: &[Air], t0: f64, seconds: f64) {
        let n = (seconds / ROW_S).round() as usize;
        let mut row = vec![0f32; BINS];
        for i in 0..n {
            let t = t0 + i as f64 * ROW_S;
            for (b, v) in row.iter_mut().enumerate() {
                let p = noise.power() + air.iter().map(|a| a(bin_hz(b), t)).sum::<f64>();
                *v = (10.0 * p.log10()) as f32;
            }
            f.push(&row, t);
        }
    }

    fn finder(sideband: Sideband) -> VoiceFinder {
        VoiceFinder::new(LO_HZ, BIN_HZ, BINS, sideband)
    }

    fn voices(f: &VoiceFinder) -> Vec<Signal> {
        f.signals()
            .iter()
            .filter(|s| s.kind == SignalKind::Voice)
            .copied()
            .collect()
    }

    #[test]
    fn a_voice_is_found_at_its_carrier_edge() {
        let mut f = finder(Sideband::Upper);
        let air = [voice(14_240_000.0, Sideband::Upper, 15.0, 0.3)];
        run(&mut f, &mut Noise(7), &air, 0.0, 10.0);
        let v = voices(&f);
        assert_eq!(v.len(), 1, "{:?}", f.signals());
        assert!((v[0].carrier_hz - 14_240_000.0).abs() <= 100.0, "{v:?}");
        assert!(v[0].snr_db >= 12.0, "{v:?}");
    }

    #[test]
    fn lower_sideband_reads_the_other_edge() {
        let mut f = finder(Sideband::Lower);
        let air = [voice(14_240_000.0, Sideband::Lower, 15.0, 1.1)];
        run(&mut f, &mut Noise(8), &air, 0.0, 10.0);
        let v = voices(&f);
        assert_eq!(v.len(), 1, "{:?}", f.signals());
        assert!((v[0].carrier_hz - 14_240_000.0).abs() <= 100.0, "{v:?}");
    }

    #[test]
    fn a_steady_carrier_is_not_a_voice() {
        let mut f = finder(Sideband::Upper);
        run(
            &mut f,
            &mut Noise(9),
            &[carrier(14_250_010.0, 20.0)],
            0.0,
            10.0,
        );
        let s = f.signals();
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!(s[0].kind, SignalKind::Carrier);
    }

    #[test]
    fn an_ft8_group_is_steady_not_a_voice() {
        let mut f = finder(Sideband::Upper);
        run(
            &mut f,
            &mut Noise(10),
            &[ft8_group(14_270_000.0, 8, 15.0)],
            0.0,
            12.0,
        );
        let s = f.signals();
        assert!(!s.is_empty(), "the group is found");
        assert!(voices(&f).is_empty(), "{s:?}");
        assert!(s.iter().all(|s| s.kind != SignalKind::Voice));
    }

    #[test]
    fn a_weak_voice_at_seven_db_is_found() {
        let mut f = finder(Sideband::Upper);
        let air = [voice(14_222_000.0, Sideband::Upper, 7.0, 2.0)];
        run(&mut f, &mut Noise(11), &air, 0.0, 15.0);
        let v = voices(&f);
        assert_eq!(v.len(), 1, "{:?}", f.signals());
        assert!((v[0].carrier_hz - 14_222_000.0).abs() <= 100.0, "{v:?}");
    }

    #[test]
    fn it_holds_over_other_noise() {
        for seed in 20..30 {
            let mut f = finder(Sideband::Upper);
            run(&mut f, &mut Noise(seed), &[], 0.0, 40.0);
            assert!(f.signals().is_empty(), "{seed}: {:?}", f.signals());
            let mut f = finder(Sideband::Upper);
            let air = [voice(14_262_300.0, Sideband::Upper, 7.0, seed as f64)];
            run(&mut f, &mut Noise(seed), &air, 0.0, 15.0);
            let v = voices(&f);
            assert_eq!(v.len(), 1, "{seed}: {:?}", f.signals());
            assert!(
                (v[0].carrier_hz - 14_262_300.0).abs() <= 100.0,
                "{seed}: {v:?}"
            );
        }
    }

    #[test]
    fn noise_alone_finds_nothing() {
        let mut f = finder(Sideband::Upper);
        run(&mut f, &mut Noise(12), &[], 0.0, 100.0);
        assert!(f.signals().is_empty(), "{:?}", f.signals());
    }

    #[test]
    fn a_busy_band_does_not_raise_its_floor() {
        let mean = |f: &VoiceFinder| {
            let fl = f.floor();
            fl.iter().map(|&v| f64::from(v)).sum::<f64>() / fl.len() as f64
        };
        let mut quiet = finder(Sideband::Upper);
        run(&mut quiet, &mut Noise(13), &[], 0.0, 8.0);
        let mut busy = finder(Sideband::Upper);
        let air: Vec<Air> = (0..10)
            .map(|i| {
                voice(
                    14_205_000.0 + f64::from(i) * 9_000.0,
                    Sideband::Upper,
                    20.0,
                    f64::from(i),
                )
            })
            .collect();
        run(&mut busy, &mut Noise(13), &air, 0.0, 8.0);
        assert!(mean(&quiet).abs() < 3.0, "the floor is the noise's level");
        assert!(
            (mean(&busy) - mean(&quiet)).abs() <= 1.0,
            "{} {}",
            mean(&busy),
            mean(&quiet)
        );
    }

    #[test]
    fn silence_drops_a_voice_after_a_minute() {
        let mut f = finder(Sideband::Upper);
        let mut n = Noise(14);
        run(
            &mut f,
            &mut n,
            &[voice(14_240_000.0, Sideband::Upper, 15.0, 0.5)],
            0.0,
            10.0,
        );
        assert_eq!(voices(&f).len(), 1);
        run(&mut f, &mut n, &[], 10.0, 50.0);
        let held = voices(&f);
        assert_eq!(held.len(), 1, "held through 50 s of silence");
        assert!(held[0].last_s < 10.5, "{held:?}");
        run(&mut f, &mut n, &[], 60.0, 15.0);
        assert!(voices(&f).is_empty(), "{:?}", f.signals());
    }

    #[test]
    fn overs_join_short_gaps_and_drop_short_bursts() {
        let series = |on: &[(f64, f64)]| -> Vec<(f64, f64)> {
            (0..200)
                .map(|i| {
                    let t = f64::from(i) * 0.1;
                    let db = if on.iter().any(|&(a, b)| t >= a && t < b) {
                        20.0
                    } else {
                        1.0
                    };
                    (t, db)
                })
                .collect()
        };
        assert!(
            overs(&series(&[(3.0, 3.3)])).is_empty(),
            "a burst is no over"
        );
        let joined = overs(&series(&[(2.0, 4.0), (4.5, 6.5)]));
        assert_eq!(joined.len(), 1, "{joined:?}");
        assert!((joined[0].start_s - 2.0).abs() < 0.11 && (joined[0].end_s - 6.5).abs() < 0.11);
        assert_eq!(joined[0].peak_db, 20.0);
        let two = overs(&series(&[(2.0, 4.0), (6.0, 8.0)]));
        assert_eq!(two.len(), 2, "{two:?}");
        let open = overs(&series(&[(18.0, 30.0)]));
        assert_eq!(open.len(), 1);
        assert!((open[0].end_s - 19.9).abs() < 0.11, "{open:?}");
    }
}

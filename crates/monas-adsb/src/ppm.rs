// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

pub(crate) const PREAMBLE_HALF_CELLS: usize = 16;
const FRAME_BITS: usize = 112;

/// Half-cell integrals in input-power times sample periods.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BitEvidence {
    pub early_energy: f64,
    pub late_energy: f64,
}

impl BitEvidence {
    /// Signed contrast in [-1, 1]. Zero represents a tie or no energy.
    pub fn margin(self) -> f64 {
        let total = self.early_energy + self.late_energy;
        if total > 0.0 {
            (self.early_energy - self.late_energy) / total
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PpmError {
    InvalidSampleRate,
    InvalidStart,
    IncompletePreamble,
    IncompleteFrame,
    InvalidPower { index: usize },
}

/// Mode S pulse-position slicer for a candidate with known preamble timing.
#[derive(Clone, Copy, Debug)]
pub struct PpmSlicer {
    half_cell_samples: f64,
}

impl PpmSlicer {
    /// Initialize from the actual IQ pair rate, in pairs per second.
    /// This integrator requires at least one sample period per half-cell.
    pub fn new(sample_rate_hz: f64) -> Result<Self, PpmError> {
        Ok(Self {
            half_cell_samples: half_cell_samples(sample_rate_hz)?,
        })
    }

    /// Pack a 112-bit candidate MSB-first, starting 8 µs after the given edge.
    ///
    /// The input is power (I² + Q²). Slice-local sample n represents a
    /// constant-power cell [n, n+1), centered at n+0.5. Fractional windows
    /// use the overlapping portion of each cell. An exact tie packs a zero.
    /// Returned bytes still need a downlink-format and CRC check.
    pub fn slice_frame(
        &self,
        power: &[f32],
        preamble_start: f64,
        trace: Option<&mut [BitEvidence; FRAME_BITS]>,
    ) -> Result<[u8; 14], PpmError> {
        if !preamble_start.is_finite() || preamble_start < 0.0 {
            return Err(PpmError::InvalidStart);
        }
        let payload_end = self.boundary(preamble_start, PREAMBLE_HALF_CELLS + 2 * FRAME_BITS);
        if payload_end > power.len() as f64 {
            return Err(PpmError::IncompleteFrame);
        }
        let mut bytes = [0; 14];
        let mut evidence = trace
            .is_some()
            .then(|| [BitEvidence::default(); FRAME_BITS]);
        for bit in 0..FRAME_BITS {
            let measured = self.bit(power, preamble_start, bit)?;
            if measured.early_energy > measured.late_energy {
                bytes[bit / 8] |= 0x80 >> (bit % 8);
            }
            if let Some(evidence) = &mut evidence {
                evidence[bit] = measured;
            }
        }
        if let (Some(trace), Some(evidence)) = (trace, evidence) {
            *trace = evidence;
        }
        Ok(bytes)
    }

    pub(crate) fn frame_lookahead(&self) -> usize {
        // Cover any fractional preamble edge within the first cell.
        self.boundary(1.0, PREAMBLE_HALF_CELLS + 2 * FRAME_BITS)
            .ceil() as usize
    }

    /// At 2 MS/s each nominal PPM half-cell has just one sample. Fit a
    /// two-tap power model whose second tap describes spill into the next
    /// sample, using the four pulse cells and two trailing preamble cells.
    pub(crate) fn slice_delayed_pulse(&self, power: &[f32]) -> Option<[u8; 14]> {
        let frame_cells = PREAMBLE_HALF_CELLS + 2 * FRAME_BITS;
        if self.half_cell_samples != 1.0 {
            return None;
        }
        let power = power.get(..frame_cells)?;
        let main = [0, 2, 7, 9]
            .into_iter()
            .map(|i| f64::from(power[i]))
            .sum::<f64>()
            / 4.0;
        let tail = (f64::from(power[3]) + f64::from(power[10])) / 2.0;
        // This alternative specifically models a substantial delayed
        // component behind a stronger main tap.
        if tail <= main * 0.25 || tail >= main {
            return None;
        }
        Some(decode_delayed_pairs(
            &power[PREAMBLE_HALF_CELLS..],
            main,
            tail,
        ))
    }

    /// The five header bits of a candidate, or `None` where the samples end
    /// before them.
    pub(crate) fn downlink_format(&self, sums: RunningSum<'_>, start: f64) -> Option<u8> {
        if self.boundary(start, PREAMBLE_HALF_CELLS + 10) > sums.power.len() as f64 {
            return None;
        }
        Some((0..5).fold(0, |format, bit| {
            (format << 1) | u8::from(self.one(sums, start, bit))
        }))
    }

    /// [`Self::slice_frame`]'s decisions, from the running sum.
    pub(crate) fn frame_bytes(&self, sums: RunningSum<'_>, start: f64) -> Option<[u8; 14]> {
        let end = self.boundary(start, PREAMBLE_HALF_CELLS + 2 * FRAME_BITS);
        if end > sums.power.len() as f64 {
            return None;
        }
        let mut bytes = [0; 14];
        for bit in 0..FRAME_BITS {
            bytes[bit / 8] |= u8::from(self.one(sums, start, bit)) << (7 - bit % 8);
        }
        Some(bytes)
    }

    fn one(&self, sums: RunningSum<'_>, start: f64, bit: usize) -> bool {
        let first_half = PREAMBLE_HALF_CELLS + 2 * bit;
        let edges = [0, 1, 2].map(|half| Edge::new(self.boundary(start, first_half + half)));
        sums.energy(edges[0], edges[1]) > sums.energy(edges[1], edges[2])
    }

    fn boundary(&self, start: f64, half_cell: usize) -> f64 {
        start + half_cell as f64 * self.half_cell_samples
    }

    fn bit(&self, power: &[f32], start: f64, bit: usize) -> Result<BitEvidence, PpmError> {
        let first_half = PREAMBLE_HALF_CELLS + 2 * bit;
        let middle = self.boundary(start, first_half + 1);
        Ok(BitEvidence {
            early_energy: integrate(power, self.boundary(start, first_half), middle)?,
            late_energy: integrate(power, middle, self.boundary(start, first_half + 2))?,
        })
    }
}

fn decode_delayed_pairs(power: &[f32], main: f64, tail: f64) -> [u8; 14] {
    // Viterbi states are the previous bit. Its late cell was on for a
    // zero and can contribute tail power to the current early cell.
    // Before the payload the preamble's last cell is nominally quiet.
    let mut costs = [f64::INFINITY, 0.0];
    let mut backtrack = [[0; 2]; FRAME_BITS];
    for (pair, previous) in power.as_chunks::<2>().0.iter().zip(&mut backtrack) {
        let [early, late] = pair.map(f64::from);
        let mut next = [0.0; 2];
        for bit in 0..2 {
            let (early_target, late_target) = if bit == 0 { (0.0, main) } else { (main, tail) };
            let after_zero = costs[0] + (early - (early_target + tail)).powi(2);
            let after_one = costs[1] + (early - early_target).powi(2);
            let (cost, from) = if after_zero < after_one {
                (after_zero, 0)
            } else {
                (after_one, 1)
            };
            previous[bit] = from;
            next[bit] = cost + (late - late_target).powi(2);
        }
        costs = next;
    }
    let mut selected = usize::from(costs[1] < costs[0]);
    let mut bytes = [0; 14];
    for (bit, previous) in backtrack.iter().enumerate().rev() {
        bytes[bit / 8] |= (selected as u8) << (7 - bit % 8);
        selected = previous[selected];
    }
    bytes
}

/// A place between samples: the cell it falls in and how far into it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    cell: usize,
    fraction: f64,
}

impl Edge {
    pub(crate) fn new(sample: f64) -> Self {
        let cell = sample as usize;
        Self {
            cell,
            fraction: sample - cell as f64,
        }
    }

    pub(crate) fn sample(self) -> f64 {
        self.cell as f64 + self.fraction
    }
}

/// Checked power samples with their running sum, one entry longer, so the
/// energy between any two edges is a subtraction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunningSum<'a> {
    pub power: &'a [f32],
    pub sums: &'a [f64],
}

impl RunningSum<'_> {
    pub(crate) fn energy(self, start: Edge, end: Edge) -> f64 {
        let before = self.until(start);
        let after = self.until(end);
        let energy = after - before;
        // Preserve weak windows just after a much stronger sample.
        if before > 0.0 && energy <= after * (8.0 * f64::EPSILON) {
            integrate(self.power, start.sample(), end.sample()).unwrap_or(energy)
        } else {
            energy
        }
    }

    fn until(self, edge: Edge) -> f64 {
        let partial = self.power.get(edge.cell).copied().unwrap_or(0.0);
        self.sums[edge.cell] + f64::from(partial) * edge.fraction
    }
}

pub(crate) fn half_cell_samples(rate_hz: f64) -> Result<f64, PpmError> {
    if !rate_hz.is_finite() || rate_hz < 2_000_000.0 {
        return Err(PpmError::InvalidSampleRate);
    }
    Ok(rate_hz / 2_000_000.0)
}

pub(crate) fn sample_power(sample: f32, index: usize) -> Result<f64, PpmError> {
    if !sample.is_finite() || sample < 0.0 {
        return Err(PpmError::InvalidPower { index });
    }
    Ok(f64::from(sample))
}

pub(crate) fn integrate(power: &[f32], start: f64, end: f64) -> Result<f64, PpmError> {
    let first = start.floor() as usize;
    let last = end.ceil() as usize;
    let mut energy = 0.0;
    for (offset, &sample) in power[first..last].iter().enumerate() {
        let index = first + offset;
        let left = index as f64;
        let overlap = end.min(left + 1.0) - start.max(left);
        energy += sample_power(sample, index)? * overlap;
    }
    Ok(energy)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Df17Frame;

    // PR #22, src/signal/adsb.rs, REFERENCE_FRAME and modulate_reference_frame.
    pub(crate) const ARCHIVED_FRAME: [u8; 14] = [
        0x8D, 0x4B, 0xB4, 0x63, 0x00, 0x3D, 0x10, 0x00, 0x00, 0x00, 0x00, 0x1B, 0x5B, 0xEC,
    ];
    // https://mode-s.org/1090mhz/content/ads-b/8-error-control.html
    pub(crate) const PUBLISHED_FRAME: [u8; 14] = [
        0x8D, 0x40, 0x6B, 0x90, 0x20, 0x15, 0xA6, 0x78, 0xD4, 0xD2, 0x20, 0xAA, 0x4B, 0xDA,
    ];

    /// Point-sample the rectangular pulses or average the complex voltage
    /// over a cell with 16 sub-samples. Convert those IQ values into power.
    pub(crate) fn sampled_power(
        bytes: &[u8; 14],
        rate: f64,
        start: f64,
        subsamples: usize,
    ) -> Vec<f32> {
        let samples_per_us = rate / 1_000_000.0;
        let len = (start + 120.0 * samples_per_us).ceil() as usize;
        (0..len)
            .map(|index| {
                let on = (0..subsamples)
                    .filter(|&sub| {
                        let fraction = (sub as f64 + 0.5) / subsamples as f64;
                        let time_us = (index as f64 + fraction - start) / samples_per_us;
                        pulse_at(bytes, time_us)
                    })
                    .count();
                let voltage = on as f32 / subsamples as f32;
                let (i, q) = (0.6 * voltage, 0.8 * voltage);
                i * i + q * q
            })
            .collect()
    }

    pub(crate) use crate::testing::pulse_at;

    pub(crate) fn delayed_pulse_fixture() -> Vec<f32> {
        let ideal = sampled_power(&ARCHIVED_FRAME, 2_000_000.0, 0.0, 1);
        let mut delayed = ideal.clone();
        for (next, previous) in delayed[1..].iter_mut().zip(&ideal) {
            *next += 0.9 * previous;
        }
        // Bit 11 is a zero after a zero. Spill and a small injection
        // make its nominally off early half stronger than its late half.
        delayed[PREAMBLE_HALF_CELLS + 2 * 11] += 0.25;
        delayed
    }

    #[test]
    fn sequence_decisions_account_for_spill_from_the_previous_bit() {
        let rate = 2_000_000.0;
        let slicer = PpmSlicer::new(rate).unwrap();
        let delayed = delayed_pulse_fixture();
        let ordinary = slicer.slice_frame(&delayed, 0.0, None).unwrap();
        assert_ne!(ordinary, ARCHIVED_FRAME);
        assert!(Df17Frame::try_from(ordinary.as_slice()).is_err());
        assert_eq!(slicer.slice_delayed_pulse(&delayed), Some(ARCHIVED_FRAME));
        assert_eq!(slicer.slice_delayed_pulse(&delayed[..239]), None);
        assert_eq!(
            slicer.slice_delayed_pulse(&sampled_power(&ARCHIVED_FRAME, rate, 0.0, 1)),
            None
        );
        let airspy = PpmSlicer::new(2_500_000.0).unwrap();
        assert_eq!(airspy.slice_delayed_pulse(&delayed), None);
    }

    #[test]
    fn slices_both_reference_frames_across_fractional_phases_and_rates() {
        for rate in [2_400_000.0, 2_500_000.0, 6_000_000.0, 10_000_000.0] {
            let slicer = PpmSlicer::new(rate).unwrap();
            for expected in [ARCHIVED_FRAME, PUBLISHED_FRAME] {
                for phase in 0..64 {
                    let start = 5.0 + f64::from(phase) / 64.0;
                    for subsamples in [1, 16] {
                        let power = sampled_power(&expected, rate, start, subsamples);
                        let actual = slicer.slice_frame(&power, start, None).unwrap();
                        assert_eq!(actual, expected, "{rate} Hz, phase {phase}, {subsamples}x");
                        assert!(Df17Frame::try_from(actual.as_slice()).is_ok());
                    }
                }
            }
        }
    }

    #[test]
    fn reports_the_fractional_overlap_of_each_half_cell() {
        let slicer = PpmSlicer::new(2_500_000.0).unwrap();
        let mut power = [0.0; 301];
        power[20..23].copy_from_slice(&[2.0, 4.0, 8.0]);
        let mut trace = [BitEvidence::default(); FRAME_BITS];
        let bytes = slicer.slice_frame(&power, 0.25, Some(&mut trace)).unwrap();
        assert_eq!(trace[0].early_energy, 3.5);
        assert_eq!(trace[0].late_energy, 8.0);
        assert!((trace[0].margin() - (-4.5 / 11.5)).abs() < 1e-12);
        assert_eq!(bytes[0] & 0x80, 0);
        assert_eq!(trace[111].margin(), 0.0);
        assert!(matches!(
            slicer.slice_frame(&power[..300], 0.25, None),
            Err(PpmError::IncompleteFrame)
        ));
    }

    #[test]
    fn consumes_the_exact_length_at_an_integral_boundary() {
        let slicer = PpmSlicer::new(10_000_000.0).unwrap();
        let mut trace = [BitEvidence::default(); FRAME_BITS];
        assert_eq!(
            slicer.slice_frame(&[1.0; 1200], 0.0, Some(&mut trace)),
            Ok([0; 14])
        );
        assert!(trace
            .iter()
            .all(|bit| bit.early_energy == 5.0 && bit.late_energy == 5.0));
        assert_eq!(
            slicer.slice_frame(&[0.0; 1199], 0.0, None),
            Err(PpmError::IncompleteFrame)
        );
    }

    #[test]
    fn rejects_invalid_rate_start_and_used_power() {
        for rate in [f64::NAN, f64::INFINITY, -1.0, 1_999_999.0] {
            assert!(matches!(
                PpmSlicer::new(rate),
                Err(PpmError::InvalidSampleRate)
            ));
        }
        let slicer = PpmSlicer::new(2_500_000.0).unwrap();
        for start in [f64::NAN, f64::INFINITY, -0.25] {
            assert_eq!(
                slicer.slice_frame(&[], start, None),
                Err(PpmError::InvalidStart)
            );
        }
        let mut power = [0.0; 300];
        let marker = BitEvidence {
            early_energy: 5.0,
            late_energy: 0.0,
        };
        let mut trace = [marker; FRAME_BITS];
        for invalid in [f32::NAN, f32::INFINITY, -0.25] {
            power[299] = invalid;
            assert_eq!(
                slicer.slice_frame(&power, 0.0, Some(&mut trace)),
                Err(PpmError::InvalidPower { index: 299 })
            );
            assert_eq!(trace, [marker; FRAME_BITS]);
        }
    }
}

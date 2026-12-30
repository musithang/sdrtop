// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Device-agnostic per-block sample accumulation. Every IQ backend funnels its
//! raw byte blocks through here: HackRF from its `extern "C"` callback,
//! RTL-SDR from its owned read thread, SoapySDR from its read loop.
//!
//! **In two halves, on two threads**, and the split is the point. [`arrive`]
//! runs on the driver's thread and does only what must happen the moment a
//! block arrives: stamp its place in the stream, read the settings it was
//! captured under, hand it to the recorder. [`digest`] does everything else,
//! on the intake thread (`super::intake`), so the driver is never kept waiting
//! by the work. A HackRF whose transfer thread was kept waiting lost a third of
//! its samples at 20 Msps without a word: the radio's own buffer overflowed
//! while the callback was still folding the previous block. Only the byte→sample decode
//! branches on [`SampleFormat`]; the saturation test, every accumulator, the
//! histogram, drops, jitter, and the hand-off to the FFT worker are identical.
//! The rail a sample is tested against is the *declared full scale*, which is
//! also what the histogram bins and the peak level use, so the ADC bench's three
//! readings of one sample cannot disagree.

use std::time::Instant;

use super::traits::{RxContext, SampleFormat, SampleGeometry};

/// Closest two constellation samples may be taken, in I/Q pairs.
///
/// A floor, not the stride: see [`const_stride`]. Adjacent samples of a band-
/// limited stream are correlated, and a scope wants points that are not.
const CONST_DECIMATE: usize = 1024;
/// Constellation points one block may contribute.
///
/// A budget spread over the whole block rather than a cap that stops partway.
/// It bounds the per-block vector and the drain-and-extend the lock below pays
/// for, and it sets how fast the [`crate::state::CONSTELLATION_CAP`]-deep ring
/// turns over: sixteen blocks, which is about 210 ms of a 10 Msps HackRF.
const CONST_MAX_PER_BLOCK: usize = 64;

/// Pairs between constellation samples, for a block of this many pairs.
///
/// At least [`CONST_DECIMATE`], and otherwise wide enough that the budget
/// reaches the end of the block.
///
/// **The budget used to truncate instead.** A HackRF transfer is 131072 pairs,
/// which offers 128 candidates at a fixed stride of 1024, and the 64-point
/// budget ran out halfway: every point in the cloud came from the first half of
/// every transfer, and so did the ellipse, the EVM and the MER fitted to it. A
/// burst landing in the second half was in none of them. The smaller blocks the
/// other two backends deliver never reached the budget, so nothing there
/// changes.
fn const_stride(pairs: usize) -> usize {
    CONST_DECIMATE.max(pairs.div_ceil(CONST_MAX_PER_BLOCK))
}

/// The most 6 dB bands the ADC's band histogram keeps: one a bit of a
/// 16-bit converter, the widest any radio here delivers.
pub const ADC_BANDS: usize = 16;

/// The 6 dB band of the ADC's band histogram a centered sample falls in, one
/// a bit: band 0 holds `|v|` from half of full scale up (the converter's top
/// bit), band `k` from `fs / 2^(k+1)` to `fs / 2^k`, and the last band the
/// converter has holds everything below it, zero included.
///
/// The reference the fast path is checked against: the plain definition, a
/// comparison per band.
#[cfg(test)]
fn band_bin(g: &SampleGeometry, v: i64) -> usize {
    let fs = (g.full_scale as i64).max(1) as u64;
    let last = band_count(g) - 1;
    let a = v.unsigned_abs();
    (0..last).find(|&k| a << (k + 1) >= fs).unwrap_or(last)
}

/// The bands the converter has: its own depth, at most [`ADC_BANDS`].
fn band_count(g: &SampleGeometry) -> usize {
    (g.bits() as usize).clamp(1, ADC_BANDS)
}

/// Counts per bucket of the *amplitude* histogram, which spans 0..+FS rather
/// than −FS..+FS and so uses half the width.
#[inline]
fn amp_bin_width(full_scale: i64) -> u64 {
    (full_scale as u64 / 32).max(1)
}

/// Where a sample lands in the two histograms, decided once per block.
///
/// **A shift where a bucket is a power of two wide**, which it is on every
/// 8-bit and 16-bit converter, and the division otherwise. The two agree
/// exactly: for a numerator that is not negative, a shift by `k` is a division
/// by `2^k`, and a negative one (a sample past minus full scale) clamps to
/// bucket 0 either way. The divisions this replaces were the largest single
/// cost of the per-sample fold, measured: four a pair, on the thread that must
/// keep up with the radio.
#[derive(Clone, Copy, Default)]
struct Bins {
    fs: i64,
    /// `log2(fs)` where the full scale is a power of two, which makes a
    /// sample's band its leading zeros; the comparison otherwise.
    fs_log2: Option<u32>,
    /// The last band the converter has.
    last_band: usize,
    amp_width: u64,
    amp_shift: Option<u32>,
}

/// Everything the fold needs to know about one centered sample.
///
/// Worked out per sample on a 16-bit radio, and looked up on an 8-bit one,
/// where a byte has only 256 values: [`Bins::table`].
#[derive(Clone, Copy, Default)]
struct Sample {
    v: i64,
    rail: bool,
    /// Its 6 dB band, one a bit: [`Bins::band`].
    band: u8,
    /// `|v|`, and its amplitude bucket. The pair's Chebyshev amplitude is the
    /// larger of its two, and so is its bucket, because the bucketing never
    /// puts a larger amplitude in a lower bucket.
    abs: u32,
    amp_bucket: u8,
}

impl Bins {
    /// One decoded sample, with its buckets.
    #[inline(always)]
    fn sample(&self, (v, rail): (i64, bool)) -> Sample {
        let abs = v.unsigned_abs();
        Sample {
            v,
            rail,
            band: self.band(abs) as u8,
            abs: abs as u32,
            amp_bucket: self.amp(abs) as u8,
        }
    }

    /// Every byte of an 8-bit format, decoded and bucketed once.
    fn table(&self, format: SampleFormat) -> [Sample; 256] {
        std::array::from_fn(|b| self.sample(decode(format, self.fs, b as u8)))
    }

    fn new(g: &SampleGeometry) -> Self {
        let fs = g.full_scale as i64;
        let amp_width = amp_bin_width(fs);
        let shift = |w: u64| w.is_power_of_two().then(|| w.trailing_zeros());
        Self {
            fs,
            fs_log2: (fs > 1).then(|| shift(fs as u64)).flatten(),
            last_band: band_count(g) - 1,
            amp_width,
            amp_shift: shift(amp_width),
        }
    }

    /// The 6 dB band of a sample's `|v|`, one a bit: band 0 from half of
    /// full scale up, band `k` from `fs / 2^(k+1)` to `fs / 2^k`, the
    /// converter's last band everything below. A leading-zero count where
    /// the full scale is a power of two, which it is on every converter
    /// here; a comparison a band otherwise. The tests check it against the
    /// plain comparisons on every input.
    #[inline]
    fn band(&self, abs: u64) -> usize {
        if abs == 0 {
            return self.last_band;
        }
        let k = match self.fs_log2 {
            // |v| at or above fs / 2^(k+1) is band k: the bit below the
            // full scale's that |v|'s highest bit sits on.
            Some(l) => (l as i64 - 1 - abs.ilog2() as i64).max(0) as usize,
            None => {
                let fs = self.fs.max(1) as u64;
                (0..self.last_band)
                    .find(|&k| abs << (k + 1) >= fs)
                    .unwrap_or(self.last_band)
            }
        };
        k.min(self.last_band)
    }

    /// The amplitude histogram's bucket for a Chebyshev amplitude.
    #[inline]
    fn amp(&self, amp: u64) -> usize {
        let bucket = match self.amp_shift {
            Some(k) => amp >> k,
            None => amp / self.amp_width,
        };
        (bucket as usize).min(31)
    }
}

/// Both halves at once, on the caller's thread: [`arrive`] then [`digest`].
///
/// What the tests drive; a backend goes through `super::intake::deliver`.
/// `dropped_pairs` is the backend's short-transfer count (HackRF computes it
/// from `buffer_length − valid_length`; RTL-SDR has no equivalent and passes
/// 0). `now` is captured by the *caller* so jitter measures the true
/// inter-callback interval, not callback-entry-plus-processing time.
#[cfg(test)]
pub fn process_block(
    buf: &[u8],
    geometry: SampleGeometry,
    dropped_pairs: u64,
    ctx: &RxContext,
    now: Instant,
) {
    let arrival = arrive(buf, geometry, dropped_pairs, ctx, now);
    digest(buf, geometry, &arrival, 0, ctx);
}

/// What was true when a block arrived, taken on the driver's thread and
/// carried with the block to wherever it is digested.
#[derive(Clone, Copy)]
pub struct Arrival {
    cal: crate::state::IqCalState,
    fft_enabled: bool,
    demod_enabled: bool,
    net_enabled: bool,
    pager_enabled: bool,
    adsb_enabled: bool,
    castaway_enabled: bool,
    ft8_enabled: bool,
    doppler_enabled: bool,
    floor_enabled: bool,
    listen_enabled: bool,
    watch_enabled: bool,
    /// Unix seconds at arrival, taken only when something needs it (the FT8
    /// feed, a recording); zero otherwise.
    arrived_unix: f64,
    centre_hz: u64,
    rate_hz: f64,
    /// The block's place in the stream, after the pairs the driver lost.
    pub first_pair: u64,
    pub dropped_pairs: u64,
    now: Instant,
}

/// The half that runs on the driver's thread: stamp, snapshot, record.
///
/// One short lock, one atomic add, and while a recording runs one copy.
/// Nothing here grows with the work the block will cause.
pub fn arrive(
    buf: &[u8],
    geometry: SampleGeometry,
    dropped_pairs: u64,
    ctx: &RxContext,
    now: Instant,
) -> Arrival {
    let pairs = buf.len() / geometry.bytes_per_pair();

    // Snapshot the live correction state once (cheap Copy). The accumulators below
    // stay on the RAW samples, because a correction has to be built from what the
    // front end actually did, while a corrected copy of the stream feeds the FFT,
    // the demod and the constellation so the [D] DC-block / [C] auto-cal cleanup
    // is visible. What the bench *prints* is the residual after that correction
    // and not the raw impairment: this comment used to say otherwise, and the
    // split it was describing lives in `tasks::rx::metrics::iq_metrics`.
    // Read both feed gates in the same lock as the correction state - each
    // costs an extra copy of the block, so each must be free when switched off.
    // The NET, pager and FT8 gates are the engine's mode rather than switches
    // of their own: what the mode asks for is the only consumer, and a view
    // nobody asked for is not a reason to copy every block off the USB
    // callback.
    // The tuning is read in the same lock: it travels with the block, so a
    // worker that processes it later still knows where it was captured.
    // The recorder's gate is its own atomic, read before the lock so an idle
    // recorder adds nothing inside it; a running one takes the gain with the
    // tuning, from the same lock, so the file's gain and frequency are the
    // settings of one moment.
    let recording = ctx.record.armed();
    // The FFT's gate is whether a panel on screen reads the spectrum, or a
    // frequency reference was asked for, which the FFT worker measures from
    // the blocks it gets: at 20 Msps the transform is a core, and on a NET
    // view nothing reads it.
    let (
        cal,
        fft_enabled,
        demod_enabled,
        net_enabled,
        pager_enabled,
        adsb_enabled,
        castaway_enabled,
        ft8_enabled,
        doppler_enabled,
        floor_enabled,
        listen_enabled,
        watch_enabled,
        centre_hz,
        rate_hz,
        gain,
    ) = {
        let mut m = ctx.metrics.lock().unwrap_or_else(|e| e.into_inner());
        // What the radio delivered, counted where it arrives: a block the
        // intake later has no room for still crossed the USB link.
        m.radio.bytes_since_last_poll += buf.len() as u64;
        (
            m.iq.cal,
            m.spectrum.wanted || m.radio.reference_request,
            m.demod.enabled,
            m.mode.feeds.net,
            m.mode.feeds.pager,
            m.mode.feeds.adsb,
            m.mode.feeds.castaway,
            m.mode.feeds.ft8,
            m.mode.feeds.doppler,
            m.mode.feeds.floor,
            m.listen.tuning.is_some(),
            m.watch.band.is_some(),
            m.radio.frequency,
            m.radio.config_sample_rate,
            recording.then(|| (m.radio.gains.clone(), m.radio.amp_enabled)),
        )
    };
    // Where this block sits in the stream. The pairs the driver lost come
    // first - they happened before this block - and then the block itself, so
    // the next block's position is exactly past both.
    let first_pair = ctx.stream_pairs.fetch_add(
        dropped_pairs + pairs as u64,
        std::sync::atomic::Ordering::Relaxed,
    ) + dropped_pairs;
    // The wall clock, read once, and only when someone needs it: FT8 must
    // know when its samples were taken, and it is read here, on the driver's
    // thread, before any queue can delay the block.
    let arrived_unix = if ft8_enabled || gain.is_some() {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    } else {
        0.0
    };
    // The recorder takes the raw bytes, whatever the correction: a correction
    // can be applied to a recording afterwards and never taken out of one.
    if let Some((gains, boost)) = gain {
        ctx.record.offer(
            super::record_tap::BlockAt {
                first_pair,
                pairs: pairs as u64,
                driver_dropped: dropped_pairs,
                centre_hz,
                rate_hz,
                arrived_unix,
            },
            buf,
            gains,
            boost,
        );
    }

    Arrival {
        cal,
        fft_enabled,
        demod_enabled,
        net_enabled,
        pager_enabled,
        adsb_enabled,
        castaway_enabled,
        ft8_enabled,
        doppler_enabled,
        floor_enabled,
        listen_enabled,
        watch_enabled,
        arrived_unix,
        centre_hz,
        rate_hz,
        first_pair,
        dropped_pairs,
        now,
    }
}

/// Every per-sample figure of one block, with no lock and no state: the part
/// of [`digest`] that runs once for every pair.
fn accumulate(buf: &[u8], geometry: SampleGeometry, cal: crate::state::IqCalState) -> Accumulators {
    let format = geometry.format;
    let fs_counts = geometry.full_scale as i64;
    let pairs = buf.len() / geometry.bytes_per_pair();
    let correcting = cal.correcting();
    let mut acc = Accumulators {
        geometry,
        bins: Bins::new(&geometry),
        full_scale: geometry.full_scale,
        const_stride: const_stride(pairs),
        correcting,
        cal,
        ..Accumulators::default()
    };
    if correcting {
        acc.out.reserve(buf.len());
    }

    // The width branch is taken **once per block**, not once per sample. Both
    // arms call the same `fold`, so there is one copy of the accumulation and
    // two ways of getting a pair out of the bytes.
    match format {
        SampleFormat::Int8 | SampleFormat::Uint8 => {
            let table = acc.bins.table(format);
            for c in buf.as_chunks::<2>().0 {
                acc.fold(&table[c[0] as usize], &table[c[1] as usize]);
            }
        }
        SampleFormat::Int16 => {
            let bins = acc.bins;
            for c in buf.as_chunks::<4>().0 {
                acc.fold(
                    &bins.sample(decode_i16(fs_counts, [c[0], c[1]])),
                    &bins.sample(decode_i16(fs_counts, [c[2], c[3]])),
                );
            }
        }
        SampleFormat::Int32 => {
            let bins = acc.bins;
            let word = geometry.counts_per_word();
            for c in buf.as_chunks::<8>().0 {
                acc.fold(
                    &bins.sample(decode_i32(fs_counts, word, [c[0], c[1], c[2], c[3]])),
                    &bins.sample(decode_i32(fs_counts, word, [c[4], c[5], c[6], c[7]])),
                );
            }
        }
    }
    acc
}

/// The half that does the work: every accumulator, and the hand-off to the
/// FFT, demod and NET feeds.
///
/// `lost_before` is how many pairs never reached this function between the
/// previous block and this one besides the ones the driver reported: blocks
/// the intake queue had no room for. They are drops like any other, and the
/// feeds downstream are told a gap came before this block.
pub fn digest(
    buf: &[u8],
    geometry: SampleGeometry,
    arrival: &Arrival,
    lost_before: u64,
    ctx: &RxContext,
) {
    let Arrival {
        cal,
        fft_enabled,
        demod_enabled,
        net_enabled,
        pager_enabled,
        adsb_enabled,
        castaway_enabled,
        ft8_enabled,
        doppler_enabled,
        floor_enabled,
        listen_enabled,
        watch_enabled,
        arrived_unix,
        centre_hz,
        rate_hz,
        first_pair,
        dropped_pairs,
        now,
    } = *arrival;
    // The driver's own loss, kept apart from the intake's: the timing bench
    // says whose it was.
    let driver_dropped = dropped_pairs;
    let dropped_pairs = dropped_pairs + lost_before;
    let pairs = buf.len() / geometry.bytes_per_pair();
    let correcting = cal.correcting();
    let acc = accumulate(buf, geometry, cal);

    let Accumulators {
        saturated,
        i_sum,
        q_sum,
        i_sq,
        q_sq,
        iq_cross,
        hist: local_hist,
        bands: local_bands,
        peak: local_peak,
        consts: local_const,
        out: out_buf,
        ..
    } = acc;

    let block_seq: u64;
    // Outside the lock: it divides. Inside, only Instants are compared.
    let lead = crate::state::Lead::of(now, first_pair + pairs as u64, rate_hz);

    // Single brief lock to flush accumulated results - O(1), no loops inside.
    {
        let Ok(mut m) = ctx.metrics.lock() else {
            if fft_enabled {
                let taken = ctx.sample_tx.try_send(buf.to_vec()).is_ok();
                ctx.fft_feed.record(ctx.sample_tx.len(), taken);
            }
            return;
        };

        if dropped_pairs > 0 {
            m.acc.drops += dropped_pairs;
            m.signal.total_drops_session += dropped_pairs;
            m.signal.driver_drops_session += driver_dropped;
        }

        m.acc.saturated += saturated;
        m.acc.i_sum += i_sum;
        m.acc.q_sum += q_sum;
        m.acc.i_sq_sum += i_sq as u128;
        m.acc.q_sq_sum += q_sq as u128;
        m.acc.iq_cross_sum += i128::from(iq_cross);
        m.acc.sample_count += pairs as u64;

        for (acc, &local) in m.acc.iq_hist.iter_mut().zip(local_hist.iter()) {
            *acc += local;
        }
        for (acc, &local) in m.acc.adc_band_hist.iter_mut().zip(local_bands.iter()) {
            *acc += local;
        }
        m.acc.peak_amp = m.acc.peak_amp.max(local_peak);

        if !local_const.is_empty() {
            let cap = crate::state::CONSTELLATION_CAP;
            let excess = m.iq.constellation.len() + local_const.len();
            if excess > cap {
                m.iq.constellation.drain(..excess - cap);
            }
            m.iq.constellation.extend(local_const.iter().copied());
        }

        if let Some(last) = m.acc.last_callback {
            let gap_us = now.duration_since(last).as_micros() as u64;
            m.acc.jitter_sum_us += gap_us;
            m.acc.jitter_sq_sum += gap_us.saturating_mul(gap_us);
            m.acc.jitter_count += 1;
            // Rolling per-callback gap ring for the lab_timing strip chart. Bounded
            // FIFO; the poll task only snapshots it, so it stays continuous across
            // the 200 ms windows the sum/variance accumulators reset on.
            if m.acc.cb_gaps_us.len() >= crate::state::CB_GAP_HISTORY_LEN {
                m.acc.cb_gaps_us.pop_front();
            }
            m.acc.cb_gaps_us.push_back(gap_us);
        }
        m.acc.last_callback = Some(now);
        if let Some(lead) = lead {
            if m.acc.relay_earliest.is_none_or(|e| lead.key < e.key) {
                m.acc.relay_earliest = Some(lead);
            }
            if m.acc.relay_latest.is_none_or(|l| lead.key > l.key) {
                m.acc.relay_latest = Some(lead);
            }
        }
        // Stamped here, inside the lock that already runs, so the demod can tell a
        // contiguous run of blocks from one interrupted by a drop.
        m.demod.block_seq = m.demod.block_seq.wrapping_add(1);
        block_seq = m.demod.block_seq;
    }

    // Forward the corrected stream when a correction is active, else the raw bytes.
    let forward = if correcting { out_buf } else { buf.to_vec() };
    // The demod sees the same corrected stream as the FFT: a residual DC offset
    // would otherwise land straight on the discriminator's carrier-offset reading,
    // since a centre-tuned channel sits exactly on the DC spike.
    //
    // `dropped_pairs` travels with it. The sequence number is stamped in this
    // function, so it can only record a block lost after this point; samples the
    // driver threw away never became a block and leave the numbers consecutive.
    // Without the flag the demod read the run as unbroken straight across the
    // hole, and CTCSS reported a tone measured over the join.
    if demod_enabled {
        ctx.demod_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .ok();
    }
    // The third feed, and the one that counts what it could not take. A Wi-Fi
    // frame at 6 Mbps carrying 1500 bytes is 2 ms, which at 20 Msps is 40 000
    // samples and several driver blocks: one block lost in the middle destroys
    // the frame. An unbounded queue would only move that failure into memory, so
    // this drops like the other two - and, unlike the other two, says so.
    if net_enabled {
        let taken = ctx
            .net_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.net_feed.record(ctx.net_tx.len(), taken);
    }
    // The fourth feed, counted for the third's reason: a page's codewords run
    // across blocks, and one lost block in the middle destroys them.
    if pager_enabled {
        let taken = ctx
            .pager_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.pager_feed.record(ctx.pager_tx.len(), taken);
    }
    // Beside it, for the pager's reason: a frame lost in a lost block is
    // an aircraft not heard, and the count says so.
    if adsb_enabled {
        let taken = ctx
            .adsb_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.adsb_feed.record(ctx.adsb_tx.len(), taken);
    }
    // And Iridium's.
    if castaway_enabled {
        let taken = ctx
            .castaway_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.castaway_feed.record(ctx.castaway_tx.len(), taken);
    }
    // The fifth, for the pager's reason, with the arrival time FT8's cycles
    // are cut by.
    if ft8_enabled {
        let taken = ctx
            .ft8_tx
            .try_send(super::TimedBlock {
                block: super::StreamBlock {
                    seq: block_seq,
                    gap_before: dropped_pairs > 0,
                    bytes: forward.clone(),
                    first_pair,
                    centre_hz,
                    rate_hz,
                },
                arrived_unix,
            })
            .is_ok();
        ctx.ft8_feed.record(ctx.ft8_tx.len(), taken);
    }
    // The sixth, for the pager's reason: a lost block breaks the phase of
    // the window it falls in.
    if doppler_enabled {
        let taken = ctx
            .doppler_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.doppler_feed.record(ctx.doppler_tx.len(), taken);
    }
    // The seventh, for the same reason: a lost block cuts a frame short.
    if floor_enabled {
        let taken = ctx
            .floor_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.floor_feed.record(ctx.floor_tx.len(), taken);
    }
    // The eighth, to the listening worker, while something is listened to:
    // a lost block is a gap in the sound, which the worker fades over and
    // counts.
    if listen_enabled {
        let taken = ctx
            .listen_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.listen_feed.record(ctx.listen_tx.len(), taken);
    }
    // The ninth, to the watch worker, while a band is watched: a lost block
    // is a gap the worker marks on the overs it falls in.
    if watch_enabled {
        let taken = ctx
            .watch_tx
            .try_send(super::StreamBlock {
                seq: block_seq,
                gap_before: dropped_pairs > 0,
                bytes: forward.clone(),
                first_pair,
                centre_hz,
                rate_hz,
            })
            .is_ok();
        ctx.watch_feed.record(ctx.watch_tx.len(), taken);
    }
    // The one point where a lost block is observable. This channel is lossy by
    // design - dropping under load beats blocking the USB callback - but lossy
    // and invisible are different things: it carries no sequence number, so once
    // `try_send` has returned there is nothing downstream that can tell the block
    // ever existed. The depth is read straight after, which can only understate
    // it if the worker drained the queue in between.
    // Not offered, not lost: with nobody reading the spectrum the block is
    // not the FFT feed's to count.
    if fft_enabled {
        let taken = ctx.sample_tx.try_send(forward).is_ok();
        ctx.fft_feed.record(ctx.sample_tx.len(), taken);
    }
}

/// The running totals one block folds into, and the per-pair body that fills
/// them.
///
/// Split out so the two sample widths share one accumulation instead of two
/// copies that agree only until someone edits one of them. The width branch
/// lives outside the loop, in `process_block`, which is the same discipline
/// `signal::fft::frame` uses: an answer that cannot change within a block is not
/// worth asking thousands of times.
#[derive(Default)]
struct Accumulators {
    geometry: SampleGeometry,
    /// The histograms' bucketing, precomputed once.
    bins: Bins,
    /// Pairs between constellation samples, from this block's own length.
    const_stride: usize,
    /// Pairs until the next constellation sample: a countdown rather than a
    /// remainder, because a remainder is a division every pair.
    until_const: usize,
    full_scale: f32,
    cal: crate::state::IqCalState,
    correcting: bool,

    saturated: u64,
    i_sum: i64,
    q_sum: i64,
    i_sq: i64,
    q_sq: i64,
    iq_cross: i64,
    hist: [u64; 32],
    /// Every I and Q sample by its 6 dB band, one a bit: how much of the
    /// converter the signal uses.
    bands: [u64; ADC_BANDS],
    /// Loudest |i|,|q| this block.
    peak: u32,
    consts: Vec<(f32, f32)>,
    /// Corrected samples re-encoded for the display path. Empty unless a
    /// correction is live.
    out: Vec<u8>,
}

impl Accumulators {
    /// Fold one decoded I/Q pair in, in the order the block holds them: the
    /// constellation countdown relies on it.
    ///
    /// `always`, because the hint alone left it a call per pair, measured:
    /// every running sum went back to memory between two samples.
    #[inline(always)]
    fn fold(&mut self, si: &Sample, sq: &Sample) {
        let (i, q) = (si.v, sq.v);
        self.i_sum += i;
        self.q_sum += q;
        self.i_sq += i * i;
        self.q_sq += q * q;
        self.iq_cross += i * q;
        self.saturated += u64::from(si.rail) + u64::from(sq.rail);
        // Chebyshev distance over 32 bins. `unsigned_abs` of the centered value
        // can reach full scale itself (the -FS extreme); the bucket is clamped
        // to the last bin (`Bins::amp`) instead of indexing [32] and panicking
        // inside the RX callback.
        self.hist[si.amp_bucket.max(sq.amp_bucket) as usize] += 1;
        // Both on the RAW samples: the physical ADC's-eye view.
        self.peak = self.peak.max(si.abs.max(sq.abs));
        self.bands[si.band as usize] += 1;
        self.bands[sq.band as usize] += 1;

        // Display path: corrected samples feed the FFT (re-encoded bytes) and the
        // constellation. When no correction is active these equal the raw samples.
        let (ci, cq) = if self.correcting {
            self.cal.apply(i as f32, q as f32)
        } else {
            (i as f32, q as f32)
        };
        if self.correcting {
            encode_into(&mut self.out, ci, cq, &self.geometry);
        }
        // Constellation decimation: one normalised (I, Q) pair per stride, and
        // the stride is chosen so the budget lands evenly across the whole
        // block rather than running out inside it. Frozen ([F]) → stop
        // collecting so the cloud holds its last shape.
        if self.until_const == 0 {
            if !self.cal.frozen {
                self.consts
                    .push((ci / self.full_scale, cq / self.full_scale));
            }
            self.until_const = self.const_stride;
        }
        self.until_const -= 1;
    }
}

/// Re-encode one corrected (I, Q) sample back to the wire byte format, clamping
/// to the device's own range. Used only when a correction is active.
fn encode_into(out: &mut Vec<u8>, i: f32, q: f32, g: &SampleGeometry) {
    let hi = g.full_scale - 1.0;
    let lo = -g.full_scale;
    let ci = i.round().clamp(lo, hi) as i32;
    let cq = q.round().clamp(lo, hi) as i32;
    match g.format {
        SampleFormat::Int8 => {
            out.push(ci as i8 as u8);
            out.push(cq as i8 as u8);
        }
        SampleFormat::Uint8 => {
            out.push((ci + 128) as u8);
            out.push((cq + 128) as u8);
        }
        SampleFormat::Int16 => {
            out.extend_from_slice(&(ci as i16).to_le_bytes());
            out.extend_from_slice(&(cq as i16).to_le_bytes());
        }
        SampleFormat::Int32 => {
            out.extend_from_slice(&ci.to_le_bytes());
            out.extend_from_slice(&cq.to_le_bytes());
        }
    }
}

/// Whether a centered sample sits on the converter's own rail.
///
/// **Against the declared full scale, not against the container.** A twelve-bit
/// converter handing over sixteen-bit words rails at 2047 counts and never comes
/// near 32767, so a test written against `i16::MAX` cannot fire on one - and
/// every SoapySDR radio that reports `CS16` with a full scale below 32768 is
/// exactly that. The saturation reading stayed at 0.00 % for the whole session
/// while the ADC's histogram was slammed into its top bucket and the peak read
/// 0 dBFS: three accounts of one sample, and only this one said the front end
/// was fine.
///
/// `full_scale - 1` on the positive side and `-full_scale` on the negative,
/// which is what two's complement gives at every width: 127 / -128 at eight
/// bits, 2047 / -2048 at twelve, 32767 / -32768 at sixteen.
///
/// A full scale below one count locates no rail at all, and a clip cannot be
/// asserted against a rail nobody can find. `soapy::caps::geometry_for` refuses
/// such a scale before it can reach here and both native backends report 128, so
/// this is the unreachable case declining to answer rather than calling every
/// sample in the block a clip.
#[inline]
fn on_rail(full_scale: i64, v: i64) -> bool {
    full_scale >= 1 && (v >= full_scale - 1 || v <= -full_scale)
}

/// Decode one raw byte of an 8-bit format into a centered signed value in
/// [-128, 127], and say whether it sits on a rail.
///
/// The two formats differ only here: HackRF sends `Int8`, RTL-SDR `Uint8` whose
/// analogue zero sits between code 127 and code 128. Centering by 128 rather
/// than by 127.5 is what keeps this an integer path, and every accumulator below
/// it integer with it: a half-count offset would have to be carried in floats
/// through the whole per-sample loop to buy back a shift that is the same for
/// every sample in it.
///
/// It is **not** negligible where it lands, though, whatever this comment used
/// to say. Half an LSB is 0.0039 of full scale, which is 78 % of the DC offset
/// the IQ bench warns at and a -45 dBFS floor under a spike it grades from -40:
/// no RTL-SDR could read better than that however clean its front end. Nothing
/// here changes, because the fix costs nothing where the arithmetic is already
/// floating point - see [`SampleGeometry::centre_bias`] and the one place that
/// adds it back, `tasks::rx::metrics::iq_metrics`.
///
/// `#[inline]` because this runs twice per sample in the RX callback.
#[inline]
fn decode(format: SampleFormat, full_scale: i64, b: u8) -> (i64, bool) {
    let v = match format {
        SampleFormat::Int8 => b as i8 as i64,
        SampleFormat::Uint8 => b as i64 - 128,
        // Unreachable: `process_block` sends 16- and 32-bit blocks down their
        // own arms, where one byte on its own means nothing.
        SampleFormat::Int16 | SampleFormat::Int32 => return (0, false),
    };
    (v, on_rail(full_scale, v))
}

/// Decode one little-endian signed 16-bit component, and say whether it sits on
/// a rail.
///
/// Little endian because that is what `SOAPY_SDR_CS16` is on every platform
/// sdrtop runs on. Getting the byte order wrong here does not crash: it produces
/// a spectrum that looks plausible and is wrong, which is the hardest kind of
/// bug to notice, so the test asserts against a literal byte pair rather than
/// against another expression that could be wrong the same way.
#[inline]
fn decode_i16(full_scale: i64, bytes: [u8; 2]) -> (i64, bool) {
    let v = i16::from_le_bytes(bytes) as i64;
    (v, on_rail(full_scale, v))
}

/// Decode one little-endian signed 32-bit component, and say whether it sits
/// on the converter's rail.
///
/// The positive rail is the converter's top word, `word` counts below the full
/// scale ([`SampleGeometry::counts_per_word`]), not one count below it: a
/// 16-bit word carried with eight fraction bits tops out at 32767 x 256, and a
/// test at `full_scale - 1` would never see it. Anything past the rail counts
/// too, since the library's processing can carry a sample a little beyond the
/// word it came from.
#[inline]
fn decode_i32(full_scale: i64, word: i64, bytes: [u8; 4]) -> (i64, bool) {
    let v = i32::from_le_bytes(bytes) as i64;
    (
        v,
        full_scale >= 1 && (v >= full_scale - word || v <= -full_scale),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::{SampleFormat, SampleGeometry};
    use crate::hardware::{RxContext, StreamBlock};
    use crate::state::SdrMetrics;

    // These exercise the decode/saturation/histogram arithmetic that
    // `process_block` performs inline; constructing a full RxContext is left to
    // the hardware-in-the-loop verification.

    /// A live `RxContext` with the demod switched on, and the two receiving ends.
    ///
    /// The module comment used to say building one of these was left to the
    /// hardware-in-the-loop verification. It is not: every field is plain data
    /// and two channels, so what `process_block` forwards can be read back here
    /// with no radio anywhere.
    /// Both receivers come back so the caller holds them: a dropped receiver
    /// disconnects its channel and every `try_send` after that silently fails,
    /// which is the same shape as the bug being tested for.
    pub(crate) fn rx_ctx() -> (
        Arc<RxContext>,
        crossbeam_channel::Receiver<Vec<u8>>,
        crossbeam_channel::Receiver<StreamBlock>,
        crossbeam_channel::Receiver<StreamBlock>,
    ) {
        rx_ctx_holding(8, 8)
    }

    /// The same, for a backend whose samples have this geometry.
    pub(crate) fn rx_ctx_of(
        geometry: SampleGeometry,
    ) -> (
        Arc<RxContext>,
        crossbeam_channel::Receiver<Vec<u8>>,
        crossbeam_channel::Receiver<StreamBlock>,
        crossbeam_channel::Receiver<StreamBlock>,
    ) {
        rx_ctx_shaped(8, 8, geometry)
    }

    /// The same, with the FFT queue's depth chosen: a shallow one can be filled
    /// in a test, which is how the lossy hand-off is exercised without needing a
    /// slow FFT worker to be behind.
    fn rx_ctx_holding(
        fft_cap: usize,
        net_cap: usize,
    ) -> (
        Arc<RxContext>,
        crossbeam_channel::Receiver<Vec<u8>>,
        crossbeam_channel::Receiver<StreamBlock>,
        crossbeam_channel::Receiver<StreamBlock>,
    ) {
        rx_ctx_shaped(fft_cap, net_cap, eight_bit())
    }

    fn rx_ctx_shaped(
        fft_cap: usize,
        net_cap: usize,
        geometry: SampleGeometry,
    ) -> (
        Arc<RxContext>,
        crossbeam_channel::Receiver<Vec<u8>>,
        crossbeam_channel::Receiver<StreamBlock>,
        crossbeam_channel::Receiver<StreamBlock>,
    ) {
        let (sample_tx, sample_rx) = crossbeam_channel::bounded(fft_cap);
        let (demod_tx, demod_rx) = crossbeam_channel::bounded(8);
        let (net_tx, net_rx) = crossbeam_channel::bounded(net_cap);
        let (pager_tx, _) = crossbeam_channel::bounded(1);
        let (power_tx, _) = crossbeam_channel::bounded(1);
        let mut m = SdrMetrics::fixture();
        m.demod.enabled = true;
        m.show_section(crate::signal::net::SECTION);
        let ctx = RxContext {
            metrics: Arc::new(Mutex::new(m)),
            sample_tx,
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx,
            net_tx,
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx,
            geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        };
        (Arc::new(ctx), sample_rx, demod_rx, net_rx)
    }

    /// **The FFT worker gets no block when nothing on screen reads it**,
    /// and one again for a frequency reference asked for, which it measures
    /// from the blocks it gets; a block not offered is not a loss.
    #[test]
    fn the_fft_feed_is_gated_on_a_reader() {
        let (ctx, sample_rx, _demod_rx, _net_rx) = rx_ctx();
        let block: Vec<u8> = (0..64u8).collect();
        ctx.metrics.lock().unwrap().spectrum.wanted = false;
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert!(sample_rx.try_recv().is_err(), "nobody reads it");
        ctx.metrics.lock().unwrap().radio.reference_request = true;
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert!(sample_rx.try_recv().is_ok(), "a reference was asked for");
        let mut m = ctx.metrics.lock().unwrap();
        m.radio.reference_request = false;
        m.spectrum.wanted = true;
        drop(m);
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert!(sample_rx.try_recv().is_ok());
    }

    /// **The recorder gets the raw bytes**, even while the other feeds carry
    /// a DC-blocked stream, stamped with the block's place in the stream and
    /// the gain set when it arrived. Idle, it gets nothing.
    #[test]
    fn the_recorder_gets_the_raw_block_with_its_place_and_gain() {
        use crate::hardware::record_tap::RecordMsg;
        let (ctx, sample_rx, _demod_rx, _net_rx) = rx_ctx();
        {
            let mut m = ctx.metrics.lock().unwrap();
            m.iq.cal.dc_block_on = true;
            m.iq.cal.dc_i_raw = 10.0;
            m.radio.gains = vec![24.0, 30.0];
            m.radio.amp_enabled = true;
        }
        let block: Vec<u8> = (0..64u8).collect();
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        let (tx, rx) = crossbeam_channel::unbounded();
        ctx.record.arm(tx);
        super::process_block(&block, eight_bit(), 7, &ctx, Instant::now());
        match rx.try_recv().unwrap() {
            RecordMsg::Block {
                at,
                bytes,
                gains,
                boost,
            } => {
                assert_eq!(bytes, block, "the raw bytes, not the corrected ones");
                assert_eq!(
                    (at.first_pair, at.pairs, at.driver_dropped),
                    (32 + 7, 32, 7)
                );
                assert_eq!((gains, boost), (vec![24.0, 30.0], true));
            }
            RecordMsg::Refused { .. } | RecordMsg::Radio(_) => {
                panic!("an empty queue refused a block")
            }
        }
        assert!(rx.try_recv().is_err(), "the idle block was not recorded");
        let forwarded = sample_rx.try_iter().last().unwrap();
        assert_ne!(
            forwarded, block,
            "the FFT feed still sees the corrected stream"
        );
    }

    /// The per-sample fold as it was before the bins became shifts and the
    /// constellation stride a countdown: four divisions a pair. Kept as the
    /// reference the fast one is held to, field by field.
    fn reference_accumulate(
        buf: &[u8],
        geometry: SampleGeometry,
        cal: crate::state::IqCalState,
    ) -> super::Accumulators {
        let format = geometry.format;
        let fs = geometry.full_scale as i64;
        let pairs = buf.len() / geometry.bytes_per_pair();
        let stride = super::const_stride(pairs);
        let amp_width = super::amp_bin_width(fs);
        let mut a = super::Accumulators {
            geometry,
            full_scale: geometry.full_scale,
            const_stride: stride,
            correcting: cal.correcting(),
            cal,
            ..super::Accumulators::default()
        };
        let word = geometry.counts_per_word();
        let pair_at = |k: usize| match format {
            SampleFormat::Int32 => {
                let c = &buf[k * 8..k * 8 + 8];
                (
                    super::decode_i32(fs, word, [c[0], c[1], c[2], c[3]]),
                    super::decode_i32(fs, word, [c[4], c[5], c[6], c[7]]),
                )
            }
            SampleFormat::Int16 => {
                let c = &buf[k * 4..k * 4 + 4];
                (
                    super::decode_i16(fs, [c[0], c[1]]),
                    super::decode_i16(fs, [c[2], c[3]]),
                )
            }
            _ => (
                super::decode(format, fs, buf[k * 2]),
                super::decode(format, fs, buf[k * 2 + 1]),
            ),
        };
        for idx in 0..pairs {
            let ((i, i_sat), (q, q_sat)) = pair_at(idx);
            a.i_sum += i;
            a.q_sum += q;
            a.i_sq += i * i;
            a.q_sq += q * q;
            a.iq_cross += i * q;
            a.saturated += u64::from(i_sat) + u64::from(q_sat);
            let amp = i.unsigned_abs().max(q.unsigned_abs());
            a.hist[((amp / amp_width) as usize).min(31)] += 1;
            a.peak = a.peak.max(amp as u32);
            a.bands[super::band_bin(&geometry, i)] += 1;
            a.bands[super::band_bin(&geometry, q)] += 1;
            let (ci, cq) = if a.correcting {
                cal.apply(i as f32, q as f32)
            } else {
                (i as f32, q as f32)
            };
            if a.correcting {
                super::encode_into(&mut a.out, ci, cq, &geometry);
            }
            if !cal.frozen && idx.is_multiple_of(stride) {
                a.consts.push((ci / a.full_scale, cq / a.full_scale));
            }
        }
        a
    }

    fn assert_same(what: &str, fast: &super::Accumulators, reference: &super::Accumulators) {
        assert_eq!(
            (
                fast.saturated,
                fast.i_sum,
                fast.q_sum,
                fast.i_sq,
                fast.q_sq,
                fast.iq_cross
            ),
            (
                reference.saturated,
                reference.i_sum,
                reference.q_sum,
                reference.i_sq,
                reference.q_sq,
                reference.iq_cross
            ),
            "{what}: sums"
        );
        assert_eq!(fast.hist, reference.hist, "{what}: amplitude histogram");
        assert_eq!(fast.bands, reference.bands, "{what}: band histogram");
        assert_eq!(fast.peak, reference.peak, "{what}: peak");
        assert_eq!(fast.consts, reference.consts, "{what}: constellation");
        assert_eq!(fast.out, reference.out, "{what}: corrected stream");
    }

    /// **Bit for bit what the divisions gave**, on every input that matters:
    /// every one of the 65 536 byte pairs in both 8-bit formats, 16-bit
    /// blocks at a power-of-two full scale and at one that is not (the
    /// division path), samples past both rails, a live correction, a frozen
    /// constellation, and block lengths that do and do not divide by the
    /// stride.
    #[test]
    fn the_fast_fold_is_the_reference_fold_bit_for_bit() {
        let every_pair: Vec<u8> = (0..=255u8)
            .flat_map(|a| (0..=255u8).flat_map(move |b| [a, b]))
            .collect();
        let mut rng = crate::signal::dsp::testkit::Rng::new(11);
        let wide: Vec<u8> = (0..40_001)
            .flat_map(|_| {
                let v = ((rng.unit() * 2.0 - 1.0) * 40_000.0) as i16;
                v.to_le_bytes()
            })
            .collect();
        // A 16-bit converter's words with eight fraction bits, past the rail
        // both ways now and then, as the library's correction can carry them.
        let deep: Vec<u8> = (0..40_001)
            .flat_map(|_| {
                let v = ((rng.unit() * 2.0 - 1.0) * 9_000_000.0) as i32;
                v.to_le_bytes()
            })
            .collect();
        let correcting = crate::state::IqCalState {
            dc_block_on: true,
            dc_i_raw: 3.5,
            dc_q_raw: -1.25,
            ..Default::default()
        };
        let frozen = crate::state::IqCalState {
            frozen: true,
            ..Default::default()
        };
        let cases = [
            ("int8", SampleFormat::Int8, 128.0, &every_pair),
            ("uint8", SampleFormat::Uint8, 128.0, &every_pair),
            ("int16 at 2048", SampleFormat::Int16, 2048.0, &wide),
            ("int16 at 1000", SampleFormat::Int16, 1000.0, &wide),
            ("int16 at 32768", SampleFormat::Int16, 32768.0, &wide),
            ("int32 at 2^23", SampleFormat::Int32, 8_388_608.0, &deep),
        ];
        for (name, format, full_scale, buf) in cases {
            let g = SampleGeometry {
                format,
                full_scale,
                converter_bits: (format == SampleFormat::Int32).then_some(16),
            };
            for cal in [crate::state::IqCalState::default(), correcting, frozen] {
                for len in [buf.len(), buf.len() / 3 * 2] {
                    let len = len - len % g.bytes_per_pair();
                    let block = &buf[..len];
                    assert_same(
                        name,
                        &super::accumulate(block, g, cal),
                        &reference_accumulate(block, g, cal),
                    );
                }
            }
        }
    }

    /// **What one HackRF block costs to process, measured.** Not a check:
    /// run it by hand, in release, on the machine the question is about
    /// (`cargo test --release what_a_block_costs -- --ignored --nocapture`).
    /// A 131 072-pair block of noise through `process_block` alone, the Lab
    /// feeds only; at 20 Msps the block lasts 6.55 ms, and the callback that
    /// cannot keep inside that loses samples.
    #[test]
    #[ignore]
    fn what_a_block_costs() {
        let (ctx, sample_rx, _d, _n) = rx_ctx();
        ctx.metrics.lock().unwrap().demod.enabled = false;
        ctx.metrics.lock().unwrap().show_section("lab");
        let mut rng = crate::signal::dsp::testkit::Rng::new(3);
        let block: Vec<u8> = rng
            .noise(131_072, 0.02)
            .iter()
            .flat_map(|z| [(z.re * 128.0) as i8 as u8, (z.im * 128.0) as i8 as u8])
            .collect();
        let cal = crate::state::IqCalState::default();
        let (mut old, mut new, mut whole) = (0.0, 0.0, 0.0);
        const ROUNDS: usize = 200;
        // Interleaved, so a machine that is busier for a moment is busier
        // for all three.
        for _ in 0..ROUNDS {
            let t = Instant::now();
            std::hint::black_box(reference_accumulate(&block, eight_bit(), cal));
            old += t.elapsed().as_secs_f64();
            let t = Instant::now();
            std::hint::black_box(super::accumulate(&block, eight_bit(), cal));
            new += t.elapsed().as_secs_f64();
            let t = Instant::now();
            super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
            whole += t.elapsed().as_secs_f64();
            while sample_rx.try_recv().is_ok() {}
        }
        let us = |s: f64| s / ROUNDS as f64 * 1e6;
        eprintln!(
            "per 131072-pair block: fold as it was {:.0} us, fold now {:.0} us, process_block now {:.0} us (a block lasts 6554 us at 20 Msps)",
            us(old),
            us(new),
            us(whole)
        );
    }

    /// The block the FFT feed could not take is counted.
    ///
    /// The channel is lossy by design and carries no sequence number, so this is
    /// the only point in the program where the loss is observable at all: after
    /// the `try_send` returns the block is simply gone, and nothing downstream
    /// can tell it ever existed. It used to be discarded with an `.ok()`, and the
    /// spectrum's frame rate halved under load with every panel reporting a
    /// comfortable buffer.
    #[test]
    fn a_block_the_fft_feed_cannot_take_is_counted() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(1, 8);
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        let (depth, dropped) = ctx.fft_feed.take();
        assert_eq!((depth, dropped), (1, 0), "the queue took it");

        // The worker has not drained it, so the next block has nowhere to go.
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        let (depth, dropped) = ctx.fft_feed.take();
        assert_eq!(dropped, 1, "a block the spectrum never saw");
        assert_eq!(depth, 1, "and the queue was full when it happened");
    }

    /// A mode nobody asked for costs nothing on the hot path.
    ///
    /// The gate is the engine's mode rather than a switch of its own, because
    /// what the mode asks for is the feed's only consumer. Forwarding costs a
    /// full copy of every block inside the USB callback, and paying it for a
    /// view nobody opened is exactly the kind of cost that is invisible until
    /// it is a dropped frame.
    #[test]
    fn a_mode_nobody_asked_for_is_never_fed() {
        let (ctx, _sample_rx, _demod_rx, net_rx) = rx_ctx();
        {
            let mut m = ctx.metrics.lock().unwrap();
            m.show_section("lab");
        }
        super::process_block(&[0x10u8; 64], eight_bit(), 0, &ctx, Instant::now());
        assert!(net_rx.is_empty(), "nothing forwarded, and nothing copied");
        let (depth, dropped) = ctx.net_feed.take();
        assert_eq!(
            (depth, dropped),
            (0, 0),
            "and no refusal either: a closed gate is not a loss"
        );

        // Open it, and the same block arrives with its continuity facts.
        {
            let mut m = ctx.metrics.lock().unwrap();
            m.show_section(crate::signal::net::SECTION);
        }
        super::process_block(&[0x10u8; 64], eight_bit(), 0, &ctx, Instant::now());
        let block = net_rx.try_recv().expect("one block");
        assert!(!block.gap_before);
        assert_eq!(block.bytes.len(), 64);
    }

    /// Every block carries where it sits in the stream and the tuning it was
    /// captured at, and the position counts what the driver lost as well as
    /// what arrived - so two positions alone say whether blocks are
    /// contiguous. A new stream starts again from zero.
    #[test]
    fn blocks_carry_their_stream_position_and_capture_tuning() {
        let (ctx, _sample_rx, _demod_rx, net_rx) = rx_ctx_holding(8, 8);
        {
            let mut m = ctx.metrics.lock().unwrap();
            m.radio.frequency = 2_402_000_000;
            m.radio.config_sample_rate = 4_000_000.0;
        }
        // 32 pairs, then 32 more after the driver reports 10 lost.
        super::process_block(&[0u8; 64], eight_bit(), 0, &ctx, Instant::now());
        super::process_block(&[0u8; 64], eight_bit(), 10, &ctx, Instant::now());
        let a = net_rx.try_recv().unwrap();
        let b = net_rx.try_recv().unwrap();
        assert_eq!(a.first_pair, 0);
        assert_eq!(
            b.first_pair,
            32 + 10,
            "past the first block and the lost pairs"
        );
        assert_eq!((a.centre_hz, a.rate_hz), (2_402_000_000, 4_000_000.0));

        // Retuned between blocks: each carries the tuning it was captured at.
        ctx.metrics.lock().unwrap().radio.frequency = 2_480_000_000;
        super::process_block(&[0u8; 64], eight_bit(), 0, &ctx, Instant::now());
        let c = net_rx.try_recv().unwrap();
        assert_eq!(c.centre_hz, 2_480_000_000);
        assert_eq!(c.first_pair, 32 + 10 + 32, "and the stream carried on");

        // A restarted stream counts from zero again.
        ctx.begin_stream();
        super::process_block(&[0u8; 64], eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(net_rx.try_recv().unwrap().first_pair, 0);
    }

    /// The block the NET feed could not take is counted.
    ///
    /// The same shape as the FFT feed's test above and for the same reason,
    /// with one difference that matters: this number is testimony rather than
    /// diagnostics. A Wi-Fi frame spans several driver blocks, so a refusal
    /// here is a frame nobody will ever see, and a panel that reported the
    /// frames it decoded without reporting these would be presenting a lower
    /// bound as a total.
    #[test]
    fn a_block_the_net_feed_cannot_take_is_counted() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.net_feed.take(), (1, 0), "the queue took it");

        // Nothing has drained it, so the next block has nowhere to go.
        let (depth, dropped) = {
            super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
            ctx.net_feed.take()
        };
        assert_eq!(dropped, 1, "a block no decoder will ever see");
        assert_eq!(depth, 1, "and the queue was full when it happened");
    }

    /// The pager feed runs only while a pager view is on screen, and counts
    /// the block it could not take, as the NET feed does.
    #[test]
    fn the_pager_feed_runs_on_its_view_and_counts_what_it_refuses() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (pager_tx, pager_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        // On a NET view the pager feed forwards nothing and counts nothing.
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.pager_feed.take(), (0, 0));
        assert!(pager_rx.is_empty());

        ctx.metrics
            .lock()
            .unwrap()
            .show_section(crate::signal::pocsag::SECTION);
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.pager_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(
            ctx.pager_feed.take(),
            (1, 1),
            "a block no pager will ever see"
        );
        assert_eq!(pager_rx.len(), 1);
    }

    /// The doppler feed runs only in its mode, and counts the block it could
    /// not take, as the pager's does.
    /// The ADS-B feed runs only while an ADS-B view is on screen, and counts
    /// the block it could not take, as the NET feed does.
    #[test]
    fn the_adsb_feed_runs_on_its_view_and_counts_what_it_refuses() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (adsb_tx, adsb_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx: crossbeam_channel::bounded(1).0,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        // On a NET view the ADS-B feed forwards nothing and counts nothing.
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.adsb_feed.take(), (0, 0));
        assert!(adsb_rx.is_empty());

        ctx.metrics
            .lock()
            .unwrap()
            .show_section(crate::signal::adsb::SECTION);
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.adsb_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(
            ctx.adsb_feed.take(),
            (1, 1),
            "a block no receiver will ever see"
        );
        assert_eq!(adsb_rx.len(), 1);
    }

    /// The doppler feed runs only in its mode, and counts the block it could
    /// not take, as the pager's does.
    #[test]
    fn the_doppler_feed_runs_on_its_mode_and_counts_what_it_refuses() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (doppler_tx, doppler_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx: crossbeam_channel::bounded(1).0,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.doppler_feed.take(), (0, 0), "not its mode");
        assert!(doppler_rx.is_empty());

        ctx.metrics.lock().unwrap().mode = crate::engine::mode::Mode::named("lab_doppler").unwrap();
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.doppler_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(
            ctx.doppler_feed.take(),
            (1, 1),
            "a block no tracker will see"
        );
        assert_eq!(doppler_rx.len(), 1);
    }

    /// The listen feed runs only while something is listened to, whatever
    /// the mode, and counts the block it could not take, as the doppler's
    /// does.
    #[test]
    fn the_listen_feed_runs_while_something_is_listened_to_and_counts_what_it_refuses() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (listen_tx, listen_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx: crossbeam_channel::bounded(1).0,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.listen_feed.take(), (0, 0), "nothing listened to");
        assert!(listen_rx.is_empty());

        ctx.metrics.lock().unwrap().listen.tuning = Some(crate::state::listen::ListenTuning {
            mode: crate::signal::listen::ListenMode::Nfm,
            hz: 145_500_000,
            bandwidth_hz: 12_500.0,
            deemphasis: crate::signal::listen::Deemphasis::Us50,
        });
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.listen_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.listen_feed.take(), (1, 1), "a block nobody will hear");
        assert_eq!(listen_rx.len(), 1);
    }

    /// The watch feed runs only while a band is watched, and counts the block
    /// it could not take.
    #[test]
    fn the_watch_feed_runs_only_while_a_band_is_watched() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (watch_tx, watch_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx: crossbeam_channel::bounded(1).0,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.watch_feed.take(), (0, 0), "no band watched");
        assert!(watch_rx.is_empty());

        ctx.metrics
            .lock()
            .unwrap()
            .watch
            .watch(crate::signal::listen::bands::band("pmr446"));
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.watch_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.watch_feed.take(), (1, 1), "a block the watch lost");
        assert_eq!(watch_rx.len(), 1);
    }

    /// The floor feed runs only in its mode, and counts the block it could not
    /// take, as the doppler's does.
    #[test]
    fn the_floor_feed_runs_on_its_mode_and_counts_what_it_refuses() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (floor_tx, floor_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx: crossbeam_channel::bounded(1).0,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.floor_feed.take(), (0, 0), "not its mode");
        assert!(floor_rx.is_empty());

        ctx.metrics.lock().unwrap().mode = crate::engine::mode::Mode::named("lab_floor").unwrap();
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.floor_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.floor_feed.take(), (1, 1), "a block no frame will see");
        assert_eq!(floor_rx.len(), 1);
    }

    /// **Each window keeps the deliveries that came earliest and latest for
    /// their place in the stream**, for a relayed stream's clock and hold: a
    /// block that came 10 ms after the one before it, with 32 pairs (16 us
    /// at 2 MSPS) more of stream, came later for its place.
    #[test]
    fn a_window_keeps_its_earliest_and_latest_delivery() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        ctx.metrics.lock().unwrap().radio.config_sample_rate = 2_000_000.0;
        let block = vec![0x10u8; 64];
        let t0 = Instant::now();
        let t1 = t0 + std::time::Duration::from_millis(10);
        super::process_block(&block, eight_bit(), 0, &ctx, t0);
        super::process_block(&block, eight_bit(), 0, &ctx, t1);
        let m = ctx.metrics.lock().unwrap();
        let (early, late) = (m.acc.relay_earliest.unwrap(), m.acc.relay_latest.unwrap());
        assert_eq!((early.at, early.end_pair), (t0, 32));
        assert_eq!((late.at, late.end_pair), (t1, 64));
    }

    /// The FT8 feed runs only on its view, carries the wall clock at the
    /// block's arrival, and counts what it refuses.
    #[test]
    fn the_ft8_feed_runs_on_its_view_with_the_arrival_time() {
        let (ctx, _sample_rx, _demod_rx, _net_rx) = rx_ctx_holding(8, 1);
        let (ft8_tx, ft8_rx) = crossbeam_channel::bounded(1);
        let ctx = Arc::new(RxContext {
            metrics: Arc::clone(&ctx.metrics),
            sample_tx: ctx.sample_tx.clone(),
            fft_feed: crate::hardware::FeedHealth::default(),
            demod_tx: ctx.demod_tx.clone(),
            net_tx: ctx.net_tx.clone(),
            net_feed: crate::hardware::FeedHealth::default(),
            pager_tx: crossbeam_channel::bounded(1).0,
            pager_feed: crate::hardware::FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: crate::hardware::FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: crate::hardware::FeedHealth::default(),
            ft8_tx,
            ft8_feed: crate::hardware::FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx: ctx.power_tx.clone(),
            geometry: ctx.geometry,
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        });
        let block = vec![0x10u8; 64];

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.ft8_feed.take(), (0, 0));
        assert!(ft8_rx.is_empty());

        ctx.metrics
            .lock()
            .unwrap()
            .show_section(crate::signal::ft8::SECTION);
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.ft8_feed.take(), (1, 0), "the queue took it");
        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        assert_eq!(ctx.ft8_feed.take(), (1, 1), "a block no decoder will see");
        let got = ft8_rx.try_recv().unwrap();
        assert!(got.arrived_unix >= before && got.arrived_unix - before < 5.0);
        assert_eq!(got.block.first_pair, 32);
    }

    /// The stride follows the block, so the budget reaches the end of it.
    ///
    /// The two smaller backends never spent the budget and must not move; the
    /// HackRF's transfer is the one that did.
    #[test]
    fn the_stride_spreads_the_budget_over_whatever_block_arrives() {
        assert_eq!(super::const_stride(16_384), 1_024, "a SoapySDR read");
        assert_eq!(super::const_stride(32_768), 1_024, "an RTL-SDR transfer");
        assert_eq!(super::const_stride(131_072), 2_048, "a HackRF transfer");
        assert_eq!(super::const_stride(0), 1_024, "an empty overflow block");
    }

    /// Whatever the block, the budget is spent and not overspent: every point
    /// costs the lock a copy, and the last one has to be inside the block.
    #[test]
    fn every_block_size_lands_inside_its_budget() {
        for pairs in [
            1_usize, 1_024, 16_384, 32_768, 65_536, 131_072, 262_144, 131_073,
        ] {
            let stride = super::const_stride(pairs);
            let taken = (0..pairs).filter(|i| i.is_multiple_of(stride)).count();
            assert!(
                taken <= super::CONST_MAX_PER_BLOCK,
                "{pairs} pairs took {taken} points"
            );
            assert!(stride >= super::CONST_DECIMATE, "{pairs} pairs: {stride}");
        }
    }

    /// End to end: the cloud is drawn from the whole transfer.
    ///
    /// The two halves of the block tell themselves apart by amplitude, so what
    /// lands in the ring says which part of the transfer it came from. With a
    /// fixed stride and a budget that stopped at 64, the answer was always "the
    /// first half" - and the ellipse, EVM and MER fitted to the cloud inherited
    /// that blind spot.
    #[test]
    fn the_cloud_is_drawn_from_the_whole_transfer_and_not_just_its_start() {
        let (ctx, _fft_rx, _demod_rx, _net_rx) = rx_ctx();
        const PAIRS: usize = 131_072; // one HackRF transfer
        let mut block = vec![0u8; PAIRS * 2];
        for (idx, pair) in block.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            pair[0] = if idx < PAIRS / 2 { 10 } else { 100 };
        }

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());

        let m = ctx.metrics.lock().unwrap();
        let cloud = &m.iq.constellation;
        assert_eq!(cloud.len(), 64, "the budget is spent, not overspent");
        let late = cloud.iter().filter(|(i, _)| *i > 0.5).count();
        assert_eq!(
            late, 32,
            "half the points belong to the second half of the transfer"
        );
    }

    /// The two halves of the correction split, which prose alone used to assert
    /// and two comments used to assert wrongly.
    ///
    /// A correction has to be built from what the front end actually did, so the
    /// per-sample sums are taken before it. If they ever moved onto the corrected
    /// stream the bench would measure the app's own arithmetic, report a
    /// perfectly balanced radio, and have nothing left to build the next
    /// correction from.
    #[test]
    fn the_accumulators_stay_on_the_raw_stream_while_a_correction_runs() {
        let (ctx, _fft_rx, _demod_rx, _net_rx) = rx_ctx();
        {
            let mut m = ctx.metrics.lock().unwrap();
            m.iq.cal = crate::state::IqCalState {
                dc_block_on: true,
                dc_i_raw: 10.0,
                dc_q_raw: -5.0,
                ..crate::state::IqCalState::default()
            };
        }
        // Four pairs of (i = 20, q = -30). The correction would make them
        // (10, -25), which is what the sums must *not* say.
        let block: Vec<u8> = std::iter::repeat_n([20u8, (-30i8) as u8], 4)
            .flatten()
            .collect();

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());

        let m = ctx.metrics.lock().unwrap();
        assert_eq!(m.acc.i_sum, 80, "four raw 20s, not four corrected 10s");
        assert_eq!(m.acc.q_sum, -120, "four raw -30s, not four corrected -25s");
    }

    /// And the other half: the corrected stream is what leaves for the FFT, and
    /// the demod gets the same one rather than the raw bytes.
    ///
    /// The FFT is not a display. Every spectrum measurement the app makes is
    /// derived from it, and a residual DC offset would land straight on the
    /// demod's carrier-offset reading, since a centre-tuned channel sits exactly
    /// on the DC spike.
    #[test]
    fn the_corrected_stream_is_what_the_fft_and_the_demod_receive() {
        let (ctx, fft_rx, demod_rx, _net_rx) = rx_ctx();
        {
            let mut m = ctx.metrics.lock().unwrap();
            m.iq.cal = crate::state::IqCalState {
                dc_block_on: true,
                dc_i_raw: 10.0,
                dc_q_raw: -5.0,
                ..crate::state::IqCalState::default()
            };
        }
        let block: Vec<u8> = std::iter::repeat_n([20u8, (-30i8) as u8], 4)
            .flatten()
            .collect();
        let corrected: Vec<u8> = std::iter::repeat_n([10u8, (-25i8) as u8], 4)
            .flatten()
            .collect();

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());

        assert_eq!(fft_rx.recv().expect("no FFT block"), corrected);
        assert_eq!(
            demod_rx.recv().expect("no demod block").bytes,
            corrected,
            "the demod must see the same stream the FFT does"
        );
    }

    /// The block a driver-side loss precedes is marked as such.
    ///
    /// This is the fact the sequence number cannot carry. It is stamped inside
    /// this function, so it counts blocks that reached it; samples the driver
    /// threw away never became a block and leave no gap in the numbers. Both
    /// backends have a way to lose them - a HackRF short transfer
    /// (`valid_length < buffer_length`) and a SoapySDR overflow - and both report
    /// it through `dropped_pairs`, which until now went only to the drop counter.
    #[test]
    fn a_driver_side_loss_marks_the_forwarded_demod_block() {
        let (ctx, _fft_rx, demod_rx, _net_rx) = rx_ctx();
        let block = vec![0u8; 8]; // four Int8 pairs, contents irrelevant

        super::process_block(&block, eight_bit(), 0, &ctx, Instant::now());
        let clean = demod_rx.recv().expect("the first block was not forwarded");
        assert!(!clean.gap_before, "nothing was lost before this one");

        super::process_block(&block, eight_bit(), 64, &ctx, Instant::now());
        let after_loss = demod_rx.recv().expect("the second block was not forwarded");
        assert!(
            after_loss.gap_before,
            "the driver reported 64 lost pairs and the demod was not told"
        );
        assert_eq!(
            after_loss.seq,
            clean.seq + 1,
            "the numbers stay consecutive across the loss, which is exactly why \
             the flag has to exist"
        );
    }

    /// A SoapySDR overflow forwards nothing but the fact of the loss.
    ///
    /// The overflow path has no samples to hand over - it calls `process_block`
    /// with an empty slice purely so the drop is counted. That block still has to
    /// break the run, or the audio either side of the overflow is spliced.
    #[test]
    fn an_empty_overflow_block_still_carries_the_gap() {
        let (ctx, _fft_rx, demod_rx, _net_rx) = rx_ctx();
        super::process_block(&[], eight_bit(), 16_384, &ctx, Instant::now());
        let b = demod_rx.recv().expect("the overflow was not forwarded");
        assert!(b.bytes.is_empty());
        assert!(b.gap_before, "an overflow is a gap by definition");
    }

    // --- Int8 (HackRF) decode -------------------------------------------------
    #[test]
    fn int8_flags_both_rails_and_nothing_between() {
        // This used to assert `0x7F == 0x7F || 0x7F == 0x80`, which is true of
        // any program. It now asks `decode` itself.
        for b in [0x7Fu8, 0x80] {
            assert!(
                super::decode(SampleFormat::Int8, 128, b).1,
                "{b:#04x} is a rail"
            );
        }
        for b in [0x00u8, 0x40, 0x7E, 0x81, 0xC0] {
            assert!(
                !super::decode(SampleFormat::Int8, 128, b).1,
                "{b:#04x} is not a rail"
            );
        }
    }

    /// An 8-bit geometry, which is what both shipped radios report.
    pub(crate) fn eight_bit() -> SampleGeometry {
        SampleGeometry {
            format: SampleFormat::Int8,
            full_scale: 128.0,
            converter_bits: None,
        }
    }

    /// One band a bit, from the top: on an 8-bit converter `|v|` 64 to 128 is
    /// the top bit's band, 1 count is the LSB's band 6, and zero is band 7,
    /// the last the converter has.
    #[test]
    fn band_bin_puts_one_bit_in_each_band() {
        let g = eight_bit();
        for (v, band) in [
            (-128, 0),
            (127, 0),
            (64, 0),
            (63, 1),
            (-32, 1),
            (31, 2),
            (2, 5),
            (1, 6),
            (-1, 6),
            (0, 7),
        ] {
            assert_eq!(super::band_bin(&g, v), band, "{v}");
        }
        // Past the rails is still the top band, never an index past the end.
        assert_eq!(super::band_bin(&g, 200), 0);
        assert_eq!(super::band_bin(&g, -200), 0);
    }

    /// **The R2's twelve bits, not the sixteen of its container**: libairspy
    /// scales them to a full scale of 16384, so its LSB is 8 counts, and
    /// everything under 8 is the twelfth band, not a thirteenth to sixteenth
    /// the converter does not have.
    #[test]
    fn a_twelve_bit_converter_in_sixteen_bits_has_twelve_bands() {
        let g = crate::hardware::native::airspy::caps().sample_geometry;
        assert_eq!(super::band_count(&g), 12);
        assert_eq!(super::band_bin(&g, 16383), 0);
        assert_eq!(super::band_bin(&g, 8192), 0);
        assert_eq!(super::band_bin(&g, 8191), 1);
        assert_eq!(super::band_bin(&g, 8), 10);
        assert_eq!(super::band_bin(&g, 7), 11);
        assert_eq!(super::band_bin(&g, 0), 11);
    }

    /// The bin width this file used to hardcode, now derived, must come out
    /// identical for 8 bits. If someone later "tidies" full_scale to the RTL's
    /// true 127.5 bias, this is what fails and says why.
    #[test]
    fn eight_bit_geometry_reproduces_the_old_constants() {
        assert_eq!(super::amp_bin_width(128), 4, "the amplitude one was amp/4");
    }

    /// The same arithmetic on a wider converter still puts the rails in the
    /// top band and zero in the last. Exercised before any device reports it,
    /// because the alternative is finding out from a stranger's screenshot.
    #[test]
    fn a_wider_converter_bins_the_same_way() {
        let g = SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 32768.0,
            converter_bits: None,
        };
        assert_eq!(super::band_count(&g), 16);
        assert_eq!(super::band_bin(&g, -32768), 0);
        assert_eq!(super::band_bin(&g, 32767), 0);
        // One count is the LSB's band, as on 8 bits; only zero is under it.
        assert_eq!(super::band_bin(&g, 1), 14);
        assert_eq!(super::band_bin(&g, 0), 15);
    }

    // --- Int16 (SoapySDR CS16) decode ----------------------------------------
    /// Byte order, asserted against literal bytes rather than against another
    /// expression that could be wrong the same way. A swapped decoder produces
    /// a spectrum that looks plausible and is wrong, which is the hardest kind
    /// of mistake to spot on a screen.
    #[test]
    fn int16_is_little_endian() {
        assert_eq!(
            super::decode_i16(32768, [0x00, 0x01]).0,
            256,
            "low byte first"
        );
        assert_eq!(super::decode_i16(32768, [0x01, 0x00]).0, 1);
        assert_eq!(
            super::decode_i16(32768, [0xFF, 0xFF]).0,
            -1,
            "two's complement"
        );
        assert_eq!(super::decode_i16(32768, [0x00, 0x80]).0, -32768);
    }

    /// The rail is the converter's, not the container's.
    ///
    /// An Airspy R2 through SoapySDR reports `CS16` with a full scale of 2048:
    /// twelve bits handed over in sixteen-bit words. Its ADC rails at 2047
    /// counts and can never reach 32767, so a clip test written against
    /// `i16::MAX` cannot fire on one - and the same is true of every 12- and
    /// 14-bit radio this backend exists for. The saturation reading sat at
    /// 0.00 % for the whole session while the front end was slamming its rails.
    #[test]
    fn a_twelve_bit_converter_clips_at_its_own_rail() {
        // The converter pinned at each rail in turn.
        for v in [2047i16, -2048] {
            assert!(
                super::decode_i16(2048, v.to_le_bytes()).1,
                "{v} is the rail of a converter whose full scale is 2048"
            );
        }
        // One count inside either rail is not clipping, at this scale as at any.
        for v in [2046i16, -2047, 0] {
            assert!(
                !super::decode_i16(2048, v.to_le_bytes()).1,
                "{v} is not a rail"
            );
        }
    }

    // --- Int32 (a converter's words carried with fractions) decode ----------
    /// Little endian, two's complement, four bytes, against literal bytes.
    #[test]
    fn int32_is_little_endian() {
        let fs = 8_388_608;
        assert_eq!(super::decode_i32(fs, 256, [0x00, 0x01, 0x00, 0x00]).0, 256);
        assert_eq!(super::decode_i32(fs, 256, [0x01, 0x00, 0x00, 0x00]).0, 1);
        assert_eq!(super::decode_i32(fs, 256, [0x00, 0x00, 0x80, 0x00]).0, fs);
        assert_eq!(super::decode_i32(fs, 256, [0xFF, 0xFF, 0xFF, 0xFF]).0, -1);
        assert_eq!(
            super::decode_i32(fs, 256, [0x00, 0x00, 0x80, 0xFF]).0,
            -fs,
            "two's complement over all four bytes"
        );
    }

    /// The rail of a 16-bit word with eight fraction bits under it is the
    /// word's top, 32767 x 256, and the bottom, -32768 x 256; past either is a
    /// clip too, because the library's correction can carry a sample beyond
    /// the word it came from. One count of fraction inside is not a clip.
    #[test]
    fn a_word_carried_with_fractions_clips_at_the_words_rail() {
        let fs: i64 = 8_388_608;
        let at = |v: i64| super::decode_i32(fs, 256, (v as i32).to_le_bytes()).1;
        for v in [32_767 * 256, 32_767 * 256 + 100, fs, -fs, -fs - 5000] {
            assert!(at(v), "{v} is on or past the rail");
        }
        for v in [32_767 * 256 - 1, -fs + 1, 0, 12_345] {
            assert!(!at(v), "{v} is not a rail");
        }
    }

    /// A poll window of a 32-bit format near full scale holds more than 64
    /// bits of squares: 4096-pair blocks of samples the library's correction
    /// carried 40 % past the top of a 16-bit converter's word (eight fraction
    /// bits under it), for 287 ms at 912 kS/s. The window's sums must hold
    /// them, exactly.
    #[test]
    fn a_window_of_full_scale_32_bit_samples_does_not_overflow_its_sums() {
        let (ctx, _s, _d, _n) = rx_ctx();
        let g = SampleGeometry {
            format: SampleFormat::Int32,
            full_scale: 8_388_608.0,
            converter_bits: Some(16),
        };
        let v: i32 = 11_744_051; // 1.4 x 2^23
        let block: Vec<u8> = (0..4096)
            .flat_map(|_| [v.to_le_bytes(), (-v).to_le_bytes()].concat())
            .collect();
        let blocks = 64; // 262144 pairs, 287 ms at 912 kS/s
        for _ in 0..blocks {
            super::process_block(&block, g, 0, &ctx, Instant::now());
        }
        let m = ctx.metrics.lock().unwrap();
        let pairs = 4096u128 * blocks;
        let sq = (v as i128 * v as i128) as u128;
        assert!(
            sq * pairs > u128::from(u64::MAX),
            "the case is the one that overflows u64"
        );
        assert_eq!(m.acc.i_sq_sum, sq * pairs);
        assert_eq!(m.acc.q_sq_sum, sq * pairs);
        assert_eq!(m.acc.iq_cross_sum, -(sq as i128) * pairs as i128);
        assert_eq!(
            m.acc.saturated,
            2 * 4096 * blocks as u64,
            "every sample on a rail"
        );
    }

    /// The three readings of one fact must agree at every declared scale.
    ///
    /// The clip flag, the band histogram and the peak level are three accounts
    /// of the same sample, and they were taken against two different notions of
    /// full scale: the histogram and the peak followed the geometry, the clip
    /// flag followed the container. A sample can sit in the histogram's top
    /// bucket, read 0 dBFS, and report as unclipped - which is what the ADC bench
    /// showed on every 12-bit radio.
    #[test]
    fn the_clip_flag_agrees_with_the_histogram_and_the_peak() {
        for (format, fs) in [
            (SampleFormat::Int8, 128i64),
            (SampleFormat::Int16, 2048),
            (SampleFormat::Int16, 32768),
        ] {
            let g = SampleGeometry {
                format,
                full_scale: fs as f32,
                converter_bits: None,
            };
            let flagged = |v: i64| match format {
                SampleFormat::Int16 => super::decode_i16(fs, (v as i16).to_le_bytes()).1,
                _ => super::decode(format, fs, v as i8 as u8).1,
            };
            // The positive rail: top band, 0 dBFS, and clipping.
            assert_eq!(super::band_bin(&g, fs - 1), 0, "{format:?}/{fs}");
            assert!(
                (20.0 * ((fs - 1) as f32 / fs as f32).log10()).abs() < 0.1,
                "{format:?}/{fs}: the peak reading does not call this full scale"
            );
            assert!(
                flagged(fs - 1),
                "{format:?}/{fs}: +rail must read as clipping"
            );
            // The negative rail, the same three ways.
            assert_eq!(super::band_bin(&g, -fs), 0, "{format:?}/{fs}");
            assert!(flagged(-fs), "{format:?}/{fs}: -rail must read as clipping");
            // Mid-scale is none of those things.
            assert_eq!(
                super::band_bin(&g, 0),
                super::band_count(&g) - 1,
                "{format:?}/{fs}"
            );
            assert!(!flagged(0), "{format:?}/{fs}: mid-scale is not clipping");
        }
    }

    #[test]
    fn int16_flags_both_rails_and_nothing_inside_them() {
        assert!(super::decode_i16(32768, [0xFF, 0x7F]).1, "+32767 is a rail");
        assert!(super::decode_i16(32768, [0x00, 0x80]).1, "-32768 is a rail");
        // One count inside either rail is not clipping.
        assert!(!super::decode_i16(32768, [0xFE, 0x7F]).1);
        assert!(!super::decode_i16(32768, [0x01, 0x80]).1);
        assert!(!super::decode_i16(32768, [0x00, 0x00]).1);
    }

    /// A 16-bit pair is four bytes, so a block holds half as many pairs as an
    /// 8-bit block of the same length. Getting this wrong scales every
    /// throughput and drop reading by two.
    #[test]
    fn a_sixteen_bit_pair_is_four_bytes() {
        let g = SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 32768.0,
            converter_bits: None,
        };
        assert_eq!(g.bytes_per_pair(), 4);
        assert_eq!(
            1024 / g.bytes_per_pair(),
            256,
            "1 KiB is 256 pairs, not 512"
        );
    }

    /// Re-encoding a corrected sample round-trips through the wire format. The
    /// 16-bit path writes four bytes where the 8-bit ones write two, and a
    /// mismatch here would desynchronise the whole display stream by a byte.
    #[test]
    fn encoding_round_trips_at_both_widths() {
        let wide = SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 32768.0,
            converter_bits: None,
        };
        let mut out = Vec::new();
        super::encode_into(&mut out, 1234.0, -5678.0, &wide);
        assert_eq!(out.len(), 4, "one 16-bit pair is four bytes");
        assert_eq!(super::decode_i16(32768, [out[0], out[1]]).0, 1234);
        assert_eq!(super::decode_i16(32768, [out[2], out[3]]).0, -5678);

        let narrow = eight_bit();
        out.clear();
        super::encode_into(&mut out, 100.0, -100.0, &narrow);
        assert_eq!(out.len(), 2);
        assert_eq!(super::decode(SampleFormat::Int8, 128, out[0]).0, 100);
    }

    /// Clamping follows the declared full scale, so a correction that overshoots
    /// lands on the rail instead of wrapping to the opposite one.
    #[test]
    fn encoding_clamps_rather_than_wrapping() {
        let wide = SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 32768.0,
            converter_bits: None,
        };
        let mut out = Vec::new();
        super::encode_into(&mut out, 90_000.0, -90_000.0, &wide);
        assert_eq!(super::decode_i16(32768, [out[0], out[1]]).0, 32767);
        assert_eq!(super::decode_i16(32768, [out[2], out[3]]).0, -32768);
    }

    /// A driver reporting a tiny full scale must not divide by zero inside the
    /// RX callback, which is the one place in the program that cannot afford it.
    #[test]
    fn a_nonsense_full_scale_does_not_divide_by_zero() {
        for fs in [0i64, 1, 15] {
            assert!(super::amp_bin_width(fs) >= 1);
        }
        let g = SampleGeometry {
            format: SampleFormat::Int8,
            full_scale: 0.0,
            converter_bits: None,
        };
        let _ = super::band_bin(&g, 0);
        let bins = super::Bins::new(&g);
        for v in [0u64, 1, 2, 128] {
            assert_eq!(bins.band(v), 0, "a full scale of zero has one band");
        }
    }

    /// ...and it must not call the whole block a clip either.
    ///
    /// The rail test is a comparison rather than a division, so it fails the
    /// other way: at a full scale of zero, `v >= -1` is true of very nearly
    /// every sample, and the ADC bench would report 100 % saturation on a
    /// perfectly healthy stream. A rail that cannot be located is declined.
    #[test]
    fn a_full_scale_that_locates_no_rail_reports_no_clipping() {
        for fs in [0i64, -1] {
            for v in [0i64, 1, -1, 127, -128, 32767] {
                assert!(
                    !super::on_rail(fs, v),
                    "full scale {fs} locates no rail, so {v} cannot be on one"
                );
            }
        }
        // One count is a degenerate but locatable scale: 0 and -1 are its rails.
        assert!(super::on_rail(1, 0));
        assert!(super::on_rail(1, -1));
    }

    #[test]
    fn int8_centered_value() {
        let v = |b| super::decode(SampleFormat::Int8, 128, b).0;
        assert_eq!(v(0x7F), 127);
        assert_eq!(v(0x80), -128);
        assert_eq!(v(0x00), 0);
    }

    // --- Uint8 (RTL-SDR) decode ----------------------------------------------
    #[test]
    fn uint8_centered_value() {
        // 0x00 → -128, 0x80 → 0, 0xFF → +127
        let v = |b| super::decode(SampleFormat::Uint8, 128, b).0;
        assert_eq!(v(0x00), -128);
        assert_eq!(v(0x80), 0);
        assert_eq!(v(0xFF), 127);
    }

    #[test]
    fn uint8_flags_the_unsigned_extremes() {
        for b in [0x00u8, 0xFF] {
            assert!(
                super::decode(SampleFormat::Uint8, 128, b).1,
                "{b:#04x} is a rail"
            );
        }
        assert!(
            !super::decode(SampleFormat::Uint8, 128, 0x80).1,
            "the DC-bias midpoint must not read as clipping"
        );
    }

    // --- Histogram binning (shared) ------------------------------------------
    #[test]
    fn histogram_extreme_does_not_overflow() {
        // Centered -128 (Uint8 0x00, or Int8 0x80) → unsigned_abs 128 → bin 31.
        let v: i64 = -128;
        let amp = v.unsigned_abs();
        assert_eq!(amp, 128);
        assert_eq!(((amp / 4) as usize).min(31), 31);
    }

    #[test]
    fn histogram_zero_amplitude_bin_zero() {
        let v: i64 = 0;
        assert_eq!(((v.unsigned_abs() / 4) as usize).min(31), 0);
    }

    /// **What the hot path costs, measured.** Not a check: run it by hand, in
    /// release (`cargo test --release measure_the_hot_path -- --ignored
    /// --nocapture`), before and after a change that should cost nothing.
    /// It prints, for each sample format, how many million I/Q pairs a second
    /// `process_block` digests with nothing fed and with the spectrum fed,
    /// and how many the FFT worker takes in, best of five runs each, so a
    /// slower run of a busy machine does not read as a slower build. The NET
    /// worker's own figure is `measure_the_receive_chain`.
    #[test]
    #[ignore]
    fn measure_the_hot_path() {
        use crate::signal::dsp::testkit::Rng;
        const BLOCK_PAIRS: usize = 131_072;
        const BLOCKS: usize = 300;
        const RUNS: usize = 5;
        let noise = Rng::new(7).noise(BLOCK_PAIRS, 0.02);
        let geometry = |format, full_scale| SampleGeometry {
            format,
            full_scale,
            converter_bits: None,
        };
        let cases = [
            ("int8", geometry(SampleFormat::Int8, 128.0)),
            ("uint8", geometry(SampleFormat::Uint8, 127.5)),
            ("int16", geometry(SampleFormat::Int16, 32768.0)),
        ];
        let best = |run: &mut dyn FnMut() -> f64| (0..RUNS).map(|_| run()).fold(0.0_f64, f64::max);
        for (name, g) in cases {
            let block: Vec<u8> = noise
                .iter()
                .flat_map(|z| {
                    let (i, q) = (z.re * g.full_scale, z.im * g.full_scale);
                    match g.format {
                        SampleFormat::Int8 => vec![i as i8 as u8, q as i8 as u8],
                        SampleFormat::Uint8 => vec![(i + 127.5) as u8, (q + 127.5) as u8],
                        _ => {
                            let mut v = (i as i16).to_le_bytes().to_vec();
                            v.extend((q as i16).to_le_bytes());
                            v
                        }
                    }
                })
                .collect();
            let pairs = (BLOCK_PAIRS * BLOCKS) as f64;
            let digest_with = |spectrum: bool| {
                let (ctx, sample_rx, _demod_rx, _net_rx) = rx_ctx_of(g);
                ctx.metrics.lock().unwrap().spectrum.wanted = spectrum;
                let start = Instant::now();
                for _ in 0..BLOCKS {
                    super::process_block(&block, g, 0, &ctx, Instant::now());
                    while sample_rx.try_recv().is_ok() {}
                }
                pairs / start.elapsed().as_secs_f64() / 1e6
            };
            let bare = best(&mut || digest_with(false));
            let fed = best(&mut || digest_with(true));
            let fft = best(&mut || {
                let state = Arc::new(Mutex::new(SdrMetrics::fixture().streaming()));
                let (tx, rx) = crossbeam_channel::unbounded();
                for _ in 0..BLOCKS {
                    tx.send(block.clone()).unwrap();
                }
                drop(tx);
                let start = Instant::now();
                crate::signal::FftWorker::new(rx, state, g).run();
                pairs / start.elapsed().as_secs_f64() / 1e6
            });
            eprintln!(
                "{name:<6} digest {bare:>8.1} Msps   digest+spectrum {fed:>8.1} Msps   fft worker {fft:>8.1} Msps"
            );
        }
    }
}

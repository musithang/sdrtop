// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! **Lock block 1**: drain the accumulators and do the integer work.
//!
//! One critical section, entered once per poll. Everything in here is integer
//! arithmetic, ring-buffer pushes and field copies - cheap operations that the
//! UI thread can afford to wait behind. The `sqrt` / `log10` / `asin` that turn
//! these sums into readings happen in [`metrics`](super::metrics), after the
//! guard is dropped.
//!
//! That division is the whole discipline of this file, and it is easy to undo by
//! accident: a single float computed here holds the mutex through a
//! transcendental while `App::draw` waits to clone the snapshot.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::hardware::RxContext;
use crate::state::{IqCalState, SdrMetrics, THROUGHPUT_HISTORY_LEN};

use super::metrics::Moments;

/// What one poll takes out of the shared state, for the float half to work on.
pub(super) struct Drained {
    pub moments: Moments,
    /// The correction that was live while this window was captured.
    pub cal: IqCalState,
    pub jitter_sum_us: u64,
    pub jitter_sq_sum: u64,
    pub jitter_count: u64,
    /// The configured sample rate this window was captured at.
    ///
    /// The task watches it for changes. A long baseline that spans a retune to
    /// a different rate is an average of two regimes, and would report the blend
    /// as a clock fault for the length of the baseline.
    pub config_sample_rate: f64,
    /// Bytes this window, and when its **last block** arrived.
    ///
    /// The pair goes to the task's rate tracker, which measures one window from
    /// the previous window's last block to this one's. Timing between poll
    /// instants instead would divide an exact whole-block byte count by an
    /// interval that starts and ends wherever the poll happened to fall, and
    /// that mismatch is one block: 437 ppm over 30 s on a HackRF.
    pub bytes: u64,
    pub last_block_at: Option<Instant>,
    /// The deliveries that came earliest and latest for their place in the
    /// stream this window, for a relayed stream's clock and hold.
    pub relay: Option<(crate::state::Lead, crate::state::Lead)>,
    /// The session's lost samples so far, all and the driver's part: the
    /// task dates each new loss in the log.
    pub lost_session: (u64, u64),
}

/// Enter the lock, take everything this window produced, reset the accumulators,
/// and update every reading that is a matter of counting.
pub(super) fn drain(
    state: &Arc<Mutex<SdrMetrics>>,
    rx_ctx: &Arc<RxContext>,
    now: Instant,
    hw_streaming: bool,
) -> Drained {
    let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
    // Microseconds, not milliseconds. Truncating a ~200 ms window to whole
    // milliseconds throws away up to 5000 ppm on its own, which is ten times the
    // threshold the sample-rate offset is graded against.
    let elapsed_us = now.duration_since(m.radio.last_poll_time).as_micros() as u64;
    let bytes = m.radio.bytes_since_last_poll;
    m.radio.bytes_since_last_poll = 0;
    m.radio.last_poll_time = now;
    if m.radio.hw_streaming != hw_streaming {
        // On the edge only: a client is told once that the readings stopped
        // being live, and once that they are live again.
        m.events.publish(crate::engine::events::Event::Stale {
            stale: !hw_streaming,
        });
    }
    m.radio.hw_streaming = hw_streaming;

    // The live throughput figure stays per window: the MB/s readout and the flow
    // bar want to react now. Only the sample-rate offset moves to a long
    // baseline, because that one feeds a 500 ppm threshold.
    if let Some(bps) = (bytes * 1_000_000).checked_div(elapsed_us) {
        m.radio.current_throughput_bps = bps;
        let throughput_kb = bps / 1024;
        if m.radio.throughput_history.len() >= THROUGHPUT_HISTORY_LEN {
            m.radio.throughput_history.pop_front();
        }
        m.radio.throughput_history.push_back(throughput_kb);
    }
    if let Some(dps) = (m.acc.drops * 1_000_000).checked_div(elapsed_us) {
        m.signal.drops_per_sec = dps;
    }
    let drops_snapshot = m.signal.drops_per_sec;
    if m.signal.drop_history.len() >= THROUGHPUT_HISTORY_LEN {
        m.signal.drop_history.pop_front();
    }
    m.signal.drop_history.push_back(drops_snapshot);

    let acc_saturated = m.acc.saturated;
    let drained = Drained {
        moments: Moments {
            i_sum: m.acc.i_sum,
            q_sum: m.acc.q_sum,
            i_sq_sum: m.acc.i_sq_sum,
            q_sq_sum: m.acc.q_sq_sum,
            cross_sum: m.acc.iq_cross_sum,
            samples: m.acc.sample_count,
            peak_amp: m.acc.peak_amp,
        },
        cal: m.iq.cal,
        jitter_sum_us: m.acc.jitter_sum_us,
        jitter_sq_sum: m.acc.jitter_sq_sum,
        jitter_count: m.acc.jitter_count,
        bytes,
        last_block_at: m.acc.last_callback,
        relay: m.acc.relay_earliest.take().zip(m.acc.relay_latest.take()),
        lost_session: (m.signal.total_drops_session, m.signal.driver_drops_session),
        config_sample_rate: m.radio.config_sample_rate,
    };
    m.acc.drops = 0;
    m.acc.saturated = 0;
    m.acc.i_sum = 0;
    m.acc.q_sum = 0;
    m.acc.i_sq_sum = 0;
    m.acc.q_sq_sum = 0;
    m.acc.iq_cross_sum = 0;
    m.acc.sample_count = 0;
    m.acc.jitter_sum_us = 0;
    m.acc.jitter_sq_sum = 0;
    m.acc.jitter_count = 0;

    m.iq.iq_amplitude_hist = m.acc.iq_hist;
    m.acc.iq_hist = [0u64; 32];
    m.iq.adc_band_hist = m.acc.adc_band_hist;
    m.acc.adc_band_hist = [0u64; crate::hardware::ADC_BANDS];
    m.acc.peak_amp = 0;
    m.signal.adc_clip_events = acc_saturated;

    let saturable = drained.moments.samples * 2;
    m.signal.adc_saturation_pct = if saturable > 0 {
        (acc_saturated as f32 / saturable as f32) * 100.0
    } else {
        0.0
    };
    if m.signal.adc_saturation_pct > m.signal.adc_saturation_peak {
        m.signal.adc_saturation_peak = m.signal.adc_saturation_pct;
    }
    let sat_snapshot = m.signal.adc_saturation_pct;
    if m.signal.saturation_history.len() >= THROUGHPUT_HISTORY_LEN {
        m.signal.saturation_history.pop_front();
    }
    m.signal.saturation_history.push_back(sat_snapshot);
    // Remember the moment of a real clip so the rail can show a fading
    // "last clip Xs" memory (decays in render; nothing flickers here).
    if sat_snapshot >= crate::state::SAT_CLIP_PCT {
        m.signal.last_clip_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .ok();
    }

    let usb_now = m.signal.usb_errors_session;
    let usb_delta = usb_now.saturating_sub(m.signal.usb_errors_last_poll);
    m.signal.usb_errors_last_poll = usb_now;
    if m.signal.usb_error_history.len() >= THROUGHPUT_HISTORY_LEN {
        m.signal.usb_error_history.pop_front();
    }
    m.signal.usb_error_history.push_back(usb_delta);

    // The FFT feed's own account of the window, taken from the hot path rather
    // than sampled here: `sample_tx.len()` at poll time is one instant in 200 ms
    // of a queue that fills and drains in microseconds. The blocks it refused are
    // the event the depth was only ever a proxy for, and nothing counted them.
    let (peak_depth, fft_drops) = rx_ctx.fft_feed.take();
    let cap = rx_ctx.sample_tx.capacity().unwrap_or(4);
    m.iq.buf_fill_pct = if cap > 0 {
        peak_depth as f32 / cap as f32 * 100.0
    } else {
        0.0
    };
    m.iq.fft_drops = fft_drops;
    m.iq.fft_drops_session += fft_drops;

    // The NET feed's account of the same window. Taken unconditionally, because
    // a feed that stopped being forwarded to still has one last window's worth
    // of refusals to hand over, and leaving them in the atomics would attach
    // them to whenever the section is next opened.
    let (net_depth, net_drops) = rx_ctx.net_feed.take();
    m.net.health.peak_depth = net_depth;
    m.net.health.refused = net_drops;
    m.net.health.refused_session += net_drops;
    if net_drops > 0 {
        m.net.health.last_loss = Some(now);
    }
    // The pager feed's, taken unconditionally for the NET feed's reason.
    let (pager_depth, pager_drops) = rx_ctx.pager_feed.take();
    m.pager.feed.peak_depth = pager_depth;
    m.pager.feed.refused = pager_drops;
    m.pager.feed.refused_session += pager_drops;
    if pager_drops > 0 {
        m.pager.feed.last_loss = Some(now);
    }
    // The ADS-B feed's, the same way.
    let (adsb_depth, adsb_drops) = rx_ctx.adsb_feed.take();
    m.adsb.feed.peak_depth = adsb_depth;
    m.adsb.feed.refused = adsb_drops;
    m.adsb.feed.refused_session += adsb_drops;
    if adsb_drops > 0 {
        m.adsb.feed.last_loss = Some(now);
    }
    // The Castaway feed's, the same way.
    let (castaway_depth, castaway_drops) = rx_ctx.castaway_feed.take();
    m.castaway.feed.peak_depth = castaway_depth;
    m.castaway.feed.refused = castaway_drops;
    m.castaway.feed.refused_session += castaway_drops;
    if castaway_drops > 0 {
        m.castaway.feed.last_loss = Some(now);
    }
    // The FT8 feed's, the same way.
    let (ft8_depth, ft8_drops) = rx_ctx.ft8_feed.take();
    m.ft8.feed.peak_depth = ft8_depth;
    m.ft8.feed.refused = ft8_drops;
    m.ft8.feed.refused_session += ft8_drops;
    if ft8_drops > 0 {
        m.ft8.feed.last_loss = Some(now);
    }
    // The doppler feed's, the same way.
    let (doppler_depth, doppler_drops) = rx_ctx.doppler_feed.take();
    m.doppler.feed.peak_depth = doppler_depth;
    m.doppler.feed.refused = doppler_drops;
    m.doppler.feed.refused_session += doppler_drops;
    if doppler_drops > 0 {
        m.doppler.feed.last_loss = Some(now);
    }
    // The floor's.
    let (floor_depth, floor_drops) = rx_ctx.floor_feed.take();
    m.floor.feed.peak_depth = floor_depth;
    m.floor.feed.refused = floor_drops;
    m.floor.feed.refused_session += floor_drops;
    if floor_drops > 0 {
        m.floor.feed.last_loss = Some(now);
    }
    // And the listening worker's.
    let (listen_depth, listen_drops) = rx_ctx.listen_feed.take();
    m.listen.feed.peak_depth = listen_depth;
    m.listen.feed.refused = listen_drops;
    m.listen.feed.refused_session += listen_drops;
    if listen_drops > 0 {
        m.listen.feed.last_loss = Some(now);
    }
    // And the watch worker's.
    let (watch_depth, watch_drops) = rx_ctx.watch_feed.take();
    m.watch.feed.peak_depth = watch_depth;
    m.watch.feed.refused = watch_drops;
    m.watch.feed.refused_session += watch_drops;
    if watch_drops > 0 {
        m.watch.feed.last_loss = Some(now);
    }
    let buf_sample = (m.iq.buf_fill_pct * 10.0) as u64;
    if m.iq.buf_fill_history.len() >= THROUGHPUT_HISTORY_LEN {
        m.iq.buf_fill_history.pop_front();
    }
    m.iq.buf_fill_history.push_back(buf_sample);

    drained
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{FeedHealth, SampleFormat, SampleGeometry};

    /// Both receivers come back so the caller holds them for the length of the
    /// test: a dropped receiver disconnects its channel, and the queue's own
    /// capacity is what the percentage below is measured against.
    #[allow(clippy::type_complexity)]
    fn ctx_and_state() -> (
        Arc<Mutex<SdrMetrics>>,
        Arc<RxContext>,
        crossbeam_channel::Receiver<Vec<u8>>,
        crossbeam_channel::Receiver<crate::hardware::StreamBlock>,
        crossbeam_channel::Receiver<crate::hardware::StreamBlock>,
    ) {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        let (sample_tx, sample_rx) = crossbeam_channel::bounded(4);
        let (demod_tx, demod_rx) = crossbeam_channel::bounded(2);
        let (net_tx, net_rx) = crossbeam_channel::bounded(4);
        let (pager_tx, _) = crossbeam_channel::bounded(1);
        let (power_tx, _) = crossbeam_channel::bounded(1);
        let ctx = RxContext {
            metrics: Arc::clone(&state),
            sample_tx,
            fft_feed: FeedHealth::default(),
            demod_tx,
            net_tx,
            net_feed: FeedHealth::default(),
            pager_tx,
            pager_feed: FeedHealth::default(),
            adsb_tx: crossbeam_channel::bounded(1).0,
            adsb_feed: FeedHealth::default(),
            castaway_tx: crossbeam_channel::bounded(1).0,
            castaway_feed: FeedHealth::default(),
            ft8_tx: crossbeam_channel::bounded(1).0,
            ft8_feed: FeedHealth::default(),
            doppler_tx: crossbeam_channel::bounded(1).0,
            doppler_feed: crate::hardware::FeedHealth::default(),
            floor_tx: crossbeam_channel::bounded(1).0,
            floor_feed: crate::hardware::FeedHealth::default(),
            listen_tx: crossbeam_channel::bounded(1).0,
            listen_feed: crate::hardware::FeedHealth::default(),
            watch_tx: crossbeam_channel::bounded(1).0,
            watch_feed: crate::hardware::FeedHealth::default(),
            power_tx,
            geometry: SampleGeometry {
                format: SampleFormat::Int8,
                full_scale: 128.0,
                converter_bits: None,
            },
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        };
        (state, Arc::new(ctx), sample_rx, demod_rx, net_rx)
    }

    /// The depth the hot path recorded becomes a share of the queue's own size,
    /// and the blocks it refused accumulate across polls: a feed that lost three
    /// blocks two windows ago and none since still says so.
    #[test]
    fn the_feeds_window_becomes_a_percentage_and_a_session_total() {
        let (state, ctx, _fft_rx, _demod_rx, _net_rx) = ctx_and_state();

        ctx.fft_feed.record(2, true);
        ctx.fft_feed.record(4, false);
        drain(&state, &ctx, Instant::now(), true);
        {
            let m = state.lock().unwrap();
            assert_eq!(m.iq.buf_fill_pct, 100.0, "four of four is full");
            assert_eq!((m.iq.fft_drops, m.iq.fft_drops_session), (1, 1));
        }

        // A quiet window clears the per-window count and leaves the total.
        drain(&state, &ctx, Instant::now(), true);
        let m = state.lock().unwrap();
        assert_eq!(m.iq.buf_fill_pct, 0.0);
        assert_eq!((m.iq.fft_drops, m.iq.fft_drops_session), (0, 1));
    }

    /// A block the pager feed refused is counted for the window and the
    /// session, and dated.
    #[test]
    fn a_refused_pager_block_is_counted_and_dated() {
        let (state, ctx, _fft_rx, _demod_rx, _net_rx) = ctx_and_state();
        ctx.pager_feed.record(4, false);
        let when = Instant::now();
        drain(&state, &ctx, when, true);
        {
            let m = state.lock().unwrap();
            assert_eq!((m.pager.feed.refused, m.pager.feed.refused_session), (1, 1));
            assert_eq!(m.pager.feed.last_loss, Some(when));
        }
        drain(&state, &ctx, when, true);
        let m = state.lock().unwrap();
        assert_eq!((m.pager.feed.refused, m.pager.feed.refused_session), (0, 1));
    }

    /// A block the ADS-B feed refused is counted for the window and the
    /// session, and dated.
    #[test]
    fn a_refused_adsb_block_is_counted_and_dated() {
        let (state, ctx, _fft_rx, _demod_rx, _net_rx) = ctx_and_state();
        ctx.adsb_feed.record(4, false);
        let when = Instant::now();
        drain(&state, &ctx, when, true);
        {
            let m = state.lock().unwrap();
            assert_eq!((m.adsb.feed.refused, m.adsb.feed.refused_session), (1, 1));
            assert_eq!(m.adsb.feed.last_loss, Some(when));
        }
        drain(&state, &ctx, when, true);
        let m = state.lock().unwrap();
        assert_eq!((m.adsb.feed.refused, m.adsb.feed.refused_session), (0, 1));
    }

    /// A block the NET feed refused is a loss, and the loss is dated at the
    /// window that reported it - which is what the panels' feed-loss caveat
    /// reads. A clean window does not move the date.
    #[test]
    fn a_refused_net_block_dates_the_loss() {
        let (state, ctx, _fft_rx, _demod_rx, _net_rx) = ctx_and_state();

        drain(&state, &ctx, Instant::now(), true);
        assert!(state.lock().unwrap().net.health.last_loss.is_none());

        ctx.net_feed.record(4, false);
        let when = Instant::now();
        drain(&state, &ctx, when, true);
        assert_eq!(state.lock().unwrap().net.health.last_loss, Some(when));

        drain(&state, &ctx, when + std::time::Duration::from_secs(1), true);
        assert_eq!(
            state.lock().unwrap().net.health.last_loss,
            Some(when),
            "a clean window leaves the last loss where it was"
        );
    }

    /// The radio going quiet and coming back are events, once each, on the
    /// edge: a client is told when the readings stop being live without
    /// polling for it.
    #[test]
    fn the_stream_stopping_and_starting_are_each_one_event() {
        let (state, ctx, _fft_rx, _demod_rx, _net_rx) = ctx_and_state();
        let watching = state.lock().unwrap().events.subscribe(8);
        drain(&state, &ctx, Instant::now(), true);
        drain(&state, &ctx, Instant::now(), true);
        drain(&state, &ctx, Instant::now(), false);
        drain(&state, &ctx, Instant::now(), false);
        let seen: Vec<_> = std::iter::from_fn(|| watching.try_next())
            .map(|d| d.event)
            .collect();
        use crate::engine::events::Event;
        assert_eq!(
            seen,
            vec![Event::Stale { stale: false }, Event::Stale { stale: true }]
        );
    }
}

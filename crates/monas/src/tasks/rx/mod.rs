// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The RX poll: one 200 ms loop that is the only writer of most of `SdrMetrics`.
//!
//! The loop is split by **when it holds the lock**, because that is the property
//! the hot path is built around and the one an edit is most likely to break:
//!
//! ```text
//! control::note_unexpected_stop   device query, then a short lock
//! poll::drain                     ── LOCK ──  integer work only
//! metrics::iq_metrics             ── no lock ──  sqrt / log10 / asin
//! publish::write_back             ── LOCK ──  write results, read rx_enabled
//! control::apply_rx_request       device call with no lock held
//! control::answer_silence         device calls with no lock held
//! control::track_gain             lock, drop, device call, lock
//! control::advance_noise_sweep     lock, drop, device call, lock
//! control::advance_scan            lock, drop, device call, lock
//! ```
//!
//! Two lock blocks per poll, with every transcendental between them. The UI
//! thread clones the whole of `SdrMetrics` under this same mutex on every frame,
//! so a float computed inside a lock block is a dropped frame; a device call
//! inside one is a visible stall.
//!
//! - [`poll`]: lock block 1, the accumulator drain.
//! - [`metrics`]: the pure maths in between. No lock, no device, no clock.
//! - [`publish`]: lock block 2, writing the results back.
//! - [`control`]: everything that talks to the radio.

mod control;
mod metrics;
mod poll;
mod publish;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::hardware::{RxContext, SdrDevice};
use crate::state::SdrMetrics;

use publish::{Computed, Throughput};

/// How often the poll runs. Everything derived here is a rate over this window.
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// Poll the device every 200 ms:
///   - start / stop RX in response to `state.rx_enabled`
///   - compute throughput, drop rate, ADC saturation, IQ metrics, jitter
///   - write results back to `state`
pub fn spawn_rx_task(
    state: Arc<Mutex<SdrMetrics>>,
    device: Arc<dyn SdrDevice>,
    rx_ctx: Arc<RxContext>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut hw_rx_active = false;
        // Throttles SNR history sampling to ~500 ms regardless of the 200 ms poll.
        let mut last_snr_push = Instant::now();
        let mut throughput = Throughput::default();
        // Task local: the sample-rate baseline is neither drawn nor shared, so it
        // stays out of the per-frame clone of SdrMetrics.
        let mut rate = metrics::RateTracker::default();
        // The same reading for a stream a service relays, with the hold.
        let mut relay = metrics::RelayClock::default();
        // Each loss said in the log with its time.
        let mut losses = metrics::LossLog::default();
        // Last reading of the pull backend's cumulative read-loop clock, so each
        // poll reports this window rather than the whole session.
        let mut last_loop_us: Option<(u64, u64)> = None;
        // The rate the baselines below are averaging over. A change makes every
        // sample they hold describe a different stream.
        //
        // Seeded NaN, which compares unequal to everything including itself, so
        // the first poll always clears. They are empty then, so it costs
        // nothing, and it means there is no separate first-time branch to get
        // wrong.
        let mut baseline_rate = f64::NAN;
        // The streams begun at the last baseline restart.
        let mut baseline_streams = 0u64;
        // The radio's drop count and stream position at the last reading.
        let mut drops_seen: Option<(u32, u64)> = None;
        // Where the constellation is zoomed to: it holds before zooming in.
        let mut scale = metrics::ConstellationScale::default();
        // Whether the running stream has given anything yet.
        let mut first_block = control::FirstBlock::default();

        loop {
            // Single is_streaming() call per iteration - the result is used for
            // both the unexpected-stop check and the hw_streaming state update.
            let hw_streaming = device.is_streaming();
            let now = Instant::now();

            hw_rx_active =
                control::note_unexpected_stop(&state, &device, &rx_ctx, hw_rx_active, hw_streaming);

            let drained = poll::drain(&state, &rx_ctx, now, hw_streaming);
            // `[S]` retunes the rate mid-stream. Averaging across that would
            // report the blend of two rates as an offset from one of them, for
            // the whole length of the baseline.
            // A stream begun again (a rate change made by stopping and
            // starting it) restarts the baseline too: the silence between the
            // two streams is not the radio's rate.
            let streams = rx_ctx
                .streams_begun
                .load(std::sync::atomic::Ordering::Relaxed);
            let rate_restarted = metrics::baseline_restarts(
                (drained.config_sample_rate, streams),
                (baseline_rate, baseline_streams),
            );
            if rate_restarted {
                baseline_rate = drained.config_sample_rate;
                baseline_streams = streams;
                rate.reset();
                relay.reset();
                throughput.reset();
            } else {
                // Not the window the baseline restarted in: its last block can
                // be the old stream's, and taken as the new baseline's start it
                // counted the silence before the new stream as time with no
                // samples in it (93 ms, -9435 ppm ten seconds on).
                rate.push(drained.last_block_at, drained.bytes);
                relay.push(drained.relay);
            }
            let delivery = device.capabilities().delivery;
            let relayed = delivery == crate::hardware::DeliveryModel::Relayed;
            // The clock from each position's earliest delivery wherever the
            // arrival times are not the radio's own: a relaying service's,
            // and a pull loop's, whose reads land when the link and our
            // rhythm let them. Over a 30 s baseline one reply 24 ms late at
            // either end is 800 ppm; a PlutoSky R2 streaming without a lost
            // sample read -539 to +736 ppm by the last-delivery figure.
            let earliest_clock = relayed || delivery == crate::hardware::DeliveryModel::Pull;

            let iq = metrics::iq_metrics(
                drained.moments,
                drained.cal,
                device.capabilities().sample_geometry,
            );
            let had_samples = drained.moments.samples > 0;
            let computed = Computed {
                constellation_outer_db: had_samples
                    .then(|| scale.update(iq.adc_rms_dbfs as f64, drained.cal.frozen)),
                iq,
                had_samples,
                callback: metrics::callback_timing(
                    drained.jitter_sum_us,
                    drained.jitter_sq_sum,
                    drained.jitter_count,
                ),
                measured_rate: if earliest_clock {
                    relay.rate()
                } else {
                    rate.rate(device.capabilities().sample_geometry.bytes_per_pair())
                },
                relay_hold_us: relayed.then(|| relay.hold_us()).flatten(),
                loss_note: losses.window(drained.lost_session, now),
                rate_restarted,
                read_occupancy: window_occupancy(device.read_loop_us(), &mut last_loop_us),
                // Asked only of a running stream: the count is the stream's.
                radio_drops: if hw_streaming && hw_rx_active {
                    Some(device.radio_drops().map(|kept| {
                        kept.map(|reading| {
                            metrics::drop_window(
                                &mut drops_seen,
                                reading,
                                rx_ctx
                                    .stream_pairs
                                    .load(std::sync::atomic::Ordering::Relaxed),
                                device.capabilities().sample_geometry.bytes_per_pair() as u64,
                            )
                        })
                    }))
                } else {
                    drops_seen = None;
                    None
                },
            };

            // A running recording keeps the radio's account too: every
            // reading, zero included, so the file can tell "none dropped"
            // from "this radio keeps no count".
            if rx_ctx.record.armed() {
                use crate::hardware::record_tap::RadioNote;
                match &computed.radio_drops {
                    Some(Ok(Some(w))) => rx_ctx.record.radio(RadioNote::Counted {
                        events: w.events,
                        from_pair: w.from_pair,
                        to_pair: w.to_pair,
                        longest_bytes: w.reading.longest_bytes,
                    }),
                    Some(Err(why)) => rx_ctx.record.radio(RadioNote::Unreadable(why.clone())),
                    _ => {}
                }
            }

            let rx_enabled = publish::write_back(
                &state,
                &device,
                &computed,
                &mut throughput,
                now,
                hw_streaming,
                &mut last_snr_push,
            );

            hw_rx_active = control::apply_rx_request(
                &state,
                &device,
                &rx_ctx,
                &mut throughput,
                &mut rate,
                rx_enabled,
                hw_rx_active,
            );
            let silent = first_block.poll(
                hw_rx_active && hw_streaming,
                streams,
                drained.bytes > 0,
                now,
            );
            hw_rx_active = control::answer_silence(&state, &device, &rx_ctx, silent, hw_rx_active);

            if hw_streaming && hw_rx_active && computed.had_samples {
                control::track_gain(&state, &device, computed.iq.adc_peak_dbfs);
            }
            // **Outside the streaming gate, deliberately.** Auto-track only has
            // something to do while blocks are arriving, but the sweep's most
            // important job is the one it does when they stop: a sweep parks the
            // front stage at each setting in turn, so a run interrupted by [Space]
            // would leave the radio at some intermediate step with nothing left
            // running to put it back.
            control::advance_noise_sweep(&state, &device);
            // Outside the gate too: a scan of the ham bands goes back where it
            // began whether or not blocks are arriving.
            control::advance_scan(&state, &device);

            tokio::time::sleep(POLL_INTERVAL).await;
        }
    })
}

/// Control a backend that publishes complete power-spectrum traces.
pub fn spawn_power_rx_task(
    state: Arc<Mutex<SdrMetrics>>,
    device: Arc<dyn SdrDevice>,
    rx_ctx: Arc<RxContext>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut active = false;
        loop {
            active = power_control_step(&state, &device, &rx_ctx, active);
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    })
}

fn power_control_step(
    state: &Arc<Mutex<SdrMetrics>>,
    device: &Arc<dyn SdrDevice>,
    rx_ctx: &Arc<RxContext>,
    active: bool,
) -> bool {
    let requested = state
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .radio
        .rx_enabled;
    let transition = control::request_transition(
        requested,
        active,
        || {
            // A new stream counts its positions from zero, so its first block
            // is never mistaken for the continuation of the last stream's.
            rx_ctx.begin_stream();
            device.start_rx(Arc::clone(rx_ctx))
        },
        || device.stop_rx(),
    );
    let unchanged_active = matches!(transition, control::RxRequestTransition::Unchanged(true));
    let active = match transition {
        control::RxRequestTransition::Started => {
            let mut metrics = state.lock().unwrap_or_else(|error| error.into_inner());
            metrics.radio.stream_ended = None;
            metrics.radio.rx_start_time = Some(Instant::now());
            metrics.radio.hw_streaming = true;
            metrics.push_log("Power trace acquisition started");
            true
        }
        control::RxRequestTransition::StartFailed(error) => {
            let mut metrics = state.lock().unwrap_or_else(|e| e.into_inner());
            metrics.radio.rx_enabled = false;
            metrics.radio.hw_streaming = false;
            metrics.push_log(format!("Error starting power trace acquisition: {error}"));
            false
        }
        control::RxRequestTransition::Stopped(result) => {
            let mut metrics = state.lock().unwrap_or_else(|error| error.into_inner());
            metrics.radio.rx_start_time = None;
            metrics.radio.hw_streaming = false;
            match result {
                Ok(()) => metrics.push_log("Power trace acquisition stopped"),
                Err(error) => {
                    metrics.push_log(format!("Error stopping power trace acquisition: {error}"))
                }
            }
            false
        }
        control::RxRequestTransition::Unchanged(active) => active,
    };

    if unchanged_active {
        let streaming = device.is_streaming();
        if let Some(cleanup) = control::unexpected_stop(active, streaming, || device.stop_rx()) {
            let mut metrics = state.lock().unwrap_or_else(|error| error.into_inner());
            metrics.radio.rx_enabled = false;
            metrics.radio.hw_streaming = false;
            metrics.radio.rx_start_time = None;
            metrics.push_log("WARNING: Power trace acquisition stopped unexpectedly");
            metrics.radio.stream_ended =
                Some("power trace acquisition stopped unexpectedly".into());
            if let Err(error) = cleanup {
                metrics.push_log(format!(
                    "Error cleaning up power trace acquisition: {error}"
                ));
            }
            return false;
        }
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .radio
            .hw_streaming = streaming;
    }
    active
}

/// Turn the read loop's cumulative clock into this window's occupancy.
///
/// The counters are cumulative and never reset, so the first poll of a session
/// has nothing to subtract from and reports `None` rather than the whole
/// session's average. `saturating_sub` guards the case a push backend or a
/// restart could otherwise turn into a wrapped subtraction.
fn window_occupancy(current: Option<(u64, u64)>, last: &mut Option<(u64, u64)>) -> Option<f32> {
    let (wait, work) = current?;
    let previous = last.replace((wait, work));
    let (prev_wait, prev_work) = previous?;
    metrics::occupancy(
        wait.saturating_sub(prev_wait),
        work.saturating_sub(prev_work),
    )
}

#[cfg(test)]
mod power_control_tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::hardware::{DeviceCapabilities, DeviceInfo, FeedHealth, RateSet, SampleGeometry};

    struct TestDevice {
        caps: DeviceCapabilities,
        streaming: AtomicBool,
        fail_start: AtomicBool,
        fail_stop: AtomicBool,
        end_reason: Mutex<Option<String>>,
        starts: AtomicUsize,
        stops: AtomicUsize,
    }

    impl TestDevice {
        fn new() -> Self {
            let mut caps = crate::hardware::native::hackrf::caps();
            caps.acquisition = crate::hardware::AcquisitionKind::PowerTrace;
            Self {
                caps,
                streaming: AtomicBool::new(false),
                fail_start: AtomicBool::new(false),
                fail_stop: AtomicBool::new(false),
                end_reason: Mutex::new(None),
                starts: AtomicUsize::new(0),
                stops: AtomicUsize::new(0),
            }
        }
    }

    impl SdrDevice for TestDevice {
        fn capabilities(&self) -> &DeviceCapabilities {
            &self.caps
        }

        fn info(&self) -> DeviceInfo {
            DeviceInfo::default()
        }

        fn start_rx(&self, _ctx: Arc<RxContext>) -> anyhow::Result<()> {
            self.starts.fetch_add(1, Ordering::Relaxed);
            if self.fail_start.load(Ordering::Relaxed) {
                anyhow::bail!("start failed")
            }
            self.streaming.store(true, Ordering::Relaxed);
            Ok(())
        }

        fn stop_rx(&self) -> anyhow::Result<()> {
            self.stops.fetch_add(1, Ordering::Relaxed);
            self.streaming.store(false, Ordering::Relaxed);
            if self.fail_stop.load(Ordering::Relaxed) {
                anyhow::bail!("stop failed")
            }
            Ok(())
        }

        fn is_streaming(&self) -> bool {
            self.streaming.load(Ordering::Relaxed)
        }

        fn set_frequency(&self, hz: u64) -> anyhow::Result<u64> {
            Ok(hz)
        }

        fn set_sample_rate(&self, hz: f64) -> anyhow::Result<RateSet> {
            Ok(RateSet::new(hz, Some(hz), 0))
        }

        fn set_lna_gain(&self, _db: u32) -> anyhow::Result<()> {
            Ok(())
        }

        fn stream_end_reason(&self) -> Option<String> {
            self.end_reason.lock().unwrap().clone()
        }
    }

    fn context(state: &Arc<Mutex<SdrMetrics>>) -> Arc<RxContext> {
        let (sample_tx, _) = crossbeam_channel::bounded(1);
        let (demod_tx, _) = crossbeam_channel::bounded(1);
        let (net_tx, _) = crossbeam_channel::bounded(1);
        let (pager_tx, _) = crossbeam_channel::bounded(1);
        let (power_tx, _) = crossbeam_channel::bounded(1);
        Arc::new(RxContext {
            metrics: Arc::clone(state),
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
            geometry: SampleGeometry::default(),
            stream_pairs: std::sync::atomic::AtomicU64::new(0),
            streams_begun: std::sync::atomic::AtomicU64::new(0),
            record: Default::default(),
            intake: Default::default(),
        })
    }

    #[test]
    fn a_power_start_failure_clears_the_request() {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        state.lock().unwrap().radio.rx_enabled = true;
        let device = Arc::new(TestDevice::new());
        device.fail_start.store(true, Ordering::Relaxed);
        let dyn_device: Arc<dyn SdrDevice> = device;

        assert!(!power_control_step(
            &state,
            &dyn_device,
            &context(&state),
            false
        ));
        let metrics = state.lock().unwrap();
        assert!(!metrics.radio.rx_enabled);
        assert!(!metrics.radio.hw_streaming);
        assert!(metrics.log.back().unwrap().text.contains("start failed"));
    }

    #[test]
    fn a_requested_power_stop_closes_the_active_session() {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        state.lock().unwrap().radio.rx_enabled = true;
        let device = Arc::new(TestDevice::new());
        let dyn_device: Arc<dyn SdrDevice> = device.clone();
        let ctx = context(&state);
        let active = power_control_step(&state, &dyn_device, &ctx, false);
        assert!(active);

        state.lock().unwrap().radio.rx_enabled = false;
        assert!(!power_control_step(&state, &dyn_device, &ctx, active));
        assert_eq!(device.stops.load(Ordering::Relaxed), 1);
        assert!(!state.lock().unwrap().radio.hw_streaming);
    }

    #[test]
    fn an_unexpected_power_stop_reports_cleanup_failure() {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        {
            let mut metrics = state.lock().unwrap();
            metrics.radio.rx_enabled = true;
            metrics.radio.hw_streaming = true;
        }
        let device = Arc::new(TestDevice::new());
        device.fail_stop.store(true, Ordering::Relaxed);
        let dyn_device: Arc<dyn SdrDevice> = device.clone();

        assert!(!power_control_step(
            &state,
            &dyn_device,
            &context(&state),
            true
        ));
        let metrics = state.lock().unwrap();
        assert!(!metrics.radio.rx_enabled);
        assert!(!metrics.radio.hw_streaming);
        assert_eq!(device.stops.load(Ordering::Relaxed), 1);
        assert!(metrics
            .log
            .iter()
            .any(|entry| { entry.text.contains("stopped unexpectedly") }));
        assert!(metrics.radio.stream_ended.is_some(), "the end is recorded");
        assert!(metrics
            .log
            .iter()
            .any(|entry| entry.text.contains("cleaning up") && entry.text.contains("stop failed")));
    }

    /// **A radio that starts and sends nothing is not left at that**: started
    /// once more after three seconds, and after three more the stream is over
    /// and the reason is said.
    #[test]
    fn a_silent_stream_is_restarted_once_then_ended() {
        use control::{FirstBlock, Silent};
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        state.lock().unwrap().radio.rx_enabled = true;
        let device = Arc::new(TestDevice::new());
        let dyn_device: Arc<dyn SdrDevice> = device.clone();
        let ctx = context(&state);
        let streams = || ctx.streams_begun.load(Ordering::Relaxed);
        ctx.begin_stream();
        dyn_device.start_rx(Arc::clone(&ctx)).unwrap();

        let t0 = Instant::now();
        let mut first = FirstBlock::default();
        let mut active = true;
        let mut acts = Vec::new();
        for ms in (0..10_000u64).step_by(200) {
            let now = t0 + Duration::from_millis(ms);
            let silent = first.poll(active && device.is_streaming(), streams(), false, now);
            if silent != Silent::Fine {
                acts.push((ms, silent));
            }
            active = control::answer_silence(&state, &dyn_device, &ctx, silent, active);
        }
        assert_eq!(acts.len(), 2, "{acts:?}");
        assert_eq!(acts[0], (3_000, Silent::Restart));
        assert_eq!(acts[1].1, Silent::GiveUp);
        assert_eq!(device.starts.load(Ordering::Relaxed), 2);
        assert!(!active && !device.is_streaming());
        let m = state.lock().unwrap();
        assert!(!m.radio.rx_enabled);
        let why = m.radio.stream_ended.as_deref().unwrap();
        assert!(why.contains("no samples"), "{why}");
    }

    /// A stream that has given a block is left alone however long the next
    /// one takes, and one begun again (a new rate) is watched anew.
    #[test]
    fn only_the_first_block_is_waited_for() {
        use control::{FirstBlock, Silent};
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut first = FirstBlock::default();
        assert_eq!(first.poll(true, 1, false, at(0)), Silent::Fine);
        assert_eq!(first.poll(true, 1, true, at(2)), Silent::Fine);
        assert_eq!(first.poll(true, 1, false, at(60)), Silent::Fine);
        assert_eq!(first.poll(true, 2, false, at(61)), Silent::Fine);
        assert_eq!(first.poll(true, 2, false, at(64)), Silent::Restart);
        // Stopped on request in between: the next starts with a clean sheet.
        assert_eq!(first.poll(false, 2, false, at(65)), Silent::Fine);
        assert_eq!(first.poll(true, 3, false, at(66)), Silent::Fine);
        assert_eq!(first.poll(true, 3, false, at(69)), Silent::Restart);
    }

    /// **A recording ends with its stream**, whether the user stopped it or
    /// it stopped on its own: the tap is let go, so the writer closes the
    /// file saying why instead of waiting, armed, for blocks that will not
    /// come.
    #[test]
    fn a_stream_that_stops_lets_the_recording_go() {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        let device = Arc::new(TestDevice::new());
        let dyn_device: Arc<dyn SdrDevice> = device.clone();
        let ctx = context(&state);
        let arm = || {
            let (tx, rx) = crossbeam_channel::unbounded();
            ctx.record.arm(tx);
            rx
        };

        let _rx = arm();
        let mut tp = Throughput::default();
        let mut rate = metrics::RateTracker::default();
        assert!(!control::apply_rx_request(
            &state,
            &dyn_device,
            &ctx,
            &mut tp,
            &mut rate,
            false,
            true
        ));
        assert!(!ctx.record.armed(), "asked to stop");

        let _rx = arm();
        state.lock().unwrap().radio.rx_enabled = true;
        assert!(!control::note_unexpected_stop(
            &state,
            &dyn_device,
            &ctx,
            true,
            false
        ));
        assert!(!ctx.record.armed(), "stopped on its own");

        // The device's own account of why, where it has one.
        let last = |state: &Arc<Mutex<SdrMetrics>>| {
            state
                .lock()
                .unwrap()
                .log
                .back()
                .map(|e| e.text.clone())
                .unwrap_or_default()
        };
        assert!(
            last(&state).contains("the radio gave no reason"),
            "{}",
            last(&state)
        );
        *device.end_reason.lock().unwrap() = Some("the service stopped answering".into());
        state.lock().unwrap().radio.rx_enabled = true;
        control::note_unexpected_stop(&state, &dyn_device, &ctx, true, false);
        assert_eq!(
            &*last(&state),
            "WARNING: Streaming stopped: the service stopped answering"
        );
    }
}

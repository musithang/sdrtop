// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The 2.4 GHz worker: one thread, one block at a time.
//!
//! Same shape as [`crate::signal::DemodWorker`], for the same reason: a thread
//! that owns the state carried between blocks, so that everything below it can
//! be a pure function of its arguments and be tested with no radio anywhere.
//!
//! **One thread owns it; the decoders of one block run side by side.** The
//! BLE receiver and each classic channel's receiver own everything they
//! touch and read the same block, so [`classic::push_all`] runs them on scoped
//! threads for that block and hands their answers back in the order one
//! thread would have produced them: the same results, in less time on a
//! machine with more than one core.
//!
//! **It counts what arrived and measures what was in the band.** What the
//! receiver missed is a first-class displayed number rather than an
//! inference, and a feed whose losses are only visible once
//! there is something to lose is a feed nobody will trust when the losses
//! matter - so the counting was built and shown before any measurement sat on
//! top of it. The band measurement is [`super::scan`] over
//! [`super::occupancy`].
//!
//! **The decoders run here**, rather than each in its own task, because they
//! need the same per-block bytes the occupancy scan already has: a second
//! worker reading the same channel would need its own copy of the geometry
//! and the retune detection this one carries.
//!
//! - **BLE**, on the advertising channel in view: its packets, the census,
//!   the connections a CONNECT_IND sets up (followed event by event), and
//!   the auxiliary packets an `ADV_EXT_IND`'s AuxPtr promises.
//! - **LE Coded**, on its own view, in LE 1M's place, with its AuxPtrs
//!   followed the same way.
//! - **Classic Bluetooth**: one `signal::bt::receive::Receiver` per channel
//!   `signal::bt::channel::channels_in_span` and the configured
//!   [`SAFE_BT_CHANNELS`]-guarded cap together let it watch, closest to the
//!   tuned centre first, rebuilt whenever the tuning or the wanted channel
//!   list changes. One `signal::bt::header::PiconetClock` per LAP narrows
//!   each piconet's UAP as far as a header alone can (two candidates, not
//!   one: `PiconetClock`'s doc has why), and `signal::bt::payload::
//!   break_uap_tie` breaks the tie from a captured payload.
//!   [`classic::Classic`] remembers a LAP resolved this way for the rest of
//!   the session: a piconet's real UAP does not change, so a later header whose
//!   payload cannot be read (a POLL or an FHS, say) must not undo an answer
//!   already earned.
//!
//! **Split by what each part carries from one block to the next.** Each owns
//! its state and the lock blocks that publish it, and keeps every float and
//! every receiver's work outside them; [`NetWorker::run`] only sequences
//! them, in the order the block needs:
//!
//! - [`feed`]: where the stream stands (a gap, a pause, a new stream, a
//!   retune), the samples held for the measurement path, and the decode load.
//! - [`band`]: the survey's band measurement, a dwell at a time.
//! - [`le`]: the BLE and LE Coded receivers, the AuxPtr promises their
//!   advertisements made ([`promises`]) and the connections they followed
//!   ([`follow`]); [`ble`] is what a decoded LE packet becomes in the state.
//! - [`classic`]: the classic fleet and what each piconet has taught it.
//! - [`wifi`]: whether Wi-Fi's receiver runs, on its views alone, and on
//!   which channel.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crossbeam_channel::Receiver as SampleReceiver;

use crate::hardware::{SampleGeometry, StreamBlock};
use crate::state::SdrMetrics;

// The views the classic receiver runs for (the Classic and the Piconet
// view): a plain string comparison, because that is what the menu is keyed
// by, and the registry's structural tests hold the strings and the preset
// files' names to agreeing. A view left out would show an empty list forever.

mod band;
mod ble;
mod classic;
mod feed;
mod follow;
mod le;
mod promises;
mod wifi;

use band::Band;
use classic::{push_all, Classic};
use feed::{decoded_block, Feed};
use le::Le;
use wifi::Wifi;

/// Above this many simultaneous classic BT channels, `NetWorker::new` logs a
/// warning naming the cost rather than staying quiet about it -
/// `signal::bt::receive`'s own doc has the measured tap counts this is
/// guarding against. Matches `config::default_bt_channels`, so a default
/// config never warns; only a config that deliberately asks for more does.
pub const SAFE_BT_CHANNELS: usize = 8;

/// Where one block sits in the stream and what it was captured at: what
/// every receiver is built for and every window is cut against.
#[derive(Clone, Copy, Debug)]
struct Tuning {
    first_pair: u64,
    centre_hz: f64,
    rate_hz: f64,
    /// The usable span: the baseband filter's where the radio has one.
    span_hz: f64,
}

/// What the user is looking at, read from the state once a block: which
/// receivers the block is for.
#[derive(Clone, Copy, Debug)]
struct View {
    /// The NET section is open: nothing decodes while it is not.
    open: bool,
    /// A classic view (`lock::CLASSIC_VIEWS`).
    classic: bool,
    /// The survey, the one view that measures the band.
    survey: bool,
    /// An LE Coded view (`lock::CODED_VIEWS`).
    coded: bool,
    /// A Wi-Fi view that keeps the survey's visits
    /// (`lock::WIFI_VISIT_VIEWS`).
    wifi_visits: bool,
    /// The Wi-Fi view that follows a router's path
    /// (`lock::WIFI_PATHS_VIEW`), and what was asked of it since the last
    /// block.
    wifi_paths: bool,
    asked: crate::state::paths::Asked,
    /// A Wi-Fi view: no Bluetooth receiver runs on it. Wi-Fi's and
    /// Bluetooth's receivers are two separate things, and a view runs the
    /// one its question needs.
    wifi: bool,
    /// The LE PHY the user chose (`NetState::ble_phy`).
    phy: crate::signal::ble::Phy,
    /// LOCK rather than SURVEY.
    locked: bool,
    /// A connection is being followed.
    following: bool,
}

impl View {
    /// The view, and the usable span of the tuning at `rate_hz`, read inside
    /// the caller's lock.
    fn read(m: &SdrMetrics, rate_hz: f64) -> (View, f64) {
        // The usable span is the baseband filter's where the radio has one,
        // because the bins the front end rolled off carry no measurement and
        // averaging them in would drag every cell at the edges of the view
        // down towards a floor that is not the band's. Where there is no
        // filter, the rate is all we know.
        let span = if m.radio.bb_filter_hz > 0 {
            m.radio.bb_filter_hz as f64
        } else {
            rate_hz
        };
        let view = View {
            open: m.mode.feeds.net,
            classic: m.mode.net.classic,
            survey: m.mode.net.survey,
            coded: m.mode.net.coded,
            wifi: m.mode.net.wifi,
            wifi_visits: m.mode.net.wifi_visits,
            wifi_paths: m.mode.net.wifi_paths,
            asked: m.net.wifi.paths.asked,
            phy: m.net.ble_phy,
            locked: m.net.mode == crate::state::NetMode::Lock,
            following: m
                .net
                .ble_connections
                .iter()
                .any(|f| *f.connection.state() == crate::signal::ble::follow::State::Following),
        };
        (view, span.min(rate_hz))
    }
}

pub struct NetWorker {
    pub sample_rx: SampleReceiver<StreamBlock>,
    pub state: Arc<Mutex<SdrMetrics>>,
    pub geometry: SampleGeometry,
    /// How many classic BT channels to give a live receiver at once - see
    /// [`SAFE_BT_CHANNELS`] and `signal::bt::receive`'s own doc for why this
    /// is capped rather than left to follow the full view.
    pub bt_channels: usize,
    /// How often one piconet's slot grid may be refitted
    /// (`signal::bt::slots`): the rate search is real work, and a jitter
    /// figure does not need refreshing faster. A test sets it to zero.
    pub slot_fit_every: std::time::Duration,
    /// How many classic channels the survey starts with, before its first
    /// load reading: none, because room for a receiver is measured, not
    /// assumed. A test sets it, since the reading follows the clock.
    pub survey_bt_start: usize,
}

impl NetWorker {
    pub fn new(
        sample_rx: SampleReceiver<StreamBlock>,
        state: Arc<Mutex<SdrMetrics>>,
        geometry: SampleGeometry,
        bt_channels: usize,
    ) -> Self {
        if bt_channels > SAFE_BT_CHANNELS {
            let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
            m.push_log(format!(
                "NET: [net].bt_channels = {bt_channels} asks for real capacity - \
                 classic Bluetooth's own 1 MHz channel spacing makes each watched \
                 channel expensive (see signal::bt::receive's own doc); the \
                 default of {SAFE_BT_CHANNELS} is the reasoned-safe figure"
            ));
        }
        Self {
            slot_fit_every: std::time::Duration::from_secs(1),
            survey_bt_start: 0,
            sample_rx,
            state,
            geometry,
            bt_channels,
        }
    }

    pub fn run(self) {
        let mut feed = Feed::new(self.geometry);
        let mut band = Band::default();
        let mut le = Le::default();
        let mut classic = Classic::new(self.survey_bt_start);
        let mut wifi = Wifi::default();

        while let Ok(block) = self.sample_rx.recv() {
            // The clock is read outside the lock, because the lock block below
            // does integer work only and a float or a syscall inside one is a
            // dropped frame on the UI thread.
            let now = Instant::now();
            let arrival = feed.arrive(&block);
            let StreamBlock {
                bytes,
                first_pair,
                centre_hz,
                rate_hz,
                ..
            } = block;
            if arrival.new_stream {
                classic.new_stream();
            }
            classic.rate(rate_hz);
            if !arrival.continuous {
                le.interrupted(&self.state);
                classic.fleet.clear();
            }
            if arrival.retuned {
                le.retuned(&self.state);
            }
            if !arrival.continuous || arrival.retuned {
                // A gap keeps the stream's clock; a new stream or a retune
                // starts another.
                let same_clock = !arrival.new_stream && !arrival.retuned;
                wifi.interrupted(same_clock.then_some(first_pair), &self.state);
            }
            // The survey's visit ends where the radio moved or the stream
            // began again, not at a gap: a dropped block has not moved it.
            if arrival.retuned || arrival.new_stream {
                wifi.end_visit(&self.state);
            }

            let (view, span_hz) = {
                let mut m = self.state.lock().unwrap_or_else(|e| e.into_inner());
                arrival.count(&mut m.net.health, now);
                let read = View::read(&m, rate_hz);
                m.net.wifi.paths.asked = Default::default();
                read
            };
            // The tuning and rate these samples were captured at, from the
            // block rather than the state: see `StreamBlock::centre_hz`.
            let tuning = Tuning {
                first_pair,
                centre_hz: centre_hz as f64,
                rate_hz,
                span_hz,
            };
            let feeds = le.choose(tuning, view, &self.state);
            wifi.choose(tuning, view, &self.state);

            // Decoded once, by the first receiver that needs it, before any
            // runs, and shared by them all.
            let classic_here = view.open && (view.classic || view.survey);
            let follow_here = view.open && view.following;
            let survey_here = view.open && view.survey;
            let wifi_here = wifi.running();
            let mut iq: Option<Vec<num_complex::Complex<f32>>> = None;
            if feeds.any() || classic_here || follow_here || survey_here || wifi_here {
                decoded_block(&mut iq, &bytes, self.geometry);
            }
            if let Some(block) = iq.as_mut() {
                feed.take_off_dc(block, first_pair, rate_hz);
            }
            if let Some(block) = iq.as_deref().filter(|_| wifi_here) {
                wifi.look(
                    first_pair,
                    block,
                    tuning,
                    view.wifi_visits,
                    now,
                    &self.state,
                );
            }
            if survey_here {
                band.measure(iq.as_deref(), tuning, now, &self.state);
            } else {
                band.unobserved(view.open, now, &self.state);
            }
            let block: &[num_complex::Complex<f32>] = iq.as_deref().unwrap_or(&[]);
            // What is held of the stream, this block included: what every
            // window and measurement below is cut from, and where it ends
            // once this block is decoded.
            let window = feed.window(iq.as_deref().map(|v| (first_pair, v)));
            let held_end = iq.as_deref().map(|v| (first_pair + v.len() as u64) as f64);
            let mut ble_packets: Option<Vec<crate::signal::ble::pdu::Packet>> = None;
            if let Some(end) = held_end.filter(|_| wifi_here) {
                wifi.judge(&window, end as u64, centre_hz as f64, now, &self.state);
            }

            // The classic receiver, one per channel the current tuning and
            // the cap together let it watch: `self.bt_channels` on the
            // Classic view, and on the survey only as many as its measured
            // load leaves room for (`SURVEY_LOAD_HIGH`), so the coexistence
            // history can mark classic hits without starving the band
            // measurement the survey is for. Classic BT has no fixed channel
            // set to gate on, so the preset's name is the gate.
            if classic_here {
                classic.watch(tuning, view.classic, self.bt_channels, &self.state);
                let (ble_out, answers) =
                    push_all(le.beside(feeds), &mut classic.fleet, block, first_pair);
                ble_packets = ble_out;
                classic.read(
                    answers,
                    &window,
                    tuning,
                    now,
                    self.slot_fit_every,
                    &self.state,
                );
            } else {
                classic.stand_down(&self.state);
            }
            // Every receiver for this block is chosen and has said its
            // channel: what the worker is working on, told as one account
            // (copies only, inside the lock).
            {
                let mut m = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let watched = &m.net.bt_channels_watched;
                let bt = watched
                    .iter()
                    .min()
                    .copied()
                    .zip(watched.iter().max().copied());
                m.net.receiver = Some(crate::state::ReceiverNow {
                    centre_hz: tuning.centre_hz as u64,
                    span_hz: tuning.span_hz as u64,
                    ble: m.net.ble_channel,
                    coded: m.net.coded_channel,
                    bt,
                });
            }

            // The BLE receiver alone, when no classic fleet ran beside it,
            // then what it found, as it always was.
            let ble_packets = ble_packets.or_else(|| le.push_ble(feeds, block, first_pair));
            le.ble_packets(feeds, ble_packets, &window, tuning, now, &self.state);
            if let Some(end) = held_end.filter(|_| follow_here) {
                le.follow_events(&window, end, tuning, &self.state);
            }
            if let Some(this) = iq.as_deref() {
                le.coded_packets(feeds, this, &window, tuning, now, &self.state);
            }
            if let Some(end) = held_end {
                le.keep_promises(&window, end, tuning, now, &self.state);
            }

            let longer = view.following || view.coded || le.waiting() || wifi.waiting();
            feed.hold(first_pair, iq, view.open, longer, rate_hz);

            // Closing the section stops `process_block` forwarding, but blocks
            // already in the channel still arrive - and the run they belong to
            // is over whether or not they are the last of it.
            if !view.open {
                feed.close();
                band.close();
                le.close(&self.state);
                classic.close();
                wifi.close(&self.state);
                let mut m = self.state.lock().unwrap_or_else(|e| e.into_inner());
                Classic::unpublish(&mut m);
                m.net.ble_channel = None;
                // Nothing is being decoded, so there is no load to report -
                // and a figure from before the section closed must not be
                // shown on reopening as if it were current.
                m.net.health.decode_load = None;
            } else if let Some(reading) = feed.cost(now.elapsed(), arrival.pairs, rate_hz) {
                // The clock read and the division both happened above, outside
                // the lock; only the finished figure goes in.
                let mut m = self.state.lock().unwrap_or_else(|e| e.into_inner());
                m.net.health.decode_load = Some(reading);
                // The survey's classic channels follow the load it measured:
                // one fewer over the high mark, one more under the low one.
                if view.survey {
                    classic.loaded(reading, self.bt_channels);
                }
            }
        }
        // The feed is gone: the survey's visit under way is as long as it
        // will ever be, and is kept if it is long enough to be one.
        wifi.end_visit(&self.state);
    }
}

#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::*;
    use crate::hardware::SampleFormat;
    use std::io::Read;

    /// Pairs in a block, as the HackRF's come.
    const PAIRS: u64 = 131_072;

    /// A ci8 recording through the worker, on the view, tuning and rate
    /// `state` holds, `seconds` of it or all: the feed waits for the worker,
    /// so nothing is lost to load. How many blocks went in.
    pub fn replay_ci8(path: &str, seconds: Option<f64>, state: &Arc<Mutex<SdrMetrics>>) -> u64 {
        let (centre_hz, rate_hz) = {
            let m = state.lock().unwrap();
            (m.radio.frequency, m.radio.config_sample_rate)
        };
        let geometry = SampleGeometry {
            format: SampleFormat::Int8,
            full_scale: 128.0,
            converter_bits: None,
        };
        let (tx, rx) = crossbeam_channel::bounded(4);
        let worker = NetWorker::new(rx, Arc::clone(state), geometry, SAFE_BT_CHANNELS);
        let worker = std::thread::spawn(move || worker.run());
        let mut f = std::fs::File::open(path).unwrap();
        let most = seconds.map_or(u64::MAX, |s| (s * rate_hz) as u64 / PAIRS);
        let mut sent = 0;
        while sent < most {
            let mut bytes = vec![0u8; PAIRS as usize * 2];
            if f.read_exact(&mut bytes).is_err() {
                break;
            }
            tx.send(StreamBlock {
                seq: sent + 1,
                gap_before: false,
                first_pair: sent * PAIRS,
                centre_hz,
                rate_hz,
                bytes,
            })
            .unwrap();
            sent += 1;
        }
        drop(tx);
        worker.join().unwrap();
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::SampleFormat;
    use crate::state::{BlePacket, RowKind};

    /// The survey starts with no classic channel, and says it is the load:
    /// its first reading has not come yet, and a receiver it has not measured
    /// room for is not run on the band measurement's time.
    #[test]
    fn the_survey_runs_no_classic_channel_until_its_load_leaves_room() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset(super::super::lock::SURVEY_VIEW);
        m.radio.frequency = 2_441_000_000;
        m.radio.config_sample_rate = 8e6;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 2 * 4096]))
            .unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert!(m.net.bt_channels_watched.is_empty());
        assert!(m.net.bt_load_limited);
        assert_eq!(
            m.net.bt_refused.as_deref(),
            Some("not running: the survey's load leaves no room")
        );
    }

    /// A block as `hardware::process::process_block` would stamp it: its
    /// position is the `seq`-th block of this size, so a jump in `seq` is a
    /// jump in the stream, and its tuning is whatever the test put in the
    /// state - read now, at capture, the way the real stamp is.
    fn stamped(
        state: &Arc<Mutex<SdrMetrics>>,
        seq: u64,
        gap_before: bool,
        bytes: Vec<u8>,
    ) -> StreamBlock {
        let m = state.lock().unwrap();
        let pairs = bytes.len() as u64 / 2;
        StreamBlock {
            seq,
            gap_before,
            first_pair: seq.saturating_sub(1) * pairs,
            centre_hz: m.radio.frequency,
            rate_hz: m.radio.config_sample_rate,
            bytes,
        }
    }

    /// **What the receive chain costs, measured.** Not a check: run it by
    /// hand, in release, on the machine the question is about
    /// (`cargo test --release measure_the_receive_chain -- --ignored
    /// --nocapture`), and it prints each view's wall time over the stream
    /// time it covered, the figure the header calls the decode load. Fed
    /// noise, so it measures the chain's floor, not a busy room's.
    #[test]
    #[ignore]
    fn measure_the_receive_chain() {
        use crate::signal::dsp::testkit::Rng;
        const SECONDS: f64 = 4.0;
        const BLOCK_PAIRS: usize = 131_072;
        let cases: [(&str, f64, u64); 7] = [
            ("net_survey", 8e6, 2_426_500_000),
            ("net_ble", 8e6, 2_426_000_000),
            ("net_ble", 20e6, 2_426_000_000),
            ("net_bt", 4e6, 2_440_000_000),
            ("net_bt", 8e6, 2_440_000_000),
            ("net_bt", 20e6, 2_440_000_000),
            ("net_survey", 20e6, 2_426_500_000),
        ];
        // Noise at a level an ADC sees in a quiet band: well clear of clipping.
        let block: Vec<u8> = Rng::new(7)
            .noise(BLOCK_PAIRS, 0.02)
            .iter()
            .flat_map(|z| {
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(z.re), q(z.im)]
            })
            .collect();
        // `SDRTOP_MEASURE=net_bt@8` runs that one case alone, for a profiler.
        let only = std::env::var("SDRTOP_MEASURE").ok();
        for (preset, rate, tuned) in cases {
            let name = format!("{preset}@{}", rate / 1e6);
            if only.as_ref().is_some_and(|o| *o != name) {
                continue;
            }
            let mut m = SdrMetrics::fixture().streaming();
            m.show_section(crate::signal::net::SECTION);
            m.show_preset(preset);
            m.radio.frequency = tuned;
            m.radio.config_sample_rate = rate;
            m.radio.bb_filter_hz = 0;
            let state = Arc::new(Mutex::new(m));
            let blocks = (SECONDS * rate / BLOCK_PAIRS as f64).ceil() as u64;
            let (tx, rx) = crossbeam_channel::unbounded();
            for seq in 1..=blocks {
                tx.send(stamped(&state, seq, false, block.clone())).unwrap();
            }
            drop(tx);
            let start = std::time::Instant::now();
            NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
            let wall = start.elapsed().as_secs_f64();
            let stream = blocks as f64 * BLOCK_PAIRS as f64 / rate;
            let m = state.lock().unwrap();
            eprintln!(
                "{preset:<11} {:>5.1} Msps  BLE ch {:?}  BT {} ch  {:.2}x real time",
                rate / 1e6,
                m.net.ble_channel,
                m.net.bt_channels_watched.len(),
                wall / stream
            );
        }
    }

    fn eight_bit() -> SampleGeometry {
        SampleGeometry {
            format: SampleFormat::Int8,
            full_scale: 128.0,
            converter_bits: None,
        }
    }

    /// Run the worker over a scripted feed and read back what it recorded.
    ///
    /// The channel is closed before the worker starts, so `run` drains it and
    /// returns rather than blocking: the loop under test is the same one either
    /// way, and a test that has to join a live thread is a test that can hang
    /// CI.
    fn feed(blocks: &[(u64, bool, usize)], open: bool) -> crate::state::NetDecodeHealth {
        let mut m = SdrMetrics::fixture();
        m.show_section(if open {
            crate::signal::net::SECTION
        } else {
            ""
        });
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        for &(seq, gap_before, pairs) in blocks {
            tx.send(stamped(&state, seq, gap_before, vec![0u8; pairs * 2]))
                .unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        m.net.health.clone()
    }

    #[test]
    fn an_unbroken_feed_reports_no_gaps_and_one_growing_run() {
        let h = feed(&[(1, false, 64), (2, false, 64), (3, false, 64)], true);
        assert_eq!(h.blocks_in, 3);
        assert_eq!(h.pairs_in, 192, "eight-bit pairs are two bytes each");
        assert_eq!((h.gaps, h.blocks_lost), (0, 0));
        assert_eq!(h.run_blocks, 3);
        assert!(h.last_block.is_some());
        assert!(
            h.last_loss.is_none(),
            "nothing was lost, so there is no when"
        );
    }

    /// Opening the section on a radio that is already streaming is the normal
    /// case, and it must not read as a loss.
    ///
    /// The device stamps every callback whether or not this feed is being
    /// forwarded to, so the first block through carries a sequence number
    /// thousands past whatever the worker last saw. Counting that as an
    /// interruption put a phantom gap on the panel once per visit, and a panel
    /// whose job is to say what the receiver missed is the last place that can
    /// afford one.
    #[test]
    fn opening_the_section_mid_stream_is_not_an_interruption() {
        let h = feed(&[(9_412, false, 64), (9_413, false, 64)], true);
        assert_eq!(h.gaps, 0, "nothing was interrupted; nothing had started");
        assert_eq!(h.blocks_lost, 0);
        assert!(h.last_loss.is_none(), "and no loss is dated either");
        assert_eq!(
            h.run_blocks, 2,
            "and the run is the two blocks that arrived"
        );
    }

    #[test]
    fn a_gap_breaks_the_run_and_starts_a_new_one() {
        // Three good blocks, then the driver says samples went missing.
        let h = feed(
            &[
                (1, false, 64),
                (2, false, 64),
                (3, false, 64),
                (4, true, 64),
            ],
            true,
        );
        assert_eq!(h.gaps, 1);
        assert_eq!(h.blocks_lost, 1, "the floor: samples went, count unknown");
        assert_eq!(h.run_blocks, 1, "and the new run is one block long");
        assert!(h.last_loss.is_some(), "a loss says when it happened");
    }

    #[test]
    fn blocks_lost_by_the_channel_are_counted_too() {
        // 1, then 5: three blocks the bounded feed refused, plus a driver gap.
        let h = feed(&[(1, false, 64), (5, true, 64)], true);
        assert_eq!(h.blocks_lost, 4);
        assert_eq!(h.gaps, 1);
    }

    /// End to end, with no radio: bytes in, a duty cycle out, on the cell the
    /// transmitter was actually on.
    ///
    /// The synthetic transmitter is a carrier three megahertz above the tuning,
    /// keyed on for a quarter of the time. Everything between those bytes and
    /// the number on the panel runs here: the transform, the bin-to-cell
    /// mapping, the noise floor and its correction, and the threshold.
    #[test]
    fn a_transmitter_in_the_band_lands_on_its_own_cell() {
        use crate::signal::dsp::testkit::Rng;
        use std::f64::consts::TAU;

        const RATE: f64 = 20_000_000.0;
        const CENTRE: u64 = 2_437_000_000;
        const OFFSET: f64 = 3_000_000.0;
        const DUTY: f64 = 0.25;
        // Eight microseconds at 20 Msps is 160 samples, so the transform is 128
        // and one block holds a whole number of windows.
        const PAIRS: usize = 128 * 400;

        let mut rng = Rng::new(0xB0_1234);
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        // The band is measured on the survey, the view that shows it.
        m.show_preset(super::super::lock::SURVEY_VIEW);
        m.radio.frequency = CENTRE;
        m.radio.config_sample_rate = RATE;
        m.radio.bb_filter_hz = 18_000_000;
        let state = Arc::new(Mutex::new(m));

        let (tx, rx) = crossbeam_channel::unbounded();
        let mut phase = 0.0f64;
        // Enough blocks to complete one dwell, so the real publish path runs.
        for seq in 1..=20u64 {
            let mut bytes = Vec::with_capacity(PAIRS * 2);
            for i in 0..PAIRS {
                // Keyed in whole windows, so a window is either on or off and
                // the duty cycle the measurement recovers is the one keyed.
                let window = i / 128;
                let on = (window % 100) < (100.0 * DUTY) as usize;
                phase += TAU * OFFSET / RATE;
                let (mut re, mut im) = (0.0f64, 0.0f64);
                if on {
                    re = 40.0 * phase.cos();
                    im = 40.0 * phase.sin();
                }
                let (a, b) = rng.normal_pair();
                bytes.push((re + a).clamp(-127.0, 127.0) as i8 as u8);
                bytes.push((im + b).clamp(-127.0, 127.0) as i8 as u8);
            }
            tx.send(stamped(&state, seq, false, bytes)).unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        let band = &m.net.band;
        assert!(band.trusted, "tail {} spread {}", band.tail, band.spread);
        assert_eq!(band.cells.len(), crate::signal::net::occupancy::CELLS);

        // The carrier is at 2440 MHz, which is cell 40.
        let cell = crate::signal::net::occupancy::cell_of(2_440_000_000.0).unwrap();
        assert_eq!(cell, 40);
        let hit = &band.cells[cell];
        assert!(hit.observed());
        assert!(
            (hit.duty - DUTY).abs() < 0.02,
            "cell {cell} read {} for a keyed {DUTY}",
            hit.duty
        );

        // A cell nobody transmitted in reads empty, which is a measurement.
        let quiet = &band.cells[30];
        assert!(quiet.observed());
        assert_eq!(quiet.duty, 0.0);
        assert!(quiet.mean_dbfs < hit.mean_dbfs - 10.0);

        // A cell outside the eighteen megahertz in view was not looked at, and
        // that is a different answer from an empty one.
        assert!(!band.cells[0].observed());
        assert!(!band.cells[60].observed());
    }

    /// A dwell is published when it is a dwell, and not before.
    ///
    /// A fraction measured over four hundred windows can only take values a
    /// quarter of a percent apart, and carries a standard error four times
    /// coarser than that. Publishing whatever has arrived so far would put a
    /// number on screen finer than the observation behind it, which is the same
    /// mistake `Uncertain::decimals` exists to prevent one layer up.
    #[test]
    fn a_partial_dwell_is_not_published() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.radio.frequency = 2_437_000_000;
        m.radio.config_sample_rate = 20_000_000.0;
        m.radio.bb_filter_hz = 18_000_000;
        let state = Arc::new(Mutex::new(m));

        let (tx, rx) = crossbeam_channel::unbounded();
        // One block: four hundred windows of six and a half microseconds, which
        // is under three milliseconds of the fifty a dwell is.
        tx.send(stamped(&state, 1, false, vec![0x05u8; 128 * 400 * 2]))
            .unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        assert_eq!(m.net.health.blocks_in, 1, "the block arrived");
        assert!(
            m.net.band.cells.is_empty(),
            "and nothing was published from it"
        );
    }

    #[test]
    fn closing_the_section_ends_the_run_rather_than_losing_it() {
        // The section is closed, so every block in the channel is one already in
        // flight when it closed. The jump between them must not be reported as a
        // loss, because the device counts callbacks whether or not we take them.
        let h = feed(&[(1, false, 64), (9_000, false, 64)], false);
        assert_eq!(h.blocks_in, 2, "blocks in flight are still counted");
        assert_eq!(
            (h.gaps, h.blocks_lost),
            (0, 0),
            "and the pause is not a loss"
        );
    }

    /// Through the actual worker rather than
    /// `Receiver` directly: tuned to an advertising channel at a rate the
    /// decoder can reach, a synthetic packet in the block stream ends up in
    /// `net.ble_packets`, CRC-checked.
    #[test]
    fn a_synthetic_advertising_packet_reaches_ble_packets() {
        use crate::signal::ble::detect::{
            access_address_bits, preamble_bits, ADVERTISING_ACCESS_ADDRESS,
        };
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::ble::pdu::encode;
        use crate::signal::ble::Phy;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        const SPS: usize = 4;
        const SAMPLE_RATE: f64 = 4_000_000.0;
        const CHANNEL: u8 = 37; // 2402 MHz

        let addr = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66];
        let mut bits = preamble_bits(ADVERTISING_ACCESS_ADDRESS, Phy::OneM);
        bits.extend_from_slice(&access_address_bits(ADVERTISING_ACCESS_ADDRESS));
        bits.extend_from_slice(&encode(
            CHANNEL,
            0x00,
            &crate::signal::ble::pdu::air_octets(addr),
        ));
        let mut rng = Rng::new(1);
        bits.extend((0..16).map(|_| rng.next_u64() & 1 == 1));
        // Heard out of silence, as every packet is: its SNR is read against
        // the noise just before it.
        let mut clean = vec![Complex::new(0.0f32, 0.0); 200 * SPS];
        clean.extend(modulate(&bits, SPS, 250_000.0, SAMPLE_RATE, 0.5));
        let noisy = at_snr(&clean, 20.0, &mut Rng::new(2));

        let geometry = eight_bit();
        let bytes: Vec<u8> = noisy
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.radio.frequency = 2_402_000_000;
        m.radio.config_sample_rate = SAMPLE_RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), geometry, SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        assert!(m.net.ble_refused.is_none(), "{:?}", m.net.ble_refused);
        assert_eq!(
            m.net.ble_channel,
            Some(CHANNEL),
            "the receiver says where it is running"
        );
        assert_eq!(m.net.ble_packets.len(), 1, "{:?}", m.net.ble_packets);
        let p = &m.net.ble_packets[0];
        assert_eq!(p.channel, CHANNEL);
        assert_eq!(p.adv_addr, Some(addr));
        assert!(p.crc_ok);
        // Numbered on arrival, so `masked` can show it.
        assert_eq!(m.net.address_book.get(addr), Some(1));

        // What was decoded reaches the state whole: the payload the AD
        // structures will be read from, the address in air order inside it.
        assert_eq!(
            p.payload,
            crate::signal::ble::pdu::air_octets(addr).to_vec(),
            "{p:?}"
        );
        assert!(!p.ch_sel && !p.rx_add_random);
        // The section's frame error curve took it, in its SNR bin.
        assert_eq!(m.net.fer.total(), 1, "{:?}", m.net.fer);
        // A confirmed device reaches the shared census too, keyed by the same
        // address `net_ble_packets` shows.
        assert_eq!(m.net.census.devices.len(), 1, "{:?}", m.net.census.devices);
        assert_eq!(m.net.census.devices[0].address, addr);
        assert_eq!(m.net.census.devices[0].packets, 1);
    }

    /// A synthetic ADV_IND on LE 2M, as raw 8 Msps bytes on data channel
    /// `ch`: the advertising access address and the channel's own
    /// whitening, as a secondary advertising channel carries them.
    fn ble_2m_bytes(ch: u8) -> (Vec<u8>, [u8; 6]) {
        use crate::signal::ble::detect::{
            access_address_bits, preamble_bits, ADVERTISING_ACCESS_ADDRESS,
        };
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::ble::pdu::encode;
        use crate::signal::ble::Phy;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        let addr = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66];
        let mut bits: Vec<bool> = (0..16).map(|i| i % 3 == 0).collect();
        bits.extend(preamble_bits(ADVERTISING_ACCESS_ADDRESS, Phy::TwoM));
        bits.extend_from_slice(&access_address_bits(ADVERTISING_ACCESS_ADDRESS));
        bits.extend_from_slice(&encode(
            ch,
            0x00,
            &crate::signal::ble::pdu::air_octets(addr),
        ));
        let mut rng = Rng::new(1);
        bits.extend((0..32).map(|_| rng.next_u64() & 1 == 1));
        let clean = modulate(&bits, 4, Phy::TwoM.deviation_hz(), 8_000_000.0, 0.5);
        let noisy = at_snr(&clean, 20.0, &mut Rng::new(2));
        let geometry = eight_bit();
        let bytes = noisy
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();
        (bytes, addr)
    }

    /// A connection set up and run on the air, as a 20 Msps stream tuned to
    /// 2426 MHz: a CONNECT_IND on advertising channel 38, then `events`
    /// events on the channels CSA #1 gives, each in view one an empty PDU
    /// from the Central at its anchor and one from the Peripheral T_IFS
    /// after. Returns the stream's eight-bit bytes, block by block, and the
    /// access address.
    fn a_connection_on_the_air(events: u16) -> (Vec<Vec<u8>>, u32) {
        a_connection_with_chsel(events, false, None)
    }

    /// [`a_connection_on_the_air`] with the CONNECT_IND's ChSel bit, and,
    /// when given, an ADV_DIRECT_IND from its AdvA with that ChSel 150 us
    /// before it, the PDU it answers.
    fn a_connection_with_chsel(
        events: u16,
        connect_ch_sel: bool,
        advertised: Option<bool>,
    ) -> (Vec<Vec<u8>>, u32) {
        use crate::signal::ble::connect::Csa1;
        use crate::signal::ble::data::{encode as encode_data, DataPdu};
        use crate::signal::ble::detect::{
            access_address_bits, preamble_bits, ADVERTISING_ACCESS_ADDRESS,
        };
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::ble::pdu::encode;
        use crate::signal::ble::Phy;
        use crate::signal::dsp::testkit::Rng;
        use num_complex::Complex;

        const RATE: f64 = 20e6;
        const SPS: usize = 20;
        const TUNED: f64 = 2_426e6;
        const BLOCK: usize = 131_072;
        const AA: u32 = 0x5065_4b6a;
        const CRC: u32 = 0x3a_5b7c;
        let us = |x: f64| x * 1e-6 * RATE;
        let total = (us(2_000.0 + 1_250.0 + events as f64 * 7_500.0) as usize / BLOCK + 2) * BLOCK;
        let mut iq = vec![Complex::new(0.0f32, 0.0); total];
        let mut rng = Rng::new(17);
        // A burst whose preamble starts at `at`, on `ch`.
        let mut put = |at: usize, ch: u8, aa: u32, pdu_bits: Vec<bool>| {
            let mut bits: Vec<bool> = (0..16).map(|_| rng.next_u64() & 1 == 1).collect();
            bits.extend(preamble_bits(aa, Phy::OneM));
            bits.extend_from_slice(&access_address_bits(aa));
            bits.extend(pdu_bits);
            let wave = modulate(&bits, SPS, Phy::OneM.deviation_hz(), RATE, 0.5);
            let offset = crate::signal::ble::channel::centre_hz(ch).unwrap() as f64 - TUNED;
            let from = at - 16 * SPS;
            for (k, s) in wave.iter().enumerate() {
                let n = from + k;
                let ph = std::f64::consts::TAU * offset * n as f64 / RATE;
                iq[n] += s * Complex::new(ph.cos() as f32, ph.sin() as f32) * 0.6;
            }
        };
        // CONNECT_IND: InitA, AdvA, then LLData: AA, CRCInit, WinSize 1,
        // WinOffset 0, Interval 6 (7.5 ms), Latency 0, Timeout 100, every
        // channel, Hop 7, SCA 0.
        let mut payload = vec![
            0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
        ];
        payload.extend(AA.to_le_bytes());
        payload.extend(&CRC.to_le_bytes()[..3]);
        payload.extend([1, 0, 0, 6, 0, 0, 0, 100, 0, 0xff, 0xff, 0xff, 0xff, 0x1f, 7]);
        let connect_at = us(2_000.0) as usize;
        if let Some(adv_ch_sel) = advertised {
            // ADV_DIRECT_IND: AdvA then TargetA (the initiator), air order.
            let direct: Vec<u8> = payload[6..12]
                .iter()
                .chain(&payload[..6])
                .copied()
                .collect();
            let header = 0x01 | (adv_ch_sel as u8) << 5;
            // 8 + 32 + 16 + 12 * 8 + 24 bits, then T_IFS.
            let before = (8 + 32 + 16 + 12 * 8 + 24) * SPS + us(150.0) as usize;
            put(
                connect_at - before,
                38,
                ADVERTISING_ACCESS_ADDRESS,
                encode(38, header, &direct),
            );
        }
        let header = 0x05 | (connect_ch_sel as u8) << 5;
        put(
            connect_at,
            38,
            ADVERTISING_ACCESS_ADDRESS,
            encode(38, header, &payload),
        );
        // Preamble 8, address 32, header 16, 34 octets, CRC 24, 20 pairs a bit.
        let connect_end = connect_at + (8 + 32 + 16 + 34 * 8 + 24) * SPS;
        let empty = |sn: bool| DataPdu {
            llid: 1,
            nesn: !sn,
            sn,
            md: false,
            cte_info: None,
            payload: Vec::new(),
            crc_ok: true,
        };
        let mut csa = Csa1::new(7, (1u64 << 37) - 1).unwrap();
        for k in 0..events {
            let ch = csa.next();
            if !(7..=14).contains(&ch) {
                continue;
            }
            let anchor = connect_end + us(1_250.0 + k as f64 * 7_500.0) as usize;
            put(anchor, ch, AA, encode_data(&empty(false), CRC, ch));
            let central_end = anchor + (8 + 32 + 16 + 24) * SPS;
            put(
                central_end + us(150.0) as usize,
                ch,
                AA,
                encode_data(&empty(true), CRC, ch),
            );
        }
        let blocks = iq
            .chunks(BLOCK)
            .map(|c| {
                c.iter()
                    .flat_map(|s| {
                        let re = (s.re * 128.0).clamp(-127.0, 127.0) as i8;
                        let im = (s.im * 128.0).clamp(-127.0, 127.0) as i8;
                        [re as u8, im as u8]
                    })
                    .collect()
            })
            .collect();
        (blocks, AA)
    }

    /// Runs the worker on the LE Advertising view over `blocks`, leaving out
    /// the ones `skip` names (a lost block), and returns the state.
    fn follow_over(blocks: &[Vec<u8>], skip: &[usize]) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section("le");
        m.show_preset("net_ble");
        m.radio.frequency = 2_426_000_000;
        m.radio.config_sample_rate = 20e6;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        for (i, bytes) in blocks.iter().enumerate() {
            if !skip.contains(&i) {
                tx.send(stamped(&state, i as u64 + 1, false, bytes.clone()))
                    .unwrap();
            }
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap().clone();
        m
    }

    /// **What following a connection costs, measured**, as
    /// `measure_the_receive_chain` measures the views: run by hand, in
    /// release, on the machine the question is about (`cargo test --release
    /// measure_following_a_connection -- --ignored --nocapture`). One
    /// connection at the shortest interval the Core allows (7.5 ms), a
    /// second of it, against `net_ble@20` in that probe for the same view
    /// with nothing to follow.
    #[test]
    #[ignore]
    fn measure_following_a_connection() {
        let (blocks, _) = a_connection_on_the_air(133);
        let start = std::time::Instant::now();
        let m = follow_over(&blocks, &[]);
        let wall = start.elapsed().as_secs_f64();
        let stream = blocks.iter().map(|b| b.len() / 2).sum::<usize>() as f64 / 20e6;
        let c = &m.net.ble_connections[0].connection;
        let followed = c
            .events()
            .iter()
            .filter(|e| e.account == crate::signal::ble::follow::Account::Followed)
            .count();
        eprintln!(
            "following at 20 Msps: {} events, {followed} followed, {:.2}x real time",
            c.events().len(),
            wall / stream
        );
    }

    /// A recording at `path` (ci8 at 20 Msps tuned to 2426 MHz) through the
    /// worker on `section`'s `preset`, locked, every block taken: the feed
    /// waits for the worker, so nothing is lost to load. The state it left,
    /// and how many blocks went in.
    fn replay(path: &str, section: &str, preset: &str) -> (SdrMetrics, u64) {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(section);
        m.show_preset(preset);
        m.net.mode = crate::state::NetMode::Lock;
        // Tuned and sampled as the recording says beside it, where it says.
        let meta = std::fs::read_to_string(path.replace(".sigmf-data", ".sigmf-meta"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        let capture = meta
            .as_ref()
            .and_then(|m| m["captures"][0]["core:frequency"].as_u64());
        let rate = meta
            .as_ref()
            .and_then(|m| m["global"]["core:sample_rate"].as_f64());
        let told = std::env::var("SDRTOP_REPLAY_HZ")
            .ok()
            .and_then(|hz| hz.parse().ok());
        m.radio.frequency = capture.or(told).unwrap_or(2_426_000_000);
        m.radio.config_sample_rate = rate.unwrap_or(20e6);
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let blocks = super::testing::replay_ci8(path, None, &state);
        let m = state.lock().unwrap().clone();
        (m, blocks)
    }

    /// Counts the LE 1M `ADV_EXT_IND`s on channel 38 in a recording
    /// (`SDRTOP_REPLAY=path.sigmf-data`, ci8 at 20 Msps tuned to 2426 MHz)
    /// and where their AuxPtrs point: how much following them would have to
    /// listen to. By hand, in release.
    #[test]
    #[ignore]
    fn count_1m_extended_advertising() {
        use crate::signal::ble::aux_ptr::AuxPhy;
        use std::io::Read;
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        let mut rx = crate::signal::ble::receive::Receiver::new(
            20e6,
            38,
            crate::signal::ble::Phy::OneM,
            2_426e6,
        )
        .unwrap();
        let mut f = std::fs::File::open(&path).unwrap();
        let (mut at, mut all, mut ext, mut ok) = (0u64, 0u64, 0u64, 0u64);
        let mut by_phy = std::collections::BTreeMap::new();
        let (mut in_view, mut out_of_view, mut none) = (0u64, 0u64, 0u64);
        let mut senders = std::collections::BTreeSet::new();
        let mut buf = vec![0u8; 131_072 * 2];
        let mut iq = Vec::new();
        let started = std::time::Instant::now();
        while f.read_exact(&mut buf).is_ok() {
            crate::signal::demod::decode(&buf, eight_bit(), usize::MAX, &mut iq);
            for p in rx.push_iq_at(&iq, at) {
                all += 1;
                if p.pdu_type != crate::signal::ble::pdu::PduType::Other(0x07) {
                    continue;
                }
                ext += 1;
                if !p.crc_ok {
                    continue;
                }
                ok += 1;
                let Ok(h) = crate::signal::ble::ext::parse(&p.payload) else {
                    continue;
                };
                if let Some(a) = h.adi {
                    senders.insert((a.sid, a.did));
                }
                match h.aux_ptr.filter(|a| !a.promises_nothing()) {
                    None => none += 1,
                    Some(a) => {
                        let phy = match a.phy {
                            Some(AuxPhy::OneM) => "1M",
                            Some(AuxPhy::TwoM) => "2M",
                            Some(AuxPhy::Coded) => "Coded",
                            None => "reserved",
                        };
                        *by_phy.entry(phy).or_insert(0u64) += 1;
                        if (7..=14).contains(&a.channel) {
                            in_view += 1;
                        } else {
                            out_of_view += 1;
                        }
                    }
                }
            }
            at += 131_072;
        }
        let secs = at as f64 / 20e6;
        eprintln!(
            "{secs:.1} s · {all} packets on 38 · {ext} ADV_EXT_IND ({ok} CRC good, {:.2}/s) · \
             AuxPtr by PHY {by_phy:?} · to 7..=14 {in_view}, elsewhere {out_of_view}, none {none} · \
             {} sets · {:.1} s to read",
            ok as f64 / secs,
            senders.len(),
            started.elapsed().as_secs_f64()
        );
    }

    /// Replays a survey recording (`SDRTOP_SURVEY=dir`: one raw ci8 file a
    /// visit at 20 Msps, named `r<round>-ch<channel>.iq`, as
    /// `survey_capture.sh` writes them) through the worker on the Wi-Fi
    /// survey, visit by visit, each tuned to its channel and after a break,
    /// and prints every channel's visits as the view reads them, its least
    /// busy verdict, and what it cost. By hand, in release.
    #[test]
    #[ignore]
    fn replay_a_wifi_survey() {
        use std::io::Read;
        let Ok(dir) = std::env::var("SDRTOP_SURVEY") else {
            return;
        };
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".iq"))
            .collect();
        names.sort();
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section("wifi_channel");
        m.show_preset("wifi_survey");
        m.radio.config_sample_rate = 20e6;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::bounded(4);
        let st = Arc::clone(&state);
        let start = std::time::Instant::now();
        let worker = std::thread::spawn(move || {
            NetWorker::new(rx, st, eight_bit(), SAFE_BT_CHANNELS).run();
        });
        let mut seq = 1u64;
        let mut pairs = 0u64;
        for name in &names {
            let ch: u64 = name[name.find("ch").unwrap() + 2..name.len() - 3]
                .parse()
                .unwrap();
            state.lock().unwrap().radio.frequency = 2_407_000_000 + 5_000_000 * ch;
            let mut f = std::fs::File::open(format!("{dir}/{name}")).unwrap();
            let mut first = true;
            loop {
                let mut buf = vec![0u8; 131_072 * 2];
                let mut got = 0;
                while got < buf.len() {
                    let n = f.read(&mut buf[got..]).unwrap();
                    if n == 0 {
                        break;
                    }
                    got += n;
                }
                if got < buf.len() {
                    break;
                }
                tx.send(stamped(&state, seq, first, buf)).unwrap();
                first = false;
                seq += 1;
                pairs += 131_072;
            }
        }
        drop(tx);
        worker.join().unwrap();
        let wall = start.elapsed().as_secs_f64();
        let m = state.lock().unwrap().clone();
        let s = &m.net.wifi.survey;
        for ch in 1..=13u8 {
            let b = s.busy(ch);
            let air = s.airtime(ch);
            let v = &s.visits[usize::from(ch) - 1];
            eprintln!(
                "ch {ch:>2}: {} visits, busy {:?} %, airtime {:?} %, read {}, other {}",
                v.len(),
                b.map(|b| (
                    (b.mean * 1e3).round() / 10.0,
                    b.sigma.map(|x| (x * 1e3).round() / 10.0)
                )),
                air.map(|a| (a * 1e3).round() / 10.0),
                v.iter().map(|x| x.read).sum::<u32>(),
                v.iter().map(|x| x.other).sum::<u32>(),
            );
        }
        eprintln!("least busy: {:?}", s.least_busy());
        eprintln!(
            "{:.1} s of samples in {wall:.1} s: {:.2}x real time",
            pairs as f64 / 20e6,
            wall / (pairs as f64 / 20e6)
        );
    }

    /// Replays a recording (`SDRTOP_REPLAY=path.sigmf-data`, ci8 at 20 Msps on
    /// a Wi-Fi channel centre) through the worker on the Airtime view, locked,
    /// and prints what the view reads: the visits' busy share and the
    /// frames' share of the time by family, weighted by their seconds, the
    /// ledger and the rhythm. By hand, in release.
    #[test]
    #[ignore]
    fn replay_the_airtime_view() {
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        let (m, blocks) = replay(&path, "wifi_channel", "wifi_airtime");
        let secs = blocks as f64 * 131_072.0 / 20e6;
        let w = &m.net.wifi;
        let ch = w.channel.expect("on a channel");
        let visits = &w.survey.visits[usize::from(ch) - 1];
        let heard: f64 = visits.iter().map(|v| v.seconds).sum();
        let span: f64 = visits.iter().map(|v| v.span_s).sum();
        let busy = visits.iter().map(|v| v.busy * v.seconds).sum::<f64>() / heard;
        let mut by = [0.0f64; 7];
        for v in visits {
            for (b, a) in by.iter_mut().zip(v.airtime) {
                *b += a * v.seconds / heard;
            }
        }
        eprintln!(
            "{secs:.1} s · channel {ch} · {} visits, {heard:.2} s heard of {span:.2} s",
            visits.len()
        );
        eprintln!(
            "busy {:.2} % · frames {:.2} %",
            100.0 * busy,
            100.0 * by.iter().sum::<f64>()
        );
        for (f, b) in crate::state::Family::ALL.iter().zip(by) {
            if b > 0.0 {
                eprintln!("  {:<12} {:.3} %", f.label(), 100.0 * b);
            }
        }
        let centre = m.radio.frequency as f64;
        if let Some(l) = w.ledger(centre) {
            eprintln!("ledger over {:.2} s, {:.2} s heard:", l.span_s, l.heard_s);
            for r in &l.rows {
                eprintln!(
                    "  {:<20} {:>7.3} % {:>7.1}/s {:>8}",
                    r.label(),
                    100.0 * l.share(r),
                    l.per_s(r),
                    r.mean_us().map_or("-".into(), |m| format!("{m:.0} us"))
                );
            }
        }
        if let Some(r) = w.rhythm(centre) {
            let top: Vec<(usize, u32)> = {
                let mut v: Vec<(usize, u32)> = r.bins.iter().copied().enumerate().collect();
                v.sort_by_key(|b| std::cmp::Reverse(b.1));
                v.into_iter().take(6).collect()
            };
            eprintln!(
                "rhythm: under {} past {} corrected {} unplaced {} · top bins (from us, count) {:?}",
                r.under,
                r.past,
                r.corrected,
                r.unplaced,
                top.iter()
                    .map(|(k, n)| (10f64.powf(*k as f64 / 10.0).round() as u64, *n))
                    .collect::<Vec<_>>()
            );
        }
    }

    /// Replays a recording (`SDRTOP_REPLAY=path.sigmf-data`, ci8 at 20 Msps on
    /// a Wi-Fi channel centre) through the worker on the Wi-Fi view, locked,
    /// and prints Wi-Fi's funnel and how often it found a preamble. By hand,
    /// in release.
    #[test]
    #[ignore]
    fn replay_a_wifi_recording() {
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        let (m, blocks) = replay(&path, "wifi_channel", "wifi_survey");
        let secs = blocks as f64 * 131_072.0 / 20e6;
        let f = m.net.health.wifi;
        eprintln!(
            "{secs:.1} s · channel {:?} · repeats {} ({:.1}/s): this channel {} (L-SIG read {}, \
             greenfield {}, unreadable {}), adjacent {}, not a preamble {}, not a short field {}, \
             cut {} · latest {:?}",
            m.net.wifi.channel,
            f.detected,
            f.detected as f64 / secs,
            f.this_channel,
            f.lsig_read,
            f.greenfield,
            f.unreadable,
            f.adjacent,
            f.not_preamble,
            f.not_short_field,
            f.cut,
            m.net
                .wifi
                .rows
                .back()
                .map(|r| (r.offset_hz, r.snr_db, r.kind))
        );
        eprintln!(
            "802.11b: {} SYNCs, {} read, {} refused, {} no SFD, {} cut, {} inside a frame, {} another channel's · latest {:?}",
            f.dsss_found,
            f.dsss_read,
            f.dsss_refused,
            f.dsss_no_sfd,
            f.dsss_cut,
            f.dsss_inside,
            f.dsss_adjacent,
            m.net
                .wifi
                .rows
                .iter()
                .rev()
                .find(|r| matches!(r.kind, RowKind::Dsss { .. }))
                .map(|r| (r.kind, r.offset_hz))
        );
        let c = m.net.wifi.clock_check;
        eprintln!(
            "clocks read {} · clock - carrier {:?} ppm · chi2 a frame {:?} · latest {:?}",
            c.frames,
            c.mean(),
            c.chi2_per_dof(),
            m.net.wifi.rows.iter().rev().find_map(|r| r.clock).map(|k| (
                k.clock_ppm,
                k.carrier_ppm,
                k.symbols
            ))
        );
    }

    /// Replays a recording (`SDRTOP_REPLAY=path.sigmf-data`, ci8 at 20 Msps,
    /// `SDRTOP_REPLAY_HZ` its centre where nothing beside it says) through
    /// the worker on the Paths view, and prints each second of the path it
    /// followed. By hand, in release. No name or address is printed.
    #[test]
    #[ignore]
    fn replay_the_paths_view() {
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        let start = std::time::Instant::now();
        let (m, blocks) = replay(&path, "wifi_room", "wifi_paths");
        let secs = blocks as f64 * 131_072.0 / 20e6;
        let (f, p) = (m.net.health.wifi, &m.net.wifi.paths);
        eprintln!(
            "{secs:.1} s in {:.1} s · load {:?} · DATA read {}, failed {}, cut {} · worked {} · \
             networks {:?} · {:?}",
            start.elapsed().as_secs_f64(),
            m.net.health.decode_load,
            f.data_read,
            f.data_failed,
            f.data_cut,
            f.paths_worked,
            p.networks.iter().map(|n| n.beacons).collect::<Vec<_>>(),
            p.picture,
        );
        for s in &p.seconds {
            let since = s.since.as_ref().map(|s| (s.change_db, s.noise_db));
            eprintln!(
                "{:>3} s · {:>2} beacons{} · {:.3?} · {:.1?} dB · {since:.1?}",
                s.at,
                s.beacons,
                if s.gap { " · gap" } else { "" },
                s.over_noise,
                s.tone_snr_db,
            );
        }
    }

    /// Replays a recording (`SDRTOP_REPLAY=path.sigmf-data`, ci8 at 20 Msps
    /// tuned to 2426 MHz) of a phone advertising on LE Coded through the
    /// worker on the LE Coded view, locked on channel 38, and prints what it
    /// read. By hand, in release: the phone's `ADV_EXT_IND`s are decoded,
    /// at least one AuxPtr is followed to its `AUX_ADV_IND`, the phone's
    /// name is read from it, and every trigger ends once.
    #[test]
    #[ignore]
    fn replay_a_coded_recording() {
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        let (m, blocks) = replay(&path, "coded", "net_coded");
        let f = m.net.health.coded;
        let a = m.net.health.aux;
        let kept: Vec<_> = m.net.coded_packets.iter().collect();
        let role = |p: &&BlePacket| p.ext.as_ref().map(|e| e.role.label());
        let primaries = kept
            .iter()
            .filter(|p| role(p) == Some("ADV_EXT_IND"))
            .count();
        let auxes: Vec<_> = kept
            .iter()
            .filter(|p| role(p) == Some("AUX_ADV_IND"))
            .collect();
        let names: std::collections::BTreeSet<String> = auxes
            .iter()
            .filter_map(|p| {
                let e = p.ext.as_ref()?;
                let structures = crate::signal::ble::ad::parse(&e.header.adv_data);
                crate::signal::ble::ad::name(&structures).map(|(n, _)| n.to_string())
            })
            .collect();
        let snr = |ps: &[&&BlePacket]| {
            let mut v: Vec<f64> = ps.iter().filter_map(|p| p.snr_db).collect();
            v.sort_by(f64::total_cmp);
            let (lo, hi) = (v.first().copied(), v.last().copied());
            let median = (!v.is_empty()).then(|| v[v.len() / 2]);
            format!(
                "{} to {} dB, median {}, {} of {} read",
                lo.map_or("-".into(), |x| format!("{x:.1}")),
                hi.map_or("-".into(), |x| format!("{x:.1}")),
                median.map_or("-".into(), |x| format!("{x:.1}")),
                v.len(),
                ps.len()
            )
        };
        let prim: Vec<_> = kept
            .iter()
            .filter(|p| role(p) == Some("ADV_EXT_IND"))
            .collect();
        let repairs: Vec<u32> = kept
            .iter()
            .filter_map(|p| p.coded.as_ref().map(|c| c.fec_repairs))
            .collect();
        eprintln!(
            "blocks {blocks} · heard {} · kept {} ({primaries} ADV_EXT_IND, {} AUX_ADV_IND)",
            m.net.coded_heard,
            kept.len(),
            auxes.len()
        );
        eprintln!(
            "funnel: {} triggers · {} CRC ok · {} CRC failed · {} gave up",
            f.triggered, f.decoded, f.crc_failed, f.gave_up
        );
        eprintln!(
            "aux: {} heard · {} missed · {} not in view · {} feed lost · {} none promised · {} refused",
            a.heard, a.missed, a.not_in_view, a.feed_lost, a.none_promised, a.refused
        );
        eprintln!(
            "SNR primary {} · aux {} · FEC repairs max {} mean {:.2}",
            snr(&prim),
            snr(&auxes),
            repairs.iter().max().unwrap_or(&0),
            repairs.iter().sum::<u32>() as f64 / repairs.len().max(1) as f64
        );
        for p in auxes.iter().take(3) {
            eprintln!(
                "aux ch {} · {} · SNR {:?} · CFO {:?}",
                p.channel,
                p.phy.label(),
                p.snr_db,
                p.freq_offset_hz
            );
        }
        eprintln!("names {names:?}");
        // What was decoded, and nothing about when: two runs of one
        // recording through two decoders that should agree print one value.
        let decoded = kept
            .iter()
            .map(|p| {
                format!(
                    "{:?}|{:?}|{:?}|{}|{}|{:?};",
                    p.pdu_type,
                    p.adv_addr,
                    p.payload,
                    p.crc_ok,
                    p.length,
                    p.coded.as_ref().map(|c| c.fec_repairs)
                )
            })
            .collect::<String>()
            + &format!("{f:?}{a:?}");
        let digest = decoded.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3)
        });
        eprintln!("decoded digest {digest:#018x}");
        assert!(primaries > 0, "no ADV_EXT_IND");
        assert!(a.heard > 0 && !auxes.is_empty(), "no AuxPtr followed");
        assert!(!names.is_empty(), "no name read");
        assert_eq!(f.triggered, f.decoded + f.crc_failed + f.gave_up, "{f:?}");
    }

    /// Replays a recording (`SDRTOP_REPLAY=path.sigmf-data`, ci8 at 20 Msps
    /// tuned to 2426 MHz) through the worker on LE 2, locked, and prints the
    /// connections followed. By hand, in release.
    #[test]
    #[ignore]
    fn replay_a_recording() {
        use std::io::Read;
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        let (m, blocks) = replay(&path, "le", "net_ble");
        let connects = m
            .net
            .ble_packets
            .iter()
            .filter(|p| p.pdu_type == crate::signal::ble::pdu::PduType::ConnectInd)
            .count();
        eprintln!(
            "blocks {blocks} · packets kept {} · CONNECT_IND kept {connects}",
            m.net.ble_packets.len()
        );
        eprintln!("funnel: {:?}", m.net.health.ble);
        // A second pass, with no follower: every packet with the link's
        // access address on the eight data channels in view, and the
        // CONNECT_IND on 38, from `SDRTOP_REPLAY_FROM` pairs on.
        if let Some(f) = m.net.ble_connections.first() {
            use crate::signal::ble::receive::{Link, Receiver};
            let (aa, crc) = (f.connection.access_address(), f.connection.crc_init());
            let from: u64 = std::env::var("SDRTOP_REPLAY_FROM")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let mut adv = Receiver::new(20e6, 38, crate::signal::ble::Phy::OneM, 2_426e6).unwrap();
            let mut links: Vec<(u8, Receiver)> = (7..=14u8)
                .map(|ch| {
                    (
                        ch,
                        Receiver::for_link(
                            20e6,
                            ch,
                            crate::signal::ble::Phy::OneM,
                            2_426e6,
                            Link::Data {
                                access_address: aa,
                                crc_init: crc,
                            },
                        )
                        .unwrap(),
                    )
                })
                .collect();
            let mut f = std::fs::File::open(&path).unwrap();
            use std::io::Seek;
            f.seek(std::io::SeekFrom::Start(from * 2)).unwrap();
            let mut at = from;
            let mut heard = Vec::new();
            loop {
                let mut buf = vec![0u8; 131_072 * 2];
                let mut got = 0;
                while got < buf.len() {
                    let n = f.read(&mut buf[got..]).unwrap();
                    if n == 0 {
                        break;
                    }
                    got += n;
                }
                if got < buf.len() {
                    break;
                }
                let mut iq = Vec::new();
                crate::signal::demod::decode(&buf, eight_bit(), usize::MAX, &mut iq);
                for p in adv.push_iq_at(&iq, at) {
                    if p.pdu_type == crate::signal::ble::pdu::PduType::ConnectInd {
                        let end = p.pdu_pair.map(|c| {
                            c + (crate::signal::ble::pdu::used_bits(p.length) as f64 - 0.5) * 20.0
                        });
                        eprintln!(
                            "CONNECT_IND crc {} pdu_pair {:?} end {:?}",
                            p.crc_ok, p.pdu_pair, end
                        );
                    }
                }
                for (ch, rx) in links.iter_mut() {
                    rx.push_iq_at(&iq, at);
                    for (d, timing) in rx.take_data() {
                        heard.push((timing.start_pair, *ch, d.llid, d.payload.len(), d.crc_ok));
                    }
                }
                at += 131_072;
                if at > from + 200_000_000 {
                    break;
                }
            }
            heard.sort_by(|a, b| a.0.total_cmp(&b.0));
            eprintln!("heard with AA {aa:08x}: {}", heard.len());
            for h in heard.iter().take(60) {
                eprintln!(
                    "  start {:.1} ch{} llid {} len {} crc {}",
                    h.0, h.1, h.2, h.3, h.4
                );
            }
        }
        for f in &m.net.ble_connections {
            let c = &f.connection;
            let p = c.params();
            eprintln!(
                "AA {:08x} CSA#{} interval {} win {}+{} sca {} state {:?}",
                c.access_address(),
                c.algorithm(),
                p.interval,
                p.win_offset,
                p.win_size,
                p.sca,
                c.state()
            );
            for e in c.events().iter().rev() {
                let ctl: Vec<String> = e
                    .pdus
                    .iter()
                    .filter_map(|h| {
                        h.control
                            .as_ref()
                            .map(|k| format!("{:?} {}", k.name, k.words))
                    })
                    .collect();
                if !ctl.is_empty() || (125..=150).contains(&e.counter) {
                    eprintln!(
                        "  {:>4} ch{:>2} {:?} {:?} {:?}",
                        e.counter,
                        e.channel,
                        e.account,
                        e.pdus
                            .iter()
                            .map(|h| (h.sender, h.pdu.llid, h.pdu.payload.len(), h.pdu.crc_ok))
                            .collect::<Vec<_>>(),
                        ctl
                    );
                }
            }
            eprintln!(
                "encrypted from {:?} · clock {:?} · t_ifs {:?}",
                c.encrypted_from(),
                c.clock_ppm(),
                c.t_ifs()
            );
        }
    }

    /// **The band is measured where it is shown.** On the survey a dwell of
    /// noise fills the band; on the Advertising view the same samples leave
    /// it unmeasured, and the receiver it was costing time runs alone.
    #[test]
    fn the_band_is_measured_on_the_survey_only() {
        use crate::signal::dsp::testkit::Rng;
        let block: Vec<u8> = Rng::new(7)
            .noise(131_072, 0.02)
            .iter()
            .flat_map(|z| {
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(z.re), q(z.im)]
            })
            .collect();
        let run = |section: &str, preset: &str| {
            let mut m = SdrMetrics::fixture().streaming();
            m.show_section(section);
            m.show_preset(preset);
            m.radio.frequency = 2_426_000_000;
            m.radio.config_sample_rate = 20e6;
            m.radio.bb_filter_hz = 0;
            let state = Arc::new(Mutex::new(m));
            let (tx, rx) = crossbeam_channel::unbounded();
            // A dwell is 50 ms of windows, a block 6.5 ms: a dozen is enough.
            for seq in 1..=12 {
                tx.send(stamped(&state, seq, false, block.clone())).unwrap();
            }
            drop(tx);
            NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
            let m = state.lock().unwrap().clone();
            m
        };
        let survey = run("net", super::super::lock::SURVEY_VIEW);
        assert!(
            !survey.net.band.cells.is_empty(),
            "the survey measures the band"
        );
        let ble = run("le", "net_ble");
        assert!(ble.net.band.cells.is_empty(), "LE 2 does not");
        assert_eq!(ble.net.ble_channel, Some(38), "and its receiver still runs");
    }

    /// **A Wi-Fi view runs no Bluetooth receiver.** Tuned to 2426 MHz, where
    /// a Bluetooth view would decode advertising channel 38, at 20 Msps: no
    /// BLE, LE Coded or classic receiver, no band measurement, and the BLE
    /// refusal says why; the same blocks on LE 2 run BLE as before.
    #[test]
    fn a_wifi_view_runs_no_bluetooth_receiver() {
        use crate::signal::dsp::testkit::Rng;
        let block: Vec<u8> = Rng::new(11)
            .noise(131_072, 0.02)
            .iter()
            .flat_map(|z| {
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(z.re), q(z.im)]
            })
            .collect();
        let run = |section: &str, preset: &str| {
            let mut m = SdrMetrics::fixture().streaming();
            m.show_section(section);
            m.show_preset(preset);
            m.radio.frequency = 2_426_000_000;
            m.radio.config_sample_rate = 20e6;
            m.radio.bb_filter_hz = 0;
            let state = Arc::new(Mutex::new(m));
            let (tx, rx) = crossbeam_channel::unbounded();
            for seq in 1..=4 {
                tx.send(stamped(&state, seq, false, block.clone())).unwrap();
            }
            drop(tx);
            NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
            let m = state.lock().unwrap().clone();
            m
        };
        let wifi = run("wifi_channel", "wifi_survey");
        assert_eq!(wifi.net.ble_channel, None);
        assert_eq!(wifi.net.coded_channel, None);
        assert!(wifi.net.bt_channels_watched.is_empty());
        assert!(wifi.net.band.cells.is_empty());
        assert_eq!(
            wifi.net.ble_refused.as_deref(),
            Some("a Wi-Fi view runs no Bluetooth receiver")
        );
        assert!(
            wifi.net.health.last_block.is_some(),
            "the feed still counts"
        );
        let ble = run("le", "net_ble");
        assert_eq!(ble.net.ble_channel, Some(38));
        assert_eq!(ble.net.ble_refused, None);
    }

    /// Noise as the radio's eight-bit pairs, a block of 131 072.
    fn noise_block(seed: u64) -> Vec<u8> {
        use crate::signal::dsp::testkit::Rng;
        Rng::new(seed)
            .noise(131_072, 0.02)
            .iter()
            .flat_map(|z| {
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(z.re), q(z.im)]
            })
            .collect()
    }

    /// Four blocks of noise through a worker on `preset` under `section`,
    /// tuned to `hz` at `rate`: the state it leaves.
    fn run_noise(section: &str, preset: &str, hz: u64, rate: f64) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(section);
        m.show_preset(preset);
        m.radio.frequency = hz;
        m.radio.config_sample_rate = rate;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        let block = noise_block(13);
        for seq in 1..=4 {
            tx.send(stamped(&state, seq, false, block.clone())).unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap().clone();
        m
    }

    /// The survey's visits are kept on the views that read them, the
    /// survey and Airtime, and on no other Wi-Fi view.
    #[test]
    fn the_wifi_visits_are_kept_on_the_views_that_read_them() {
        let on = |preset: &str| {
            let mut m = SdrMetrics::fixture().streaming();
            m.show_section("wifi_channel");
            m.show_preset(preset);
            View::read(&m, 20e6).0.wifi_visits
        };
        assert!(on("wifi_survey"));
        assert!(on("wifi_airtime"));
        assert!(!on("wifi_frames"));
    }

    /// **The worker tells what it is working on as one account**: the
    /// centre and span of the last block it took, with the channels its
    /// receivers ran on there, written together.
    #[test]
    fn the_receiver_is_told_as_one_account() {
        let m = run_noise("classic", "net_bt", 2_441_000_000, 20e6);
        let r = m.net.receiver.expect("a block was taken");
        assert_eq!(r.centre_hz, 2_441_000_000);
        assert_eq!(r.span_hz, 20_000_000);
        assert_eq!(r.ble, m.net.ble_channel);
        let watched = &m.net.bt_channels_watched;
        assert!(!watched.is_empty());
        assert_eq!(
            r.bt,
            Some((
                *watched.iter().min().unwrap(),
                *watched.iter().max().unwrap()
            ))
        );
    }

    /// On a Wi-Fi view, at 20 Msps on a channel centre, Wi-Fi's receiver
    /// runs on that channel and the session remembers it ran.
    #[test]
    fn wifi_runs_on_its_view_on_a_channel_centre() {
        let m = run_noise("wifi_channel", "wifi_survey", 2_437_000_000, 20e6);
        assert_eq!(m.net.wifi.channel, Some(6));
        assert_eq!(m.net.wifi.refused, None);
        assert!(m.net.wifi.ran);
    }

    /// At another rate, or between two channels, it does not run, and says
    /// why in words.
    #[test]
    fn wifi_refuses_a_wrong_rate_and_an_off_centre_tuning() {
        let slow = run_noise("wifi_channel", "wifi_survey", 2_437_000_000, 8e6);
        assert_eq!(slow.net.wifi.channel, None);
        let why = slow.net.wifi.refused.unwrap();
        assert!(why.contains("needs 20.000 Msps"), "{why}");
        assert!(!slow.net.wifi.ran);

        let off = run_noise("wifi_channel", "wifi_survey", 2_440_000_000, 20e6);
        assert_eq!(off.net.wifi.channel, None);
        let why = off.net.wifi.refused.unwrap();
        assert!(why.contains("not on a Wi-Fi channel centre"), "{why}");
        assert!(why.contains("2440.000 MHz"), "{why}");
    }

    /// Off the Wi-Fi views nothing Wi-Fi runs, and nothing is refused
    /// either: not running there is not a refusal.
    #[test]
    fn nothing_wifi_runs_off_the_wifi_views() {
        let m = run_noise("le", "net_ble", 2_437_000_000, 20e6);
        assert_eq!(m.net.wifi, Default::default());
    }

    /// The annex's frame at `start` pairs into a block of 4096 eight-bit
    /// pairs of noise, the frame 20 dB over it, cut off at the block's end.
    fn frame_block(start: usize, seed: u64) -> Vec<u8> {
        use crate::signal::wifi::{annex::MESSAGE, ppdu::ppdu, signal_field::Rate};
        let f = ppdu(&MESSAGE, Rate::R36, 54);
        let power = f[..320].iter().map(|z| z.norm_sqr()).sum::<f64>() / 320.0;
        let scale = 0.2 / power.sqrt();
        let noise = crate::signal::dsp::testkit::Rng::new(seed).noise(4096, 0.0004);
        (0..4096usize)
            .flat_map(|n| {
                let s = n
                    .checked_sub(start)
                    .and_then(|i| f.get(i))
                    .map_or(num_complex::Complex::new(0.0, 0.0), |z| z * scale);
                let re = s.re as f32 + noise[n].re;
                let im = s.im as f32 + noise[n].im;
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(re), q(im)]
            })
            .collect()
    }

    /// Blocks through a worker on the Wi-Fi view on channel 6 at 20 Msps,
    /// each `(seq, bytes)`: a jump in `seq` is a break in the stream.
    fn run_wifi(section: &str, preset: &str, blocks: &[(u64, Vec<u8>)]) -> SdrMetrics {
        run_wifi_with(section, preset, blocks, |_| {})
    }

    /// [`run_wifi`], the state first set up by `setup`.
    fn run_wifi_with(
        section: &str,
        preset: &str,
        blocks: &[(u64, Vec<u8>)],
        setup: impl FnOnce(&mut SdrMetrics),
    ) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(section);
        m.show_preset(preset);
        m.radio.frequency = 2_437_000_000;
        m.radio.config_sample_rate = 20e6;
        m.radio.bb_filter_hz = 0;
        setup(&mut m);
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        for (seq, bytes) in blocks {
            tx.send(stamped(&state, *seq, false, bytes.clone()))
                .unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap().clone();
        m
    }

    /// OFDM frames at the given pairs into `blocks` blocks of 4096 eight-bit
    /// pairs, each 20 dB over the noise: equal blocks, so the stream's pairs
    /// are one clock from block to block.
    fn ofdm_blocks(
        frames: &[(usize, &[num_complex::Complex<f64>])],
        blocks: usize,
        seed: u64,
    ) -> Vec<Vec<u8>> {
        let mut air = vec![num_complex::Complex::new(0.0f64, 0.0); 4096 * blocks];
        for (start, f) in frames {
            let power = f[..320].iter().map(|z| z.norm_sqr()).sum::<f64>() / 320.0;
            let scale = 0.2 / power.sqrt();
            for (o, z) in air[*start..].iter_mut().zip(f.iter()) {
                *o += z * scale;
            }
        }
        let noise = crate::signal::dsp::testkit::Rng::new(seed).noise(4096 * blocks, 0.0004);
        let all: Vec<u8> = air
            .iter()
            .zip(&noise)
            .flat_map(|(s, n)| {
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(s.re as f32 + n.re), q(s.im as f32 + n.im)]
            })
            .collect();
        all.chunks(8192).map(|c| c.to_vec()).collect()
    }

    /// **Every frame is kept as a row, with the gap before it.** A data
    /// frame and a 14-octet frame a SIFS after it: two rows of this
    /// channel's OFDM, the first where it was sent and stating the airtime
    /// it took, the second 16 us after the first one's end, each with its
    /// SNR and its channel's magnitudes.
    #[test]
    fn every_frame_is_kept_as_a_row_with_the_gap_before_it() {
        use crate::signal::wifi::{annex::MESSAGE, ppdu::ppdu, signal_field::Rate};
        let a = ppdu(&MESSAGE, Rate::R36, 54);
        let b = ppdu(&[0x5a; 14], Rate::R6, 0x5d);
        let at_b = 1_000 + a.len() + 16 * 20;
        let blocks: Vec<(u64, Vec<u8>)> = ofdm_blocks(&[(1_000, &a), (at_b, &b)], 3, 7)
            .into_iter()
            .enumerate()
            .map(|(i, b)| (1 + i as u64, b))
            .collect();
        let m = run_wifi("wifi_channel", "wifi_frames", &blocks);
        let rows = &m.net.wifi.rows;
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].start, 1_000);
        assert_eq!(rows[0].airtime_us, Some((a.len() / 20) as u32));
        assert!(matches!(rows[0].kind, crate::state::RowKind::Ofdm(_)));
        assert!(
            rows[0].snr_db.is_some_and(|s| s > 15.0),
            "{:?}",
            rows[0].snr_db
        );
        // Sent through no channel at all: every tone within 1.5 dB of the
        // mean at 20 dB.
        let ch = rows[0].channel.expect("its channel");
        assert!(ch.iter().all(|c| c.abs() < 150), "{ch:?}");
        let gap = rows[1].gap_us.expect("a gap within one run");
        assert!((gap - 16.0).abs() < 0.1, "{gap}");
    }

    /// Across a break the gap is unknown, never a number.
    #[test]
    fn a_break_leaves_the_gap_unknown() {
        use crate::signal::wifi::{annex::MESSAGE, ppdu::ppdu, signal_field::Rate};
        let a = ppdu(&MESSAGE, Rate::R36, 54);
        let first = ofdm_blocks(&[(1_000, &a)], 1, 8).remove(0);
        let second = ofdm_blocks(&[(500, &a)], 1, 9).remove(0);
        let quiet = ofdm_blocks(&[], 1, 10).remove(0);
        // Block 3 never arrives: a break.
        let m = run_wifi(
            "wifi_channel",
            "wifi_frames",
            &[(1, first), (2, quiet.clone()), (4, second), (5, quiet)],
        );
        let rows = &m.net.wifi.rows;
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[1].gap_us, None);
        // The stream's clock ran through the gap: one epoch, two runs, and
        // the lost block named where it was.
        assert_eq!(rows[0].epoch, rows[1].epoch);
        assert_ne!(rows[0].run, rows[1].run);
        let lost: Vec<(u64, u64)> = m.net.wifi.lost.iter().map(|l| (l.from, l.to)).collect();
        assert_eq!(lost, [(2 * 4_096, 3 * 4_096)]);
        assert_eq!(m.net.wifi.lost[0].epoch, rows[0].epoch);
    }

    /// A new stream starts another clock: the frames either side of it
    /// are on different epochs, and nothing is called lost between them.
    #[test]
    fn a_new_stream_starts_another_clock() {
        use crate::signal::wifi::{annex::MESSAGE, ppdu::ppdu, signal_field::Rate};
        let a = ppdu(&MESSAGE, Rate::R36, 54);
        let first = ofdm_blocks(&[(1_000, &a)], 1, 8).remove(0);
        let quiet = ofdm_blocks(&[], 1, 10).remove(0);
        // The second stream starts again at block 1.
        let m = run_wifi(
            "wifi_channel",
            "wifi_frames",
            &[
                (1, first.clone()),
                (2, quiet.clone()),
                (1, first),
                (2, quiet),
            ],
        );
        let rows = &m.net.wifi.rows;
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_ne!(rows[0].epoch, rows[1].epoch);
        assert!(m.net.wifi.lost.is_empty(), "{:?}", m.net.wifi.lost);
    }

    /// The worker takes a capture once its window has been heard: a frame
    /// 1 000 pairs in, a window of 10 cells at 40 us (8 000 pairs).
    #[test]
    fn the_worker_takes_a_capture_once_its_window_is_heard() {
        use crate::signal::wifi::{annex::MESSAGE, ppdu::ppdu, signal_field::Rate};
        let a = ppdu(&MESSAGE, Rate::R36, 54);
        let first = ofdm_blocks(&[(1_000, &a)], 1, 8).remove(0);
        let quiet = ofdm_blocks(&[], 1, 10).remove(0);
        let blocks = [
            (1, first),
            (2, quiet.clone()),
            (3, quiet.clone()),
            (4, quiet.clone()),
            (5, quiet),
        ];
        let m = run_wifi_with("wifi_channel", "wifi_frames", &blocks, |m| {
            m.net.wifi.scope.window_cells = 10;
            m.net.wifi.frames_view.zoom = crate::state::FrameZoom::Rhythm;
        });
        let c = m.net.wifi.scope.capture.as_ref().expect("a capture");
        assert_eq!(c.rows.len(), 1);
        assert_eq!(c.to - c.from, 8_000);
        assert_eq!(c.rows[0].start, 1_000);
    }

    /// An 802.11b frame of this channel is kept with its header's airtime
    /// and its SNR read from its SYNC (20 dB put in); one of another
    /// channel with its shift.
    #[test]
    fn an_802_11b_frame_is_kept_as_a_row() {
        use crate::state::RowKind;
        let h = beacon_like();
        let mut blocks = vec![(1, noise_block(1))];
        for (i, b) in dsss_blocks(1000, 2, &h, 2).into_iter().enumerate() {
            blocks.push((2 + i as u64, b));
        }
        blocks.push((4, noise_block(4)));
        let m = run_wifi("wifi_channel", "wifi_frames", &blocks);
        let r = m.net.wifi.rows.back().expect("a row");
        assert!(matches!(r.kind, RowKind::Dsss { .. }), "{r:?}");
        let air = h.airtime_us(crate::signal::wifi::dsss::header::Preamble::Long);
        assert_eq!(r.airtime_us, Some(air));
        assert!(
            r.snr_db.is_some_and(|s| (s - 20.0).abs() < 1.5),
            "{:?}",
            r.snr_db
        );

        let mut blocks = vec![(1, noise_block(1))];
        for (i, b) in dsss_blocks_faded(1000, 2, &h, 60, None, 3.0e6, 2)
            .into_iter()
            .enumerate()
        {
            blocks.push((2 + i as u64, b));
        }
        blocks.push((4, noise_block(4)));
        let m = run_wifi("wifi_channel", "wifi_frames", &blocks);
        let r = m.net.wifi.rows.back().expect("a row");
        assert!(
            matches!(r.kind, RowKind::OtherDsss { shift_mhz: 3, .. }),
            "{r:?}"
        );
        // Its offset against the centre it was sent on, 3 MHz from ours,
        // where the test sent it: near nothing, not near 3 MHz.
        let offset = r.offset_hz.expect("its offset");
        assert!(offset.value().abs() < 5_000.0, "{offset:?}");
        assert_eq!(r.centre_hz(), 2_440e6);
    }

    /// A frame on the Wi-Fi view is found once, judged this channel's by
    /// its long training field, and its offset shown: the annex's frame was
    /// sent on the channel's centre, so the offset is near nothing.
    #[test]
    fn a_frame_on_the_wifi_view_is_judged_this_channels() {
        let m = run_wifi(
            "wifi_channel",
            "wifi_survey",
            &[
                (1, noise_block(1)),
                (2, frame_block(1000, 2)),
                (3, noise_block(3)),
            ],
        );
        let f = m.net.health.wifi;
        assert_eq!(
            (
                f.detected,
                f.this_channel,
                f.adjacent,
                f.not_preamble,
                f.cut
            ),
            (1, 1, 0, 0, 0),
            "{f:?}"
        );
        let last = m.net.wifi.rows.back().expect("a frame kept");
        let offset = last.offset_hz.expect("its offset");
        assert!(offset.value().abs() < 5_000.0, "{offset:?}");
        assert!(offset.sigma() < 5_000.0, "{offset:?}");
        assert_eq!(last.carrier_hz, 2_437_000_000.0);
        let RowKind::Ofdm(heard) = last.kind else {
            panic!("{:?}", last.kind)
        };
        // Its L-SIG read: the annex's 36 Mb/s and 100 octets, six DATA
        // symbols, 44 us on the air.
        // A clause 17 frame: no later format's signature after it.
        use crate::signal::wifi::{format::Format, lsig::LSig, signal_field::Rate};
        let want = LSig {
            rate: Rate::R36,
            length: 100,
        };
        assert_eq!(heard.lsig, Some(Ok(want)));
        assert_eq!(heard.format, Some(Format::NonHt));
        assert_eq!(
            (f.lsig_read, f.greenfield, f.unreadable),
            (1, 0, 0),
            "{f:?}"
        );
    }

    /// A frame whose short field was whole but whose long one the break
    /// took is found and then cut, never judged; the whole frame after it
    /// is judged; and every repeat found ends in exactly one place.
    #[test]
    fn a_frame_the_break_took_its_long_field_from_is_cut() {
        let m = run_wifi(
            "wifi_channel",
            "wifi_survey",
            &[
                (1, noise_block(1)),
                (2, frame_block(4096 - 240, 2)),
                (5, noise_block(5)),
                (6, frame_block(2000, 6)),
                (7, noise_block(7)),
            ],
        );
        let f = m.net.health.wifi;
        assert_eq!(f.detected, 2, "{f:?}");
        assert_eq!(f.this_channel, 1, "{f:?}");
        assert_eq!(f.cut, 1, "{f:?}");
        assert_eq!(
            f.detected,
            f.this_channel + f.adjacent + f.not_preamble + f.not_short_field + f.cut,
            "{f:?}"
        );
        assert_eq!(
            f.this_channel,
            f.lsig_read + f.greenfield + f.unreadable,
            "{f:?}"
        );
    }

    /// A frame whose long field was whole but whose SIGNAL symbol the break
    /// took is cut, not judged: what it would say is not there to read.
    #[test]
    fn a_frame_the_break_took_its_signal_from_is_cut() {
        let m = run_wifi(
            "wifi_channel",
            "wifi_survey",
            &[
                (1, noise_block(1)),
                // The long field ends 40 pairs before the block does, the
                // SIGNAL symbol 40 after.
                (2, frame_block(4096 - 360, 2)),
                (5, noise_block(5)),
                (6, noise_block(6)),
            ],
        );
        let f = m.net.health.wifi;
        assert_eq!((f.detected, f.this_channel, f.cut), (1, 0, 1), "{f:?}");
    }

    /// **The funnel adds up across a break**: a frame the break cut in its
    /// preamble is counted as cut, the whole one after it as found, and
    /// nothing twice.
    #[test]
    fn the_wifi_funnel_adds_up_across_a_break() {
        let m = run_wifi(
            "wifi_channel",
            "wifi_survey",
            &[
                (1, noise_block(1)),
                // Its short training field begins 150 pairs before the end.
                (2, frame_block(4096 - 150, 2)),
                // Two blocks missing: the stream broke.
                (5, noise_block(5)),
                (6, frame_block(2000, 6)),
                (7, noise_block(7)),
            ],
        );
        let f = m.net.health.wifi;
        assert_eq!(f.cut, 1, "{f:?}");
        assert_eq!(f.detected, 1, "{f:?}");
        assert_eq!(f.this_channel, 1, "{f:?}");
    }

    /// A 6 Mb/s frame of 200 octets (ceil(1622 / 24) = 68 DATA symbols,
    /// 5841 pairs, 292 us) starting `start` pairs into the first of
    /// `blocks` blocks of 4096, 20 dB over the noise.
    fn long_frame_blocks(start: usize, blocks: usize, seed: u64) -> Vec<Vec<u8>> {
        use crate::signal::wifi::{ppdu::ppdu, signal_field::Rate};
        let psdu: Vec<u8> = (0..200).map(|i| (i * 31 + 7) as u8).collect();
        let f = ppdu(&psdu, Rate::R6, 0x5d);
        let power = f[..320].iter().map(|z| z.norm_sqr()).sum::<f64>() / 320.0;
        let scale = 0.2 / power.sqrt();
        let noise = crate::signal::dsp::testkit::Rng::new(seed).noise(4096 * blocks, 0.0004);
        let all: Vec<u8> = (0..4096 * blocks)
            .flat_map(|n| {
                let s = n
                    .checked_sub(start)
                    .and_then(|i| f.get(i))
                    .map_or(num_complex::Complex::new(0.0, 0.0), |z| z * scale);
                let re = s.re as f32 + noise[n].re;
                let im = s.im as f32 + noise[n].im;
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(re), q(im)]
            })
            .collect();
        all.chunks(8192).map(|c| c.to_vec()).collect()
    }

    /// An 802.11b frame, long preamble, `header` with 60 data symbols after
    /// it, starting `start` pairs into the first of `blocks` blocks of 4096,
    /// 20 dB over the noise.
    fn dsss_blocks(
        start: usize,
        blocks: usize,
        header: &crate::signal::wifi::dsss::header::Header,
        seed: u64,
    ) -> Vec<Vec<u8>> {
        dsss_blocks_faded(start, blocks, header, 60, None, 0.0, seed)
    }

    /// The same with `data` data symbols, silenced over `fade` symbols of
    /// the frame (counted from its first), its centre `offset_hz` from ours.
    fn dsss_blocks_faded(
        start: usize,
        blocks: usize,
        header: &crate::signal::wifi::dsss::header::Header,
        data: usize,
        fade: Option<std::ops::Range<usize>>,
        offset_hz: f64,
        seed: u64,
    ) -> Vec<Vec<u8>> {
        use crate::signal::wifi::dsss::{header::Preamble, transmit::frame};
        let mut rng = crate::signal::dsp::testkit::Rng::new(seed);
        let mut f = frame(Preamble::Long, header, data, 2, &mut rng);
        if let Some(fade) = fade {
            for z in &mut f[(2 + fade.start) * 20..(2 + fade.end) * 20] {
                *z = num_complex::Complex::new(0.0, 0.0);
            }
        }
        let turn = std::f64::consts::TAU * offset_hz / 20e6;
        for (n, z) in f.iter_mut().enumerate() {
            *z *= num_complex::Complex::from_polar(1.0, turn * n as f64);
        }
        let power = f.iter().map(|z| z.norm_sqr()).sum::<f64>() / f.len() as f64;
        let scale = 0.2 / power.sqrt();
        let noise = rng.noise(4096 * blocks, 0.0004);
        let all: Vec<u8> = (0..4096 * blocks)
            .flat_map(|n| {
                let s = n
                    .checked_sub(start)
                    .and_then(|i| f.get(i))
                    .map_or(num_complex::Complex::new(0.0, 0.0), |z| z * scale);
                let re = s.re as f32 + noise[n].re;
                let im = s.im as f32 + noise[n].im;
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(re), q(im)]
            })
            .collect();
        all.chunks(8192).map(|c| c.to_vec()).collect()
    }

    fn beacon_like() -> crate::signal::wifi::dsss::header::Header {
        crate::signal::wifi::dsss::header::Header {
            rate: crate::signal::wifi::dsss::header::Rate::M1,
            locked: true,
            extension: false,
            length_us: 2_400,
        }
    }

    /// An 802.11b frame on the Wi-Fi view, across two blocks, is found by
    /// its SYNC and its header read; it is no OFDM frame of this channel.
    #[test]
    fn an_802_11b_frame_is_found_and_its_header_read() {
        let h = beacon_like();
        let mut blocks = vec![(1, noise_block(1))];
        for (i, b) in dsss_blocks(1000, 2, &h, 2).into_iter().enumerate() {
            blocks.push((2 + i as u64, b));
        }
        blocks.push((4, noise_block(4)));
        let m = run_wifi("wifi_channel", "wifi_survey", &blocks);
        let f = m.net.health.wifi;
        assert_eq!(
            (
                f.dsss_found,
                f.dsss_read,
                f.dsss_refused,
                f.dsss_no_sfd,
                f.dsss_cut
            ),
            (1, 1, 0, 0, 0),
            "{f:?}"
        );
        assert_eq!(f.this_channel, 0, "{f:?}");
        let last = m.net.wifi.rows.back().expect("a frame kept");
        let RowKind::Dsss { header, .. } = last.kind else {
            panic!("{:?}", last.kind)
        };
        assert_eq!(header, Ok(h));
        let offset = last.offset_hz.expect("its offset");
        assert!(offset.value().abs() < 5_000.0, "{offset:?}");
    }

    const BLOCK_S: f64 = 4096.0 / 20e6;

    /// A beacon of `bssid`'s at 1 Mb/s, long enough for its path to be
    /// worked out, on blocks of its own and 20 dB over the noise.
    fn beacon_blocks(bssid: u8, seed: u64) -> Vec<Vec<u8>> {
        use crate::signal::wifi::dsss::{
            header::{Preamble, Rate},
            transmit::{frame_of, with_fcs},
        };
        let mut rng = crate::signal::dsp::testkit::Rng::new(seed);
        let mut mpdu = vec![0x80, 0, 0, 0];
        mpdu.extend([0xff; 6]);
        mpdu.extend([2, 0, 0, 0, 0, bssid, 2, 0, 0, 0, 0, bssid, 0, 0]);
        mpdu.extend((0..8).map(|_| rng.next_u64() as u8));
        mpdu.extend([100, 0, 0x21, 0x04, 0, 9]);
        mpdu.extend(b"Workbench");
        mpdu.extend([221, 200]);
        mpdu.extend((0..200).map(|_| rng.next_u64() as u8));
        let f = frame_of(Preamble::Long, Rate::M1, &with_fcs(&mpdu), 2);
        let blocks = f.len() / 4096 + 2;
        let power = f.iter().map(|z| z.norm_sqr()).sum::<f64>() / f.len() as f64;
        let scale = 0.2 / power.sqrt();
        let noise = rng.noise(4096 * blocks, 0.0004);
        let all: Vec<u8> = (0..4096 * blocks)
            .flat_map(|n| {
                let s = n.checked_sub(1_000).and_then(|i| f.get(i));
                let s = s.map_or(num_complex::Complex::default(), |z| z * scale);
                let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
                [q(s.re as f32 + noise[n].re), q(s.im as f32 + noise[n].im)]
            })
            .collect();
        all.chunks(8192).map(|c| c.to_vec()).collect()
    }

    /// Beacons of each `(second, bssid)`, the stream between them lost.
    fn beacons_at(at: &[(f64, u8)]) -> Vec<(u64, Vec<u8>)> {
        let mut out: Vec<(u64, Vec<u8>)> = Vec::new();
        for (i, &(s, bssid)) in at.iter().enumerate() {
            let first = 1 + (s / BLOCK_S) as u64;
            let seq = out.last().map_or(first, |l| first.max(l.0 + 1));
            let these = beacon_blocks(bssid, 100 + i as u64);
            out.extend((seq..).zip(these));
        }
        out
    }

    /// A router's beacons, read across blocks, become a network and, once it
    /// is followed, a path.
    #[test]
    fn beacons_become_a_followed_path() {
        let air = beacons_at(&[(0.0, 1), (0.1, 1), (0.2, 2), (2.1, 1), (2.2, 1), (3.3, 2)]);
        let m = run_wifi("wifi_room", "wifi_paths", &air);
        let (f, p) = (m.net.health.wifi, &m.net.wifi.paths);
        assert_eq!((f.data_read, f.data_failed, f.data_cut), (6, 0, 0), "{f:?}");
        assert_eq!(p.networks.len(), 2, "{p:?}");
        assert_eq!(p.networks[0].ssid.as_deref(), Some(&b"Workbench"[..]));
        assert_eq!(p.chosen, Some([2, 0, 0, 0, 0, 1]), "heard twice");
        assert_eq!(f.paths_worked, 1, "the followed one's, once followed");
        let second = p.seconds.front().expect("a second closed");
        assert_eq!(second.beacons, 1, "{second:?}");
        assert!(second.gap, "the stream was lost in it");
        let snr = second.tone_snr_db.expect("its tones' SNR");
        // 20 dB a sample, and what 20 000 of them over 42 tones add.
        assert!((45.0..53.0).contains(&snr), "{snr}");
        assert_eq!(m.net.address_book.get([2, 0, 0, 0, 0, 2]), Some(2));
    }

    #[test]
    fn another_view_reads_no_data() {
        let air = beacons_at(&[(0.0, 1), (0.1, 1), (2.1, 1)]);
        let m = run_wifi("wifi_channel", "wifi_frames", &air);
        assert_eq!(m.net.health.wifi.dsss_read, 3);
        assert_eq!(m.net.health.wifi.data_read, 0);
        assert!(m.net.wifi.paths.networks.is_empty());
    }

    /// A beacon the feed lost the end of is cut, and counted as that.
    #[test]
    fn a_beacon_a_break_took_is_cut() {
        let mut air = beacons_at(&[(0.0, 1), (0.1, 1)]);
        air.remove(6);
        let m = run_wifi("wifi_room", "wifi_paths", &air);
        let f = m.net.health.wifi;
        assert_eq!((f.dsss_read, f.data_read, f.data_cut), (2, 1, 1), "{f:?}");
    }

    /// Another tuning, another view: nothing of the path before is kept.
    #[test]
    fn another_tuning_or_view_starts_the_path_anew() {
        for (hz, section, preset) in [
            (2_462_000_000, "wifi_room", "wifi_paths"),
            (2_437_000_000, "wifi_channel", "wifi_frames"),
        ] {
            let mut m = SdrMetrics::fixture().streaming();
            m.show_section("wifi_room");
            m.show_preset("wifi_paths");
            m.radio.frequency = 2_437_000_000;
            m.radio.config_sample_rate = 20e6;
            m.radio.bb_filter_hz = 0;
            let state = Arc::new(Mutex::new(m));
            let (tx, rx) = crossbeam_channel::bounded(0);
            let st = Arc::clone(&state);
            let worker = std::thread::spawn(move || {
                NetWorker::new(rx, st, eight_bit(), SAFE_BT_CHANNELS).run();
            });
            let air = beacons_at(&[(0.0, 1), (0.1, 1), (2.1, 1)]);
            let last = air.last().unwrap().0;
            for (seq, bytes) in air {
                tx.send(stamped(&state, seq, false, bytes)).unwrap();
            }
            tx.send(stamped(&state, last + 1, false, noise_block(1)))
                .unwrap();
            {
                let mut m = state.lock().unwrap();
                assert!(m.net.wifi.paths.chosen.is_some(), "followed before");
                m.radio.frequency = hz;
                m.show_section(section);
                m.show_preset(preset);
            }
            for k in 2..5 {
                tx.send(stamped(&state, last + k, false, noise_block(k)))
                    .unwrap();
            }
            drop(tx);
            worker.join().unwrap();
            let p = state.lock().unwrap().net.wifi.paths.clone();
            assert_eq!(p, crate::state::paths::Paths::default(), "{preset}");
        }
    }

    /// What was asked for is done once, and is gone from the state.
    #[test]
    fn what_was_asked_is_taken_once() {
        let air = beacons_at(&[(0.0, 1), (0.1, 1), (2.1, 1)]);
        let m = run_wifi_with("wifi_room", "wifi_paths", &air, |m| {
            m.net.wifi.paths.asked.picture = true;
        });
        assert_eq!(m.net.wifi.paths.asked, Default::default());
        assert!(m.net.wifi.paths.chosen.is_some());
    }

    /// An 802.11b frame of another channel, its centre 3 MHz from ours, is
    /// read at its own centre and counted as another channel's: never this
    /// channel's header, never the frame the view shows.
    #[test]
    fn an_802_11b_frame_off_our_centre_is_another_channels() {
        let h = beacon_like();
        let mut blocks = vec![(1, noise_block(1))];
        for (i, b) in dsss_blocks_faded(1000, 2, &h, 60, None, 3.0e6, 2)
            .into_iter()
            .enumerate()
        {
            blocks.push((2 + i as u64, b));
        }
        blocks.push((4, noise_block(4)));
        let m = run_wifi("wifi_channel", "wifi_survey", &blocks);
        let f = m.net.health.wifi;
        assert_eq!(
            (f.dsss_found, f.dsss_read, f.dsss_refused, f.dsss_adjacent),
            (1, 0, 0, 1),
            "{f:?}"
        );
        assert!(!m
            .net
            .wifi
            .rows
            .iter()
            .any(|r| matches!(r.kind, RowKind::Dsss { .. })));
    }

    /// A break before its header was held cuts the frame, and every SYNC
    /// found ends in exactly one place.
    #[test]
    fn an_802_11b_frame_a_break_took_is_cut() {
        let parts = dsss_blocks(4096 - 1500, 2, &beacon_like(), 3);
        let blocks = vec![
            (1, noise_block(1)),
            (2, parts[0].clone()),
            (5, noise_block(5)),
            (6, noise_block(6)),
        ];
        let m = run_wifi("wifi_channel", "wifi_survey", &blocks);
        let f = m.net.health.wifi;
        assert_eq!((f.dsss_found, f.dsss_cut), (1, 1), "{f:?}");
        assert_eq!(
            f.dsss_found,
            f.dsss_read
                + f.dsss_refused
                + f.dsss_no_sfd
                + f.dsss_cut
                + f.dsss_inside
                + f.dsss_adjacent
        );
        assert!(!m
            .net
            .wifi
            .rows
            .iter()
            .any(|r| matches!(r.kind, RowKind::Dsss { .. })));
    }

    /// A long 802.11b frame with a fade in its data: the SYNC found again
    /// after the fade is inside the frame already read, and counted so,
    /// not as a SYNC with no SFD.
    #[test]
    fn a_sync_inside_a_frame_already_read_is_counted_as_that() {
        let h = crate::signal::wifi::dsss::header::Header {
            rate: crate::signal::wifi::dsss::header::Rate::M1,
            locked: true,
            extension: false,
            length_us: 400,
        };
        let mut blocks = vec![(1, noise_block(1))];
        for (i, b) in dsss_blocks_faded(1000, 3, &h, 400, Some(250..260), 0.0, 4)
            .into_iter()
            .enumerate()
        {
            blocks.push((2 + i as u64, b));
        }
        blocks.push((5, noise_block(5)));
        let m = run_wifi("wifi_channel", "wifi_survey", &blocks);
        let f = m.net.health.wifi;
        assert_eq!(
            (f.dsss_found, f.dsss_read, f.dsss_inside, f.dsss_no_sfd),
            (2, 1, 1, 0),
            "{f:?}"
        );
        assert_eq!(
            f.dsss_found,
            f.dsss_read
                + f.dsss_refused
                + f.dsss_no_sfd
                + f.dsss_cut
                + f.dsss_inside
                + f.dsss_adjacent
        );
    }

    /// An OFDM frame is no 802.11b SYNC.
    #[test]
    fn an_ofdm_frame_is_no_802_11b_sync() {
        let m = run_wifi(
            "wifi_channel",
            "wifi_survey",
            &[
                (1, noise_block(1)),
                (2, frame_block(1000, 2)),
                (3, noise_block(3)),
            ],
        );
        assert_eq!(m.net.health.wifi.dsss_found, 0);
        assert_eq!(m.net.health.wifi.this_channel, 1);
    }

    /// A frame long enough to read a clock from, across three blocks: its
    /// row carries the clock, near nothing (both ends' clocks are the
    /// test's one), and the session's cross-check has one frame in it.
    #[test]
    fn a_long_frames_clock_is_read_once_its_end_is_held() {
        let mut blocks = vec![(1, noise_block(1))];
        for (i, b) in long_frame_blocks(1000, 3, 2).into_iter().enumerate() {
            blocks.push((2 + i as u64, b));
        }
        blocks.push((5, noise_block(5)));
        let m = run_wifi("wifi_channel", "wifi_survey", &blocks);
        assert_eq!(m.net.health.wifi.lsig_read, 1, "{:?}", m.net.health.wifi);
        assert_eq!(m.net.wifi.rows.len(), 1);
        let clock = m.net.wifi.rows[0].clock.expect("a clock read");
        assert_eq!(clock.symbols, 68);
        // The carrier over the data, the test's own, near nothing too; the
        // preamble's beside it.
        assert!(
            clock.carrier_ppm.value().abs() < 5.0 * clock.carrier_ppm.sigma() + 0.05,
            "{clock:?}"
        );
        assert!(clock.preamble_ppm.sigma() > 0.0, "{clock:?}");
        assert!(
            clock.clock_ppm.value().abs() < 5.0 * clock.clock_ppm.sigma() + 1.0,
            "{clock:?}"
        );
        assert_eq!(m.net.wifi.clock_check.frames, 1);
        assert!(m.net.wifi.clock_check.mean().is_some());
    }

    /// A break inside the DATA field drops the clock reading, not the
    /// frame: it was found, judged and its L-SIG read all the same.
    #[test]
    fn a_break_inside_the_data_field_drops_only_the_clock() {
        let parts = long_frame_blocks(1000, 3, 2);
        let blocks = vec![
            (1, noise_block(1)),
            (2, parts[0].clone()),
            // The second block of the frame lost.
            (4, parts[2].clone()),
            (5, noise_block(5)),
        ];
        let m = run_wifi("wifi_channel", "wifi_survey", &blocks);
        assert_eq!(m.net.health.wifi.lsig_read, 1, "{:?}", m.net.health.wifi);
        assert_eq!(m.net.wifi.rows.len(), 1);
        assert!(m.net.wifi.rows[0].clock.is_none());
        assert_eq!(m.net.wifi.clock_check.frames, 0);
    }

    /// Off the Wi-Fi views the same frame is not looked for.
    #[test]
    fn off_the_wifi_views_no_frame_is_looked_for() {
        let m = run_wifi(
            "le",
            "net_ble",
            &[
                (1, noise_block(1)),
                (2, frame_block(1000, 2)),
                (3, noise_block(3)),
            ],
        );
        assert_eq!(m.net.health.wifi, Default::default());
    }

    /// Leaving the Wi-Fi view mid-stream stands the receiver down; the
    /// session still remembers it ran.
    #[test]
    fn leaving_the_wifi_view_stands_the_receiver_down() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section("wifi_channel");
        m.show_preset("wifi_survey");
        m.radio.frequency = 2_437_000_000;
        m.radio.config_sample_rate = 20e6;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        let block = noise_block(17);
        tx.send(stamped(&state, 1, false, block.clone())).unwrap();
        let worker = {
            let state = Arc::clone(&state);
            std::thread::spawn(move || {
                NetWorker::new(rx, state, eight_bit(), SAFE_BT_CHANNELS).run()
            })
        };
        // Until the first block has been through, then the view changes.
        while state.lock().unwrap().net.health.blocks_in < 1 {
            std::thread::yield_now();
        }
        {
            let mut m = state.lock().unwrap();
            m.show_section("le");
            m.show_preset("net_ble");
        }
        tx.send(stamped(&state, 2, false, block)).unwrap();
        drop(tx);
        worker.join().unwrap();
        let m = state.lock().unwrap();
        assert_eq!(m.net.wifi.channel, None);
        assert_eq!(m.net.wifi.refused, None);
        assert!(m.net.wifi.ran);
    }

    /// An LE Coded S=8 `ADV_EXT_IND` on channel 38 at 20 Msps, the radio at
    /// 2426 MHz, starting at pair `start` of `blocks` blocks of 131 072 pairs,
    /// as the radio's eight-bit bytes.
    fn coded_on_the_air(start: usize, blocks: usize) -> Vec<Vec<u8>> {
        use crate::signal::ble::coded::{self, Coding};
        use crate::signal::ble::detect::ADVERTISING_ACCESS_ADDRESS;
        let symbols = coded::transmit(
            ADVERTISING_ACCESS_ADDRESS,
            Coding::S8,
            38,
            0x07,
            &[6, 0b0001_1000, 0x23, 0x31, 0x09, 0x64, 0x40],
        );
        let wave = crate::signal::ble::gfsk::modulate(&symbols, 20, 250e3, 20e6, 0.5);
        let len = 131_072;
        let mut iq = vec![num_complex::Complex::new(0.0f32, 0.0); len * blocks];
        let mut rng = crate::signal::dsp::testkit::Rng::new(5);
        for (z, n) in iq.iter_mut().zip(rng.noise(len * blocks, 0.0005)) {
            *z = n;
        }
        for (k, w) in wave.iter().enumerate() {
            iq[start + k] += w * 0.5;
        }
        let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
        iq.chunks(len)
            .map(|c| c.iter().flat_map(|z| [q(z.re), q(z.im)]).collect())
            .collect()
    }

    fn run_view(section: &str, preset: &str, blocks: &[(u64, Vec<u8>)]) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(section);
        m.show_preset(preset);
        m.radio.frequency = 2_426_000_000;
        m.radio.config_sample_rate = 20e6;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        for (seq, bytes) in blocks {
            tx.send(stamped(&state, *seq, false, bytes.clone()))
                .unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap().clone();
        m
    }

    /// Coded S=8 packets on the air at 20 Msps, the radio at 2426 MHz:
    /// `(channel, header octet 0, payload, first pair)` each, in `blocks`
    /// blocks of 131 072 pairs, as the radio's eight-bit bytes.
    fn coded_scene(packets: &[(u8, u8, Vec<u8>, usize)], blocks: usize) -> Vec<Vec<u8>> {
        coded_scene_at(packets, blocks, 0.5, num_complex::Complex::new(0.0, 0.0))
    }

    /// [`coded_scene`] with the packets sent at `amplitude` and the radio's
    /// DC offset `dc` added to every sample.
    fn coded_scene_at(
        packets: &[(u8, u8, Vec<u8>, usize)],
        blocks: usize,
        amplitude: f32,
        dc: num_complex::Complex<f32>,
    ) -> Vec<Vec<u8>> {
        use crate::signal::ble::coded::{self, Coding};
        use crate::signal::ble::detect::ADVERTISING_ACCESS_ADDRESS;
        let len = 131_072;
        let mut rng = crate::signal::dsp::testkit::Rng::new(6);
        let mut iq = rng.noise(len * blocks, 0.0005);
        iq.iter_mut().for_each(|z| *z += dc);
        for (ch, byte0, payload, start) in packets {
            let symbols =
                coded::transmit(ADVERTISING_ACCESS_ADDRESS, Coding::S8, *ch, *byte0, payload);
            let wave = crate::signal::ble::gfsk::modulate(&symbols, 20, 250e3, 20e6, 0.5);
            let shift = crate::signal::ble::channel::centre_hz(*ch).unwrap() as f64 - 2.426e9;
            let step = std::f64::consts::TAU * shift / 20e6;
            for (k, w) in wave.iter().enumerate() {
                let rot =
                    num_complex::Complex::from_polar(amplitude, (step * (start + k) as f64) as f32);
                iq[start + k] += w * rot;
            }
        }
        let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
        iq.chunks(len)
            .map(|c| c.iter().flat_map(|z| [q(z.re), q(z.im)]).collect())
            .collect()
    }

    /// An ADV_EXT_IND's payload: ADI 0x3123 (SID 3, DID 0x123) and an
    /// AuxPtr to `channel`, 100 units of 30 us on, LE Coded, CA 1.
    fn adv_ext_ind(channel: u8) -> Vec<u8> {
        let v: u32 = channel as u32 | 1 << 6 | 100 << 8 | 0b010 << 21;
        vec![
            6,
            0b0001_1000,
            0x23,
            0x31,
            v as u8,
            (v >> 8) as u8,
            (v >> 16) as u8,
        ]
    }

    /// Its AUX_ADV_IND's: AdvA 66:55:44:33:22:11, the same ADI, the name.
    fn aux_adv_ind() -> Vec<u8> {
        let mut payload = vec![
            9,
            0b0000_1001,
            0x11,
            0x22,
            0x33,
            0x44,
            0x55,
            0x66,
            0x23,
            0x31,
        ];
        payload.extend([6, 0x09, b'P', b'i', b'x', b'e', b'l']);
        payload
    }

    fn scene_view(packets: &[(u8, u8, Vec<u8>, usize)]) -> SdrMetrics {
        let blocks: Vec<(u64, Vec<u8>)> = coded_scene(packets, 4)
            .into_iter()
            .enumerate()
            .map(|(i, b)| (i as u64 + 1, b))
            .collect();
        run_view("coded", "net_coded", &blocks)
    }

    /// **An LE Coded advertisement is followed to its auxiliary packet.**
    /// The ADV_EXT_IND on 38 points 3000 us on to data channel 9, in view;
    /// the AUX_ADV_IND there is heard, bound to it, and names the advertiser.
    #[test]
    fn a_coded_advertisement_is_followed_to_its_aux() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let m = scene_view(&[
            (38, 0x07, adv_ext_ind(9), 20_000),
            (9, 0x47, aux_adv_ind(), 20_000 + 60_000),
        ]);
        assert_eq!(m.net.coded_packets.len(), 2, "{:?}", m.net.coded_packets);
        let aux = &m.net.coded_packets[0];
        let superior = &m.net.coded_packets[1];
        let aux_ext = aux.ext.as_ref().expect("read as extended");
        assert_eq!(
            aux_ext.role,
            crate::state::ExtRole::AuxAdv {
                superior_seq: Some(superior.seq)
            }
        );
        assert_eq!(aux.channel, 9);
        assert_eq!(aux.adv_addr, Some([0x66, 0x55, 0x44, 0x33, 0x22, 0x11]));
        match superior.ext.as_ref().expect("read as extended").aux {
            AuxOutcome::Heard { seq, after_us } => {
                assert_eq!(seq, aux.seq);
                assert!((after_us - 3000.0).abs() < 31.0, "{after_us}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(m.net.health.aux.heard, 1);
    }

    /// An AuxPtr to a channel the radio does not see is said to be one.
    #[test]
    fn an_aux_out_of_view_is_said_to_be() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let m = scene_view(&[(38, 0x07, adv_ext_ind(30), 20_000)]);
        assert_eq!(m.net.coded_packets.len(), 1);
        let ext = m.net.coded_packets[0].ext.as_ref().unwrap();
        assert_eq!(ext.aux, AuxOutcome::NotInView);
        assert_eq!(m.net.health.aux.not_in_view, 1);
    }

    /// An AuxPtr to LE 2M at 20 Msps, where no LE 2M receiver can be
    /// built: not followed, and why, rather than "its samples were not held".
    #[test]
    fn an_aux_on_a_phy_this_rate_cannot_receive_is_refused() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let mut payload = adv_ext_ind(9);
        // The AuxPtr's PHY bits, 21 to 23 of its three octets: LE 2M.
        payload[6] = (payload[6] & 0b0001_1111) | 0b001 << 5;
        let m = scene_view(&[(38, 0x07, payload, 20_000)]);
        let ext = m.net.coded_packets[0].ext.as_ref().unwrap();
        assert!(matches!(ext.aux, AuxOutcome::Refused(_)), "{:?}", ext.aux);
        assert_eq!(m.net.health.aux.feed_lost, 0);
        assert_eq!(m.net.health.aux.refused, 1);
    }

    /// In view, listened to, and nothing there: missed.
    #[test]
    fn an_aux_not_sent_is_missed() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let m = scene_view(&[(38, 0x07, adv_ext_ind(9), 20_000)]);
        let ext = m.net.coded_packets[0].ext.as_ref().unwrap();
        assert_eq!(ext.aux, AuxOutcome::Missed);
        assert_eq!(m.net.health.aux.missed, 1);
    }

    /// LE 1M advertising packets on the air at 20 Msps, the radio at 2426
    /// MHz: `(channel, header octet 0, payload, first pair)` each, in
    /// `blocks` blocks, as the radio's eight-bit bytes.
    fn le_scene(packets: &[(u8, u8, Vec<u8>, usize)], blocks: usize) -> Vec<Vec<u8>> {
        le_scene_at(packets, blocks, 0.5, num_complex::Complex::new(0.0, 0.0))
    }

    /// [`le_scene`] with the packets sent at `amplitude` and the radio's DC
    /// offset `dc` added to every sample.
    fn le_scene_at(
        packets: &[(u8, u8, Vec<u8>, usize)],
        blocks: usize,
        amplitude: f32,
        dc: num_complex::Complex<f32>,
    ) -> Vec<Vec<u8>> {
        use crate::signal::ble::detect::{
            access_address_bits, preamble_bits, ADVERTISING_ACCESS_ADDRESS,
        };
        let len = 131_072;
        let mut iq = crate::signal::dsp::testkit::Rng::new(8).noise(len * blocks, 0.0005);
        iq.iter_mut().for_each(|z| *z += dc);
        for (ch, byte0, payload, start) in packets {
            let mut bits = preamble_bits(ADVERTISING_ACCESS_ADDRESS, crate::signal::ble::Phy::OneM);
            bits.extend_from_slice(&access_address_bits(ADVERTISING_ACCESS_ADDRESS));
            bits.extend(crate::signal::ble::pdu::encode(*ch, *byte0, payload));
            let wave = crate::signal::ble::gfsk::modulate(&bits, 20, 250e3, 20e6, 0.5);
            let shift = crate::signal::ble::channel::centre_hz(*ch).unwrap() as f64 - 2.426e9;
            let step = std::f64::consts::TAU * shift / 20e6;
            for (k, w) in wave.iter().enumerate() {
                let rot =
                    num_complex::Complex::from_polar(amplitude, (step * (start + k) as f64) as f32);
                iq[start + k] += w * rot;
            }
        }
        let q = |v: f32| (v * 128.0).clamp(-127.0, 127.0) as i8 as u8;
        iq.chunks(len)
            .map(|c| c.iter().flat_map(|z| [q(z.re), q(z.im)]).collect())
            .collect()
    }

    /// The LE Advertising view over `le_scene`'s packets, four blocks.
    fn le_view(packets: &[(u8, u8, Vec<u8>, usize)]) -> SdrMetrics {
        let blocks: Vec<(u64, Vec<u8>)> = le_scene(packets, 4)
            .into_iter()
            .enumerate()
            .map(|(i, b)| (i as u64 + 1, b))
            .collect();
        run_view("le", "net_ble", &blocks)
    }

    /// How faint the packets of the two tests below are: about 12 dB over
    /// the noise in 1 MHz, a packet across a few rooms.
    const FAINT: f32 = 0.02;

    /// The radio's DC offset in those tests: about 14 dB over the faint
    /// packet, as a HackRF's was on the air, under a packet at the tuned
    /// centre.
    const RADIO_DC: (f32, f32) = (0.08, -0.05);

    /// `blocks` numbered from 1 as the worker's feed numbers them.
    fn numbered(blocks: Vec<Vec<u8>>) -> Vec<(u64, Vec<u8>)> {
        blocks
            .into_iter()
            .enumerate()
            .map(|(i, b)| (i as u64 + 1, b))
            .collect()
    }

    /// **The radio's DC is taken off before any receiver sees the block.**
    /// A packet at the tuned centre, as every advertising packet is in
    /// LOCK, shares baseband 0 Hz with the radio's own DC offset. Added to
    /// the samples, not to the frequency, a DC stronger than the packet
    /// keeps the phasor from turning about the origin, and the frequency
    /// the receivers read falls apart: on the air an LE Coded phone two
    /// rooms away was heard in 0 of 77 advertisements until it was taken
    /// off. The same faint packet with no DC is the control.
    #[test]
    fn a_faint_coded_packet_at_the_centre_is_heard_through_the_radios_dc() {
        for dc in [
            num_complex::Complex::new(0.0, 0.0),
            num_complex::Complex::new(RADIO_DC.0, RADIO_DC.1),
        ] {
            let blocks = coded_scene_at(&[(38, 0x07, adv_ext_ind(9), 20_000)], 4, FAINT, dc);
            let m = run_view("coded", "net_coded", &numbered(blocks));
            let heard = m.net.coded_packets.iter().filter(|p| p.crc_ok).count();
            assert_eq!(heard, 1, "DC {dc}: {:?}", m.net.health.coded);
        }
    }

    /// How faint the LE 1M test's packet is: LE 1M has no coding gain, so it
    /// is sent three times as strong as [`FAINT`], clear of where it stops
    /// being heard, and the radio's DC is still stronger.
    const LE_FAINT: f32 = 0.06;

    /// LE 1M the same: on the air, half again as many packets passed their
    /// CRC once the DC was taken off.
    #[test]
    fn a_faint_le_1m_packet_at_the_centre_is_heard_through_the_radios_dc() {
        let payload: Vec<u8> = (0..20).collect();
        for dc in [
            num_complex::Complex::new(0.0, 0.0),
            num_complex::Complex::new(RADIO_DC.0, RADIO_DC.1),
        ] {
            let blocks = le_scene_at(&[(38, 0x02, payload.clone(), 20_000)], 4, LE_FAINT, dc);
            let m = run_view("le", "net_ble", &numbered(blocks));
            let heard = m.net.ble_packets.iter().filter(|p| p.crc_ok).count();
            assert_eq!(heard, 1, "DC {dc}: {:?}", m.net.health.ble);
        }
    }

    /// `adv_ext_ind(channel)` with its AuxPtr's PHY set to `phy` (Table
    /// 2.14's three bits: 0 LE 1M, 1 LE 2M, 2 LE Coded).
    fn adv_ext_ind_on(channel: u8, phy: u8) -> Vec<u8> {
        let mut payload = adv_ext_ind(channel);
        payload[6] = (payload[6] & 0b0001_1111) | phy << 5;
        payload
    }

    /// **An LE 1M advertisement is followed to its auxiliary packet**, as an
    /// LE Coded one is: the `ADV_EXT_IND` on 38 points 3000 us on to data
    /// channel 9 on LE 1M; the `AUX_ADV_IND` there is heard, joins the LE
    /// list bound to it, and names the advertiser.
    #[test]
    fn a_1m_adv_ext_ind_is_followed_to_its_aux() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let m = le_view(&[
            (38, 0x07, adv_ext_ind_on(9, 0), 20_000),
            (9, 0x47, aux_adv_ind(), 20_000 + 60_000),
        ]);
        let list: Vec<_> = m.net.ble_packets.iter().collect();
        assert_eq!(list.len(), 2, "{list:?}");
        let (aux, superior) = (list[0], list[1]);
        assert_eq!(superior.channel, 38);
        let aux_ext = aux.ext.as_ref().expect("read as extended");
        assert_eq!(
            aux_ext.role,
            crate::state::ExtRole::AuxAdv {
                superior_seq: Some(superior.seq)
            }
        );
        assert_eq!(aux.channel, 9);
        assert_eq!(aux.phy, crate::signal::ble::Phy::OneM);
        assert_eq!(aux.adv_addr, Some([0x66, 0x55, 0x44, 0x33, 0x22, 0x11]));
        let sup_ext = superior.ext.as_ref().expect("read as extended");
        assert!(
            matches!(
                sup_ext.aux,
                AuxOutcome::Heard { seq, after_us } if seq == aux.seq && (after_us - 3000.0).abs() < 5.0
            ),
            "{:?}",
            sup_ext.aux
        );
        assert_eq!(m.net.health.aux.heard, 1);
        // Nothing on the LE Coded list: one advertisement, one list.
        assert!(m.net.coded_packets.is_empty());
    }

    /// An LE 1M capture the worker cuts short at a break still ends in the
    /// funnel, as LE Coded's does: every trigger decoded, failed or given up.
    #[test]
    fn a_ble_capture_cut_by_a_break_still_ends_in_the_funnel() {
        let payload: Vec<u8> = (0..31u8).collect();
        // The packet (about 6 600 pairs) straddles the first block's end.
        let blocks = le_scene(&[(38, 0x02, payload, 131_072 - 2_000)], 3);
        let sent = vec![(1, blocks[0].clone()), (3, blocks[2].clone())];
        let m = run_view("le", "net_ble", &sent);
        let f = m.net.health.ble;
        assert!(f.gave_up >= 1, "{f:?}");
        assert_eq!(f.triggered, f.decoded + f.crc_failed + f.gave_up, "{f:?}");
    }

    /// **An extended advertiser is counted in the census.** Its address and
    /// name are in the auxiliary packet, not the `ADV_EXT_IND`, so the
    /// followed aux is what counts it: by its AdvA, with what its AdvData
    /// says, and with no arrival, since an aux's timing is its primary's
    /// offset, not an advertising interval.
    #[test]
    fn an_extended_advertiser_is_counted_in_the_census() {
        let m = le_view(&[
            (38, 0x07, adv_ext_ind_on(9, 0), 20_000),
            (9, 0x47, aux_adv_ind(), 20_000 + 60_000),
        ]);
        let addr = [0x66, 0x55, 0x44, 0x33, 0x22, 0x11];
        let devices = &m.net.census.devices;
        assert_eq!(devices.len(), 1, "{devices:?}");
        let d = &devices[0];
        assert_eq!(d.address, addr);
        assert_eq!(d.ble_pdu_codes().collect::<Vec<_>>(), [0x07]);
        let said = m.net.advertised.get(&addr).expect("its AdvData read");
        assert_eq!(said.name.as_ref().map(|n| n.0.as_str()), Some("Pixel"));
    }

    /// An LE 1M advertisement whose AuxPtr is out of view says so, on the
    /// LE list, and an LE 2M one at 20 Msps is not followed, and why.
    #[test]
    fn a_1m_adv_ext_ind_says_what_became_of_its_aux() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let m = le_view(&[(38, 0x07, adv_ext_ind_on(30, 0), 20_000)]);
        let ext = m.net.ble_packets[0].ext.as_ref().expect("read as extended");
        assert_eq!(ext.aux, AuxOutcome::NotInView);
        let m = le_view(&[(38, 0x07, adv_ext_ind_on(9, 1), 20_000)]);
        let ext = m.net.ble_packets[0].ext.as_ref().expect("read as extended");
        assert!(matches!(ext.aux, AuxOutcome::Refused(_)), "{:?}", ext.aux);
    }

    /// **Samples from another tuning are not listened to.** A retune keeps
    /// the stream's positions running, so a promise whose window comes after
    /// it would be cut from samples mixed for the old centre. The ADV_EXT_IND
    /// points 6 ms on (20 units of 300 us), past its block; the next block
    /// arrives retuned by 2 MHz, and the promise ends not followed, and why.
    #[test]
    fn a_promise_across_a_retune_is_not_followed() {
        use crate::signal::ble::aux_ptr::AuxOutcome;
        let v: u32 = 9 | 1 << 6 | 1 << 7 | 20 << 8;
        let payload = vec![
            6,
            0b0001_1000,
            0x23,
            0x31,
            v as u8,
            (v >> 8) as u8,
            (v >> 16) as u8,
        ];
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section("le");
        m.show_preset("net_ble");
        m.radio.frequency = 2_426_000_000;
        m.radio.config_sample_rate = 20e6;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        for (i, bytes) in le_scene(&[(38, 0x07, payload, 20_000)], 3)
            .into_iter()
            .enumerate()
        {
            let mut block = stamped(&state, i as u64 + 1, false, bytes);
            if i > 0 {
                block.centre_hz = 2_428_000_000;
            }
            tx.send(block).unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        let ext = m.net.ble_packets[0].ext.as_ref().expect("read as extended");
        assert_eq!(
            ext.aux,
            AuxOutcome::Refused("the radio retuned before its window")
        );
        assert_eq!(m.net.health.aux.refused, 1);
    }

    /// **The LE Coded view runs LE Coded's receiver, and only it.** A Coded
    /// advertisement on channel 38 is one row in the Coded list, its scheme,
    /// repairs and measurement with it; the LE 1M list stays empty and its
    /// receiver gets no channel. On LE 2 the same samples give no Coded row.
    #[test]
    fn the_coded_view_runs_the_coded_receiver_alone() {
        let blocks: Vec<(u64, Vec<u8>)> = coded_on_the_air(20_000, 2)
            .into_iter()
            .enumerate()
            .map(|(i, b)| (i as u64 + 1, b))
            .collect();
        let m = run_view("coded", "net_coded", &blocks);
        assert_eq!(m.net.coded_channel, Some(38));
        assert_eq!(m.net.coded_packets.len(), 1, "{:?}", m.net.coded_refused);
        let p = &m.net.coded_packets[0];
        assert_eq!(
            p.phy,
            crate::signal::ble::Phy::Coded(crate::signal::ble::coded::Coding::S8)
        );
        assert!(p.crc_ok);
        let facts = p.coded.as_ref().expect("an LE Coded packet's facts");
        assert!(facts.reading.and_then(|r| r.snr_db).is_some(), "measured");
        assert!(m.net.ble_packets.is_empty());
        assert_eq!(m.net.ble_channel, None);
        assert_eq!(m.net.health.coded.decoded, 1);

        let le2 = run_view("le", "net_ble", &blocks);
        assert!(le2.net.coded_packets.is_empty());
    }

    /// **A gap inside a Coded packet is not stitched.** The block that held
    /// its middle never arrives; what is left on either side is no packet.
    #[test]
    fn a_gap_inside_a_coded_capture_is_not_stitched() {
        let blocks = coded_on_the_air(120_000, 3);
        let sent = vec![(1, blocks[0].clone()), (3, blocks[2].clone())];
        let m = run_view("coded", "net_coded", &sent);
        assert!(m.net.coded_packets.is_empty(), "{:?}", m.net.coded_packets);
    }

    /// A capture the worker cuts short at a break still ends in the funnel:
    /// every trigger is decoded, failed or given up, and the counts add up.
    #[test]
    fn a_capture_cut_by_a_break_still_ends_in_the_funnel() {
        let blocks = coded_on_the_air(120_000, 3);
        let sent = vec![(1, blocks[0].clone()), (3, blocks[2].clone())];
        let m = run_view("coded", "net_coded", &sent);
        let f = m.net.health.coded;
        assert!(f.gave_up >= 1, "{f:?}");
        assert_eq!(f.triggered, f.decoded + f.crc_failed + f.gave_up, "{f:?}");
    }

    /// **A connection heard set up is followed.** Its CONNECT_IND on
    /// channel 38 starts it; every event on a channel the 20 MHz window
    /// holds (data channels 7 to 14) is followed, its Central placed at the
    /// anchor and its Peripheral T_IFS after; the rest are out of view.
    #[test]
    fn a_connection_heard_set_up_is_followed() {
        use crate::signal::ble::follow::{Account, Sender};
        let (blocks, aa) = a_connection_on_the_air(24);
        let m = follow_over(&blocks, &[]);
        assert_eq!(m.net.ble_connections.len(), 1);
        let c = &m.net.ble_connections[0].connection;
        assert_eq!(c.access_address(), aa);
        let events = c.events();
        assert!(events.len() >= 20, "{} accounted", events.len());
        for e in events {
            let in_view = (7..=14).contains(&e.channel);
            assert_eq!(e.account == Account::NotInView, !in_view, "{e:?}");
            if in_view {
                assert_eq!(e.account, Account::Followed, "{e:?}");
                let senders: Vec<_> = e.pdus.iter().map(|p| p.sender).collect();
                assert_eq!(
                    senders,
                    [Some(Sender::Central), Some(Sender::Peripheral)],
                    "{e:?}"
                );
                let t_ifs = e.pdus[1].t_ifs_us.unwrap();
                assert!((t_ifs - 150.0).abs() < 1.0, "{t_ifs}");
            }
        }
        assert!(
            events
                .iter()
                .filter(|e| e.account == Account::Followed)
                .count()
                >= 5
        );
    }

    /// **The advertising PDU's ChSel counts too.** A CONNECT_IND with ChSel
    /// set answering an ADV_DIRECT_IND without it is a CSA #1 connection,
    /// and is followed as one; with the advertising PDU never heard, which
    /// algorithm is unknown and the connection says so.
    #[test]
    fn the_answered_advertisings_chsel_picks_the_algorithm() {
        use crate::signal::ble::follow::{Account, State};
        let (blocks, _) = a_connection_with_chsel(24, true, Some(false));
        let m = follow_over(&blocks, &[]);
        let c = &m.net.ble_connections[0].connection;
        assert_eq!(c.algorithm(), 1);
        assert!(c.events().iter().any(|e| e.account == Account::Followed));

        let (blocks, _) = a_connection_with_chsel(24, true, None);
        let m = follow_over(&blocks, &[]);
        let c = &m.net.ble_connections[0].connection;
        assert!(
            matches!(c.state(), State::NotFollowed { .. }),
            "{:?}",
            c.state()
        );
    }

    /// A block lost inside an event's window: that event is not listened
    /// to, and says so; the ones after are followed again.
    #[test]
    fn an_event_in_a_lost_block_is_feed_lost() {
        use crate::signal::ble::follow::Account;
        let (blocks, _) = a_connection_on_the_air(24);
        // Event 6, on channel 12, has its anchor in the eighth block.
        let m = follow_over(&blocks, &[7]);
        let c = &m.net.ble_connections[0].connection;
        let six = c.events().iter().find(|e| e.counter == 6).unwrap();
        assert_eq!(six.account, Account::FeedLost, "{six:?}");
        let later = c.events().iter().find(|e| e.counter == 11).unwrap();
        assert_eq!(later.account, Account::Followed, "{later:?}");
    }

    /// Surveying, a position whose centre is not a BLE channel still decodes
    /// the advertising channel it holds: tuned to 2403.5 MHz, the first
    /// position of an 8 Msps pass, a channel-37 packet 1.5 MHz below the
    /// centre is heard as channel 37. The tuning alone gave data channel 0
    /// there, and 37 was never decoded in a survey.
    #[test]
    fn a_survey_position_decodes_the_advertising_channel_it_holds() {
        use crate::signal::ble::detect::{
            access_address_bits, preamble_bits, ADVERTISING_ACCESS_ADDRESS,
        };
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::ble::pdu::encode;
        use crate::signal::ble::Phy;
        use crate::signal::dsp::nco::Nco;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        const RATE: f64 = 8_000_000.0;
        let tuned = 2_403_500_000u64;
        let addr = [0x21u8, 0x32, 0x43, 0x54, 0x65, 0x76];
        let mut bits: Vec<bool> = (0..32).map(|i| i % 3 == 0).collect();
        bits.extend(preamble_bits(ADVERTISING_ACCESS_ADDRESS, Phy::OneM));
        bits.extend_from_slice(&access_address_bits(ADVERTISING_ACCESS_ADDRESS));
        bits.extend_from_slice(&encode(
            37,
            0x00,
            &crate::signal::ble::pdu::air_octets(addr),
        ));
        let mut rng = Rng::new(3);
        bits.extend((0..64).map(|_| rng.next_u64() & 1 == 1));
        let mut iq = modulate(&bits, 8, Phy::OneM.deviation_hz(), RATE, 0.5);
        let offset = crate::signal::ble::channel::centre_hz(37).unwrap() as f64 - tuned as f64;
        Nco::new(offset, RATE).mix(&mut iq);
        let noisy = at_snr(&iq, 25.0, &mut Rng::new(4));
        let geometry = eight_bit();
        let bytes: Vec<u8> = noisy
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_survey");
        m.radio.frequency = tuned;
        m.radio.config_sample_rate = RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), geometry, SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        assert_eq!(m.net.ble_channel, Some(37));
        assert_eq!(m.net.ble_packets.len(), 1, "{:?}", m.net.health.ble);
        let p = &m.net.ble_packets[0];
        assert_eq!(p.channel, 37);
        assert!(p.crc_ok);
        assert_eq!(p.adv_addr, Some(addr));
    }

    /// **LE 2M, run through the worker**: on a data channel a 2M packet is
    /// decoded, stamped as LE 2M, and measured like any other; on an
    /// advertising channel the decoder does not run at all and says why.
    #[test]
    fn le_2m_is_decoded_off_the_advertising_channels_and_refused_on_them() {
        let data_ch = 10u8;
        let (bytes, addr) = ble_2m_bytes(data_ch);
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.radio.frequency = crate::signal::ble::channel::centre_hz(data_ch).unwrap();
        m.radio.config_sample_rate = 8_000_000.0;
        m.radio.bb_filter_hz = 0;
        m.net.ble_phy = crate::signal::ble::Phy::TwoM;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        {
            let m = state.lock().unwrap();
            assert!(m.net.ble_refused.is_none(), "{:?}", m.net.ble_refused);
            assert_eq!(m.net.ble_packets.len(), 1, "{:?}", m.net.health.ble);
            let p = &m.net.ble_packets[0];
            assert_eq!(p.phy, crate::signal::ble::Phy::TwoM);
            assert_eq!(p.adv_addr, Some(addr));
            assert!(p.crc_ok);
            // Measured on LE 2M's own clock.
            assert!(p.drift.is_some(), "{p:?}");
        }

        let (bytes, _) = ble_2m_bytes(37);
        {
            let mut m = state.lock().unwrap();
            m.radio.frequency = crate::signal::ble::channel::centre_hz(37).unwrap();
            m.net.ble_packets.clear();
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        let why = m.net.ble_refused.clone().unwrap_or_default();
        assert!(
            why.contains("LE 2M is not used on the primary advertising channels"),
            "{why}"
        );
        assert!(m.net.ble_packets.is_empty());
        assert_eq!(m.net.ble_channel, None);
    }

    /// The same synthetic ADV_IND the test above sends, as raw 4 Msps
    /// channel-37 bytes, and the state that goes with it.
    fn ble_packet_bytes() -> (Vec<u8>, [u8; 6], Arc<Mutex<SdrMetrics>>) {
        use crate::signal::ble::detect::{
            access_address_bits, preamble_bits, ADVERTISING_ACCESS_ADDRESS,
        };
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::ble::pdu::encode;
        use crate::signal::ble::Phy;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        let addr = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66];
        let mut bits = preamble_bits(ADVERTISING_ACCESS_ADDRESS, Phy::OneM);
        bits.extend_from_slice(&access_address_bits(ADVERTISING_ACCESS_ADDRESS));
        bits.extend_from_slice(&encode(
            37,
            0x00,
            &crate::signal::ble::pdu::air_octets(addr),
        ));
        let mut rng = Rng::new(1);
        bits.extend((0..16).map(|_| rng.next_u64() & 1 == 1));
        let clean = modulate(&bits, 4, 250_000.0, 4_000_000.0, 0.5);
        let noisy = at_snr(&clean, 20.0, &mut Rng::new(2));
        let geometry = eight_bit();
        let bytes: Vec<u8> = noisy
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.radio.frequency = 2_402_000_000;
        m.radio.config_sample_rate = 4_000_000.0;
        m.radio.bb_filter_hz = 0;
        (bytes, addr, Arc::new(Mutex::new(m)))
    }

    /// Run the worker over the packet cut in two, the second half placed at
    /// `second_at` in the stream, and count the packets that came out.
    fn split_packet(second_at_offset: u64) -> usize {
        let (bytes, _, state) = ble_packet_bytes();
        // Cut inside the header: the preamble and access address are in the
        // first half, the rest of the packet in the second.
        let cut = (8 + 32 + 8) * 4 * 2;
        let first_pairs = cut as u64 / 2;
        let (tx, rx) = crossbeam_channel::unbounded();
        for (seq, first_pair, part) in [
            (1, 0, bytes[..cut].to_vec()),
            (2, first_pairs + second_at_offset, bytes[cut..].to_vec()),
        ] {
            tx.send(StreamBlock {
                seq,
                gap_before: false,
                bytes: part,
                first_pair,
                centre_hz: 2_402_000_000,
                rate_hz: 4_000_000.0,
            })
            .unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let n = state.lock().unwrap().net.ble_packets.len();
        n
    }

    /// Control: a packet cut across two *contiguous* blocks is still one
    /// packet - the receiver carries its state across a block boundary, as it
    /// must, since packets straddle boundaries all the time.
    #[test]
    fn a_packet_across_two_contiguous_blocks_is_still_decoded() {
        assert_eq!(split_packet(0), 1);
    }

    /// **The regression.** The same bytes, but the second block sits a
    /// thousand pairs further on in the stream - a refused block in between.
    /// The worker used to carry the capture straight across, and here that
    /// even yields a clean CRC, because this test's second half happens to be
    /// the true continuation; on a real radio it never is, and the splice was
    /// a packet made of two moments. A capture must never span a break.
    #[test]
    fn a_capture_never_spans_a_break_in_the_stream() {
        assert_eq!(split_packet(1_000), 0);
    }

    /// A block is decoded at the tuning it was captured at, not at wherever
    /// the radio has moved to by the time the worker reaches it.
    #[test]
    fn a_block_is_decoded_at_the_tuning_it_was_captured_at() {
        let (bytes, addr, state) = ble_packet_bytes();
        let block = stamped(&state, 1, false, bytes);
        // The survey moves on before the worker gets to the block.
        state.lock().unwrap().radio.frequency = 2_480_000_000;
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(block).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert_eq!(m.net.ble_packets.len(), 1, "{:?}", m.net.ble_packets);
        assert_eq!(m.net.ble_packets[0].channel, 37, "the capture's channel");
        assert_eq!(m.net.ble_packets[0].adv_addr, Some(addr));
        assert!(m.net.ble_packets[0].crc_ok);
    }

    /// Tuned off any advertising frequency, the worker says so rather than
    /// silently decoding nothing.
    #[test]
    fn an_off_channel_tuning_is_refused_with_a_reason() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.radio.frequency = 2_437_000_000; // Wi-Fi channel 6, not a BLE one
        m.radio.config_sample_rate = 4_000_000.0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 256])).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert!(m.net.ble_refused.is_some());
        assert_eq!(m.net.ble_channel, None, "no receiver, no channel");
        assert!(m.net.ble_packets.is_empty());
    }

    /// Closing the section drops the receiver and the load figure with it,
    /// so neither is shown on reopening as if it were still true.
    #[test]
    fn a_closed_section_leaves_no_receiver_or_load_behind() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section("lab");
        m.radio.frequency = 2_402_000_000;
        m.radio.config_sample_rate = 4_000_000.0;
        m.net.ble_channel = Some(37);
        m.net.health.decode_load = Some(0.4);
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 256])).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert_eq!(m.net.ble_channel, None);
        assert_eq!(m.net.health.decode_load, None);
    }

    /// `section` open on `preset`, tuned to an advertising channel, with an
    /// LE Coded account left over from before: what one block makes of it.
    fn coded_account_after(section: &str, preset: &str) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(section);
        m.show_preset(preset);
        m.radio.frequency = 2_426_000_000;
        m.radio.config_sample_rate = 4_000_000.0;
        m.radio.bb_filter_hz = 0;
        m.net.coded_channel = Some(38);
        m.net.coded_refused = Some("an earlier visit's reason".to_string());
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 256])).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap().clone();
        m
    }

    /// **Off the LE Coded view there is no LE Coded receiver, and the state
    /// says so.** Its channel is what the header's band field and the menu's
    /// live line read as "running"; left behind, the BLE view would show a
    /// CODED channel nothing is decoding. A refusal from an earlier visit goes
    /// too, as the classic account's does.
    #[test]
    fn leaving_the_coded_view_takes_its_channel_and_refusal_with_it() {
        let m = coded_account_after(crate::signal::net::SECTION, "net_ble");
        assert_eq!(m.net.coded_channel, None);
        assert_eq!(m.net.coded_refused, None);
    }

    /// The same once the section closes: nothing decodes, so nothing is
    /// shown as decoding on reopening.
    #[test]
    fn a_closed_section_leaves_no_coded_channel_behind() {
        let m = coded_account_after("lab", "net_coded");
        assert_eq!(m.net.coded_channel, None);
        assert_eq!(m.net.coded_refused, None);
    }

    /// **On the LE Coded view, LE 1M is off for that reason, and says so.**
    /// Tuned to 2426 MHz, an advertising channel, the BLE decoder is not
    /// running because LE Coded runs in its place, not because the tuning is
    /// off one: an export's BLE file repeats this reason word for word, and
    /// "not tuned to an advertising channel" there would be a false one.
    #[test]
    fn on_the_coded_view_the_ble_decoder_says_why_it_is_off() {
        let m = coded_account_after(crate::signal::net::SECTION, "net_coded");
        assert_eq!(m.net.ble_channel, None);
        assert_eq!(
            m.net.ble_refused.as_deref(),
            Some("the LE Coded view runs LE Coded in LE 1M's place")
        );
    }

    /// End to end through the worker: enough stream to cover a load window
    /// publishes a load. `feed`'s unit tests hold the arithmetic; this holds
    /// the wiring, which they cannot see.
    #[test]
    fn the_worker_publishes_a_load_once_a_window_of_stream_has_passed() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.radio.frequency = 2_437_000_000;
        m.radio.config_sample_rate = 1_000_000.0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        // Eight 100 000-pair blocks at 1 Msps: 0.8 s of stream.
        for seq in 1..=8 {
            tx.send(stamped(&state, seq, false, vec![0u8; 200_000]))
                .unwrap();
        }
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let load = state.lock().unwrap().net.health.decode_load;
        assert!(load.is_some_and(|l| l > 0.0), "{load:?}");
    }

    /// A view too narrow for `signal::bt::receive::front_end`'s own working
    /// rate is refused, with a reason - the same "refused, not silent"
    /// discipline `ble_refused` already follows.
    #[test]
    fn a_view_too_narrow_for_the_working_rate_is_refused() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_bt");
        m.radio.frequency = 2_437_000_000;
        m.radio.config_sample_rate = 2_000_000.0; // below the 4 Msps working rate
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 256])).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_some(), "{:?}", m.net.bt_refused);
        assert!(m.net.bt_hops.is_empty());
        assert!(m.net.bt_channels_watched.is_empty());
    }

    /// A view wide enough to hold real classic BT channels clears the
    /// refusal and says which channels it is actually watching - capped at
    /// [`SAFE_BT_CHANNELS`] here, not the full count a 20 MHz view could
    /// otherwise see, because the default config asks for no more.
    #[test]
    fn a_wide_enough_view_clears_the_refusal_and_names_the_watched_channels() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_bt");
        m.radio.frequency = 2_441_000_000;
        m.radio.config_sample_rate = 20_000_000.0;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 256])).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_none(), "{:?}", m.net.bt_refused);
        assert_eq!(m.net.bt_channels_watched.len(), SAFE_BT_CHANNELS);
    }

    /// Through the actual worker rather than
    /// `signal::bt::receive::Receiver` directly: a synthetic classic BT
    /// access code sitting on one channel of a wideband capture reaches
    /// `net.bt_hops`, tagged with the channel it was found on.
    #[test]
    fn a_synthetic_classic_bt_access_code_reaches_bt_hops() {
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::bt::access_code::access_code_bits;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        const RAW_RATE: f64 = 20_000_000.0;
        // The channel IS the tuned centre - zero offset, so it lands inside
        // the watched cap regardless of how the nearest-first sort breaks
        // ties, the same worked-example shape
        // `signal::bt::receive::the_channel_and_the_tuning_can_both_vary`
        // already exercises directly.
        let ch = 45u8;
        let channel_hz = crate::signal::bt::channel::centre_hz(ch).unwrap();
        let lap = 0x0044_5566;

        // Forty settling symbols either side - see
        // `signal::bt::receive`'s own test-module doc (`SETTLE_SYMBOLS`)
        // for why a bare few bits of margin let the modulator's own pulse
        // shaping and this receiver's own channel-select filter corrupt the
        // access code under test rather than merely surrounding it.
        let mut bits: Vec<bool> = (0..40).map(|i| i % 2 == 0).collect();
        bits.extend(access_code_bits(lap));
        bits.extend((0..40).map(|i| i % 2 == 1));
        let sps = (RAW_RATE / 1_000_000.0) as usize;
        let clean = modulate(&bits, sps, 160_000.0, RAW_RATE, 0.5);
        let placed = at_snr(&clean, 40.0, &mut Rng::new(7));

        let geometry = eight_bit();
        let bytes: Vec<u8> = placed
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_bt");
        m.radio.frequency = channel_hz;
        m.radio.config_sample_rate = RAW_RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), geometry, SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_none(), "{:?}", m.net.bt_refused);
        assert_eq!(m.net.bt_hops.len(), 1, "{:?}", m.net.bt_hops);
        let hop = &m.net.bt_hops[0];
        assert_eq!(hop.channel, ch);
        assert_eq!(hop.lap, lap);
    }

    /// The same access code on the survey, once its load has left room for
    /// one channel: the nearest classic channel runs, its hit reaches
    /// `net.bt_hops` for the coexistence history, and the account says the
    /// load holds it to that one.
    #[test]
    fn the_survey_marks_classic_hits_once_its_load_leaves_room() {
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::bt::access_code::access_code_bits;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        const RAW_RATE: f64 = 20_000_000.0;
        let ch = 45u8;
        let channel_hz = crate::signal::bt::channel::centre_hz(ch).unwrap();
        let lap = 0x0044_5566;
        let mut bits: Vec<bool> = (0..40).map(|i| i % 2 == 0).collect();
        bits.extend(access_code_bits(lap));
        bits.extend((0..40).map(|i| i % 2 == 1));
        let sps = (RAW_RATE / 1_000_000.0) as usize;
        let clean = modulate(&bits, sps, 160_000.0, RAW_RATE, 0.5);
        let placed = at_snr(&clean, 40.0, &mut Rng::new(7));
        let geometry = eight_bit();
        let bytes: Vec<u8> = placed
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset(super::super::lock::SURVEY_VIEW);
        m.radio.frequency = channel_hz;
        m.radio.config_sample_rate = RAW_RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        let mut worker = NetWorker::new(rx, Arc::clone(&state), geometry, SAFE_BT_CHANNELS);
        worker.survey_bt_start = 1;
        worker.run();

        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_none(), "{:?}", m.net.bt_refused);
        assert_eq!(m.net.bt_channels_watched, vec![ch]);
        assert!(m.net.bt_load_limited);
        assert_eq!(m.net.bt_hops.len(), 1, "{:?}", m.net.bt_hops);
        assert_eq!(m.net.bt_hops[0].lap, lap);
    }

    /// An access code with nothing after it on channel 45 of a 20 Msps
    /// capture tuned to it: the device bytes and the tuning.
    fn access_code_only(lap: u32) -> (Vec<u8>, u64) {
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::bt::access_code::access_code_bits;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;
        const RAW_RATE: f64 = 20_000_000.0;
        let channel_hz = crate::signal::bt::channel::centre_hz(45).unwrap();
        let mut bits: Vec<bool> = (0..40).map(|i| i % 2 == 0).collect();
        bits.extend(access_code_bits(lap));
        bits.extend((0..40).map(|i| i % 2 == 1));
        let clean = modulate(&bits, 20, 160_000.0, RAW_RATE, 0.5);
        let placed = at_snr(&clean, 40.0, &mut Rng::new(7));
        let geometry = eight_bit();
        let bytes = placed
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();
        (bytes, channel_hz)
    }

    /// Run one capture through the worker on `preset`, tuned to `tuned`.
    fn run_classic(preset: &str, tuned: u64, bytes: Vec<u8>) -> Arc<Mutex<SdrMetrics>> {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset(preset);
        m.radio.frequency = tuned;
        m.radio.config_sample_rate = 20_000_000.0;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        state
    }

    /// The Piconet view listens as the Classic view does: without it in the
    /// gate, the view would be empty forever.
    #[test]
    fn the_piconet_view_runs_the_classic_receiver() {
        let (bytes, tuned) = access_code_only(0x0044_5566);
        let state = run_classic("net_piconet", tuned, bytes);
        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_none(), "{:?}", m.net.bt_refused);
        assert_eq!(m.net.bt_channels_watched.len(), SAFE_BT_CHANNELS);
        assert_eq!(m.net.bt_hops.len(), 1);
    }

    /// The Bench view listens too: it reads the same receiver's packets.
    #[test]
    fn the_bench_view_runs_the_classic_receiver() {
        let (bytes, tuned) = access_code_only(0x0044_5566);
        let state = run_classic("net_bench", tuned, bytes);
        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_none(), "{:?}", m.net.bt_refused);
        assert_eq!(m.net.bt_hops.len(), 1);
    }

    /// A header read at one clock is a packet with its direction, which is
    /// that clock's slot parity, and its payload's verdict: this DH1's CRC
    /// checks out.
    #[test]
    fn a_header_read_at_one_clock_is_a_packet_with_its_direction() {
        use crate::signal::bt::piconet::{Direction, HeaderRead, PayloadVerdict};
        let lap = 0x0033_2211u32;
        let (bytes, tuned) = dh1_capture(lap, 0x7b);
        let state = run_classic("net_bt", tuned, bytes);
        let m = state.lock().unwrap();
        let p = m.net.bt_piconets.iter().find(|p| p.lap == lap).unwrap();
        assert_eq!(p.packets.len(), 1, "{:?}", p.packets);
        let packet = &p.packets[0];
        let Some(HeaderRead::Decoded(h)) = packet.header else {
            panic!("{:?}", packet.header);
        };
        assert_eq!(packet.direction, Some(Direction::of_clk6(h.clk6)));
        assert_eq!(packet.payload, PayloadVerdict::Crc(true));
        assert!(packet.deviation.settled.n > 0, "its own readings kept");
        // Its own f0, with the spread the pooled sums cannot give back, and
        // the same figure the sums hold.
        assert_eq!(packet.carrier.f0_ppm.n, 1);
        let f0 = packet.f0_ppm.expect("its own f0");
        assert!(
            (f0.value() - packet.carrier.f0_ppm.sum).abs() < 1e-3,
            "{f0:?}"
        );
        assert!(f0.sigma() > 0.0 && f0.sigma().is_finite(), "{f0:?}");
        let side = p.headers.sides.clone().of(packet.direction).packets;
        assert_eq!(side, 1, "counted on its side, not under unknown");
        assert_eq!(p.headers.sides.unknown.packets, 0);
    }

    /// An access code with no header after it is an ID row: no header, no
    /// payload, no direction.
    #[test]
    fn a_hit_with_no_header_is_an_id_row() {
        use crate::signal::bt::piconet::PayloadVerdict;
        let lap = 0x0044_5566;
        let (bytes, tuned) = access_code_only(lap);
        let state = run_classic("net_bt", tuned, bytes);
        let m = state.lock().unwrap();
        let p = m.net.bt_piconets.iter().find(|p| p.lap == lap).unwrap();
        assert_eq!(p.packets.len(), 1);
        let packet = &p.packets[0];
        assert_eq!(packet.header, None);
        assert_eq!(packet.payload, PayloadVerdict::NoPayload);
        assert_eq!(packet.direction, None);
        assert_eq!(p.headers.sides.unknown.packets, 1);
    }

    /// A classic packet on channel 45 of a 20 Msps capture tuned to it:
    /// `lap`'s access code, a real DH1 header whose HEC is `true_uap`'s, and
    /// a real DH1 payload with its own CRC-16. Returns the device bytes and
    /// the tuning.
    fn dh1_capture(lap: u32, true_uap: u8) -> (Vec<u8>, u64) {
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::bt::access_code::access_code_bits;
        use crate::signal::bt::header;
        use crate::signal::bt::payload;
        use crate::signal::dsp::testkit::{at_snr, Rng};
        use num_complex::Complex;

        const RAW_RATE: f64 = 20_000_000.0;
        let ch = 45u8;
        let channel_hz = crate::signal::bt::channel::centre_hz(ch).unwrap();
        let clk6 = 22u8;

        let lt_addr = 0b010u8;
        let flags = 0b110u8;
        let type_bits = 0b0100u8; // DH1
        let data10 = (lt_addr as u16) | ((type_bits as u16) << 3) | ((flags as u16) << 7);
        let hec = (0u16..256)
            .map(|h| h as u8)
            .find(|&h| header::uap_from_hec(data10, h) == true_uap)
            .expect("uap_from_hec is a bijection in hec for a fixed data10");
        let mut header_host = [false; header::HEADER_BITS];
        for (i, slot) in header_host[0..10].iter_mut().enumerate() {
            *slot = (data10 >> i) & 1 != 0;
        }
        for (i, slot) in header_host[10..18].iter_mut().enumerate() {
            *slot = (hec >> i) & 1 != 0;
        }
        let whitened_header = header::unwhiten_header(&header_host, clk6);

        let body = [0x44u8, 0x55, 0x66];
        let mut payload_host = vec![false, true, false]; // LLID, FLOW
        for i in 0..5 {
            payload_host.push((body.len() as u8 >> i) & 1 != 0); // LENGTH
        }
        for &byte in &body {
            for i in 0..8 {
                payload_host.push((byte >> i) & 1 != 0);
            }
        }
        let crc = payload::crcgen(&payload_host, true_uap);
        for i in 0..16 {
            payload_host.push((crc >> i) & 1 != 0);
        }
        let payload_whitened = header::unwhiten_at(&payload_host, clk6, header::HEADER_BITS);
        // A generous, arbitrary window past the real payload's own end -
        // this worker's own receiver always captures a fixed maximum
        // regardless of the real payload's shorter length
        // (`signal::bt::receive::PAYLOAD_CAPTURE_BITS`'s own doc).
        const PAYLOAD_CAPTURE_BITS: usize = 343 * 8;

        let mut bits: Vec<bool> = (0..40).map(|i| i % 2 == 0).collect();
        bits.extend(access_code_bits(lap));
        bits.extend([true, false, true, false]); // 4-bit trailer, content unread
        for &b in &whitened_header {
            bits.extend([b, b, b]); // FEC(1/3): each bit sent three times
        }
        bits.extend(payload_whitened.iter().copied());
        bits.extend((0..(PAYLOAD_CAPTURE_BITS - payload_whitened.len())).map(|i| i % 2 == 1));
        bits.extend((0..40).map(|i| i % 2 == 0));

        let sps = (RAW_RATE / 1_000_000.0) as usize;
        let clean = modulate(&bits, sps, 160_000.0, RAW_RATE, 0.5);
        let placed = at_snr(&clean, 40.0, &mut Rng::new(11));

        let geometry = eight_bit();
        let bytes: Vec<u8> = placed
            .iter()
            .flat_map(|s: &Complex<f32>| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        (bytes, channel_hz)
    }

    /// Through the actual worker: a synthetic
    /// classic BT packet carrying a real DH1 header and a real DH1
    /// payload (its own genuine CRC-16) resolves `net.bt_uap` to exactly
    /// one confirmed UAP - not the two-candidate floor a header alone
    /// reaches - the same day `signal::bt::payload::break_uap_tie` proved
    /// it could, wired here instead of left standing untested.
    #[test]
    fn a_real_dh1_payload_resolves_bt_uap_to_one_confirmed_value() {
        const RAW_RATE: f64 = 20_000_000.0;
        let lap = 0x0033_2211u32;
        let true_uap = 0x7bu8;
        use crate::signal::bt::header;
        let (bytes, channel_hz) = dh1_capture(lap, true_uap);
        let geometry = eight_bit();
        // What `dh1_capture` puts in the header.
        let lt_addr = 0b010u8;

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_bt");
        m.radio.frequency = channel_hz;
        m.radio.config_sample_rate = RAW_RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), geometry, SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        let narrowed = m
            .net
            .bt_uap
            .get(&lap)
            .expect("this LAP's header should have arrived");
        assert_eq!(narrowed, &vec![true_uap], "{narrowed:?}");

        // Resolved by this very payload, the same header is then read under the
        // UAP: a DH1 from LT_ADDR 2, counted on the roster.
        let p = m
            .net
            .bt_piconets
            .iter()
            .find(|p| p.lap == lap)
            .expect("the access code made a row");
        let h = &p.headers;
        assert_eq!((h.captured, h.decoded, h.undecoded), (1, 1, 0), "{h:?}");
        assert_eq!(h.types[header::PacketType::Dh1.code() as usize], 1);
        assert_eq!(h.lt_addrs, 1 << lt_addr);

        // The header's own symbols give the modulation index the
        // modulator was set to: 160 kHz at 1 Msym/s is h = 0.32. Read
        // against the slicer's fast tracker it came out 0.297 (149 kHz); from
        // the header's own settled centre, 0.322 (160.9 +/- 0.8 kHz).
        let df1 = h
            .deviation
            .settled
            .mean()
            .expect("settled runs in a header");
        let index = df1.value() * 2.0 / 1e6;
        assert!((index - 0.32).abs() < 0.01, "h = {index} from {df1:?}");

        // The header joins its own hit, so the export can say what the hit
        // carried.
        let hop = m
            .net
            .bt_hops
            .iter()
            .find(|h| h.lap == lap)
            .expect("the hit");
        assert!(
            matches!(
                hop.header,
                Some(crate::signal::bt::piconet::HeaderRead::Decoded(h))
                    if h.packet_type == header::PacketType::Dh1
            ),
            "{hop:?}"
        );
    }

    /// An inquiry code is counted and placed, and nothing more: the same
    /// capture that resolves an ordinary LAP's UAP and reads its header
    /// leaves the GIAC with no UAP, no header read and no slot fit, since
    /// every searching device sends it and none of those would be one
    /// device's.
    #[test]
    fn an_inquiry_code_is_counted_but_never_narrowed_or_fitted() {
        const RAW_RATE: f64 = 20_000_000.0;
        let giac = 0x9E_8B33;
        let (bytes, channel_hz) = dh1_capture(giac, 0x7b);
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_bt");
        m.radio.frequency = channel_hz;
        m.radio.config_sample_rate = RAW_RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, bytes)).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();

        let m = state.lock().unwrap();
        let p = m
            .net
            .bt_piconets
            .iter()
            .find(|p| p.lap == giac)
            .expect("the hit is still counted");
        assert_eq!(p.hits, 1);
        assert!(!m.net.bt_uap.contains_key(&giac), "{:?}", m.net.bt_uap);
        assert_eq!(p.headers.captured, 0);
        assert!(p.slots.is_none());
        // Its pace is still read: one hit, no spacing yet.
        assert_eq!(p.pace, crate::signal::bt::slots::Pace::default());
        assert!(m.net.bt_hops.iter().all(|h| h.header.is_none()));
    }

    /// **Slot timing end to end** (6.5): twelve access codes of one LAP,
    /// each on a slot of a piconet whose slots run 30 ppm long on our clock,
    /// across equal blocks of one continuous stream. The worker dates them
    /// on the stream's clock and fits a grid whose leftover is well inside
    /// the specification's 1 µs.
    #[test]
    fn a_piconets_access_codes_give_its_slot_grid() {
        use crate::signal::ble::gfsk::modulate;
        use crate::signal::bt::access_code::access_code_bits;
        use crate::signal::dsp::testkit::Rng;
        use num_complex::Complex;

        const RAW_RATE: f64 = 4_000_000.0;
        const BLOCK: usize = 10_000; // 2.5 ms: one access code a block at most
        let ch = 45u8;
        let channel_hz = crate::signal::bt::channel::centre_hz(ch).unwrap();
        let lap = 0x0012_3456u32;
        let slot_samples = 625e-6 * (1.0 + 30e-6) * RAW_RATE;
        let slots = [0u32, 5, 11, 16, 22, 28, 33, 40, 46, 51, 57, 63];

        let mut bits: Vec<bool> = (0..40).map(|i| i % 2 == 0).collect();
        bits.extend(access_code_bits(lap));
        bits.extend((0..40).map(|i| i % 2 == 1));
        let burst = modulate(&bits, 4, 160_000.0, RAW_RATE, 0.5);
        let total = ((*slots.last().unwrap() as f64 + 4.0) * slot_samples) as usize;
        let total = total.div_ceil(BLOCK) * BLOCK;
        let mut rng = Rng::new(9);
        let mut iq: Vec<Complex<f32>> = rng.noise(total, 1e-4);
        for &k in &slots {
            let at = (5_000.0 + k as f64 * slot_samples).round() as usize;
            for (i, s) in burst.iter().enumerate() {
                iq[at + i] += s;
            }
        }
        let geometry = eight_bit();
        let bytes: Vec<u8> = iq
            .iter()
            .flat_map(|s| {
                let re = (s.re * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                let im = (s.im * geometry.full_scale).clamp(-127.0, 127.0) as i8;
                [re as u8, im as u8]
            })
            .collect();

        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_bt");
        m.radio.frequency = channel_hz;
        m.radio.config_sample_rate = RAW_RATE;
        m.radio.bb_filter_hz = 0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        for (i, chunk) in bytes.chunks(BLOCK * 2).enumerate() {
            tx.send(stamped(&state, i as u64 + 1, false, chunk.to_vec()))
                .unwrap();
        }
        drop(tx);
        let mut worker = NetWorker::new(rx, Arc::clone(&state), geometry, SAFE_BT_CHANNELS);
        worker.slot_fit_every = std::time::Duration::ZERO;
        worker.run();

        let m = state.lock().unwrap();
        let p = m
            .net
            .bt_piconets
            .iter()
            .find(|p| p.lap == lap)
            .expect("a row");
        assert_eq!(p.hits, slots.len() as u64);
        let fit = p.slots.as_ref().expect("fitted").as_ref().expect("a grid");
        assert_eq!(fit.hits, slots.len());
        // Measured when written: 27.1 ppm (40 ms is short to resolve a
        // rate), rms 0.15 +/- 0.03 us, max 0.21 us - our own quarter-symbol
        // dating and the rounding of each burst to a sample, nothing more.
        assert!((fit.rate_ppm - 30.0).abs() < 5.0, "{fit:?}");
        assert!(fit.rms_us.value() < 0.3, "{fit:?}");
        assert!(fit.max_us < 0.5, "{fit:?}");

        // Every one of those hits exports its residual from that grid.
        let rows = crate::export::bt::rows(&m);
        let col = crate::export::bt::HEADER
            .split(',')
            .position(|h| h == "slot_residual_us")
            .unwrap();
        assert_eq!(rows.len(), slots.len());
        for row in &rows {
            let r: f64 = row.split(',').nth(col).unwrap().parse().expect(row);
            assert!(r.abs() < 0.5, "{row}");
        }
    }

    /// Any other preset's blocks leave `bt_refused` unset, so a stale
    /// refusal from a previous `net_bt` visit does not linger onto a screen
    /// that never claimed to be that preset.
    #[test]
    fn a_different_preset_leaves_bt_refused_unset() {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_section(crate::signal::net::SECTION);
        m.show_preset("net_ble");
        m.radio.frequency = 2_402_000_000;
        m.radio.config_sample_rate = 4_000_000.0;
        let state = Arc::new(Mutex::new(m));
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(stamped(&state, 1, false, vec![0u8; 256])).unwrap();
        drop(tx);
        NetWorker::new(rx, Arc::clone(&state), eight_bit(), SAFE_BT_CHANNELS).run();
        let m = state.lock().unwrap();
        assert!(m.net.bt_refused.is_none(), "{:?}", m.net.bt_refused);
    }
}

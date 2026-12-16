// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The system's default sound output, played while something is listened
//! to.
//!
//! **Nothing to set.** The default device, at 48 kHz, in the best format it
//! offers (`layout::choose`); the volume and the mute are the worker's,
//! before the ring. The device is opened when listening starts and closed
//! when it stops, so a terminal that is not listening holds no sound device
//! and shows up in no mixer.
//!
//! **A device that cannot be opened is said, not fatal.** Its own words go
//! where the sinks are named (`state::listen::ListenState::sinks`), the screen
//! and the API keep working, and the opening is tried again every
//! [`RETRY`], so speakers plugged in later are found. A stream that fails
//! while playing (a USB headset pulled out) is closed, said, and tried
//! again the same way.
//!
//! The device lives on a thread of its own: on some systems a stream may not
//! leave the thread that made it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::signal::listen::SoundRing;
use crate::state::SdrMetrics;

/// The name the speakers go by among the sinks.
pub const SINK: &str = "speakers";
/// How long after a refusal or a failure the device is tried again.
pub const RETRY: Duration = Duration::from_secs(5);
/// How often the follower looks at whether something is listened to.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// A sound output that is playing.
pub trait Playing: Send {
    /// What it is, as the sinks name it.
    fn name(&self) -> &str;
    /// Why it stopped, once it has.
    fn failed(&self) -> Option<String>;
}

/// What opens an output on a ring: the system's, or a test's.
pub type Opener = Box<dyn FnMut(Arc<SoundRing>) -> Result<Box<dyn Playing>, String> + Send>;

/// Opens and closes the speakers as listening starts and stops.
pub struct Follower {
    open: Opener,
    ring: Arc<SoundRing>,
    playing: Option<Box<dyn Playing>>,
    refused: Option<String>,
    retry_at: Option<Instant>,
}

impl Follower {
    pub fn new(ring: Arc<SoundRing>, open: Opener) -> Self {
        Self {
            open,
            ring,
            playing: None,
            refused: None,
            retry_at: None,
        }
    }

    /// Look once, at `now`: open, keep or close the output, and say which
    /// in the state.
    pub fn step(&mut self, state: &Mutex<SdrMetrics>, now: Instant) {
        let listening = {
            let m = state.lock().unwrap_or_else(|e| e.into_inner());
            m.listen.tuning.is_some()
        };
        if let Some(why) = self.playing.as_ref().and_then(|p| p.failed()) {
            self.playing = None;
            self.refused = Some(format!("the speakers stopped: {why}"));
            self.retry_at = Some(now + RETRY);
        }
        if !listening {
            self.playing = None;
            self.refused = None;
            self.retry_at = None;
        } else if self.playing.is_none() && self.retry_at.is_none_or(|t| now >= t) {
            // Opened with no lock held: a sound server can take its time.
            match (self.open)(Arc::clone(&self.ring)) {
                Ok(p) => {
                    self.playing = Some(p);
                    self.refused = None;
                    self.retry_at = None;
                }
                Err(why) => {
                    self.refused = Some(why);
                    self.retry_at = Some(now + RETRY);
                }
            }
        }
        let said = match (&self.playing, &self.refused) {
            (Some(p), _) => Some(Ok(p.name().to_string())),
            (None, Some(why)) => Some(Err(why.clone())),
            (None, None) => None,
        };
        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        match said {
            Some(s) => {
                m.listen.sinks.insert(SINK.to_string(), s);
            }
            None => {
                m.listen.sinks.remove(SINK);
            }
        }
    }
}

/// Play `ring` through the system's default output whenever something is
/// listened to, for the life of the process.
pub fn follow(state: Arc<Mutex<SdrMetrics>>, ring: Arc<SoundRing>) -> std::thread::JoinHandle<()> {
    let mut follower = Follower::new(ring, Box::new(open));
    std::thread::Builder::new()
        .name("speakers-follow".into())
        .spawn(move || loop {
            follower.step(&state, Instant::now());
            std::thread::sleep(LOOK_EVERY);
        })
        .expect("a thread for the speakers")
}

/// The system's default output, playing `ring`, or why it cannot.
#[cfg(feature = "audio")]
pub fn open(ring: Arc<SoundRing>) -> Result<Box<dyn Playing>, String> {
    device::open(ring)
}

/// Without the `audio` feature there is no local sound, and it says so.
#[cfg(not(feature = "audio"))]
pub fn open(_ring: Arc<SoundRing>) -> Result<Box<dyn Playing>, String> {
    Err("this build has no local sound: it was built without the audio feature".to_string())
}

#[cfg(feature = "audio")]
mod device {
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::Instant;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    use super::Playing;
    use crate::audio::layout::{choose, spread, Format, Offer};
    use crate::signal::listen::ring::RATE_HZ;
    use crate::signal::listen::SoundRing;

    /// A stream playing on its own thread; dropped, it stops.
    struct Playback {
        name: String,
        failed: Arc<Mutex<Option<String>>>,
        stop: Option<mpsc::Sender<()>>,
        thread: Option<JoinHandle<()>>,
    }

    impl Playing for Playback {
        fn name(&self) -> &str {
            &self.name
        }

        fn failed(&self) -> Option<String> {
            self.failed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        }
    }

    impl Drop for Playback {
        fn drop(&mut self) {
            self.stop.take();
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    pub fn open(ring: Arc<SoundRing>) -> Result<Box<dyn Playing>, String> {
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let failed = Arc::new(Mutex::new(None));
        let failing = Arc::clone(&failed);
        let thread = std::thread::Builder::new()
            .name("speakers".into())
            .spawn(move || match start(ring, failing) {
                Ok((stream, name)) => {
                    let _ = ready_tx.send(Ok(name));
                    // Until the playback is dropped.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(why) => {
                    let _ = ready_tx.send(Err(why));
                }
            })
            .map_err(|e| format!("no thread for the speakers: {e}"))?;
        match ready_rx.recv() {
            Ok(Ok(name)) => Ok(Box::new(Playback {
                name,
                failed,
                stop: Some(stop_tx),
                thread: Some(thread),
            })),
            Ok(Err(why)) => {
                let _ = thread.join();
                Err(why)
            }
            Err(_) => Err("the speakers' thread ended before it answered".to_string()),
        }
    }

    fn start(
        ring: Arc<SoundRing>,
        failed: Arc<Mutex<Option<String>>>,
    ) -> Result<(cpal::Stream, String), String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "there is no sound output device".to_string())?;
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "the default output".to_string());
        let offers: Vec<Offer> = device
            .supported_output_configs()
            .map_err(|e| format!("{name} would not say what it takes: {e}"))?
            .map(|r| Offer {
                channels: r.channels(),
                min_hz: r.min_sample_rate(),
                max_hz: r.max_sample_rate(),
                format: match r.sample_format() {
                    cpal::SampleFormat::F32 => Format::F32,
                    cpal::SampleFormat::I32 => Format::I32,
                    cpal::SampleFormat::I16 => Format::I16,
                    cpal::SampleFormat::U16 => Format::U16,
                    _ => Format::Other,
                },
            })
            .collect();
        let chosen = offers[choose(&offers).map_err(|why| format!("{name}: {why}"))?];
        let config = cpal::StreamConfig {
            channels: chosen.channels,
            sample_rate: RATE_HZ as u32,
            buffer_size: cpal::BufferSize::Default,
        };
        let stream = match chosen.format {
            Format::F32 => build::<f32>(&device, config, ring, failed),
            Format::I32 => build::<i32>(&device, config, ring, failed),
            Format::I16 => build::<i16>(&device, config, ring, failed),
            Format::U16 => build::<u16>(&device, config, ring, failed),
            Format::Other => unreachable!("choose never picks another format"),
        }
        .map_err(|why| format!("{name}: {why}"))?;
        stream
            .play()
            .map_err(|e| format!("{name} would not start: {e}"))?;
        Ok((stream, format!("{name}, {} channels", chosen.channels)))
    }

    fn build<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        ring: Arc<SoundRing>,
        failed: Arc<Mutex<Option<String>>>,
    ) -> Result<cpal::Stream, String>
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        let channels = usize::from(config.channels);
        let mut stereo: Vec<f32> = Vec::new();
        device
            .build_output_stream::<T, _, _>(
                config,
                move |out: &mut [T], _| {
                    // Grows once to the device's period, then never again.
                    stereo.resize(2 * (out.len() / channels), 0.0);
                    ring.pull(&mut stereo, Instant::now());
                    spread(&stereo, channels, out, <T as cpal::Sample>::from_sample);
                },
                move |e| {
                    *failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.to_string());
                },
                None,
            )
            .map_err(|e| format!("the stream was refused: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::state::listen::ListenTuning;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// A fake output: opened, it counts; told to, it refuses or fails.
    struct Fake {
        failed: Arc<Mutex<Option<String>>>,
    }

    impl Playing for Fake {
        fn name(&self) -> &str {
            "the fake device, 2 channels"
        }
        fn failed(&self) -> Option<String> {
            self.failed.lock().unwrap().clone()
        }
    }

    struct Bench {
        opened: Arc<AtomicUsize>,
        refuse: Arc<AtomicBool>,
        failed: Arc<Mutex<Option<String>>>,
    }

    fn follower() -> (Follower, Bench) {
        let bench = Bench {
            opened: Arc::new(AtomicUsize::new(0)),
            refuse: Arc::new(AtomicBool::new(false)),
            failed: Arc::new(Mutex::new(None)),
        };
        let (opened, refuse, failed) = (
            Arc::clone(&bench.opened),
            Arc::clone(&bench.refuse),
            Arc::clone(&bench.failed),
        );
        let open: Opener = Box::new(move |_ring| {
            opened.fetch_add(1, Ordering::SeqCst);
            if refuse.load(Ordering::SeqCst) {
                return Err("the device is busy".to_string());
            }
            *failed.lock().unwrap() = None;
            Ok(Box::new(Fake {
                failed: Arc::clone(&failed),
            }) as Box<dyn Playing>)
        });
        (Follower::new(Arc::new(SoundRing::new()), open), bench)
    }

    fn listening(on: bool) -> Mutex<SdrMetrics> {
        let mut m = SdrMetrics::fixture();
        m.listen.tuning = on.then_some(ListenTuning {
            mode: ListenMode::Wfm,
            hz: 100_000_000,
            bandwidth_hz: 200_000.0,
            deemphasis: Deemphasis::Us50,
        });
        Mutex::new(m)
    }

    fn sink(state: &Mutex<SdrMetrics>) -> Option<Result<String, String>> {
        state.lock().unwrap().listen.sinks.get(SINK).cloned()
    }

    #[test]
    fn the_speakers_open_while_listening_and_close_after() {
        let (mut f, bench) = follower();
        let state = listening(false);
        let t = Instant::now();
        f.step(&state, t);
        assert_eq!(
            bench.opened.load(Ordering::SeqCst),
            0,
            "nothing listened to"
        );
        assert_eq!(sink(&state), None);
        state.lock().unwrap().listen.tuning = listening(true).into_inner().unwrap().listen.tuning;
        f.step(&state, t);
        f.step(&state, t);
        assert_eq!(bench.opened.load(Ordering::SeqCst), 1, "opened once");
        assert_eq!(sink(&state), Some(Ok("the fake device, 2 channels".into())));
        state.lock().unwrap().listen.tuning = None;
        f.step(&state, t);
        assert!(f.playing.is_none());
        assert_eq!(sink(&state), None);
    }

    #[test]
    fn a_refusal_is_said_and_tried_again_later() {
        let (mut f, bench) = follower();
        bench.refuse.store(true, Ordering::SeqCst);
        let state = listening(true);
        let t = Instant::now();
        f.step(&state, t);
        f.step(&state, t + RETRY / 2);
        assert_eq!(
            bench.opened.load(Ordering::SeqCst),
            1,
            "not tried again too soon"
        );
        assert_eq!(sink(&state), Some(Err("the device is busy".into())));
        bench.refuse.store(false, Ordering::SeqCst);
        f.step(&state, t + RETRY);
        assert_eq!(bench.opened.load(Ordering::SeqCst), 2);
        assert!(sink(&state).is_some_and(|s| s.is_ok()));
    }

    #[test]
    fn a_stream_that_fails_while_playing_is_closed_said_and_reopened() {
        let (mut f, bench) = follower();
        let state = listening(true);
        let t = Instant::now();
        f.step(&state, t);
        *bench.failed.lock().unwrap() = Some("the device was unplugged".into());
        f.step(&state, t);
        assert_eq!(
            sink(&state),
            Some(Err("the speakers stopped: the device was unplugged".into()))
        );
        f.step(&state, t + RETRY);
        assert_eq!(bench.opened.load(Ordering::SeqCst), 2);
        assert!(sink(&state).is_some_and(|s| s.is_ok()));
    }

    #[cfg(not(feature = "audio"))]
    #[test]
    fn a_build_without_sound_says_so() {
        let why = open(Arc::new(SoundRing::new())).err().unwrap();
        assert!(why.contains("without the audio feature"), "{why}");
    }
}

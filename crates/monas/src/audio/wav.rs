// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What is listened to, recorded: a WAV, and beside it a journal of what
//! the sound in it was.
//!
//! **The sound is the decoder's.** 48 kHz, 16-bit, left and right, before
//! the volume, as UDP sends it: a recording is for listening again or
//! decoding later, and a mute pressed while it ran is not a hole in it.
//!
//! **A WAV says nothing about its frequency, so a journal does.** The
//! `.jsonl` beside it has one line per event, each at the frame it happened:
//! where it started and who wrote it, every tuning (mode, listening
//! frequency, bandwidth and the radio's centre), every stretch the disk
//! could not take in time, and how it ended. A recording made across a
//! retune never claims one frequency for all of it.
//!
//! **A lost stretch keeps its time.** Sound the writer could not take is
//! written as silence of the same length and said in the journal, so a
//! frame number in the file is still the moment it was heard.
//!
//! **The header is rewritten once a second**, so a crash or a pulled cable
//! leaves a file that opens to its last second, and the WAV's own limit
//! (four gigabytes, about six hours) ends a recording with that said, never
//! with a header that wraps around.

use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::signal::listen::ring::RATE_HZ;
use crate::signal::listen::settings::Demodulation;
use crate::state::SdrMetrics;

/// The name the WAV goes by among the sinks.
pub const SINK: &str = "wav";
/// Bytes a frame takes: two 16-bit samples.
const FRAME_BYTES: u64 = 4;
/// The most data a WAV can say it holds: its sizes are 32-bit, and the
/// RIFF size counts the 36 header bytes after it too.
const MAX_DATA_BYTES: u64 = u32::MAX as u64 - 36;
/// How often the header, the journal and the state are brought up to date.
const REFRESH: Duration = Duration::from_secs(1);
/// Chunks the writer may fall behind before the worker counts them lost:
/// a few seconds of a slow disk.
const QUEUE: usize = 256;

/// The 44 bytes that open a 48 kHz 16-bit stereo WAV holding `data_bytes`.
pub fn header(data_bytes: u32) -> [u8; 44] {
    let rate = RATE_HZ as u32;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&2u16.to_le_bytes()); // channels
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * FRAME_BYTES as u32).to_le_bytes());
    h[32..34].copy_from_slice(&(FRAME_BYTES as u16).to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

/// What a stretch of sound was listened to as.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Label {
    pub mode: Demodulation,
    pub hz: u64,
    pub bandwidth_hz: f64,
    pub centre_hz: u64,
}

/// One line of the journal.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Mark {
    Start {
        frame: u64,
        unix_s: f64,
        recorder: String,
        radio: String,
        rate_hz: f64,
    },
    Tuning {
        frame: u64,
        #[serde(flatten)]
        label: Label,
    },
    Lost {
        frame: u64,
        frames: u64,
    },
    End {
        frame: u64,
        unix_s: f64,
        why: String,
    },
}

/// A stretch of sound on its way to the writer.
pub struct Chunk {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub label: Label,
    /// Frames the writer had no room for before this one.
    pub lost_before: u64,
}

/// Where the listening worker offers its sound while a recording runs.
#[derive(Default)]
pub struct SoundTap {
    inner: Mutex<TapInner>,
}

#[derive(Default)]
struct TapInner {
    tx: Option<crossbeam_channel::Sender<Chunk>>,
    lost: u64,
}

impl SoundTap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a recording takes the sound.
    pub fn armed(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tx
            .is_some()
    }

    /// The worker's next sound, never waiting: what the writer has no room
    /// for is counted, and said with the next stretch it takes.
    pub fn offer(&self, left: &[f32], right: &[f32], label: Label) {
        let mut t = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tx) = &t.tx else {
            return;
        };
        let chunk = Chunk {
            left: left.to_vec(),
            right: right.to_vec(),
            label,
            lost_before: t.lost,
        };
        match tx.try_send(chunk) {
            Ok(()) => t.lost = 0,
            Err(_) => t.lost += left.len() as u64,
        }
    }

    pub(crate) fn arm(&self, tx: crossbeam_channel::Sender<Chunk>) {
        let mut t = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        t.tx = Some(tx);
        t.lost = 0;
    }

    fn disarm(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).tx = None;
    }
}

/// The WAV and its journal, written: no thread, no clock, no state.
pub struct Wav<W: Write + Seek, J: Write> {
    data: W,
    journal: J,
    frames: u64,
    label: Option<Label>,
    bytes: Vec<u8>,
}

impl<W: Write + Seek, J: Write> Wav<W, J> {
    /// A recording into `data` and `journal`, opened with its start.
    pub fn new(mut data: W, journal: J, start: Mark) -> std::io::Result<Self> {
        data.write_all(&header(0))?;
        let mut wav = Self {
            data,
            journal,
            frames: 0,
            label: None,
            bytes: Vec::new(),
        };
        wav.mark(&start)?;
        Ok(wav)
    }

    /// Frames written so far.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    fn mark(&mut self, mark: &Mark) -> std::io::Result<()> {
        let line = serde_json::to_string(mark).map_err(std::io::Error::other)?;
        writeln!(self.journal, "{line}")
    }

    /// Room left for this many frames, under the WAV's limit.
    fn room(&self, frames: u64) -> bool {
        (self.frames + frames) * FRAME_BYTES <= MAX_DATA_BYTES
    }

    /// Take a stretch: its loss first, as silence, then its tuning when it
    /// changed, then its sound. False once the WAV's limit is reached.
    pub fn take(&mut self, chunk: &Chunk) -> std::io::Result<bool> {
        let n = chunk.left.len() as u64;
        if !self.room(chunk.lost_before + n) {
            return Ok(false);
        }
        if chunk.lost_before > 0 {
            self.mark(&Mark::Lost {
                frame: self.frames,
                frames: chunk.lost_before,
            })?;
            let silence = vec![0u8; (chunk.lost_before * FRAME_BYTES) as usize];
            self.data.write_all(&silence)?;
            self.frames += chunk.lost_before;
        }
        if self.label != Some(chunk.label) {
            self.label = Some(chunk.label);
            self.mark(&Mark::Tuning {
                frame: self.frames,
                label: chunk.label,
            })?;
        }
        crate::audio::udp::encode(&chunk.left, &chunk.right, true, &mut self.bytes);
        self.data.write_all(&self.bytes)?;
        self.frames += n;
        Ok(true)
    }

    /// Bring the header up to the frames written, and flush both files.
    pub fn refresh(&mut self) -> std::io::Result<()> {
        let at = self.data.stream_position()?;
        self.data.seek(SeekFrom::Start(0))?;
        self.data
            .write_all(&header((self.frames * FRAME_BYTES) as u32))?;
        self.data.seek(SeekFrom::Start(at))?;
        self.data.flush()?;
        self.journal.flush()
    }

    /// The last line, and the header as it ends.
    pub fn end(mut self, unix_s: f64, why: &str) -> std::io::Result<(W, J)> {
        let frame = self.frames;
        self.mark(&Mark::End {
            frame,
            unix_s,
            why: why.to_string(),
        })?;
        self.refresh()?;
        Ok((self.data, self.journal))
    }
}

/// A running WAV recording, as a front end holds it.
pub struct WavRecorder {
    tap: Arc<SoundTap>,
    stop: Arc<AtomicBool>,
    name: String,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl WavRecorder {
    /// Record what is listened to into `dir`, or say why not. `recorder` is
    /// the program writing it, as the journal names it.
    pub fn start(
        state: &Arc<Mutex<SdrMetrics>>,
        tap: &Arc<SoundTap>,
        dir: &Path,
        now_unix: f64,
        recorder: &str,
    ) -> Result<WavRecorder, String> {
        if tap.armed() {
            return Err("a sound recording is running already".to_string());
        }
        let radio = {
            let m = state.lock().unwrap_or_else(|e| e.into_inner());
            if m.listen.tuning.is_none() {
                return Err("nothing is listened to: send the listen command first".to_string());
            }
            format!("{} {}", m.system.board_name, m.system.serial)
        };
        let name = crate::export::destination::base_name("listen", now_unix.floor() as i64);
        let wav_path = dir.join(format!("{name}.wav"));
        let journal_path = dir.join(format!("{name}.jsonl"));
        let journal = crate::export::destination::create(&journal_path)?;
        let data = crate::export::destination::create(&wav_path)?;
        let wav = Wav::new(
            std::io::BufWriter::with_capacity(1 << 18, data),
            std::io::BufWriter::new(journal),
            Mark::Start {
                frame: 0,
                unix_s: now_unix,
                recorder: recorder.to_string(),
                radio,
                rate_hz: RATE_HZ,
            },
        )
        .map_err(|e| format!("cannot write {}: {e}", wav_path.display()))?;
        let (tx, rx) = crossbeam_channel::bounded(QUEUE);
        tap.arm(tx);
        let stop = Arc::new(AtomicBool::new(false));
        let writer = Writer {
            rx,
            stop: Arc::clone(&stop),
            state: Arc::clone(state),
            path: wav_path,
            name: name.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("wav-recorder".into())
            .spawn(move || writer.run(wav))
            .map_err(|e| {
                tap.disarm();
                format!("no thread for the recording: {e}")
            })?;
        Ok(WavRecorder {
            tap: Arc::clone(tap),
            stop,
            name,
            thread: Some(thread),
        })
    }

    /// Its name: the files are this with `.wav` and `.jsonl`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether it is still writing: false once it ended by itself (a full
    /// disk, the WAV's limit) or was stopped.
    pub fn running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Stop, write what was taken, and wait for the last write.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.tap.disarm();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for WavRecorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.tap.disarm();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The thread that owns the files.
struct Writer {
    rx: crossbeam_channel::Receiver<Chunk>,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<SdrMetrics>>,
    path: PathBuf,
    name: String,
}

type FileWav = Wav<std::io::BufWriter<std::fs::File>, std::io::BufWriter<std::fs::File>>;

impl Writer {
    fn run(self, mut wav: FileWav) {
        let mut refreshed = Instant::now();
        let mut why = "stopped".to_string();
        self.say(Ok(&wav));
        loop {
            match self.rx.recv_timeout(REFRESH) {
                Ok(chunk) => match wav.take(&chunk) {
                    Ok(true) => {}
                    Ok(false) => {
                        why = "the WAV format holds no more than 4 GB".to_string();
                        break;
                    }
                    Err(e) => {
                        why = format!("the disk refused the sound: {e}");
                        break;
                    }
                },
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            }
            if self.stop.load(Ordering::SeqCst) && self.rx.is_empty() {
                break;
            }
            if refreshed.elapsed() >= REFRESH {
                refreshed = Instant::now();
                if let Err(e) = wav.refresh() {
                    why = format!("the disk refused the header: {e}");
                    break;
                }
                self.say(Ok(&wav));
            }
        }
        let unix_s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let frames = wav.frames();
        let ended = wav.end(unix_s, &why);
        let mut m = self.state.lock().unwrap_or_else(|e| e.into_inner());
        m.listen.sinks.remove(SINK);
        m.push_log(match ended {
            Ok(_) => format!(
                "Sound: {} ended after {:.1} s ({why})",
                self.path.display(),
                frames as f64 / RATE_HZ
            ),
            Err(e) => format!("Sound: {} could not be finished: {e}", self.path.display()),
        });
    }

    fn say(&self, wav: Result<&FileWav, String>) {
        let line = wav.map(|w| format!("{}.wav, {:.0} s", self.name, w.frames() as f64 / RATE_HZ));
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .listen
            .sinks
            .insert(SINK.to_string(), line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn label(hz: u64) -> Label {
        Label {
            mode: Demodulation::Nfm,
            hz,
            bandwidth_hz: 12_500.0,
            centre_hz: 145_000_000,
        }
    }

    fn chunk(n: usize, hz: u64, lost_before: u64) -> Chunk {
        Chunk {
            left: (0..n).map(|i| i as f32 / n as f32).collect(),
            right: vec![-0.5; n],
            label: label(hz),
            lost_before,
        }
    }

    fn start() -> Mark {
        Mark::Start {
            frame: 0,
            unix_s: 1_795_000_000.0,
            recorder: "monasd test".into(),
            radio: "HackRF One 1234".into(),
            rate_hz: RATE_HZ,
        }
    }

    #[test]
    fn the_header_is_a_48_khz_16_bit_stereo_pcm_wav() {
        let h = header(4800);
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()), 36 + 4800);
        assert_eq!(&h[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([h[20], h[21]]), 1, "PCM");
        assert_eq!(u16::from_le_bytes([h[22], h[23]]), 2, "stereo");
        assert_eq!(u32::from_le_bytes(h[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(h[28..32].try_into().unwrap()), 192_000);
        assert_eq!(u16::from_le_bytes([h[32], h[33]]), 4);
        assert_eq!(u16::from_le_bytes([h[34], h[35]]), 16);
        assert_eq!(&h[36..40], b"data");
        assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()), 4800);
    }

    /// The file holds every frame and every lost one as silence, its header
    /// says so, and the journal places each tuning and loss at its frame.
    #[test]
    fn a_recording_keeps_its_time_and_says_each_tuning_and_loss() {
        let mut wav = Wav::new(Cursor::new(Vec::new()), Vec::new(), start()).unwrap();
        wav.take(&chunk(480, 145_500_000, 0)).unwrap();
        wav.take(&chunk(480, 145_500_000, 0)).unwrap();
        wav.take(&chunk(480, 145_600_000, 96)).unwrap();
        let (data, journal) = wav.end(1_795_000_001.0, "stopped").unwrap();
        let data = data.into_inner();
        let frames = 3 * 480 + 96;
        assert_eq!(data.len(), 44 + 4 * frames);
        assert_eq!(&data[..44], &header(4 * frames as u32));
        // The lost stretch is silence, where it fell.
        let lost = &data[44 + 4 * 960..44 + 4 * (960 + 96)];
        assert!(lost.iter().all(|&b| b == 0));
        let lines: Vec<serde_json::Value> = String::from_utf8(journal)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let events: Vec<(&str, u64)> = lines
            .iter()
            .map(|l| (l["event"].as_str().unwrap(), l["frame"].as_u64().unwrap()))
            .collect();
        assert_eq!(
            events,
            [
                ("start", 0),
                ("tuning", 0),
                ("lost", 960),
                ("tuning", 1056),
                ("end", 1536)
            ]
        );
        assert_eq!(lines[1]["hz"], 145_500_000);
        assert_eq!(lines[1]["mode"], "nfm");
        assert_eq!(lines[1]["centre_hz"], 145_000_000);
        assert_eq!(lines[2]["frames"], 96);
        assert_eq!(lines[3]["hz"], 145_600_000);
        assert_eq!(lines[4]["why"], "stopped");
    }

    #[test]
    fn the_wav_limit_ends_a_recording_rather_than_wrapping_its_header() {
        let mut wav = Wav::new(Cursor::new(Vec::new()), Vec::new(), start()).unwrap();
        wav.frames = MAX_DATA_BYTES / FRAME_BYTES - 10;
        assert!(!wav.take(&chunk(11, 1, 0)).unwrap(), "past the limit");
        assert!(wav.take(&chunk(10, 1, 0)).unwrap(), "up to the limit");
    }

    #[test]
    fn a_tap_never_waits_and_counts_what_the_writer_had_no_room_for() {
        let tap = SoundTap::new();
        tap.offer(&[0.0; 10], &[0.0; 10], label(1));
        assert!(!tap.armed(), "nothing is taken while no recording runs");
        let (tx, rx) = crossbeam_channel::bounded(1);
        tap.arm(tx);
        tap.offer(&[0.0; 10], &[0.0; 10], label(1));
        tap.offer(&[0.0; 7], &[0.0; 7], label(1));
        tap.offer(&[0.0; 5], &[0.0; 5], label(1));
        assert_eq!(rx.try_recv().unwrap().lost_before, 0);
        tap.offer(&[0.0; 3], &[0.0; 3], label(1));
        let next = rx.try_recv().unwrap();
        assert_eq!((next.lost_before, next.left.len()), (12, 3));
    }

    #[test]
    fn a_recording_on_disk_opens_and_matches_its_header() {
        let dir = std::env::temp_dir().join(format!("monas-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = SdrMetrics::fixture();
        let state0 = {
            m.listen.tuning = Some(crate::state::listen::ListenTuning {
                mode: crate::signal::listen::ListenMode::Nfm,
                hz: 145_500_000,
                bandwidth_hz: 12_500.0,
                deemphasis: crate::signal::listen::Deemphasis::Us50,
            });
            Arc::new(Mutex::new(m))
        };
        let tap = Arc::new(SoundTap::new());
        let rec = WavRecorder::start(&state0, &tap, &dir, 1_795_000_000.0, "test").unwrap();
        assert!(rec.running());
        let name = rec.name().to_string();
        for _ in 0..10 {
            tap.offer(&[0.25; 960], &[-0.25; 960], label(145_500_000));
        }
        rec.stop();
        assert!(!tap.armed());
        let data = std::fs::read(dir.join(format!("{name}.wav"))).unwrap();
        assert_eq!(data.len(), 44 + 4 * 9600);
        assert_eq!(&data[..44], &header(4 * 9600));
        let journal = std::fs::read_to_string(dir.join(format!("{name}.jsonl"))).unwrap();
        assert!(journal
            .lines()
            .last()
            .unwrap()
            .contains("\"event\":\"end\""));
        assert!(!state0.lock().unwrap().listen.sinks.contains_key(SINK));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_listened_to_is_not_recorded() {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        let why = WavRecorder::start(
            &state,
            &Arc::new(SoundTap::new()),
            &std::env::temp_dir(),
            0.0,
            "test",
        )
        .err()
        .unwrap();
        assert!(why.contains("send the listen command"), "{why}");
    }
}

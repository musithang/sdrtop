// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The sound over TCP, to as many clients as connect, in the format UDP
//! sends: 48 kHz, signed 16-bit little-endian, mono or left and right
//! interleaved, the sound before the volume.
//!
//! **A slow client never stalls anything.** Each client has its own thread
//! and, in front of it, a queue of [`QUEUE`] stretches. The worker hands
//! every client the next stretch without waiting; a client whose queue is
//! full loses that stretch, and it is counted against it. So a client on a
//! bad link hears gaps, the worker and every other client hear nothing of
//! it, and the sinks say how much each lost.
//!
//! **Loopback unless told otherwise.** Sound on a network port is anyone's
//! who can reach it, so the default address is this machine's own.

use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use super::udp::encode;

/// Where the sound is served unless told otherwise: this machine only, one
/// port above gqrx's UDP.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:7356";
/// Stretches a client may fall behind before it starts losing them: at a
/// radio's usual blocks, a second or two.
pub const QUEUE: usize = 32;
/// How long the listener waits between looks at whether it should stop.
const ACCEPT_POLL: Duration = Duration::from_millis(50);
/// How long a client may refuse to take anything before it is let go: a
/// client gone without hanging up must not keep a thread forever.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// Where to serve, and in how many channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TcpTarget {
    pub listen: SocketAddr,
    pub stereo: bool,
}

impl TcpTarget {
    /// The address `listen` names (loopback port 7356 when left out), or
    /// why it names none.
    pub fn parse(listen: Option<&str>, stereo: bool) -> Result<TcpTarget, String> {
        let at = listen.unwrap_or(DEFAULT_LISTEN);
        let listen: SocketAddr = at
            .parse()
            .map_err(|_| format!("{at} is not an address and port, such as {DEFAULT_LISTEN}"))?;
        Ok(TcpTarget { listen, stereo })
    }

    /// The server as the sinks name it, with its clients.
    pub fn words(&self, clients: usize, lost: u64) -> String {
        let lost = match lost {
            0 => String::new(),
            n => format!("; {n} stretches lost to slow clients"),
        };
        format!(
            "{}, {} 16-bit at 48 kHz, {clients} client{}{lost}",
            self.listen,
            if self.stereo { "stereo" } else { "mono" },
            if clients == 1 { "" } else { "s" }
        )
    }
}

/// One connected client: its queue, and what it lost.
struct Client {
    tx: crossbeam_channel::Sender<Arc<Vec<u8>>>,
    lost: u64,
    gone: Arc<AtomicBool>,
}

/// A listening socket and its clients.
pub struct TcpSink {
    target: TcpTarget,
    clients: Arc<Mutex<Vec<Client>>>,
    stop: Arc<AtomicBool>,
    accept: Option<std::thread::JoinHandle<()>>,
    bytes: Vec<u8>,
    /// Stretches lost to slow clients, over every client there has been.
    lost: Arc<AtomicU64>,
}

impl TcpSink {
    /// Serve at `target`, or why not: an address taken, or not this
    /// machine's.
    pub fn open(target: TcpTarget) -> Result<TcpSink, String> {
        let listener = TcpListener::bind(target.listen)
            .map_err(|e| format!("cannot serve the sound on {}: {e}", target.listen))?;
        listener.set_nonblocking(true).map_err(|e| {
            format!(
                "the listener on {} would not stop blocking: {e}",
                target.listen
            )
        })?;
        let clients: Arc<Mutex<Vec<Client>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let accept = {
            let (clients, stop) = (Arc::clone(&clients), Arc::clone(&stop));
            std::thread::Builder::new()
                .name("sound-tcp".into())
                .spawn(move || accept(listener, clients, stop))
                .map_err(|e| format!("no thread for the sound server: {e}"))?
        };
        Ok(TcpSink {
            target,
            clients,
            stop,
            accept: Some(accept),
            bytes: Vec::new(),
            lost: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn target(&self) -> TcpTarget {
        self.target
    }

    /// The address it listens on.
    pub fn local(&self) -> SocketAddr {
        self.target.listen
    }

    /// Clients connected now, and stretches lost to slow ones so far.
    pub fn clients(&self) -> (usize, u64) {
        let n = self.clients.lock().unwrap_or_else(|e| e.into_inner()).len();
        (n, self.lost.load(Ordering::Relaxed))
    }

    /// Hand every client the next sound, never waiting.
    pub fn send(&mut self, left: &[f32], right: &[f32]) {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|c| !c.gone.load(Ordering::Relaxed));
        if clients.is_empty() {
            return;
        }
        encode(left, right, self.target.stereo, &mut self.bytes);
        let stretch = Arc::new(self.bytes.clone());
        for c in clients.iter_mut() {
            if c.tx.try_send(Arc::clone(&stretch)).is_err() {
                c.lost += 1;
                self.lost.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

impl Drop for TcpSink {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Each client's thread ends when its queue's sender is gone.
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
    }
}

/// Take clients until told to stop, each with its queue and thread.
fn accept(listener: TcpListener, clients: Arc<Mutex<Vec<Client>>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let (tx, rx) = crossbeam_channel::bounded(QUEUE);
                let gone = Arc::new(AtomicBool::new(false));
                let leaving = Arc::clone(&gone);
                let spawned = std::thread::Builder::new()
                    .name("sound-tcp-client".into())
                    .spawn(move || serve(stream, rx, leaving));
                if spawned.is_ok() {
                    clients
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(Client { tx, lost: 0, gone });
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(_) => std::thread::sleep(ACCEPT_POLL),
        }
    }
}

/// Write one client's stretches as they come, until it hangs up or the
/// server stops.
fn serve(
    mut stream: TcpStream,
    rx: crossbeam_channel::Receiver<Arc<Vec<u8>>>,
    gone: Arc<AtomicBool>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    while let Ok(stretch) = rx.recv() {
        if stream.write_all(&stretch).is_err() {
            break;
        }
    }
    gone.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::Instant;

    /// A sink on a free loopback port.
    fn sink(stereo: bool) -> TcpSink {
        // Port 0 cannot be told to a client, so a free port is found first.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        TcpSink::open(TcpTarget {
            listen: format!("127.0.0.1:{port}").parse().unwrap(),
            stereo,
        })
        .unwrap()
    }

    /// A client, returned once the sink has taken it: until then a stretch
    /// sent goes to the others only, and this one never sees it.
    ///
    /// Waiting for "any client" (and then a fixed while) was a guess that
    /// held for the first client only: the second found the first already
    /// counted, and on a slow machine missed the first stretches sent.
    fn connect(s: &TcpSink) -> TcpStream {
        let before = s.clients().0;
        let c = TcpStream::connect(s.local()).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let t = Instant::now();
        while s.clients().0 <= before {
            std::thread::sleep(Duration::from_millis(5));
            if t.elapsed() > Duration::from_secs(5) {
                panic!("never accepted");
            }
        }
        c
    }

    #[test]
    fn an_address_and_port_or_loopback_7356() {
        let t = TcpTarget::parse(None, false).unwrap();
        assert_eq!(t.listen, "127.0.0.1:7356".parse().unwrap());
        assert!(TcpTarget::parse(Some("everywhere"), false)
            .unwrap_err()
            .contains("not an address and port"));
        assert_eq!(
            t.words(1, 0),
            "127.0.0.1:7356, mono 16-bit at 48 kHz, 1 client"
        );
    }

    #[test]
    fn a_client_receives_exactly_the_samples_sent() {
        let mut s = sink(true);
        let mut c = connect(&s);
        let left: Vec<f32> = (0..4800).map(|i| (i as f32 / 300.0).sin() * 0.5).collect();
        let right: Vec<f32> = left.iter().map(|x| -x).collect();
        for (l, r) in left.chunks(960).zip(right.chunks(960)) {
            s.send(l, r);
        }
        let mut want = Vec::new();
        encode(&left, &right, true, &mut want);
        let mut got = vec![0u8; want.len()];
        c.read_exact(&mut got).unwrap();
        assert_eq!(got, want);
        assert_eq!(s.clients(), (1, 0));
    }

    /// A client that never reads fills its socket and then its queue, and
    /// from then on loses stretches; the worker's sends stay instant and a
    /// client that reads gets every byte.
    #[test]
    fn a_slow_client_loses_its_own_stretches_and_stalls_nobody() {
        let mut s = sink(false);
        let _slow = connect(&s);
        let mut fast = connect(&s);
        let read = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reader = {
            let read = Arc::clone(&read);
            std::thread::spawn(move || {
                let mut buf = [0u8; 65536];
                while let Ok(n) = fast.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    read.fetch_add(n, Ordering::Relaxed);
                }
                read.load(Ordering::Relaxed)
            })
        };
        // Large enough that the never-reading client's socket buffers,
        // megabytes on loopback, fill well before the end.
        let stretch = vec![0.25f32; 48_000];
        let bytes = 48_000 * 2;
        let stretches = 400;
        let mut slowest = Duration::ZERO;
        for sent in 0..stretches {
            // The reading client is never left more than half its queue
            // behind: paced by what it has read, not by a clock, so a slow
            // test machine cannot make the reader the client that loses.
            let behind = Instant::now();
            while sent * bytes > read.load(Ordering::Relaxed) + QUEUE / 2 * bytes {
                assert!(
                    behind.elapsed() < Duration::from_secs(10),
                    "the reading client stopped reading"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            let t = Instant::now();
            s.send(&stretch, &stretch);
            slowest = slowest.max(t.elapsed());
        }
        // A send that waited for the slow client would wait until it is let
        // go, seconds; a busy machine alone can take tens of milliseconds.
        assert!(slowest < Duration::from_secs(1), "a send took {slowest:?}");
        let (clients, lost) = s.clients();
        assert_eq!(clients, 2);
        assert!(lost > 0, "the client that never reads lost nothing");
        assert!(
            lost < stretches as u64,
            "lost {lost}: the reading client lost too"
        );
        drop(s);
        assert_eq!(
            reader.join().unwrap(),
            stretches * 48_000 * 2,
            "the reading client lost bytes"
        );
    }

    #[test]
    fn a_client_that_hangs_up_is_let_go() {
        let mut s = sink(false);
        let c = connect(&s);
        drop(c);
        let t = Instant::now();
        while s.clients().0 > 0 && t.elapsed() < Duration::from_secs(2) {
            s.send(&[0.0; 960], &[0.0; 960]);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(s.clients().0, 0);
    }

    #[test]
    fn an_address_already_taken_is_refused_with_why() {
        let s = sink(false);
        let why = TcpSink::open(s.target()).err().unwrap();
        assert!(
            why.starts_with("cannot serve the sound on 127.0.0.1:"),
            "{why}"
        );
    }
}

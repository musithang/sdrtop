// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The sound as UDP datagrams, in gqrx's format, so the decoders that take
//! gqrx's take ours as they are: multimon-ng, dsd, direwolf, or `aplay`
//! behind `nc -lu 7355`.
//!
//! **The format.** 48 kHz, signed 16-bit little-endian, mono unless stereo
//! is asked for, then left and right interleaved. The channel count is a
//! setting, not the broadcast's pilot: a receiver reading a raw stream
//! cannot follow a stream that changes its shape halfway.
//!
//! **What is sent is the sound before the volume.** The volume and the mute
//! are for whoever listens through the speakers; a decoder wants the signal
//! as the squelch let it through, at full scale.
//!
//! **Sent as made, at the radio's pace.** A datagram nobody receives is lost
//! by the network, not counted here: UDP cannot know. A socket too full to
//! take one more drops it, and that is counted.

use std::net::{SocketAddr, UdpSocket};

use serde::Serialize;

/// Where gqrx sends, and so where every tool that reads gqrx listens.
pub const DEFAULT_TO: &str = "127.0.0.1:7355";
/// The largest datagram, bytes: under an Ethernet frame's payload, so a
/// datagram crosses a network unfragmented, and a whole number of frames.
pub const MAX_DATAGRAM: usize = 1400;

/// Where to send, and in how many channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UdpTarget {
    pub to: SocketAddr,
    pub stereo: bool,
}

impl UdpTarget {
    /// The target `to` names (`host:port`, gqrx's when left out), or why it
    /// names none.
    pub fn parse(to: Option<&str>, stereo: bool) -> Result<UdpTarget, String> {
        let to = to.unwrap_or(DEFAULT_TO);
        let to: SocketAddr = to
            .parse()
            .map_err(|_| format!("{to} is not an address and port, such as {DEFAULT_TO}"))?;
        Ok(UdpTarget { to, stereo })
    }

    /// The target as the sinks name it.
    pub fn words(&self) -> String {
        format!(
            "{}, {} 16-bit at 48 kHz",
            self.to,
            if self.stereo { "stereo" } else { "mono" }
        )
    }
}

/// `left` and `right` as gqrx's bytes: mono, their mean; stereo,
/// interleaved. Each sample held at full scale.
pub fn encode(left: &[f32], right: &[f32], stereo: bool, out: &mut Vec<u8>) {
    out.clear();
    let pcm = |x: f32| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes();
    for (&l, &r) in left.iter().zip(right) {
        if stereo {
            out.extend_from_slice(&pcm(l));
            out.extend_from_slice(&pcm(r));
        } else {
            out.extend_from_slice(&pcm(0.5 * (l + r)));
        }
    }
}

/// A socket sending to one target.
pub struct UdpSink {
    target: UdpTarget,
    socket: UdpSocket,
    bytes: Vec<u8>,
    /// Datagrams the socket had no room for.
    pub dropped: u64,
}

impl UdpSink {
    /// A socket for `target`, or why there is none.
    pub fn open(target: UdpTarget) -> Result<UdpSink, String> {
        let any: SocketAddr = if target.to.is_ipv6() {
            "[::]:0".parse().expect("an address")
        } else {
            "0.0.0.0:0".parse().expect("an address")
        };
        let socket =
            UdpSocket::bind(any).map_err(|e| format!("no socket to send to {}: {e}", target.to))?;
        socket
            .set_nonblocking(true)
            .map_err(|e| format!("the socket to {} would not stop blocking: {e}", target.to))?;
        Ok(UdpSink {
            target,
            socket,
            bytes: Vec::new(),
            dropped: 0,
        })
    }

    pub fn target(&self) -> UdpTarget {
        self.target
    }

    /// Send the next sound, in datagrams of at most [`MAX_DATAGRAM`] bytes.
    pub fn send(&mut self, left: &[f32], right: &[f32]) {
        encode(left, right, self.target.stereo, &mut self.bytes);
        let frame = if self.target.stereo { 4 } else { 2 };
        for datagram in self.bytes.chunks(MAX_DATAGRAM - MAX_DATAGRAM % frame) {
            if self.socket.send_to(datagram, self.target.to).is_err() {
                self.dropped += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn mono_is_the_mean_and_stereo_is_interleaved_little_endian() {
        let mut out = Vec::new();
        encode(&[0.5, -1.5], &[0.25, -1.0], false, &mut out);
        assert_eq!(out, [0x00, 0x30, 0x01, 0x80].to_vec(), "12288 and -32767");
        encode(&[1.0], &[-0.5], true, &mut out);
        assert_eq!(out, [0xff, 0x7f, 0x00, 0xc0].to_vec(), "32767 and -16384");
    }

    #[test]
    fn a_target_is_an_address_and_port_or_gqrxs() {
        assert_eq!(
            UdpTarget::parse(None, false).unwrap().to,
            "127.0.0.1:7355".parse().unwrap()
        );
        assert!(UdpTarget::parse(Some("[::1]:9000"), true)
            .unwrap()
            .to
            .is_ipv6());
        let why = UdpTarget::parse(Some("localhost"), false).unwrap_err();
        assert!(why.contains("not an address and port"), "{why}");
    }

    #[test]
    fn a_listener_receives_every_sample_in_whole_frames() {
        let listener = UdpSocket::bind("127.0.0.1:0").unwrap();
        listener
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let target = UdpTarget {
            to: listener.local_addr().unwrap(),
            stereo: true,
        };
        let mut sink = UdpSink::open(target).unwrap();
        let left: Vec<f32> = (0..1000).map(|i| i as f32 / 2000.0).collect();
        let right: Vec<f32> = left.iter().map(|x| -x).collect();
        sink.send(&left, &right);
        let mut got = Vec::new();
        let mut buf = [0u8; 2048];
        while got.len() < 4000 {
            let n = listener.recv(&mut buf).unwrap();
            assert!(
                n <= MAX_DATAGRAM && n.is_multiple_of(4),
                "a datagram of {n} bytes"
            );
            got.extend_from_slice(&buf[..n]);
        }
        let mut want = Vec::new();
        encode(&left, &right, true, &mut want);
        assert_eq!(got, want);
        assert_eq!(sink.dropped, 0);
    }
}

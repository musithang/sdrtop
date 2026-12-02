// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Where the sound goes: the listening worker's ring, played.
//!
//! A sink pulls stereo frames at 48 kHz from the ring
//! ([`crate::signal::listen::SoundRing`]) at its own clock's pace; the worker
//! follows that clock. A sink never pushes back on the worker and never
//! blocks it.
//!
//! - `layout`: which of a device's offered formats to play in, and the
//!   ring's stereo spread over its channels. Plain data, so it is tested
//!   with no sound device at all.
//! - `speakers`: the system's default output, opened while something is
//!   listened to and closed when nothing is. Through cpal, behind the
//!   `audio` feature; a build without it says so where the sink is named.
//! - `udp`: the sound as gqrx sends it, for the decoders that read gqrx.
//!   Sent by the listening worker as it makes the sound, at the radio's
//!   pace, since a socket has no clock to follow.
//! - `tcp`: the same bytes to every client that connects, each behind a
//!   queue of its own, so a slow one loses its own sound and stalls nobody.
//! - `wav`: the same sound into a WAV, with a journal of what it was
//!   listened to as, written on a thread of its own so a slow disk never
//!   holds the worker.

pub mod layout;
pub mod speakers;
pub mod tcp;
pub mod udp;
pub mod wav;

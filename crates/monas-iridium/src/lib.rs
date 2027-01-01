// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What the Iridium satellites say to everybody: their ring calls, from the
//! samples of the one channel all of them call on (1626.270833 MHz), and their
//! broadcasts, each beam's on a sub-band its ring calls name.
//!
//! - [`receiver`]: the stream, block by block, and what was heard in it.
//! - `sync`: a burst found by the tone it opens with, and measured.
//! - `decode`: a frame's symbols read softly, with what they are believed to be
//!   used to measure the burst again.
//! - [`code`]: the block code, (32,21).
//! - [`call`], [`broadcast`]: the fields.
//!
//! **It stops where a frame stops being for everybody.** A ring call
//! goes on, after its first 48 symbols, with the numbers of the telephones
//! being called. A broadcast goes on, after 67, with answers to single telephones.
//! Those symbols are never demodulated, and no type here has a place for them.
//!
//! No radio, no clock, no lock, no thread. The layout of the frame was read
//! from iridium-toolkit's `bitsparser.py` and gr-iridium (Sec and schneider)
//! and checked on 20 000 calls of a published recording; no code is theirs. The
//! broadcast's was checked on the bits of two frames another project had heard:
//! no recording of one was to be had, so its receiver is tried on made-up ones.

pub mod broadcast;
pub mod call;
pub mod code;
mod decode;
mod list;
pub mod receiver;
mod sync;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use broadcast::{sub_band_hz, Broadcast, Says};
pub use call::{Position, RingCall};
pub use receiver::{Evidence, Heard, Message, Receiver, Search, SearchError, Stats, Unread};

/// Symbols a second.
pub const SYMBOL_RATE_HZ: f64 = 25_000.0;
/// Samples a symbol at the rate the receiver takes.
pub const SAMPLES_PER_SYMBOL: usize = 10;
/// The one rate the receiver takes.
pub const RATE_HZ: f64 = SYMBOL_RATE_HZ * SAMPLES_PER_SYMBOL as f64;
/// The channel every satellite calls on.
pub const RING_CHANNEL_HZ: f64 = 1_626_270_833.0;

/// The unmodulated symbols before the word.
pub(crate) const TONE: usize = 64;
/// The word that marks a frame sent by a satellite, in quarter turns.
pub(crate) const WORD: [u8; 12] = [0, 2, 2, 2, 2, 0, 0, 0, 2, 0, 0, 2];
/// What is known before a call is read: the tone and the word.
pub(crate) const HEAD: usize = TONE + WORD.len();
/// The symbols that carry the call's three blocks.
pub(crate) const CALL: usize = 48;
/// All the symbols of a ring call this crate looks at.
pub(crate) const ALL: usize = HEAD + CALL;

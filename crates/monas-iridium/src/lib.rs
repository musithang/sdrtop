// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ring calls of the Iridium satellites, from the samples of their channel
//! (1626.270833 MHz) to what each satellite says of itself.
//!
//! - [`receiver`]: the stream, block by block, and what was heard in it.
//! - `sync`: a burst found by the tone it opens with, and measured.
//! - `decode`: 48 symbols read softly, with what they are believed to be
//!   used to measure the burst again.
//! - [`code`]: the block code, (32,21).
//! - [`call`]: the fields.
//!
//! **It stops where the call stops being about the satellite.** A ring call
//! goes on, after its first 48 symbols, with the numbers of the telephones
//! being called. Those symbols are never demodulated, and no type here has a
//! place for them.
//!
//! No radio, no clock, no lock, no thread. The layout of the frame was read
//! from iridium-toolkit's `bitsparser.py` and gr-iridium (Sec and schneider)
//! and checked on 20 000 calls of a published recording; no code is theirs.

pub mod call;
pub mod code;
mod decode;
mod list;
pub mod receiver;
mod sync;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use call::{Position, RingCall};
pub use receiver::{Evidence, Heard, Receiver, Search, SearchError, Stats};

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
/// All the symbols this crate looks at.
pub(crate) const ALL: usize = HEAD + CALL;

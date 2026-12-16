// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Listening: a channel of the radio's stream, demodulated into sound and
//! handed to whatever plays it.
//!
//! The signal processing is `monas_demod::listen`'s, re-exported here. What
//! lives in the engine is what needs the state and a thread:
//!
//! - `worker`: blocks off the feed, through the chain, into the ring.
//! - `ring`: the sound waiting for its sink, with a target latency, and what
//!   ran short or over.
//! - `settings`: what the commands ask of it, and whether it can be done.
//! - `bands`: the bands a listener starts from, each grid from its source.
//! - `clock`: the sink's clock as the ring's fill shows it, followed in parts
//!   per million, so two clocks that never agree make no glitch.

pub mod bands;
pub mod clock;
pub mod ring;
pub mod settings;
pub mod worker;

pub use monas_demod::listen::*;

/// The menu section the Listen screen is filed under, by the name the
/// layouts use.
pub const SECTION: &str = "listen";
pub use ring::SoundRing;
pub use worker::ListenWorker;

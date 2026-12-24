// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SAME, Specific Area Message Encoding: the header NOAA Weather Radio sends
//! as a burst of tones before a warning, saying what it is, for which
//! counties, for how long and from whom. Written from 47 CFR 11.31 and the
//! National Weather Service's instruction NWSI 10-1712, with no library.
//!
//! - [`event`]: what the three letters of an event and an originator mean.
//! - [`header`]: a header's text to its fields, or refused.
//! - [`receive`]: a channel's sound to the headers and ends of message in it,
//!   the three copies of each weighed against one another.
//!
//! **There is no checksum.** A header is sent three times and nothing else
//! guards it, so a message says how many copies were heard and how many said
//! the same ([`receive::Copies`]), and one that could not be read is
//! reported as heard and not read, never guessed at.

// The documentation is its developers', so a public item's comment may
// point at the private one that explains it. rustdoc still resolves every
// such link, and a broken one fails the doc build as it always did.
#![allow(rustdoc::private_intra_doc_links)]

#[cfg(test)]
mod conformance;
pub mod event;
pub mod header;
pub mod receive;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

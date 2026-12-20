// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! ADS-B in the engine: the 1090 MHz decoder (`monas_adsb`, every part of it
//! named here), the worker that runs it on the radio's stream and
//! publishes what it heard, and the section of the screen whose being shown turns its
//! feed on.

pub use monas_adsb::*;

pub mod worker;

/// The menu section the ADS-B views are filed under: the one whose being on
/// screen turns the ADS-B feed on.
pub const SECTION: &str = "adsb";

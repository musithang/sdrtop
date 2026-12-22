// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! 802.11b: the DSSS and HR/DSSS PHY (IEEE 802.11-2024, clauses 15 and
//! 16): a frame found, its rate and length read, its airtime exact; its
//! DATA at 1 and 2 Mb/s, checked, and the network a beacon names.

pub mod beacon;
pub mod chips;
pub mod header;
pub mod path;
pub mod payload;
pub mod receive;
#[cfg(test)]
mod replay;
#[cfg(any(test, feature = "testing"))]
pub mod transmit;

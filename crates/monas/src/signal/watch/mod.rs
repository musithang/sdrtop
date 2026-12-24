// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Watching a band whole: the measuring and the deciding are
//! `monas_demod::watch`'s, re-exported here; what lives in the engine is
//! the worker that runs them on the radio's stream and moves the listener.

mod alerts;
pub mod worker;

pub use monas_demod::watch::*;
pub use worker::WatchWorker;

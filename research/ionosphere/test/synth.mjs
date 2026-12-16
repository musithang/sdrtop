// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// A made-up dawn, shaped like a recording, for the tests and for looking at
// the page with something moving on it. It is not a measurement: every
// number in it is invented, and its `recorded` field says so.
//
//   node test/synth.mjs OUT.json [HOURS]
//
// RWM 9996 kHz and the 10 MHz carrier, a window every 5 s from 03:30 UTC on
// 2026-11-27, heard at JN97: RWM swings positive around the F layer's
// sunrise over the path and a weaker second line splits off it; both
// carriers share one slow oscillator drift, which the differential leaves
// out; and 10 MHz fades in and out.
import fs from "fs";

export function synth(hours = 3.5, seed = 7) {
  let s = seed;
  const rand = () => (s = (s * 1103515245 + 12345) % 2147483648) / 2147483648;
  const gauss = () => Math.sqrt(-2 * Math.log(rand() + 1e-12)) * Math.cos(2 * Math.PI * rand());
  const t0 = Date.UTC(2026, 10, 27, 3, 30, 0), hop = 5, bin = 0.1, keep = 6, n = Math.round(hours * 3600 / hop);
  const sunrise = Date.UTC(2026, 10, 27, 5, 12);              // about when 300 km above the path is sunlit
  const rows = [], differential = [];
  for (let k = 0; k < n; k++) {
    const seq = 3 + k, at = t0 + k * hop * 1000, m = (at - sunrise) / 60000;
    const drift = 0.15 * k / n + 0.02 * Math.sin(k / 90);
    const iono = 0.95 * Math.exp(-(((m - 8) / 16) ** 2)) - 0.25 * Math.exp(-(((m - 40) / 22) ** 2)) + 0.04 * Math.sin(k / 23);
    const lines = [
      [{ hz: iono + drift - 0.05, db: 26 }, { hz: iono * 0.55 + drift + 0.25, db: m > -10 && m < 45 ? 14 : 0 }],
      [{ hz: 0.12 * Math.sin(k / 140) + drift + 0.2, db: 13 + 9 * Math.sin(k / 70) }],
    ];
    const vals = [];
    lines.forEach((ls, carrier) => {
      const bins = [];
      for (let i = 0; i < 2 * keep / bin; i++) {
        const hz = -keep + (i + 0.5) * bin;
        let db = 2.5 * gauss();
        for (const l of ls) db = Math.max(db, l.db * Math.exp(-(((hz - l.hz) / 0.07) ** 2)) + gauss());
        bins.push(Math.round(db * 10) / 10);
      }
      const main = ls[0], ok = main.db > 11.6;
      const v = ok ? { hz: main.hz + 0.003 * gauss(), sigma_hz: 0.003 + 0.002 * rand() } : null;
      vals.push(v);
      rows.push({ carrier, seq, at_unix_ms: at, window_s: 10, bin_hz: bin, start_hz: -keep, bins_db: bins,
        line: v ? { value: v } : { absent: `no line above the noise: the strongest stands ${main.db.toFixed(1)} dB over it, under the 11.6 dB a line needs` },
        snr_db: main.db, feed_loss: false });
    });
    differential.push({ seq, at_unix_ms: at, fi_hz: 10000000,
      line: vals[0] && vals[1] ? { value: { hz: vals[1].hz - vals[0].hz, sigma_hz: Math.hypot(vals[0].sigma_hz, vals[1].sigma_hz) } }
                               : { absent: vals[0] ? "second carrier: no line above the noise" : "first carrier: no line above the noise" } });
  }
  return {
    recorded: "nowhere: a made-up dawn for the tests (test/synth.mjs)",
    relative_to: "each carrier's nominal frequency as received through our oscillator, whose error is in every carrier's rows and cancels only in the differential",
    carriers: [9996000, 10000000].map(hz => ({ hz, span_hz: 25, resolution_hz: 0.1, refused: null, discarded: 0 })),
    rows, differential, receiver: { locator: "JN97", city: "Made-up" }, kept_hz: keep,
  };
}

if (process.argv[1] && process.argv[1].endsWith("synth.mjs") && process.argv[2])
  fs.writeFileSync(process.argv[2], JSON.stringify(synth(+process.argv[3] || 3.5)));

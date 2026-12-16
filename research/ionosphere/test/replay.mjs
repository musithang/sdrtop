// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The page's own script, run in node against a recording served as
// /v1/doppler?since=N would serve it: a window every 5 s, `since` honoured,
// one slow poll the server answers with `missed`. Then the sun, the
// locator, a station chosen, and the recording played back. Prints PASS or
// FAIL.
//
//   node test/replay.mjs index.html fixture.json
import fs from "fs";
import { synth } from "./synth.mjs";

const [, , html, fixturePath] = process.argv;
const src = fs.readFileSync(html, "utf8").split("<script>")[1].split("</script>")[0];
const fail = [];
const check = (ok, what) => { if (!ok) fail.push(what); };

// ---- A browser, as little of one as the script needs ----
const stub = new Proxy(function () {}, { get: (t, k) => (k === Symbol.toPrimitive ? () => 0 : k === "width" ? 100 : stub), apply: () => stub, set: () => true });
const el = () => ({ style: { setProperty() {}, display: "" }, classList: { toggle() {} }, dataset: {}, textContent: "", innerHTML: "",
  appendChild() {}, getContext: () => stub, width: 0, height: 0 });
const els = {};
let now = 0, search = "";
function browser() {
  for (const k of Object.keys(els)) delete els[k];
  globalThis.document = { getElementById: id => (els[id] ??= el()), createElement: () => el(), querySelectorAll: () => [],
    body: { classList: { toggle() {} } }, documentElement: { style: { setProperty() {} } } };
  globalThis.window = globalThis;
  Object.assign(globalThis, { innerWidth: 1920, innerHeight: 1080, devicePixelRatio: 1, addEventListener() {}, location: { search } });
  globalThis.Path2D = function () { return stub; };
  globalThis.requestAnimationFrame = () => {};
  globalThis.setInterval = () => {};
}
Object.defineProperty(globalThis, "performance", { value: { now: () => now }, configurable: true, writable: true });
const run = () => new Function(src)();
const settle = async () => { for (let k = 0; k < 20; k++) await new Promise(r => setImmediate(r)); };

// ---- 1. Live, against the recording served as the API would ----
const fx = JSON.parse(fs.readFileSync(fixturePath, "utf8"));
// The recording's RWM rows are all refused; give seqs 60..69 a line on both
// carriers and a measured differential, so "drawn only where both were
// measured" has something to draw, and one differential row whose second
// carrier was a blend, which must not be drawn.
const BOTH = new Set([60, 61, 62, 63, 64, 65, 66, 67, 68, 69]);
for (const r of fx.rows) if (BOTH.has(r.seq)) r.line = { value: { hz: r.carrier ? 0.5 : -0.9, sigma_hz: 0.004 } };
for (const d of fx.differential) if (BOTH.has(d.seq)) d.line = { value: { hz: 0.3, sigma_hz: 0.006 } };
fx.differential.find(d => d.seq === 70).line = { value: { hz: 9, sigma_hz: 0.006 } };
for (const r of fx.rows) if (r.carrier === 1 && r.seq === 70) r.line = { absent: "a blend" };
const LOST = { from: 50, to: 59 };
const seqs = fx.rows.filter(r => r.carrier === 0).map(r => r.seq);
const first = Math.min(...seqs), last = Math.max(...seqs);
let current = first - 1;
const answer = since => {
  let missed = 0;
  let rows = fx.rows.filter(r => r.seq > since && r.seq <= current);
  let diffs = fx.differential.filter(d => d.seq > since && d.seq <= current);
  if (since < LOST.to && current > LOST.to + 3 && since >= LOST.from - 1) {
    rows = rows.filter(r => r.seq > LOST.to); diffs = diffs.filter(d => d.seq > LOST.to); missed = LOST.to - since;
  }
  return { testimony: { stale: false, feed_loss: false, absent: null }, relative_to: fx.relative_to,
    carriers: fx.carriers.map((c, i) => ({ ...c, rows: rows.filter(r => r.carrier === i).map(({ carrier, ...r }) => r) })),
    differential: diffs, differential_refused: null, missed, feed: fx.feed };
};
const posted = [];
let slow = false;
globalThis.fetch = async (url, opts) => {
  if (opts && opts.method === "POST") {
    posted.push(JSON.parse(opts.body));
    return { ok: true, status: 200, json: async () => ({ applied: { detail: "ok" } }) };
  }
  const since = +new URL("http://x" + url).searchParams.get("since") || 0;
  return { ok: true, status: 200, json: async () => answer(since) };
};
search = "?at=JN97ma&city=Somewhere";
browser(); run();
const I = globalThis.__iono;
for (current = first; current <= last; current++) {
  if (current >= LOST.from && current <= LOST.to + 3) { slow = true; continue; }
  // A poll every window, except across the slow stretch.
  if (slow) slow = false;
  await I.take(answer(I.state.since));
}
const st = I.state;
check(st.carriers.length === 2, `carriers: ${st.carriers.length}`);
for (let i = 0; i < 2; i++) {
  const want = fx.rows.filter(r => r.carrier === i && !(r.seq >= LOST.from && r.seq <= LOST.to)).length;
  check(st.rows[i].size === want, `carrier ${i}: held ${st.rows[i].size} rows, wanted ${want}`);
}
check(st.gaps.length === 1 && st.gaps[0].from === LOST.from && st.gaps[0].to === LOST.to, `the missed stretch: ${JSON.stringify(st.gaps)}`);
const dp = I.diffPoints(10000000).map(p => p.seq);
check(dp.join() === [...BOTH].join(), `differential drawn at ${dp}, wanted only where both were measured`);
check(!dp.includes(70), "the blend's differential was drawn");
check(st.carriers[0].tx.join() === "RWM" && st.carriers[1].tx.join() === "WWV,WWVH,BPM", "who transmits on each carrier");

// Choosing a station: a tune, then the carriers, in that order.
await I.choose("15");
check(posted.length === 2 && posted[0].command === "tune" && posted[0].hz === 14835000, `the tune: ${JSON.stringify(posted[0])}`);
check(posted[1] && posted[1].command === "doppler" && posted[1].carriers.map(c => c.hz).join() === "14996000,14670000,15000000",
  `the carriers: ${JSON.stringify(posted[1])}`);
// Every preset's carriers sit inside the HF+'s 768 kS/s band, clear of its
// edges (10 kHz) and of the DC at the centre (1 kHz), as monasd demands.
{
  const PRE = src.split("const PRESETS = [")[1].split("];")[0];
  for (const m of PRE.matchAll(/id: "(\w+)".*?tune: (\d+), carriers: \[([\d, ]+)\]/g)) {
    const tune = +m[2];
    for (const hz of m[3].split(",").map(Number)) {
      const off = Math.abs(hz - tune);
      check(off >= 1000 && off <= 384000 - 10000 - 25, `preset ${m[1]}: ${hz} is ${off} Hz from the centre`);
    }
  }
}

// ---- 2. The sun, the locator, and the moments ----
const near = (a, b, tol) => Math.abs(a - b) <= tol;
const sol = I.subsolar(Date.UTC(2026, 5, 21, 12, 0));
check(near(sol.lat, 23.43, 0.05) && near(sol.lon, 0.4, 0.3), `the June solstice's subsolar point: ${JSON.stringify(sol)}`);
const eq = I.subsolar(Date.UTC(2026, 2, 20, 14, 46));
check(near(eq.lat, 0, 0.05), `the March equinox's declination: ${eq.lat}`);
const p = I.place("JN97ma");
check(near(p.lat, 47.0208, 0.001) && near(p.lon, 19.0417, 0.001), `JN97ma: ${JSON.stringify(p)}`);
check(near(I.place("JN97").lat, 47.5, 1e-9) && near(I.place("JN97").lon, 19, 1e-9), "JN97 at its square's centre");
check(I.place("47.5,19.04").lon === 19.04 && I.place("95,0") === null && I.place("ZZ99") === null, "lat,lon and the bad ones");
// Budapest's sunrise on 2026-11-28, by NOAA's solar calculator (Meeus's
// formulas, worked separately): 06:06:40 UTC. Within a minute.
const sr = I.crossings({ lat: 47.4979, lon: 19.0402 }, -0.833, Date.UTC(2026, 10, 28, 4), Date.UTC(2026, 10, 28, 9));
check(sr.length === 1 && sr[0].rising && near(sr[0].t, Date.UTC(2026, 10, 28, 6, 6, 40), 60000),
  `Budapest's sunrise: ${sr.map(c => new Date(c.t).toISOString())}`);
check(near(I.SUNLIT_F, -17.25, 0.05), `the sun's elevation for light 300 km up: ${I.SUNLIT_F}`);

// ---- 3. A recording, played back ----
const made = synth(1);
globalThis.fetch = async () => ({ ok: true, status: 200, json: async () => JSON.parse(JSON.stringify(made)) });
search = "?fixture&speed=100";
now = 0;
browser(); run();
const P = globalThis.__iono;
await settle();
check(P.state.carriers.length === 2, "the recording's carriers");
// Halfway through its time, about half its rows; at the end, all of them.
const span = made.rows[made.rows.length - 1].at_unix_ms - made.rows[0].at_unix_ms;
now = (span / 2 + 1000) / 100; P.step();
const n1 = P.state.rows[0].size, total = made.rows.filter(r => r.carrier === 0).length;
check(n1 > total * 0.4 && n1 < total * 0.6, `halfway: ${n1} of ${total} rows`);
now = (span + 2000) / 100; P.step();
check(P.state.rows[0].size === total, `at the end: ${P.state.rows[0].size} of ${total}`);
check(P.windowSeqs().oldest === made.rows[0].seq, "a recording is shown whole");

console.log(fail.length ? "FAIL\n" + fail.join("\n") : "PASS");
process.exit(fail.length ? 1 : 0);

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The page's measurement, run in node with no page around it: the demo is
// found where it was hidden, noise and a motor give no grid line, readings
// are dated at their window's centre, and the search agrees with match.py
// start for start. Prints PASS or FAIL.
//
//   node test/engine.mjs        (from research/enf/)
import fs from "fs";
import os from "os";
import path from "path";
import { execFileSync } from "child_process";

const here = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const page = fs.readFileSync(path.join(here, "index.html"), "utf8");
const block = id => page.split(`<script ${id}>`)[1].split("</script>")[0];
const ENF = new Function(block('id="engine"') + "\nreturn ENF;")();
const demoText = block('type="text/plain" id="demo-reference"');
const fail = [];
const check = (ok, what) => { if (!ok) fail.push(what); };
const RATE = 8000, SPAN = ENF.sharedSpan([1, 2, 3, 4, 5, 6, 7, 8]);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "enf-engine-"));
process.on("exit", () => fs.rmSync(tmp, { recursive: true, force: true }));

const readingsOf = s => s.windows.filter(w => w.hz !== null).length;
function noise(seconds, seed) {
  let s = seed >>> 0;
  return Float32Array.from({ length: seconds * RATE }, () => ((s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32 - 0.5) * 0.2);
}

// ---- 1. The demo: the grid at 100 and 200 Hz beside a motor ----
const reference = ENF.decodeDemo(demoText);
check(reference.rows.length === 3601 && reference.rows[0][0] === 1794250800, "the demo reference does not decode to its hour");
const demo = ENF.synthDemo(reference, 917, 300, RATE, 7);
const follow = h => ENF.followHarmonic(demo.samples, RATE, 50, h, SPAN);
const [h1, h2, h3, h4] = [1, 2, 3, 4].map(follow);
check(readingsOf(h1) <= 3, `the demo's fundamental, a motor's line beside empty grid, gave ${readingsOf(h1)} readings`);
check(readingsOf(h2) >= 0.9 * h2.windows.length, `the demo's 100 Hz gave only ${readingsOf(h2)} of ${h2.windows.length}`);
check(readingsOf(h4) >= 0.9 * h4.windows.length, `the demo's 200 Hz gave only ${readingsOf(h4)} of ${h4.windows.length}`);
check(h2.windows.every((w, i) => w.t === h4.windows[i].t), "harmonics do not share their window times");
const combined = ENF.combine([h2, h4]);
const trace = combined.map(w => [w.t, w.hz]);
const [first, last] = ENF.searchRange(trace, reference);
const report = await ENF.assess(trace, reference, first, last);
check(report.status === "candidate", `the demo gave no estimate: ${report.reason}`);
if (report.estimate) {
  check(Math.abs(report.estimate.start - demo.truth) < 0.1, `the demo was found ${report.estimate.start - demo.truth} s from where it was hidden`);
  check(report.estimate.sigma !== null && report.estimate.sigma < 0.1, `the demo's sigma is ${report.estimate.sigma}`);
}
check(readingsOf(h3) <= 0.1 * h3.windows.length, `the demo's empty 150 Hz gave ${readingsOf(h3)} readings`);

// ---- 2. Noise alone, and a motor alone ----
const hiss = ENF.followHarmonic(noise(120, 3), RATE, 50, 2, SPAN);
check(readingsOf(hiss) <= 0.05 * hiss.windows.length, `noise gave ${readingsOf(hiss)} readings at 100 Hz`);
const motor = Float32Array.from(noise(120, 4), (v, i) => v + 0.3 * Math.sin(2 * Math.PI * 48.71 * i / RATE));
const slow = ENF.followHarmonic(motor, RATE, 50, 1, SPAN);
check(readingsOf(slow) === 0, `a 48.71 Hz motor gave ${readingsOf(slow)} grid readings`);
const quiet = await ENF.assess(ENF.combine([hiss]).map(w => [w.t, w.hz]), reference, first, last);
check(quiet.status === "indeterminate", "noise gave an estimate");

// ---- 3. A reading is dated at its window's centre ----
const ramp = 0.02;   // Hz per second at 100 Hz
const chirp = Float32Array.from({ length: 40 * RATE }, (_, i) => { const t = i / RATE; return 0.5 * Math.sin(2 * Math.PI * (99.9 * t + ramp * t * t / 2)); });
const dated = ENF.followHarmonic(chirp, RATE, 50, 2, SPAN).windows.filter(w => w.hz !== null);
check(dated.length >= 8, `a chirp gave ${dated.length} readings`);
const lateness = Math.max(...dated.map(w => Math.abs((w.hz * 2 - (99.9 + ramp * w.t)) / ramp)));
check(lateness < 0.02, `a reading is dated ${lateness.toFixed(3)} s away from its window's centre`);

// ---- 3b. A window that reaches into silence before the sound is no reading ----
const late = Float32Array.from({ length: 30 * RATE }, (_, i) => i < 0.3 * RATE ? 0 : 0.5 * Math.sin(2 * Math.PI * 100.02 * i / RATE));
const edged = ENF.followHarmonic(late, RATE, 50, 2, SPAN, ENF.soundSpan(late, RATE));
const early = edged.windows.filter(w => w.t - 2.5 < 0.3);
check(early.length > 0 && early.every(w => w.hz === null && /silence/.test(w.reason)), "a window reaching into the leading silence still gave a reading");
check(edged.windows.filter(w => w.t - 2.5 >= 0.3 && w.t + 2.5 <= 30).every(w => w.hz !== null && Math.abs(w.hz - 50.01) < 0.001), "windows after the silence lost their readings");

// ---- 4. The search agrees with match.py ----
const csv = rows => rows.map(r => r.join(",")).join("\n") + "\n";
fs.writeFileSync(path.join(tmp, "ref.csv"), csv([["unix_s", "frequency_hz"], ...reference.rows]));
function python(tr) {
  fs.writeFileSync(path.join(tmp, "trace.csv"), csv([["elapsed_s", "frequency_hz", "tone_sigma_hz", "reason"],
    ...tr.map(([t, hz]) => [t.toFixed(9), hz === null ? "" : hz.toFixed(9), "", ""])]));
  // The trace as match.py reads it, rounded as written.
  const out = execFileSync("python3", ["-I", "-B", path.join(here, "match.py"), path.join(tmp, "trace.csv"), path.join(tmp, "ref.csv")]);
  return JSON.parse(out);
}
const rounded = tr => tr.map(([t, hz]) => [Number(t.toFixed(9)), hz === null ? null : Number(hz.toFixed(9))]);
for (const [label, tr] of [["the demo", rounded(trace)], ["150 s of the demo", rounded(trace.filter(([t]) => t < 150))]]) {
  const py = python(tr), [f, l] = ENF.searchRange(tr, reference), js = await ENF.assess(tr, reference, f, l);
  check(py.status === js.status && (py.reason ?? null) === (js.reason ?? null), `${label}: match.py says ${py.status}/${py.reason}, the page ${js.status}/${js.reason}`);
  check(py.candidates.length === js.candidates.length, `${label}: ${py.candidates.length} candidates against ${js.candidates.length}`);
  py.candidates.forEach((c, i) => {
    const j = js.candidates[i];
    if (!j) return;
    check(Math.abs(c.start_unix_s - Number(j.start.toFixed(3))) < 1e-6, `${label}: candidate ${i} at ${c.start_unix_s} against ${j.start}`);
    check(Math.abs(c.correlation - j.correlation) < 1e-9, `${label}: candidate ${i} correlates ${c.correlation} against ${j.correlation}`);
    check(Math.abs(c.gain - j.gain) < 1e-9, `${label}: candidate ${i} gain ${c.gain} against ${j.gain}`);
  });
  if (py.estimate && js.estimate) {
    const [a, b] = [py.estimate.start_sigma_s, js.estimate.sigma];
    check(a > 0 && b > 0 && a / b < 3 && b / a < 3, `${label}: sigma ${a} against ${b}`);
  }
}

// ---- 5. The references people bring ----
const charts = JSON.stringify({ endpoint: "frequency", unit: "Hz", data: [
  { timestamp: "2026-11-09T19:00:00Z", values: { frequency: 49.9878 } },
  { timestamp: "2026-11-09T19:00:01Z", values: { frequency: null } },
  { timestamp: "2026-11-09T19:00:02Z", values: { frequency: 49.9848 } }] });
const parsed = ENF.parseReference(charts);
check(parsed.clock === "utc" && parsed.rows.length === 2 && parsed.readings.get(1794250802) === 49.9848, "an Energy-Charts response does not parse");
check(ENF.parseReference("elapsed_s,frequency_hz\n1,50.01\n2,\n3,50.02\n").clock === "relative", "a relative CSV does not parse");
const older = ENF.parseReference(JSON.stringify({ unix_seconds: [1795977000, 1795977001, 1795977002], data: [49.9832, null, 49.9821], deprecated: false }));
check(older.clock === "utc" && older.rows.length === 2 && older.readings.get(1795977002) === 49.9821, "Energy-Charts' parallel-list response does not parse");

console.log(fail.length ? "FAIL\n" + fail.join("\n") : "PASS");
process.exit(fail.length ? 1 : 0);

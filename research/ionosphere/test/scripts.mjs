// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The folder's Python scripts against a stand-in for monasd on a free port:
// capture.py keeps the ±6 Hz, the locator to four characters, the radio
// without its serial, stops when the carriers change and keeps what it has
// at Ctrl-C; server.py passes reads and /v1/command through, monasd's
// refusals included, and nothing else that writes. Prints PASS or FAIL.
//
//   node test/scripts.mjs        (from research/ionosphere/)
import fs from "fs";
import http from "http";
import net from "net";
import os from "os";
import path from "path";
import { spawn } from "child_process";

const here = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ionosphere-scripts-"));
process.on("exit", () => fs.rmSync(tmp, { recursive: true, force: true }));
const fail = [];

// The stand-in: a window a poll on two carriers, ±25 Hz in 0.1 Hz bins,
// answering garbage once, and switching carriers after `switchAfter` polls.
let polls = 0, seq = 2, switchAfter = Infinity;
const commands = [];
const row = s => ({ seq: s, at_unix_ms: 1795800000000 + s * 5000, window_s: 10, bin_hz: 0.1, start_hz: -25,
  bins_db: Array.from({ length: 500 }, (_, i) => i / 7.123456), line: { value: { hz: 0.1234, sigma_hz: 0.004 } }, snr_db: 20, feed_loss: false });
const doppler = since => {
  seq++;
  const hz = polls > switchAfter ? [14996000, 15000000] : [9996000, 10000000];
  return { testimony: { stale: false, feed_loss: false, absent: null }, relative_to: "x",
    carriers: hz.map(h => ({ hz: h, span_hz: 25, resolution_hz: 0.1, refused: null, discarded: 0, rows: [row(seq)].filter(r => r.seq > since) })),
    differential: [{ seq, at_unix_ms: 0, fi_hz: hz[1], line: { value: { hz: 0.01, sigma_hz: 0.005 } } }], differential_refused: null, missed: 0 };
};
const monasd = http.createServer((req, res) => {
  if (req.url === "/v1/provenance") return res.end(JSON.stringify({ device: "Airspy HF+ Discovery  serial dd528080ff444630" }));
  if (req.method === "POST") {
    let b = ""; req.on("data", d => (b += d));
    return req.on("end", () => {
      const c = JSON.parse(b); commands.push(c);
      if (c.command === "tune" && c.hz > 31e6) { res.statusCode = 422; return res.end(JSON.stringify({ refused: { reason: "out of range" }, reason: "out of range" })); }
      res.end(JSON.stringify({ applied: { detail: "done" } }));
    });
  }
  if (req.url.startsWith("/v1/doppler")) {
    polls++;
    if (polls === 2) return res.end("not json at all");
    return res.end(JSON.stringify(doppler(+new URL("http://x" + req.url).searchParams.get("since"))));
  }
  res.statusCode = 404; res.end("{}");
});
await new Promise(r => monasd.listen(0, "127.0.0.1", r));
const port = String(monasd.address().port);

const python = (args, { killAfterMs, env } = {}) => new Promise(resolve => {
  const p = spawn("python3", ["-I", ...args], { stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, ...env } });
  let out = "", err = "";
  p.stdout.on("data", d => (out += d)); p.stderr.on("data", d => (err += d));
  if (killAfterMs) setTimeout(() => p.kill("SIGINT"), killAfterMs);
  p.on("exit", code => resolve({ code, out, err, p }));
});
const read = f => { try { return JSON.parse(fs.readFileSync(f, "utf8")); } catch { return null; } };

// 1. A short capture: survives a bad answer, trims, keeps a square, names the radio without its serial.
const one = path.join(tmp, "one.json");
const r1 = await python([path.join(here, "capture.py"), one, "0.12", "--at", "jn97ma", "--city", "Somewhere", "--port", port]);
const c1 = read(one);
if (r1.code !== 0) fail.push(`capture.py stopped: ${r1.err.trim().split("\n").pop()}`);
else if (!c1 || c1.rows.length < 4) fail.push(`capture.py kept ${c1 ? c1.rows.length : "no"} rows in 7 s`);
else {
  const r = c1.rows[0];
  if (r.bins_db.length !== 120 || Math.abs(r.start_hz + 6) > 1e-9) fail.push(`a row kept ${r.bins_db.length} bins from ${r.start_hz} Hz, wanted 120 from -6`);
  if (r.bins_db.some(v => v !== Math.round(v * 10) / 10)) fail.push("a row kept more than a tenth of a dB");
  if (JSON.stringify(c1.receiver) !== '{"locator":"JN97","city":"Somewhere"}') fail.push(`the receiver: ${JSON.stringify(c1.receiver)}`);
  if (/serial|dd5280/.test(c1.recorded)) fail.push(`the radio with its serial: ${c1.recorded}`);
  if (!c1.differential.length || c1.carriers.map(c => c.hz).join() !== "9996000,10000000") fail.push("the carriers or the differential");
  if (new Set(c1.rows.map(r => r.carrier + ":" + r.seq)).size !== c1.rows.length) fail.push("a row kept twice");
}
// 2. A bad locator is refused before a minute is spent.
const r2 = await python([path.join(here, "capture.py"), path.join(tmp, "two.json"), "1", "--at", "Budapest", "--port", port]);
if (r2.code === 0 || !/not a Maidenhead locator/.test(r2.err)) fail.push(`a bad locator: ${r2.err.trim()}`);
// 3. The carriers change: it stops there, keeping what it had.
switchAfter = polls + 2;
const three = path.join(tmp, "three.json");
const r3 = await python([path.join(here, "capture.py"), three, "1", "--port", port]);
const c3 = read(three);
if (!/carriers changed/.test(r3.err) || !c3 || c3.carriers[0].hz !== 9996000 || c3.rows.some(r => r.carrier > 1)) fail.push(`a carrier change: ${r3.err.trim()}`);
switchAfter = Infinity;
// 4. Ctrl-C keeps what was captured.
const four = path.join(tmp, "four.json");
await python([path.join(here, "capture.py"), four, "5", "--port", port], { killAfterMs: 4500 });
const c4 = read(four);
if (!c4 || c4.rows.length < 2) fail.push(`an interrupted capture kept ${c4 ? c4.rows.length : "nothing"}`);

// 5. server.py: reads and the command through, monasd's own refusal as it said it, no other writes.
const free = await new Promise(r => { const s = net.createServer().listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => r(p)); }); });
const srv = spawn("python3", ["-I", path.join(here, "server.py"), String(free)], { stdio: "ignore", env: { ...process.env, IONOSPHERE_API: `http://127.0.0.1:${port}` } });
const base = `http://127.0.0.1:${free}`;
for (let k = 0; k < 50; k++) { try { await fetch(base + "/ionosphere/status"); break; } catch { await new Promise(r => setTimeout(r, 100)); } }
try {
  const d = await (await fetch(base + "/v1/doppler?since=0")).json();
  if (!d.carriers || d.carriers.length !== 2) fail.push("server.py did not pass /v1/doppler through");
  const post = body => fetch(base + "/v1/command", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  const ok = await post({ command: "tune", hz: 9946000 });
  if (ok.status !== 200 || commands[commands.length - 1].hz !== 9946000) fail.push(`a command: ${ok.status}`);
  const no = await post({ command: "tune", hz: 99e6 });
  const said = await no.json();
  if (no.status !== 422 || said.reason !== "out of range") fail.push(`monasd's refusal came back as ${no.status} ${JSON.stringify(said)}`);
  const other = await fetch(base + "/v1/recording", { method: "POST", body: "{}" });
  if (other.status !== 405) fail.push(`a POST to /v1/recording was answered ${other.status}, wanted 405`);
  const st = await (await fetch(base + "/ionosphere/status")).json();
  if (st.live !== false) fail.push(`the status: ${JSON.stringify(st)}`);
  const page = await fetch(base + "/");
  if (page.status !== 200 || !(await page.text()).includes("The ionosphere, live")) fail.push("server.py did not serve the page");
} catch (e) { fail.push(`server.py: ${e.message}`); }
srv.kill("SIGINT");
monasd.close();

console.log(fail.length ? "FAIL\n" + fail.join("\n") : "PASS");
process.exit(fail.length ? 1 : 0);

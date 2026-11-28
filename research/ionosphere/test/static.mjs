// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The folder's own rules, checked on the files as text: nothing fetched
// from elsewhere, nothing kept past a session, no place in the config, a
// recording that holds no serial number and no place finer than a locator
// square, and the repository's conventions. Prints PASS or FAIL.
//
//   node test/static.mjs        (from research/ionosphere/)
import fs from "fs";
import path from "path";

const here = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const fail = [];
// Spelled so this file does not trip its own checks.
const EM_DASH = String.fromCharCode(0x2014), NOTES = "dev" + "_docs";
const read = f => {
  try { return fs.readFileSync(path.join(here, f), "utf8"); }
  catch { fail.push(`${f} is missing`); return ""; }
};

// The page: no request leaves its origin, nothing outlives the session.
const page = read("index.html");
for (const m of page.matchAll(/https?:\/\/[^\s"'<>)]+/g)) {
  const before = page.slice(Math.max(0, m.index - 8), m.index);
  if (!/xmlns(:\w+)?="$/.test(before)) fail.push(`index.html fetches or links ${m[0]}`);
}
for (const word of ["localStorage", "sessionStorage", "document.cookie", "indexedDB", "fonts.googleapis", "WebSocket"])
  if (page.includes(word)) fail.push(`index.html uses ${word}`);
// The only write the page makes is the command, and the server passes no other.
const posts = [...page.matchAll(/fetch\(\s*"([^"]+)"\s*,\s*\{\s*method:\s*"POST"/g)].map(m => m[1]);
if (posts.join() !== "/v1/command") fail.push(`index.html posts to ${posts.join() || "nothing"}`);
if (!/if self\.path != "\/v1\/command":/.test(read("server.py"))) fail.push("server.py passes writes other than /v1/command");

// The config: the radio and its carriers, nothing about the place.
const config = read("config.toml");
for (const word of ["[station]", "latitude", "longitude", "locator", "token"])
  if (config.includes(word)) fail.push(`config.toml holds ${word}`);
if ((config.match(/\[\[doppler\.carriers\]\]/g) || []).length < 2) fail.push("config.toml does not start with a pair of carriers");

// A recording that leaves this folder.
function checkRecording(label, text) {
  let rec;
  try { rec = JSON.parse(text); } catch { fail.push(`${label} is not JSON`); return; }
  if (rec.receiver && !/^[A-R]{2}\d{2}$/.test(rec.receiver.locator || "")) fail.push(`${label} keeps a place finer than a square: ${JSON.stringify(rec.receiver)}`);
  for (const r of rec.rows || []) {
    if (r.bins_db.length > 2 * 6 / r.bin_hz + 1) { fail.push(`${label} keeps rows wider than ±6 Hz`); break; }
  }
  const strings = [];
  (function walk(v) {
    if (typeof v === "string") strings.push(v);
    else if (v && typeof v === "object") for (const x of Object.values(v)) walk(x);
  })(rec);
  for (const s of strings) {
    if (/serial|[0-9a-f]{12,}/i.test(s)) fail.push(`${label} holds a serial number ${JSON.stringify(s)}`);
    if (/\b(lat|lon)\w*\b.*\d{1,3}\.\d+/i.test(s)) fail.push(`${label} holds a coordinate ${JSON.stringify(s)}`);
  }
}
checkRecording("fixture.json", read("fixture.json"));

// Every file here: no em dash, nothing pointing at the gitignored notes, and
// a licence on every source file.
const walk = d => fs.readdirSync(d, { withFileTypes: true }).flatMap(e =>
  e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]);
for (const f of walk(here)) {
  const rel = path.relative(here, f);
  if (/\.(png|jpe?g|svg|ico)$/i.test(rel)) continue;
  const text = fs.readFileSync(f, "utf8");
  if (text.includes(EM_DASH)) fail.push(`${rel} has an em dash`);
  if (text.includes(NOTES)) fail.push(`${rel} points into the gitignored notes`);
  if (/\.(py|mjs|html)$/.test(f) && !text.split("\n").slice(0, 3).some(l => l.includes("SPDX-License-Identifier: GPL-3.0-or-later")))
    fail.push(`${rel} has no SPDX header in its first three lines`);
}

console.log(fail.length ? "FAIL\n" + fail.join("\n") : "PASS");
process.exit(fail.length ? 1 : 0);

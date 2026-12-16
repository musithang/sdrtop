// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The folder's own rules, checked on the files as text: the page fetches
// nothing from elsewhere and keeps nothing past the session, its measurement
// never touches the page, and the repository's conventions hold. Prints PASS
// or FAIL.
//
//   node test/static.mjs        (from research/enf/)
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

// The page: no request leaves the browser, nothing outlives the session.
const page = read("index.html");
for (const m of page.matchAll(/https?:\/\/[^\s"'<>)]+/g)) {
  const before = page.slice(Math.max(0, m.index - 8), m.index);
  if (!/xmlns(:\w+)?="$/.test(before)) fail.push(`index.html fetches or links ${m[0]}`);
}
for (const word of ["localStorage", "sessionStorage", "document.cookie", "indexedDB", "fonts.googleapis", "WebSocket", "XMLHttpRequest", "sendBeacon"])
  if (page.includes(word)) fail.push(`index.html uses ${word}`);
// Its one request is for a day of the grid, from server.py beside it.
for (const m of page.matchAll(/fetch\(([^,)]*)/g))
  if (!m[1].startsWith("`grid?day=")) fail.push(`index.html fetches ${m[1]}`);
if (!/if urllib\.parse\.urlsplit\(self\.path\)\.path == "\/grid":/.test(read("server.py"))) fail.push("server.py fetches for paths other than /grid");

// The measurement runs in node with no page around it.
const engine = page.split('<script id="engine">')[1]?.split("</script>")[0] ?? "";
if (!engine) fail.push("index.html has no engine block");
for (const [what, pattern] of [["document", /\bdocument\.\w/], ["window", /\bwindow\.\w/], ["$(", /\$\(/],
                               ["a canvas", /getContext|<canvas/], ["an event", /addEventListener/]])
  if (pattern.test(engine)) fail.push(`the engine block touches the page: ${what}`);

// The demo's reference carries its source and licence beside it.
if (!/Fraunhofer ISE[\s\S]{0,120}Energy-Charts\.info[\s\S]{0,40}CC BY 4\.0/.test(page)) fail.push("the demo's reference is not attributed");

// Every file here: no em dash, nothing pointing at the gitignored notes, and
// a licence on every source file.
const walk = d => fs.readdirSync(d, { withFileTypes: true }).flatMap(e =>
  e.name === "__pycache__" ? [] : e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]);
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

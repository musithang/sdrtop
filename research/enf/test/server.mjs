// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// server.py against a stand-in for Energy-Charts on a free port: it serves
// the page, asks for exactly one UTC day of one region, keeps a past day,
// refuses what is not a day or a region, says plainly when Energy-Charts
// fails or has nothing, and takes no writes. Prints PASS or FAIL.
//
//   node test/server.mjs        (from research/enf/)
import http from "http";
import net from "net";
import path from "path";
import { spawn } from "child_process";

const here = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const fail = [];
const check = (ok, what) => { if (!ok) fail.push(what); };
const free = () => new Promise(r => { const s = net.createServer().listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => r(p)); }); });

// The stand-in: a day as parallel lists, a 500 for one region, and nothing at all for another.
const asked = [];
const upstream = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  asked.push(u);
  if (u.searchParams.get("region") === "XX-Broken") { res.statusCode = 500; return res.end("down"); }
  if (u.searchParams.get("region") === "XX-Empty") return res.end(JSON.stringify({ unix_seconds: [], data: [], deprecated: false }));
  const t0 = Date.parse(u.searchParams.get("start")) / 1000;
  res.end(JSON.stringify({ unix_seconds: [t0, t0 + 1], data: [49.99, 50.01], deprecated: false }));
});
const upPort = await free(), port = await free();
await new Promise(r => upstream.listen(upPort, "127.0.0.1", r));
const server = spawn("python3", ["-I", path.join(here, "server.py"), String(port)],
  { env: { ...process.env, ENF_GRID_API: `http://127.0.0.1:${upPort}` }, stdio: ["ignore", "pipe", "pipe"] });
const get = (p, method = "GET") => new Promise((resolve, reject) => {
  const req = http.request({ host: "127.0.0.1", port, path: p, method }, res => {
    let b = ""; res.on("data", d => (b += d)); res.on("end", () => resolve({ code: res.statusCode, body: b }));
  });
  req.on("error", reject); req.end();
});
try {
  for (let i = 0; i < 50; i++) { try { await get("/"); break; } catch { await new Promise(r => setTimeout(r, 100)); } }
  const page = await get("/");
  check(page.code === 200 && page.body.includes("The hum as a clock"), "the page is not served");

  const day = await get("/grid?day=2026-11-29");
  check(day.code === 200, `a past day answered ${day.code}: ${day.body}`);
  const u = asked[0];
  check(u && u.pathname === "/frequency" && u.searchParams.get("region") === "DE-Freiburg"
    && u.searchParams.get("start") === "2026-11-29T00:00Z" && u.searchParams.get("end") === "2026-11-30T00:00Z",
    `Energy-Charts was asked ${u && u.search}`);
  check(day.code === 200 && JSON.parse(day.body).unix_seconds[0] === 1795910400, "the day came back changed");
  await get("/grid?day=2026-11-29");
  check(asked.length === 1, "a past day was fetched twice");
  await get("/grid?day=2026-11-29&region=AT");
  check(asked.length === 2 && asked[1].searchParams.get("region") === "AT", "another region was not passed on");

  for (const bad of ["/grid", "/grid?day=29.11.2026", "/grid?day=2026-11-29&region=DE-Frei;burg", "/grid?day=2999-01-01", "/grid?day=1999-01-01"]) {
    const r = await get(bad);
    check(r.code === 400 && JSON.parse(r.body).error, `${bad} answered ${r.code}`);
  }
  check(asked.length === 2, "a refused request still reached Energy-Charts");
  const broken = await get("/grid?day=2026-11-28&region=XX-Broken");
  check(broken.code === 502 && /500/.test(JSON.parse(broken.body).error), `a failing Energy-Charts answered ${broken.code}`);
  const empty = await get("/grid?day=2026-11-28&region=XX-Empty");
  check(empty.code === 404 && /no frequency/.test(JSON.parse(empty.body).error), `an empty day answered ${empty.code}`);
  const post = await get("/grid?day=2026-11-29", "POST");
  check(post.code === 405, `a write answered ${post.code}`);
} finally {
  server.kill(); upstream.close();
}
console.log(fail.length ? "FAIL\n" + fail.join("\n") : "PASS");
process.exit(fail.length ? 1 : 0);

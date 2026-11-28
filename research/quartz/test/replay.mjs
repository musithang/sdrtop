// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

// The page's own script against a recording, played as the page plays it
// (?fixture), with a stubbed document and canvas that remember every string
// drawn or written. Checks that no name and no part of an address ever
// reaches the screen, that the "same quartz?" links are exactly the ones the
// rule gives, and that a monasd that does not answer is said so.
// Prints PASS or FAIL.
//
//   node test/replay.mjs index.html FIXTURE.json      (from research/quartz/)
import fs from "fs";
import path from "path";
import vm from "vm";

const [, , htmlPath, fixturePath] = process.argv;
const src = fs.readFileSync(htmlPath, "utf8").split("<script>")[1].split("</script>")[0];
const base = path.dirname(path.resolve(htmlPath));
const fx = JSON.parse(fs.readFileSync(fixturePath, "utf8"));
const fail = [];

// Run the page's script in a fresh context for `seconds` of simulated time.
// overlap: the page's timers are started and not waited for, as a browser
// would, so a slow answer can be overtaken by the next poll.
function run({ search, fetchImpl, seconds, during = [], overlap = false }) {
  // drawn: every text that reaches the screen; painted: the canvas's alone,
  // cut into frames at frameAt.
  const drawn = [], html = [], painted = [], frameAt = [];
  let now = 0;
  const stub = new Proxy(function () {}, {
    get: (t, k) => (k === Symbol.toPrimitive ? () => 0 : stub),
    apply: () => stub,
    set: () => true,
  });
  const ctx = new Proxy({}, {
    get: (t, k) => {
      if (k === "fillText" || k === "strokeText") return s => { drawn.push(String(s)); painted.push(String(s)); };
      if (k === "measureText") return s => ({ width: String(s).length * 10 });
      return stub;
    },
    set: () => true,
  });
  const element = () => {
    const cls = new Set();
    const on = {};
    const e = { style: { setProperty() {} }, getContext: () => ctx, width: 0, height: 0, value: "",
      addEventListener: (type, fn) => (on[type] ??= []).push(fn), fire: type => (on[type] || []).forEach(fn => fn({ target: e })),
      classList: { toggle: (c, on) => (on ?? !cls.has(c)) ? cls.add(c) : cls.delete(c), add: c => cls.add(c), remove: c => cls.delete(c), has: c => cls.has(c) } };
    let text = "", inner = "";
    Object.defineProperty(e, "textContent", { get: () => text, set: v => { text = String(v); drawn.push(text); } });
    Object.defineProperty(e, "innerHTML", { get: () => inner, set: v => { inner = String(v); drawn.push(inner); html.push(inner); } });
    return e;
  };
  const els = {};
  const listeners = {};
  const timers = [];
  let frames = [];
  let fetches = 0;
  const asked = [];
  const context = {
    document: {
      getElementById: id => (els[id] ??= element()),
      createElement: () => element(),
      body: { setAttribute() {} },
      documentElement: { style: { setProperty() {} } },
    },
    innerWidth: 1920, innerHeight: 1080, devicePixelRatio: 1,
    addEventListener: (type, fn) => (listeners[type] ??= []).push(fn),
    location: { search },
    performance: { now: () => now },
    setInterval: (fn, ms) => timers.push({ fn, ms, next: ms }),
    setTimeout: (fn, ms) => timers.push({ fn, ms, next: now + ms, once: true }),
    requestAnimationFrame: fn => frames.push(fn),
    fetch: async url => { fetches++; asked.push(String(url)); return fetchImpl(url); },
    URLSearchParams, Math, JSON, Map, Set, Promise, console,
  };
  context.window = context;
  vm.createContext(context);
  vm.runInContext(src, context);
  const step = async () => {
    for (const t of timers) if (!t.done && now >= t.next) {
      if (t.once) t.done = true; else t.next += t.ms;
      if (overlap) t.fn(); else await t.fn();
    }
    const due = frames; frames = [];
    for (const f of due) { frameAt.push(painted.length); f(now); }
    await new Promise(r => setImmediate(r));
  };
  return (async () => {
    await new Promise(r => setImmediate(r));
    while (now < seconds * 1000) {
      now += 250;
      for (const d of during) if (!d.done && now >= d.at) { d.done = true; d.fn(context.__quartz, listeners, drawn, els); }
      await step();
    }
    frameAt.push(painted.length);
    return { drawn, html, els, fetches, asked, q: context.__quartz, painted, frameAt };
  })();
}

const serveFixture = async url => {
  const file = path.resolve(base, url.split("?")[0]);
  return { ok: true, status: 200, json: async () => JSON.parse(fs.readFileSync(file, "utf8")) };
};
const span = Math.max(...fx.polls.map(p => p.t)) + 15;
// The page's links, sampled every second of the playback.
const seen = new Map(), seenGroups = new Set();
// Every point the page has placed, checked against the plot's edges
// (150..1330 by 270..740 at 1920x1080) each half second.
const outside = [];
const sample = [];
for (let at = 500; at <= span * 1000; at += 500) sample.push({ at, fn: Q => {
  for (const L of Q ? Q.links() : []) seen.set(`${L.from.address} -> ${L.to}`, L.k);
  for (const g of Q && Q.groups ? Q.groups() : []) seenGroups.add([...g].sort().join(" + "));
} });
const played = await run({ search: `?fixture=${path.relative(base, path.resolve(fixturePath))}&speed=1`, fetchImpl: serveFixture, seconds: span, during: sample });

// 1. Nothing personal reaches the screen.
const devs = fx.polls.flatMap(p => p.census.devices || []);
const addresses = [...new Set(devs.map(d => d.address))];
const names = [...new Set(devs.map(d => d.name).filter(Boolean))];
// A name is drawn cut and uppercased, so its words are looked for too.
const words = [...new Set(names.flatMap(n => n.toLowerCase().split(/[^a-z0-9']+/)).filter(w => w.length >= 4))];
for (const s of played.drawn) {
  const low = s.toLowerCase();
  if (/([0-9a-f]{2}:){2,}/i.test(s)) fail.push(`an address run drawn: ${JSON.stringify(s)}`);
  if (/#\d+/.test(s)) fail.push(`a masked address drawn: ${JSON.stringify(s)}`);
  if (/\.\.[0-9a-f]{2}/i.test(s)) fail.push(`an address tail drawn: ${JSON.stringify(s)}`);
  for (const a of addresses) if (a.length > 3 && low.includes(a.toLowerCase())) fail.push(`address ${a} drawn: ${JSON.stringify(s)}`);
  for (const n of names) if (low.includes(n.toLowerCase())) fail.push(`name ${JSON.stringify(n)} drawn: ${JSON.stringify(s)}`);
  for (const w of words) if (low.includes(w)) fail.push(`a word of a name, ${JSON.stringify(w)}, drawn: ${JSON.stringify(s)}`);
  if (s.includes("NaN") || s.includes("Infinity")) fail.push(`a non-number drawn: ${JSON.stringify(s)}`);
  if (/serial|[0-9a-f]{12,}/i.test(s)) fail.push(`a serial number drawn: ${JSON.stringify(s)}`);
  if (/\b[0-9a-f]{2}-[0-9a-f]{2}-[0-9a-f]{2}\b/i.test(s)) fail.push(`an address prefix drawn as a maker: ${JSON.stringify(s)}`);
}

// Markup in a recording stays text: what is written as HTML holds no tag
// but the page's own <b> and <br>.
for (const s of played.html) if (/<(?!\/?b>|br>)/i.test(s)) fail.push(`markup from a recording reached the page: ${JSON.stringify(s)}`);

// 1b. The receiver is named as the recording names it, its serial cut off.
if (fx.device && !played.drawn.includes(fx.device.split(/\s+serial\s/)[0].trim()))
  fail.push(`the receiver ${JSON.stringify(fx.device.split(/\s+serial\s/)[0].trim())} is not named`);

// 2. A device with no offset or no index is not drawn.
const q = played.q;
if (!q) fail.push("window.__quartz is not there");
else for (const d of q.devices()) if (!d.crystal_offset_ppm || !d.modulation_index)
  fail.push(`${d.address} drawn without an offset or an index`);

// 2b. Two readings with no uncertainty cannot be compared: their distance is
// infinite (never within 2 sigma), not NaN.
if (q && q.sep) {
  const z = { crystal_offset_ppm: { value: 1, sigma: 0 }, modulation_index: { value: 0.5, sigma: 0 } };
  const d = q.sep(z, { ...z });
  if (!(d === Infinity)) fail.push(`two zero-sigma readings are ${d} sigma apart, wanted Infinity`);
} else if (q) fail.push("window.__quartz.sep is not there");

// 3. A device with no company is labelled UNNAMED, whatever it is called.
if (devs.some(d => !d.company && d.crystal_offset_ppm && d.modulation_index) && !played.drawn.some(s => s.includes("UNNAMED")))
  fail.push("a device with no company was not labelled UNNAMED");

// 4. The links are exactly the rule's. An address that can change (RPA, NRPA
// or static random) and fell silent (gone from the answer, or not heard for
// over 20 s), and a new one of the same company that started within 30 s of
// it, compared as they were heard at the swap: the old one's last minute
// against the new one's first, within 2 combined sigma on both axes. One
// match reads NEW ADDRESS, SAME QUARTZ?, several "N CRYSTALS MATCH".
// Collected at every poll over the whole recording.
const SILENT_S = 20, SWAP_S = 30, MEMORY_S = 600, WINDOW_S = 60, MIN_PACKETS = 10;
const changeable = d => d.kind === "RPA" || d.kind === "NRPA" || d.kind === "static";
const sepOf = (a, b) => {
  if (!a || !b) return Infinity;
  const sp = Math.hypot(a.sp, b.sp), sh = Math.hypot(a.sh, b.sh);
  if (!(sp > 0) || !(sh > 0)) return Infinity;
  return Math.hypot((a.mp - b.mp) / sp, (a.mh - b.mh) / sh);
};
// The mean of the packets heard between t0 and t1, from the census's running
// means: the reading before t0 taken out of the one at t1.
const windowed = (rs, t0, t1) => {
  const upTo = t => { let r = null; for (const x of rs) if (x.at <= t) r = x; return r; };
  const e = upTo(t1); if (!e) return null;
  const a = upTo(t0);
  const p = e.d.crystal_offset_ppm, h = e.d.modulation_index;
  // A window with fewer than MIN_PACKETS packets is no measurement: its sigma
  // would be wide enough to match anything.
  if (!a || a.n >= e.n) return e.n >= MIN_PACKETS ? { mp: p.value, sp: p.sigma, mh: h.value, sh: h.sigma } : null;
  const k = e.n - a.n, f = Math.sqrt(e.n / k);
  if (k < MIN_PACKETS) return null;
  return {
    mp: (p.value * e.n - a.d.crystal_offset_ppm.value * a.n) / k, sp: p.sigma * f,
    mh: (h.value * e.n - a.d.modulation_index.value * a.n) / k, sh: h.sigma * f,
  };
};
const heard = new Map(), want = new Map(), wantGroups = new Set();
for (const p of fx.polls) {
  const T = p.t;
  const fresh = (p.census.devices || []).filter(d => d.crystal_offset_ppm && d.modulation_index);
  const inAnswer = new Set(fresh.map(d => d.address));
  for (const d of fresh) {
    const h = heard.get(d.address);
    const at = T - d.last_seen_s;
    const rs = h ? h.rs : [];
    if (!rs.length || rs[rs.length - 1].n !== d.packets) rs.push({ at, n: d.packets, d });
    heard.set(d.address, { first: h ? h.first : T - d.first_seen_s, last: at, d, rs });
  }
  const live = a => inAnswer.has(a) && T - heard.get(a).last <= SILENT_S;
  // Parallel addresses: live changeable addresses of one company, heard
  // together for 10 s or more, every pair within 2 sigma over all the time
  // they shared (one device's drift moves both alike). Grown from the most
  // packets down, a member joining only if it is close to every one already in.
  const close = (x, y) => {
    const lo = Math.max(x.first, y.first), hi = Math.min(x.last, y.last);
    if (hi - lo < 10) return false;
    return sepOf(windowed(x.rs, lo, hi), windowed(y.rs, lo, hi)) <= 2;
  };
  const cand = [...heard].filter(([a, h]) => changeable(h.d) && live(a))
    .sort(([a, x], [b, y]) => (y.d.packets - x.d.packets) || (a < b ? -1 : 1));
  const used = new Set();
  for (const [a, x] of cand) {
    if (used.has(a)) continue;
    const g = [[a, x]];
    for (const [b, y] of cand)
      if (b !== a && !used.has(b) && (y.d.company || "") === (x.d.company || "") && g.every(([, m]) => close(m, y))) g.push([b, y]);
    if (g.length > 1) { for (const [m] of g) used.add(m); wantGroups.add(g.map(([m]) => m).sort().join(" + ")); }
  }
  for (const [xa, x] of heard) {
    if (!changeable(x.d) || !live(xa) || x.first < T - MEMORY_S) continue;
    const xw = windowed(x.rs, x.first, x.first + WINDOW_S);
    const c = [...heard].filter(([ga, g]) => ga !== xa && changeable(g.d) && !live(ga)
      && (g.d.company || "") === (x.d.company || "")
      && x.first - g.last >= -2 && x.first - g.last <= SWAP_S
      && sepOf(windowed(g.rs, g.last - WINDOW_S, g.last), xw) <= 2);
    for (const [ga] of c) if (!want.has(`${ga} -> ${xa}`)) want.set(`${ga} -> ${xa}`, c.length);
  }
}
const counts = new Map([...want].map(([k, n]) => [k.split(" -> ")[1], n]));
if (q) {
  const got = [...seen.keys()].sort(), wanted = [...want.keys()].sort();
  if (wanted.join() !== got.join())
    fail.push(`links ${JSON.stringify(got)}, the rule gives ${JSON.stringify(wanted)}`);
  for (const k of new Set(counts.values())) {
    const label = k === 1 ? "NEW ADDRESS, SAME QUARTZ?" : `${k} CRYSTALS MATCH`;
    if (!played.drawn.includes(label)) fail.push(`a link was not labelled ${label}`);
  }
  // The moment takes the right-hand panel: its question, and the two numbers
  // it rests on (how close in quartz, how soon after the old one fell quiet).
  if (counts.size) {
    if (!played.drawn.some(t => t === "SAME QUARTZ?" || /^\d+ CRYSTALS MATCH$/.test(t))) fail.push("the moment's heading was never shown");
    if (!played.drawn.some(t => /\d(\.\d)?σ<\/b> apart/.test(t))) fail.push("the moment never said how far apart in quartz");
    if (!played.drawn.some(t => /later|same moment|within 30 s/.test(t))) fail.push("the moment never said when the new address began");
  }
}

// 3c. One thing speaks at a time: in any frame at most one sentence about the
// points (a swap, a match or a group) and at most five names; and no point is
// drawn off the plot.
{
  const say = /^(NEW ADDRESS, SAME QUARTZ\?|\d+ CRYSTALS MATCH|\d+ ADDRESSES, ONE QUARTZ\?)$/, value = /^[+−]?\d+\.\d{2}$/;
  let worstSay = 0, worstNames = 0;
  for (let i = 0; i + 1 < played.frameAt.length; i++) {
    const f = played.painted.slice(played.frameAt[i], played.frameAt[i + 1]);
    worstSay = Math.max(worstSay, f.filter(t => say.test(t)).length);
    worstNames = Math.max(worstNames, f.filter(t => value.test(t)).length);
  }
  if (worstSay > 1) fail.push(`a frame carried ${worstSay} sentences about the points`);
  if (worstNames > 5) fail.push(`a frame carried ${worstNames} names`);
  if (outside.length) fail.push(`points drawn off the plot: ${outside.slice(0, 3).join("; ")}${outside.length > 3 ? ` and ${outside.length - 3} more` : ""}`);
}

// 3d. A calm playback, at the speed a recording plays by default (5x): names
// stay with their devices, a label's value is refreshed every 2 s, not every
// poll, and a device pulses every 3 s at most, all in the viewer's time.
const labelSets = [], valueAt = new Map(), fastValues = [], pulseAt = new Map(), fastPulses = [];
const calm = [];
for (let at = 500; at <= (span / 5 + 5) * 1000; at += 500) calm.push({ at, fn: Q => {
  if (Q && Q.labels) {
    const ls = Q.labels();
    labelSets.push({ at, set: ls.map(l => l.address).sort().join(" ") });
    // A label that went and came back is a new label.
    for (const k of [...valueAt.keys()]) if (!ls.some(l => l.address === k)) valueAt.delete(k);
    for (const l of ls) {
      const v = valueAt.get(l.address);
      if (v && v.text !== l.text) { if (at - v.at < 2000) fastValues.push(`${l.address} ${v.text} -> ${l.text} in ${at - v.at} ms`); valueAt.set(l.address, { text: l.text, at }); }
      else if (!v) valueAt.set(l.address, { text: l.text, at });
    }
  }
  for (const d of Q ? Q.devices() : []) for (const p of d._pulses || []) {
    const seen = pulseAt.get(d.address) || new Set();
    if (!seen.has(p)) {
      const prev = Math.max(-Infinity, ...seen);
      if (p - prev < 3000) fastPulses.push(`${d.address} pulsed ${Math.round(p - prev)} ms after the last`);
      seen.add(p); pulseAt.set(d.address, seen);
    }
  }
  for (const d of Q ? Q.devices() : []) if (d._px != null && !(d._px >= 158 && d._px <= 1322 && d._py >= 278 && d._py <= 732))
    outside.push(`${d.address} at ${Math.round(d._px)},${Math.round(d._py)} (${at} ms)`);
} });
await run({ search: `?fixture=${path.relative(base, path.resolve(fixturePath))}`, fetchImpl: serveFixture, seconds: span / 5 + 5, during: calm });
if (!q || !q.labels) fail.push("window.__quartz.labels is not there");
else {
  let changes = 0;
  for (let i = 1; i < labelSets.length; i++) if (labelSets[i].set !== labelSets[i - 1].set) changes++;
  const minutes = (span / 5) / 60;
  // A moment names its new address (one every 20 s or so at 5x) and devices
  // come and go; beyond that the names hold. Before: 28 a minute.
  // Rated on a real recording only: the hand-made one packs a dozen swaps
  // into 100 s on purpose.
  if (span >= 300 && changes / minutes > 9) fail.push(`the labelled devices changed ${changes} times in ${minutes.toFixed(1)} minutes`);
  if (fastValues.length) fail.push(`label values changed within 2 s ${fastValues.length} times: ${fastValues.slice(0, 2).join("; ")}`);
}
if (fastPulses.length) fail.push(`pulses closer than 3 s, ${fastPulses.length} times: ${fastPulses.slice(0, 2).join("; ")}`);

// 4a. The parallel groups are exactly the rule's, and are said on the plot.
if (q) {
  if (!q.groups) fail.push("window.__quartz.groups is not there");
  else {
    const got = [...seenGroups].sort(), wanted = [...wantGroups].sort();
    if (got.join() !== wanted.join()) fail.push(`groups ${JSON.stringify(got)}, the rule gives ${JSON.stringify(wanted)}`);
    if (wanted.length && !played.drawn.some(t => /^\d+ ADDRESSES, ONE QUARTZ\?$/.test(t))) fail.push("a group was never labelled N ADDRESSES, ONE QUARTZ?");
  }
}

// 4b. A device with no company is called by the vendor its address's own
// prefix names, never by the session number or the bytes.
const vendorOf = d => d.vendor || ((/^(.*?)(·\w+)?\s+(#\d+|#-|\.\.[0-9a-f]{2}:[0-9a-f]{2})$/i.exec(d.address) || [])[1]);
if (q && q.label) {
  for (const d of devs) {
    const v = vendorOf(d);
    if (d.company || !v || /^(RPA|NRPA|static|public)$/i.test(v) || /^[0-9a-f]{2}(-[0-9a-f]{2}){2}$/i.test(v)) continue;
    if (!q.label(d).toUpperCase().startsWith(v.toUpperCase().slice(0, 10))) fail.push(`${JSON.stringify(v)} labelled ${JSON.stringify(q.label(d))}`);
  }
} else if (q) fail.push("window.__quartz.label is not there");

// 4c. A moment holds the stage only until the viewer looks elsewhere:
// pointing at another device ends it, and pointing back at the new address
// brings the link's small label beside it.
if (counts.size && q && !q.moment) fail.push("window.__quartz.moment is not there");
if (counts.size && q && q.moment) {
  let started = -1, checked = false, ended = null, labelAfter = false, mark = 0, to = null;
  const probe = [];
  for (let at = 1000; at < span * 1000; at += 1000) probe.push({ at, fn: (Q, L, drawn) => {
    if (started < 0 && Q.moment()) {
      started = at; to = Q.moment().to;
      // A point on the plot (150..1330 by 270..740 at 1920x1080): one the
      // view has not caught up with yet is clipped, and cannot be pointed at.
      const other = Q.devices().find(d => d.address !== Q.moment().to && d._px > 160 && d._px < 1320 && d._py > 280 && d._py < 730);
      if (other) for (const f of L.mousemove || []) f({ clientX: other._px, clientY: other._py });
      mark = drawn.length;
    } else if (started > 0 && ended === null && at >= started + 2000) {
      ended = Q.moment() || false;
      const back = Q.devices().find(d => d.address === to);
      if (back) for (const f of L.mousemove || []) f({ clientX: back._px, clientY: back._py });
      mark = drawn.length;
    } else if (started > 0 && !checked && at >= started + 4000) {
      checked = true;
      labelAfter = drawn.slice(mark).some(t => t === "NEW ADDRESS, SAME QUARTZ?" || /CRYSTALS MATCH$/.test(t));
    }
  } });
  await run({ search: `?fixture=${path.relative(base, path.resolve(fixturePath))}&speed=1`, fetchImpl: serveFixture, seconds: span, during: probe });
  if (started < 0) fail.push("no moment began");
  else {
    if (ended) fail.push("pointing at another device did not end the moment");
    if (!labelAfter) fail.push("pointed at again, the new address did not show its link's label");
  }
}

// 4d. The mouse wheel zooms about the pointer and the view stays where it
// was put; the x axis then reads in decimals; a double click hands the view
// back to the fit.
if (q) {
  if (!q.view) fail.push("window.__quartz.view is not there");
  else {
    let before = null, zoomed = null, back = null, mark = 0, decimals = 0;
    const span = v => v.x1 - v.x0;
    const probes = [
      { at: 20000, fn: (Q, L) => { before = Q.view(); for (let i = 0; i < 6; i++) for (const f of L.wheel || []) f({ clientX: 960, clientY: 500, deltaY: -400, preventDefault() {} }); } },
      { at: 30000, fn: (Q, L, drawn) => { zoomed = Q.view(); mark = drawn.length; } },
      { at: 32000, fn: (Q, L, drawn) => { decimals = drawn.slice(mark).filter(t => /^[+−]?\d+\.\d+$/.test(t)).length; for (const f of L.dblclick || []) f({}); } },
      { at: 45000, fn: Q => { back = Q.view(); } },
    ];
    await run({ search: `?fixture=${path.relative(base, path.resolve(fixturePath))}&speed=1`, fetchImpl: serveFixture, seconds: 46, during: probes });
    if (!before || !zoomed || !back) fail.push("the zoom scenario did not run");
    else {
      if (!(span(zoomed) < 0.5 * span(before))) fail.push(`the wheel did not zoom: x span ${span(before).toFixed(2)} -> ${span(zoomed).toFixed(2)}`);
      if (decimals < 3) fail.push(`zoomed in, the x axis drew ${decimals} decimal labels`);
      if (!(span(back) > 0.8 * span(before))) fail.push(`a double click did not hand the view back: ${span(back).toFixed(2)} against ${span(before).toFixed(2)}`);
    }
  }
}

// 4e. The strip below the plot (818..938 at 1080) shares its x axis: the
// wheel there zooms x alone, a drag there moves x alone, and a double click
// hands the whole room back.
if (q && q.view) {
  let before = null, zoomed = null, dragged = null, back = null;
  const span = v => v.x1 - v.x0, yspan = v => v.y1 - v.y0;
  const at = (x, y) => ({ clientX: x, clientY: y, deltaY: -400, preventDefault() {} });
  const probes = [
    { at: 20000, fn: (Q, L) => { before = Q.view(); for (let i = 0; i < 4; i++) for (const f of L.wheel || []) f(at(960, 880)); } },
    { at: 30000, fn: (Q, L) => { zoomed = Q.view();
      for (const f of L.mousedown || []) f(at(900, 880)); for (const f of L.mousemove || []) f(at(1000, 840)); for (const f of L.mouseup || []) f(at(1000, 840)); } },
    { at: 30500, fn: (Q, L) => { dragged = Q.view(); for (const f of L.dblclick || []) f({}); } },
    { at: 44000, fn: Q => { back = Q.view(); } },
  ];
  await run({ search: `?fixture=${path.relative(base, path.resolve(fixturePath))}&speed=1`, fetchImpl: serveFixture, seconds: 45, during: probes });
  if (!before || !zoomed || !dragged || !back) fail.push("the strip zoom scenario did not run");
  else {
    if (!(span(zoomed) < 0.6 * span(before))) fail.push(`the wheel over the strip did not zoom x: ${span(before).toFixed(2)} -> ${span(zoomed).toFixed(2)}`);
    if (Math.abs(yspan(zoomed) - yspan(before)) > 0.1 * yspan(before)) fail.push(`the wheel over the strip moved y: ${yspan(before).toFixed(4)} -> ${yspan(zoomed).toFixed(4)}`);
    if (!(Math.abs(dragged.x0 - zoomed.x0) > 1e-6)) fail.push("a drag over the strip did not move x");
    if (Math.abs(dragged.y0 - zoomed.y0) > 1e-9) fail.push("a drag over the strip moved y");
    if (!(span(back) > 0.8 * span(before))) fail.push("a double click did not hand back the whole room after the strip zoom");
  }
}

// 4f. A recording has a speed slider and says where it stands; live there is
// none. Changing speed keeps the playback where it is.
{
  let p1 = null, p2 = null, p3 = null, shown = null, said = null;
  const ph = Q => (Q && Q.playhead ? Q.playhead() : null);
  const r = await run({ search: `?fixture=${path.relative(base, path.resolve(fixturePath))}&speed=1`, fetchImpl: serveFixture, seconds: 15,
    during: [
      { at: 10000, fn: Q => { p1 = ph(Q); } },
      { at: 10250, fn: (Q, L, d, els) => { shown = els.play && els.play.style.display; const sl = els.speed;
        if (sl) { sl.value = "4"; sl.fire("input"); } p2 = ph(Q); said = els["speed-v"] && els["speed-v"].textContent; } },
      { at: 12250, fn: Q => { p3 = ph(Q); } },
    ] });
  if (p1 === null || !isFinite(p1)) fail.push("window.__quartz.playhead is not there");
  else {
    if (Math.abs(p2 - p1) > 1) fail.push(`a speed change moved the playback from ${p1.toFixed(1)} s to ${p2.toFixed(1)} s`);
    if (!(p3 - p2 > 30 && p3 - p2 < 50)) fail.push(`at 20x, 2 s moved the playback ${(p3 - p2).toFixed(1)} s`);
    if (said !== "20×") fail.push(`the slider at its top said ${JSON.stringify(said)}`);
    if (shown === "none") fail.push("a recording showed no speed slider");
    if (!r.els.playhead || !/^\d\d:\d\d \/ \d\d:\d\d$/.test(r.els.playhead.textContent)) fail.push(`the playhead read ${JSON.stringify(r.els.playhead.textContent)}`);
  }
  const live = await run({ search: "", fetchImpl: async () => { throw new Error("refused"); }, seconds: 2 });
  if (live.els.play && live.els.play.style.display !== "none") fail.push("live, a speed slider was shown");
}

// 5b. server.py up and monasd down: server.py answers 502 with an error body,
// which is monasd not answering too, not an empty room.
const proxyOnly = await run({ search: "", fetchImpl: async () => ({ ok: false, status: 502, json: async () => ({ error: "<urlopen error [Errno 111] Connection refused>" }) }), seconds: 6 });
if (!proxyOnly.drawn.includes("Waiting for monasd")) fail.push("a 502 from server.py was not said as monasd not answering");

// 5d. One census asked at a time: while an answer is outstanding the next poll
// waits, so an older census can never land after a newer one.
{
  const held = [];
  let asked = 0, before = -1;
  const census = { testimony: { stale: false, feed_loss: false, absent: null }, devices: [] };
  await run({ search: "", seconds: 7, overlap: true,
    fetchImpl: async url => {
      if (String(url).startsWith("/v1/net/census")) { asked++; return new Promise(res => held.push(() => res({ ok: true, status: 200, json: async () => census }))); }
      if (String(url).startsWith("/v1/provenance")) return { ok: true, status: 200, json: async () => ({}) };
      throw new Error("refused");
    },
    during: [{ at: 4900, fn: () => { before = asked; for (const f of held.splice(0)) f(); } }] });
  if (before !== 1) fail.push(`${before} census requests went out while the first was unanswered`);
  if (asked < 2) fail.push("after the first answer, the page stopped asking");
}

// 5f. An answer monasd itself gave, not server.py's 502, is shown in its words.
{
  const r = await run({ search: "", seconds: 4, fetchImpl: async url => {
    if (String(url).startsWith("/v1/net/census")) return { ok: false, status: 404, json: async () => ({ reason: "no such route <b>x</b>" }) };
    if (String(url).startsWith("/quartz/status")) return { ok: true, status: 200, json: async () => ({ live: true, monasd: "running" }) };
    return { ok: true, status: 200, json: async () => ({}) };
  } });
  const body = r.html.join("\n");
  if (!r.drawn.includes("monasd answered 404")) fail.push("a 404 from monasd was not titled as monasd's answer");
  if (!body.includes("no such route &lt;b&gt;x&lt;/b&gt;")) fail.push("a 404 from monasd was not shown in its words");
  if (/<b>x/.test(body)) fail.push("monasd's words reached the page as markup");
}

// 5g. Small honesty: a value that rounds to zero is drawn 0.00, with no
// sign it does not have; and a speed that is not a positive number plays at 1,
// not frozen at the first poll.
{
  const dev = (address, ppm) => ({ address, kind: "static", company: "Acme", packets: 50,
    crystal_offset_ppm: { value: ppm, sigma: 0.01 }, modulation_index: { value: 0.5, sigma: 0.0005 }, first_seen_s: 1, last_seen_s: 0 });
  const polls = [];
  for (let t = 0; t <= 60; t += 5) polls.push({ t, census: { testimony: { stale: false, feed_loss: false, absent: null },
    devices: [dev("Acme #1", -0.001), ...(t >= 30 ? [dev("Acme #2", 3)] : [])] } });
  const rec = { reference: "unreferenced", device: "HackRF One", polls };
  const serveRec = async () => ({ ok: true, status: 200, json: async () => rec });
  const z = await run({ search: "?fixture=zero.json", fetchImpl: serveRec, seconds: 20 });
  if (!z.painted.includes("0.00")) fail.push("a value near zero was not labelled 0.00");
  for (const t of z.drawn) if (/^[+−]0\.00$/.test(t)) { fail.push(`a value near zero was drawn ${t}`); break; }
  let n = null;
  await run({ search: "?fixture=zero.json&speed=-5", fetchImpl: serveRec, seconds: 46,
    during: [{ at: 45000, fn: Q => { n = Q.devices().length; } }] });
  if (n !== 2) fail.push(`speed=-5 played ${n} devices by 45 s, as if frozen at the start`);
  // Left out, the speed is 5: the device that arrives 30 s into the
  // recording is there 7 s in.
  let m = null;
  await run({ search: "?fixture=zero.json", fetchImpl: serveRec, seconds: 8,
    during: [{ at: 7000, fn: Q => { m = Q.devices().length; } }] });
  if (m !== 2) fail.push(`with no speed given, ${m} devices by 7 s: not five times faster`);
}

// 5c. ?fixture= plays files from the page's own folder only: anything with a
// scheme or a host is refused, never fetched.
for (const bad of ["data:application/json,{}", "//example.org/x.json", "https://example.org/x.json"]) {
  const r = await run({ search: `?fixture=${encodeURIComponent(bad)}`, fetchImpl: serveFixture, seconds: 3 });
  if (r.asked.some(u => u.includes(":") || u.startsWith("//"))) fail.push(`?fixture=${bad} was fetched`);
  if (!r.drawn.some(t => /own folder/.test(t))) fail.push(`?fixture=${bad} was not refused in words`);
}

// 5. A monasd that does not answer is said so, and the page keeps asking.
const dead = await run({ search: "", fetchImpl: async () => { throw new Error("refused"); }, seconds: 6 });
// It says what to do, from what server.py knows: started without --live,
// monasd not installed, or monasd stopped (its last words, as text); and
// always the recording to watch instead. The panel and the footer have
// nothing to show and show nothing.
if (!dead.drawn.includes("Waiting for monasd")) fail.push("an unanswering monasd was not said so");
{
  const body = dead.html.join("\n");
  if (!body.includes("python3 -I server.py --live")) fail.push("waiting for monasd, the page did not give the command that starts it");
  if (!body.includes('href="?fixture&amp;speed=5"')) fail.push("waiting for monasd, the page did not offer the recording");
  if (dead.drawn.some(t => /…/.test(t))) fail.push("waiting for monasd, a placeholder (…) was shown");
  if (/>…</.test(fs.readFileSync(htmlPath, "utf8"))) fail.push("the page carries a placeholder (…) before anything is known");
  if (!dead.els.spot || !dead.els.spot.classList.has("is-empty")) fail.push("waiting for monasd, the spotlight panel was not left empty");
}
for (const [status, want, title] of [
  [{ live: false }, "python3 -I server.py --live", "Waiting for monasd"],
  [{ live: true, monasd: "not installed" }, "cargo install monasd --locked", "monasd is not installed"],
  [{ live: true, monasd: "stopped", last: "monasd: no radio found. <b>x</b>" }, "no radio found. &lt;b&gt;x&lt;/b&gt;", "monasd stopped"],
]) {
  const r = await run({ search: "", seconds: 4, fetchImpl: async url => {
    if (String(url).startsWith("/quartz/status")) return { ok: true, status: 200, json: async () => status };
    throw new Error("refused");
  } });
  const body = r.html.join("\n");
  if (!r.drawn.includes(title)) fail.push(`server.py said ${JSON.stringify(status)}, the page did not title it ${JSON.stringify(title)}`);
  if (!body.includes(want)) fail.push(`server.py said ${JSON.stringify(status)}, the page did not say ${JSON.stringify(want)}`);
  if (/<b>x/.test(body)) fail.push("monasd's last words reached the page as markup");
}
if (dead.fetches < 5) fail.push(`the page stopped asking: ${dead.fetches} requests in 6 s`);

console.log(fail.length ? "FAIL\n" + [...new Set(fail)].join("\n") : `PASS (${want.size} link${want.size === 1 ? "" : "s"} over the playback)`);
process.exit(fail.length ? 1 : 0);

// Headless validation of the path-cover experiment on the real dataset.
// Run: node validate.mjs
import { readFileSync } from 'node:fs';
import { extractTrips, neededDemand, corridorCells, dedupeCandidates, greedyCover,
         buildPathField, bendTrip, selectedUnion, tripCoverage, censusBaseline }
  from './engine.mjs';

const meta = JSON.parse(readFileSync('../trail-lab/data/meta.json'));
const buf = readFileSync('../trail-lab/data/trace.bin');
const trace = new Uint16Array(buf.buffer, buf.byteOffset, buf.length / 2);

const cell = 16, cols = Math.ceil(meta.width / cell), rows = Math.ceil(meta.height / cell);
const fpd = Math.round(3000 / meta.sample_every);
const P = { minStep: 24, maxJump: 340, minLen: 192, radius: 24, theta: 0.95,
            minGainFrac: 0.002, dedupe: 0.6 };

console.log(`== ${meta.agents} agents × ${meta.days} days (${meta.frames} samples) ==`);

// --- 1. Extraction sanity ---------------------------------------------------
const t0 = Date.now();
const raw = extractTrips(trace, meta.agents, meta.frames,
  { minStep: P.minStep, maxJump: P.maxJump, minLen: P.minLen, fromFrame: 1 });
const byDay = new Array(meta.days).fill(0);
let totLen = 0;
for (const t of raw) { byDay[Math.min(meta.days - 1, Math.floor(t.f0 / fpd))]++; totLen += t.len; }
console.log(`extract: ${raw.length} trips, ${(totLen / 1000).toFixed(0)}ku walked, ${Date.now() - t0}ms`);
console.log(`trips/day: ${byDay.join(' ')}`);

// --- 2. Daily replay: cumulative, inclination on/off -------------------------
function dailyReplay(follow) {
  let pool = [], field = null;
  const out = [];
  for (let d = 1; d <= meta.days; d++) {
    for (const t of raw) {
      if (t.f0 < (d - 1) * fpd || t.f0 >= d * fpd) continue;
      const pts = field ? bendTrip(t.pts, field, P.radius, follow) : t.pts;
      pool.push({
        cells: corridorCells(pts, cols, rows, cell, P.radius),
        trip: pts === t.pts ? t : { pts, len: t.len, f0: t.f0 },
      });
    }
    if (!pool.length) continue;
    const { demand, mass } = neededDemand(pool, cols * rows);
    const { pool: sol } = dedupeCandidates(pool, cols, rows, cell, P.dedupe);
    const res = greedyCover(sol, demand, mass, P.theta, P.minGainFrac);
    field = buildPathField(res.selected.map((i) => sol[i]), cols, rows, cell);
    const mask = selectedUnion(sol, res.selected, cols * rows);
    const serve = tripCoverage(pool.map((c) => c.trip), mask, cols, rows, cell);
    const base = censusBaseline(pool.map((c) => c.trip), meta.markets);
    out.push({ d, trips: pool.length, pool: sol.length, paths: res.selected.length,
               dropped: res.dropped, cov: res.served / mass,
               fullPct: serve.fullPct, onNet: serve.onNetPct, bp: base.roads.length });
  }
  return out;
}

for (const f of [0, 0.6]) {
  const ts = Date.now();
  const s = dailyReplay(f);
  console.log(`\n== daily replay, appeal ${f * 100}% (${((Date.now() - ts) / 1000).toFixed(1)}s) ==`);
  console.log('day  trips  cands  paths  drop  cov%   full%  onNet%  gameRoads');
  for (const v of s) {
    console.log(
      `${String(v.d).padStart(3)}  ${String(v.trips).padStart(5)}  ${String(v.pool).padStart(5)}` +
      `  ${String(v.paths).padStart(5)}  ${String(v.dropped).padStart(4)}  ` +
      `${(v.cov * 100).toFixed(1).padStart(5)}  ${(v.fullPct * 100).toFixed(0).padStart(4)}  ` +
      `${(v.onNet * 100).toFixed(0).padStart(5)}  ${String(v.bp).padStart(8)}`);
  }
}

// --- 3. Static solve, last 3 days -------------------------------------------
const fromFrame = Math.max(1, meta.frames - 3 * fpd);
const trips3 = extractTrips(trace, meta.agents, meta.frames,
  { minStep: P.minStep, maxJump: P.maxJump, minLen: P.minLen, fromFrame });
const all3 = trips3.map((t) => ({ cells: corridorCells(t.pts, cols, rows, cell, P.radius), trip: t }));
const { demand: d3, mass: m3 } = neededDemand(all3, cols * rows);
const { pool: p3, merged: mg3 } = dedupeCandidates(all3, cols, rows, cell, P.dedupe);
const ts3 = Date.now();
const r3 = greedyCover(p3, d3, m3, P.theta, P.minGainFrac);
const solve3 = Date.now() - ts3;
const mask3 = selectedUnion(p3, r3.selected, cols * rows);
const serve3 = tripCoverage(trips3, mask3, cols, rows, cell);
const base3 = censusBaseline(trips3, meta.markets);
const bc3 = base3.roads.map((t) => ({ cells: corridorCells(t.pts, cols, rows, cell, P.radius), trip: t }));
const bm3 = selectedUnion(bc3, bc3.map((_, i) => i), cols * rows);
let bs3 = 0;
for (let i = 0; i < bm3.length; i++) bs3 += d3[i] * bm3[i];
const bserve3 = tripCoverage(trips3, bm3, cols, rows, cell);

console.log(`\n== last-3-days static solve ==`);
console.log(`min-cover : ${r3.selected.length} paths (dropped ${r3.dropped}) serve ` +
  `${(r3.served / m3 * 100).toFixed(1)}% demand · ${(serve3.fullPct * 100).toFixed(0)}% trips fully · ` +
  `${(serve3.onNetPct * 100).toFixed(0)}% dist on-net · solve ${solve3}ms`);
console.log(`game rule : ${bc3.length} roads serve ${(bs3 / m3 * 100).toFixed(1)}% demand · ` +
  `${(bserve3.fullPct * 100).toFixed(0)}% trips fully · ${(bserve3.onNetPct * 100).toFixed(0)}% dist on-net`);
console.log(`pool      : ${trips3.length} trips → ${p3.length} candidates (${mg3} merged)`);

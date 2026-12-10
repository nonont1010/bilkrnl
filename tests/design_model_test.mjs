// Tests for docs/assets/js/crucible-model.js. Expected values are derived by hand from
// docs/research/2026-12-09-crucible-design-space-model.md, not from the implementation.
// Run: node --test tests/design_model_test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const M = createRequire(import.meta.url)('../docs/assets/js/crucible-model.js');
const run = (p = {}) => M.evaluate(p);

function close(actual, expected, label, rel = 1e-9) {
  assert.ok(
    Math.abs(actual - expected) <= rel * Math.max(1e-9, Math.abs(expected)),
    `${label}: got ${actual}, expected ${expected}`,
  );
}
const sum = (o) => Object.values(o).reduce((a, b) => a + b, 0);
const hasFlag = (r, text) => r.flags.some((f) => f.includes(text));

const F = {
  fit: 'job does not fit in a chamber group',
  reticle: 'die exceeds reticle limit',
  power: 'over power budget',
  peak: 'scrub peak exceeds',
  hot: 'junction over 105',
  mutex: 'needs a per-tile mutex',
};
const METRIC_KEYS = [
  'dieArea', 'power', 'peakPower', 'tjC', 'hotspotC', 'powerDensity', 'latencyUs', 'scrubUs', 'loadUs', 'runUs',
  'throughput', 'utilisation', 'tops', 'topsPerW', 'topsPerMm2', 'energyPerJobMJ', 'sramTax', 'groupMiB',
  'crosspoints',
];
const DEFAULTS = {
  node: 5, clockGHz: 1.0, sramMiB: 160, roFraction: 0.4, groups: 8, tiles: 16, tilesPerJob: 16, concurrency: 'single',
  scrubBpc: 64, scrubbers: 1, macsPerByte: 12500, arrayUtil: 1, jobMiB: 1, hostGBs: 64, cooling: 'air', ambientC: 35,
  powerBudgetW: 300,
};
const NODE = {
  7: { sram: 1.7, logic: 1.6, energy: 1.35, leak: 0.9 },
  5: { sram: 1.4, logic: 1.0, energy: 1.0, leak: 1.0 },
  3: { sram: 1.3, logic: 0.65, energy: 0.75, leak: 1.15 },
};
const THETA = { passive: 1.0, air: 0.2, coldplate: 0.08 };

test('interface: DEFAULTS, PARAMS, METRICS', () => {
  for (const [k, v] of Object.entries(DEFAULTS)) assert.equal(M.DEFAULTS[k], v, k);
  assert.deepEqual(M.PARAMS.map((p) => p.key).sort(), Object.keys(DEFAULTS).sort());
  assert.deepEqual(M.METRICS.map((m) => m.key).sort(), [...METRIC_KEYS].sort());
  assert.equal(globalThis.CrucibleModel, M);
});

test('default point: organisation and time', () => {
  const r = run();
  close(r.groupMiB, 12, 'groupMiB');
  assert.equal(r.runners, 1);
  assert.equal(r.bpc, 64);
  close(r.scrubUs, 196.608, 'scrubUs'); // 12*2^20/64 = 196608 clocks
  close(r.loadUs, 16.384, 'loadUs'); // 2^20/64e9
  close(r.latencyUs, 262.992, 'latencyUs');
  close(r.throughput, 1 / 196.608e-6, 'throughput');
  assert.equal(r.bottleneck, 'scrub');
  close(r.utilisation, 50 / 196.608, 'utilisation');
  close(r.sramTax, 0.125, 'sramTax');
  assert.equal(r.crosspoints, 8);
});

test('default point: area, power, heat, derived', () => {
  const r = run();
  const a = r.areaBreakdown;
  close(a.sram, 224, 'sram');
  close(a.compute, 96, 'compute');
  close(a.crossbar, 16, 'crossbar');
  close(a.scrub, 0.1, 'scrub');
  close(a.io, 64, 'io');
  close(r.dieArea, 400.1, 'dieArea');
  const p = r.powerBreakdown;
  close(p.computeDyn, 16 * 6.5 * 50 / 196.608, 'computeDyn');
  close(p.sramDyn, 16 * 0.256 * 50 / 196.608, 'sramDyn');
  close(p.scrubDyn, 0.08, 'scrubDyn');
  close(p.clockTree, 8.96, 'clockTree');
  // independent iteration of T = 35 + 0.2*P(T), leakage = 11.205*2^((T-60)/30)
  const dyn = (16 * 6.5 + 16 * 0.256) * 50 / 196.608 + 0.08 + 8.96;
  let t = 35;
  for (let i = 0; i < 100; i++) t = 35 + 0.2 * (dyn + 11.205 * 2 ** ((t - 60) / 30));
  close(r.tjC, t, 'tjC', 1e-3);
  close(r.power, (t - 35) / 0.2, 'power', 1e-3);
  close(p.leakage, 11.205 * 2 ** ((r.tjC - 60) / 30), 'leakage', 1e-3);
  close(r.peakPower, r.power, 'peakPower'); // one always-busy scrubber: average = peak
  close(r.hotspotC - r.tjC, 15 * 6.5 / 6, 'hotspot rise');
  close(r.powerDensity, r.power / 400.1, 'powerDensity');
  close(r.tops, 16 * 32.768 * 50 / 196.608, 'tops');
  close(r.topsPerW, r.tops / r.power, 'topsPerW');
  close(r.topsPerMm2, r.tops / 400.1, 'topsPerMm2');
  close(r.energyPerJobMJ, r.power * 196.608e-6 * 1000, 'energyPerJobMJ');
  assert.deepEqual(r.flags, []);
  assert.equal(r.feasible, true);
});

test('scrub time and the bpc cap', () => {
  const wide = run({ scrubBpc: 8192 });
  assert.equal(wide.bpc, 3072); // 12 MiB * 256
  close(wide.scrubUs, 4.096, 'scrubUs capped');
  close(run({ scrubBpc: 128 }).scrubUs, 98.304, 'scrubUs 128');
  close(run({ clockGHz: 2 }).scrubUs, 98.304, 'scrubUs 2 GHz');
  const tiny = run({ sramMiB: 16, roFraction: 0.8, groups: 16 });
  close(tiny.groupMiB, 0.2, 'tiny groupMiB');
  close(tiny.bpc, 51.2, 'cap below 64');
  close(tiny.scrubUs, 4.096, 'tiny scrubUs');
  close(tiny.areaBreakdown.scrub, 0.1, 'scrub area is not reduced below 0.1');
});

test('bottleneck: compute', () => {
  const r = run({ scrubBpc: 3072 });
  assert.equal(r.bottleneck, 'compute');
  close(r.throughput, 20000, 'throughput');
  close(r.utilisation, 1, 'utilisation');
});

test('bottleneck: scrub, two scrubbers double the bound', () => {
  const r = run({ scrubbers: 2 });
  assert.equal(r.bottleneck, 'scrub');
  close(r.throughput, 2 / 196.608e-6, 'throughput');
});

test('bottleneck: chambers', () => {
  const r = run({ groups: 1 });
  assert.equal(r.bottleneck, 'chambers');
  close(r.throughput, 1 / (16.384e-6 + 50e-6 + 1572.864e-6), 'throughput');
});

test('bottleneck: host-link', () => {
  const r = run({ jobMiB: 8, macsPerByte: 31.25, scrubBpc: 3072 });
  assert.equal(r.bottleneck, 'host-link');
  close(r.throughput, 1 / 131.072e-6, 'throughput');
});

test('per-tile concurrency: runners, crosspoints, note only', () => {
  const r = run({ concurrency: 'per-tile', tilesPerJob: 1 });
  assert.equal(r.runners, 8);
  assert.equal(r.crosspoints, 64);
  close(r.utilisation, r.throughput * 800e-6 / 8, 'utilisation');
  assert.ok(hasFlag(r, F.mutex));
  assert.equal(r.feasible, true);
  assert.equal(run({ concurrency: 'per-tile', tilesPerJob: 1, tiles: 4 }).runners, 4);
});

test('area sum with other node, no crossbar, wide scrubbers', () => {
  const r = run({ node: 7, groups: 1, scrubBpc: 3072, scrubbers: 2 });
  const a = r.areaBreakdown;
  close(a.sram, 272, 'sram');
  close(a.compute, 153.6, 'compute');
  assert.equal(a.crossbar, 0);
  close(a.scrub, 1.6, 'scrub');
  close(a.io, 64, 'io');
  close(r.dieArea, 491.2, 'dieArea');
  assert.equal(r.crosspoints, 0);
});

test('voltage and node scaling of dynamic power', () => {
  const r = run({ node: 3, clockGHz: 2, scrubBpc: 3072 });
  const e = 0.75 * (0.95 / 0.75) ** 2;
  const fu = r.throughput * 25e-6; // one job holds all 16 tiles
  close(r.powerBreakdown.computeDyn, 16 * 6.5 * e * 2 * fu, 'computeDyn');
  close(r.powerBreakdown.sramDyn, 16 * r.throughput * 25e-6 * 2e9 * 256 * e * 1e-12, 'sramDyn');
  close(r.powerBreakdown.clockTree, 0.08 * (r.areaBreakdown.compute + r.areaBreakdown.crossbar) / 0.65 * e * 2, 'clockTree');
  close(r.peakPower, r.power - r.powerBreakdown.scrubDyn + 3072 / 8 * 10e-12 * e * 2e9, 'peakPower');
});

function assertThermal(p, r) {
  const q = { ...DEFAULTS, ...p };
  close(r.power, sum(r.powerBreakdown), 'power = sum', 1e-6);
  close(r.dieArea, sum(r.areaBreakdown), 'area = sum');
  if (r.tjC >= 200) {
    assert.ok(hasFlag(r, F.hot), 'runaway must flag');
    return;
  }
  assert.ok(Math.abs(r.tjC - (q.ambientC + THETA[q.cooling] * r.power)) < 0.1,
    `fixed point: tj ${r.tjC} vs ${q.ambientC + THETA[q.cooling] * r.power} for ${JSON.stringify(p)}`);
  const a = r.areaBreakdown;
  const v = 0.55 + 0.2 * q.clockGHz;
  const leak = (0.015 * q.sramMiB + 0.05 * (a.compute + a.crossbar + a.scrub + a.io))
    * NODE[q.node].leak * (v / 0.75) * 2 ** ((r.tjC - 60) / 30);
  close(r.powerBreakdown.leakage, leak, 'leakage at tj', 0.01);
}

test('thermal fixed point holds for each cooling option', () => {
  for (const cooling of Object.keys(THETA)) assertThermal({ cooling }, run({ cooling }));
});

test('flag: job does not fit', () => {
  const r = run({ jobMiB: 16 });
  assert.ok(hasFlag(r, F.fit));
  assert.equal(r.feasible, false);
  assert.ok(!hasFlag(run({ jobMiB: 12 }), F.fit), 'equal size fits');
});

test('flag: reticle', () => {
  const r = run({ node: 7, sramMiB: 512, tiles: 64 });
  assert.ok(r.dieArea > 858);
  assert.ok(hasFlag(r, F.reticle));
  assert.equal(r.feasible, false);
});

test('flag: over power budget', () => {
  const r = run({ concurrency: 'per-tile', tilesPerJob: 1, groups: 16, scrubBpc: 3072, scrubbers: 8, macsPerByte: 1250000, powerBudgetW: 25 });
  assert.ok(r.power > 25);
  assert.ok(hasFlag(r, F.power));
  assert.equal(r.feasible, false);
});

test('flag: scrub peak only', () => {
  const r = run({ scrubBpc: 3072, scrubbers: 8, macsPerByte: 1250000, powerBudgetW: 25, tiles: 1 });
  assert.ok(r.power < 25, `power ${r.power}`);
  close(r.peakPower - r.power + r.powerBreakdown.scrubDyn, 30.72, 'scrubPeak');
  assert.ok(hasFlag(r, F.peak));
  assert.ok(!hasFlag(r, F.power));
  assert.equal(r.feasible, false);
});

test('flag: junction over 105 / thermal runaway', () => {
  const r = run({ node: 3, clockGHz: 2, sramMiB: 512, tiles: 64, groups: 16, cooling: 'passive', ambientC: 60 });
  assert.equal(r.tjC, 200);
  assert.ok(hasFlag(r, F.hot));
  assert.equal(r.feasible, false);
  for (const k of METRIC_KEYS) assert.ok(Number.isFinite(r[k]), k);
});

function rng(seed) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
function randomParams(rand) {
  const pick = (a) => a[Math.floor(rand() * a.length)];
  const step = (lo, hi, s) => +(lo + s * Math.floor(rand() * (Math.round((hi - lo) / s) + 1))).toFixed(4);
  const log = (lo, hi) => lo * (hi / lo) ** rand();
  return {
    node: pick([7, 5, 3]), clockGHz: step(0.1, 2, 0.05), sramMiB: step(16, 512, 8), roFraction: step(0, 0.8, 0.05),
    groups: step(1, 16, 1), tiles: step(1, 64, 1), tilesPerJob: step(1, 64, 1), concurrency: pick(['single', 'per-tile']),
    scrubBpc: pick([64, 128, 256, 512, 1024, 3072, 8192]), scrubbers: step(1, 8, 1), macsPerByte: log(1, 1e7),
    jobMiB: log(0.0625, 64), hostGBs: step(16, 256, 16), cooling: pick(['passive', 'air', 'coldplate']),
    ambientC: step(15, 60, 1), powerBudgetW: step(25, 700, 25),
  };
}

test('properties over random valid inputs', () => {
  const rand = rng(12345);
  for (let i = 0; i < 3000; i++) {
    const p = randomParams(rand);
    const r = run(p);
    const ctx = JSON.stringify(p);
    for (const k of METRIC_KEYS) assert.ok(Number.isFinite(r[k]), `${k}=${r[k]} ${ctx}`);

    const groupMiB = p.sramMiB * (1 - p.roFraction) / p.groups;
    const jobTiles = Math.min(p.tilesPerJob, p.tiles);
    const runners = p.concurrency === 'single' ? 1 : Math.max(1, Math.min(Math.floor(p.tiles / jobTiles), p.groups));
    const bpc = Math.min(p.scrubBpc, groupMiB * 256);
    const hz = p.clockGHz * 1e9;
    const tScrub = groupMiB * 2 ** 20 / bpc / hz;
    const tRun = p.macsPerByte * p.jobMiB * 2 ** 20 / (Math.min(p.tilesPerJob, p.tiles) * 16384 * p.clockGHz * 1e9);
    const tLoad = p.jobMiB * 2 ** 20 / (p.hostGBs * 1e9);
    const bounds = {
      compute: runners / tRun,
      scrub: p.scrubbers / tScrub,
      chambers: p.groups / (tLoad + tRun + tScrub),
      'host-link': 1 / tLoad,
    };
    for (const [name, b] of Object.entries(bounds)) {
      assert.ok(r.throughput <= b * (1 + 1e-9), `throughput above ${name} ${ctx}`);
    }
    close(r.throughput, Math.min(...Object.values(bounds)), `throughput ${ctx}`);
    close(r.throughput, bounds[r.bottleneck], `bottleneck ${r.bottleneck} ${ctx}`);
    for (const k of ['utilisation', 'sramTax']) {
      assert.ok(r[k] >= 0 && r[k] <= 1 + 1e-9, `${k}=${r[k]} ${ctx}`);
    }
    assertThermal(p, r);

    const bad = {
      [F.fit]: p.jobMiB > r.groupMiB,
      [F.reticle]: r.dieArea > 858,
      [F.power]: r.power > p.powerBudgetW,
      [F.peak]: r.peakPower > 1.5 * p.powerBudgetW,
    };
    for (const [text, on] of Object.entries(bad)) assert.equal(hasFlag(r, text), on, `${text} ${ctx}`);
    if (r.tjC > 105) assert.ok(hasFlag(r, F.hot), ctx);
    assert.equal(hasFlag(r, F.mutex), p.concurrency === 'per-tile', ctx);
    assert.equal(r.feasible, !(Object.values(bad).some(Boolean) || hasFlag(r, F.hot)), ctx);
  }
});

test('die area is monotonic in sramMiB', () => {
  const rand = rng(99);
  for (let i = 0; i < 100; i++) {
    const p = randomParams(rand);
    let prev = -Infinity;
    for (let s = 16; s <= 512; s += 8) {
      const area = run({ ...p, sramMiB: s }).dieArea;
      assert.ok(area > prev, `sramMiB ${s}: ${area} <= ${prev} ${JSON.stringify(p)}`);
      prev = area;
    }
  }
});

test('run time follows MACs per byte and job size', () => {
  close(run().runUs, 50, 'default run time');
  close(run({ jobMiB: 2 }).runUs, 100, 'twice the job');
  close(run({ macsPerByte: 4000 }).runUs, 16, 'host-link break-even');
  close(run({ macsPerByte: 4000 }).loadUs, 16.384, 'load at break-even');
  close(run({ tiles: 8 }).runUs, 100, 'half the tiles');
});

test('array utilisation slows compute and lowers effective TOPS', () => {
  const full = run({ scrubBpc: 3072 });
  const half = run({ scrubBpc: 3072, arrayUtil: 0.5 });
  close(half.runUs, 2 * full.runUs, 'run time doubles');
  close(half.throughput, full.throughput / 2, 'compute-bound throughput halves');
  close(half.tops, full.tops / 2, 'effective TOPS halves');
  close(half.powerBreakdown.computeDyn, full.powerBreakdown.computeDyn, 'busy tiles draw the same');
  close(half.powerBreakdown.sramDyn, full.powerBreakdown.sramDyn / 2, 'half the data per second');
});

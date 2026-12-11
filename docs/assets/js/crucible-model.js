// Crucible design-space model: first-order, uncalibrated.
// Spec: docs/research/2026-12-09-crucible-design-space-model.md
(function () {
  'use strict';

  const range = (key, label, unit, def, min, max, step, log) =>
    ({ key, label, unit, type: 'range', def, min, max, step, log: !!log });
  const int = (key, label, def, min, max) =>
    ({ key, label, unit: '', type: 'int', def, min, max, step: 1, log: false });
  const choice = (key, label, unit, def, choices) =>
    ({ key, label, unit, type: 'choice', def, choices, log: false });

  const SPECS = [
    choice('node', 'Process node', 'nm', 5, [7, 5, 3]),
    range('clockGHz', 'Clock', 'GHz', 1.0, 0.1, 2.0, 0.05),
    range('sramMiB', 'On-die SRAM', 'MiB', 160, 16, 512, 8),
    range('roFraction', 'Read-only weight share', '', 0.4, 0, 0.8, 0.05),
    int('groups', 'Chamber bank groups (K)', 8, 1, 16),
    int('tiles', 'XL_SYS tiles', 16, 1, 64),
    int('tilesPerJob', 'Tiles one job can use', 16, 1, 64),
    choice('concurrency', 'Concurrency', '', 'single', ['single', 'per-tile']),
    choice('scrubBpc', 'Scrub width', 'B/clk', 64, [64, 128, 256, 512, 1024, 3072, 8192]),
    int('scrubbers', 'Scrub engines', 1, 1, 8),
    range('macsPerByte', 'MACs per job byte', 'MAC/B', 12500, 1, 1e7, 1, true),
    range('arrayUtil', 'Array utilisation', '', 1, 0.05, 1, 0.01),
    range('jobMiB', 'Job footprint', 'MiB', 1, 0.0625, 64, 0.0625, true),
    range('hostGBs', 'Host link bandwidth', 'GB/s', 64, 16, 256, 16),
    choice('cooling', 'Cooling', '', 'air', ['passive', 'air', 'coldplate']),
    range('ambientC', 'Ambient / coolant', '°C', 35, 15, 60, 1),
    range('powerBudgetW', 'Board power limit', 'W', 300, 25, 700, 25),
  ];

  const DEFAULTS = Object.fromEntries(SPECS.map(s => [s.key, s.def]));
  const PARAMS = SPECS.map(({ def, ...p }) => p);

  const METRICS = [
    ['dieArea', 'Die area', 'mm²', 'low'],
    ['power', 'Power', 'W', 'low'],
    ['peakPower', 'Peak power', 'W', 'low'],
    ['tjC', 'Junction temperature', '°C', 'low'],
    ['hotspotC', 'Hotspot temperature', '°C', 'low'],
    ['powerDensity', 'Power density', 'W/mm²', 'low'],
    ['latencyUs', 'Job latency', 'µs', 'low'],
    ['scrubUs', 'Scrub time', 'µs', 'low'],
    ['loadUs', 'Load time', 'µs', 'low'],
    ['runUs', 'Run time', 'µs', 'low'],
    ['throughput', 'Throughput', 'jobs/s', 'high'],
    ['utilisation', 'Runner utilisation', '', 'high'],
    ['tops', 'Effective INT8', 'TOPS', 'high'],
    ['topsPerW', 'Efficiency', 'TOPS/W', 'high'],
    ['topsPerMm2', 'Area efficiency', 'TOPS/mm²', 'high'],
    ['energyPerJobMJ', 'Energy per job', 'mJ', 'low'],
    ['sramTax', 'SRAM scrub tax', '', 'low'],
    ['groupMiB', 'Chamber group size', 'MiB', 'high'],
    ['crosspoints', 'Crosspoints', '', 'low'],
  ].map(([key, label, unit, better]) => ({ key, label, unit, better }));

  const NODES = {
    7: { sramMm2PerMiB: 1.7, logicScale: 1.6, energyScale: 1.35, leakScale: 0.9 },
    5: { sramMm2PerMiB: 1.4, logicScale: 1.0, energyScale: 1.0, leakScale: 1.0 },
    3: { sramMm2PerMiB: 1.3, logicScale: 0.65, energyScale: 0.75, leakScale: 1.15 },
  };
  const THETA_JA = { passive: 1.0, air: 0.2, coldplate: 0.08 };
  const T_MAX = 200;

  // Missing or unparseable values take the default; numbers are clamped,
  // numeric choices snap to the nearest one.
  function sanitize(params) {
    const out = {};
    for (const s of SPECS) {
      const raw = params ? params[s.key] : undefined;
      let v = s.def;
      if (typeof s.def === 'string') {
        if (s.choices.includes(raw)) v = raw;
      } else if (raw !== null && raw !== '' && raw !== undefined && !Number.isNaN(Number(raw))) {
        const n = Number(raw);
        if (s.type === 'choice') {
          const lo = Math.min(...s.choices), hi = Math.max(...s.choices);
          const c = Math.min(hi, Math.max(lo, n));
          v = s.choices.reduce((a, b) => (Math.abs(b - c) < Math.abs(a - c) ? b : a));
        } else {
          v = Math.min(s.max, Math.max(s.min, s.type === 'int' ? Math.round(n) : n));
        }
      }
      out[s.key] = v;
    }
    return out;
  }

  function evaluate(params) {
    const p = sanitize(params);
    const n = NODES[p.node];
    const hz = p.clockGHz * 1e9;
    const V = 0.55 + 0.2 * p.clockGHz;
    const e = n.energyScale * (V / 0.75) ** 2;

    // Organisation
    const groupMiB = p.sramMiB * (1 - p.roFraction) / p.groups;
    const jobTiles = Math.min(p.tilesPerJob, p.tiles);
    const runners = p.concurrency === 'single' ? 1
      : Math.max(1, Math.min(Math.floor(p.tiles / jobTiles), p.groups));
    const bpc = Math.min(p.scrubBpc, groupMiB * 256);

    // Time
    const tScrub = groupMiB * 2 ** 20 / bpc / hz;
    // each 128×128 tile does 16384 MACs per clock
    const tRun = p.macsPerByte * p.jobMiB * 2 ** 20 / (jobTiles * 16384 * hz * p.arrayUtil);
    const tLoad = p.jobMiB * 2 ** 20 / (p.hostGBs * 1e9);
    const latency = tLoad + tRun + tScrub;

    // Throughput: smallest bound, ties resolved in this order
    const bounds = [
      ['compute', runners / tRun],
      ['scrub', p.scrubbers / tScrub],
      ['chambers', p.groups / latency],
      ['host-link', 1 / tLoad],
    ];
    const [bottleneck, throughput] = bounds.reduce((a, b) => (b[1] < a[1] ? b : a));
    const busyRunners = throughput * tRun;
    const busyTiles = busyRunners * jobTiles;
    const utilisation = busyRunners / runners;
    const fabricUtilisation = busyTiles / p.tiles;

    // Area
    const areaBreakdown = {
      sram: p.sramMiB * n.sramMm2PerMiB,
      compute: 6 * n.logicScale * p.tiles,
      crossbar: p.groups > 1 ? 0.25 * p.groups ** 2 * n.logicScale : 0,
      scrub: p.scrubbers * (0.1 + 0.4 * Math.max(0, bpc - 64) / 3008) * n.logicScale,
      io: 64,
    };
    const a = areaBreakdown;
    const dieArea = a.sram + a.compute + a.crossbar + a.scrub + a.io;

    // Power
    const computeDyn = p.tiles * 6.5 * e * p.clockGHz * fabricUtilisation;
    const sramDyn = busyTiles * p.arrayUtil * hz * 256 * e * 1e-12;
    const scrubDyn = throughput * (groupMiB * 2 ** 20 / 8) * 10e-12 * e;
    const clockTree = 0.08 * (a.compute + a.crossbar) / n.logicScale * e * p.clockGHz;
    const leakAt = T => (0.015 * p.sramMiB + 0.05 * (a.compute + a.crossbar + a.scrub + a.io)) *
      n.leakScale * (V / 0.75) * 2 ** ((T - 60) / 30);
    const dynamic = computeDyn + sramDyn + scrubDyn + clockTree;

    // Heat: fixed point of T = ambient + thetaJA * power(T)
    let T = p.ambientC, converged = false;
    for (let i = 0; i < 1000 && !converged && T <= T_MAX; i++) {
      const next = p.ambientC + THETA_JA[p.cooling] * (dynamic + leakAt(T));
      converged = Math.abs(next - T) < 1e-6;
      T = next;
    }
    const runaway = !converged || T > T_MAX;
    if (runaway) T = T_MAX;

    const leakage = leakAt(T);
    const power = dynamic + leakage;
    const scrubPeak = Math.min(p.scrubbers, p.groups) * bpc / 8 * 10e-12 * e * hz;
    const peakPower = power - scrubDyn + scrubPeak;
    const hotspotC = T + 15 * 6.5 * e * p.clockGHz / (6 * n.logicScale);

    // Derived
    const tops = p.tiles * 32.768 * p.clockGHz * fabricUtilisation * p.arrayUtil;

    // Feasibility
    const flags = [];
    if (p.jobMiB > groupMiB) flags.push('job does not fit in a chamber group');
    if (dieArea > 858) flags.push('die exceeds reticle limit (858 mm²)');
    if (power > p.powerBudgetW) flags.push('over power budget');
    if (peakPower > 1.5 * p.powerBudgetW) flags.push('scrub peak exceeds 1.5× power budget');
    if (T > 105 || runaway) flags.push('junction over 105 °C');
    const feasible = flags.length === 0;
    if (p.concurrency === 'per-tile') flags.push('needs a per-tile mutex (not in the current spec)');

    return {
      dieArea, power, peakPower, tjC: T, hotspotC,
      powerDensity: power / dieArea,
      latencyUs: latency * 1e6, scrubUs: tScrub * 1e6, loadUs: tLoad * 1e6, runUs: tRun * 1e6,
      throughput, utilisation, fabricUtilisation, tops,
      topsPerW: tops / power,
      topsPerMm2: tops / dieArea,
      energyPerJobMJ: power / throughput * 1000,
      sramTax: Math.min(1, throughput * tScrub / p.groups),
      groupMiB,
      crosspoints: p.groups > 1 ? p.groups * runners : 0,
      areaBreakdown,
      powerBreakdown: { computeDyn, sramDyn, scrubDyn, clockTree, leakage },
      bottleneck, flags, feasible, runaway, runners, bpc,
    };
  }

  const api = { DEFAULTS, PARAMS, METRICS, evaluate };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  if (typeof globalThis !== 'undefined') globalThis.CrucibleModel = api;
})();

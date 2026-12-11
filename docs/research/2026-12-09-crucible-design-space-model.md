# Crucible Design-Space Model

**Date:** 2026-12-09 · **Status:** first-order analytic model, uncalibrated
**Code:** [`docs/assets/js/crucible-model.js`](../assets/js/crucible-model.js) · **Explorer:** [`design-explorer.html`](../design-explorer.html)
**Related:** [Gröbner-fan note](2026-12-09-groebner-fan-chambers-pingpong.md) · [Micro-architecture](../isa/MICROARCHITECTURE.md)

Every coefficient below is an assumption or a figure copied from the floorplan drawing. Use the model to compare design choices and find which assumptions matter, not to quote watts or square millimetres.

## 1. Inputs

| Key | Meaning | Default | Range / choices |
|---|---|---:|---|
| `node` | process node (nm) | 5 | 7, 5, 3 |
| `clockGHz` | clock | 1.0 | 0.1 – 2.0, step 0.05 |
| `sramMiB` | on-die chamber + weight SRAM | 160 | 16 – 512, step 8 |
| `roFraction` | share that is signed read-only weights (never scrubbed) | 0.4 | 0 – 0.8, step 0.05 |
| `groups` | K, chamber bank groups | 8 | integer 1 – 16 |
| `tiles` | `XL_SYS` 128×128 tiles | 16 | integer 1 – 64 |
| `tilesPerJob` | most tiles one job can use | 16 | integer 1 – 64 |
| `concurrency` | `single` (today's `ComputeFabricMutex`) or `per-tile` | `single` | choice |
| `scrubBpc` | bytes zeroed per clock per scrubber | 64 | 64, 128, 256, 512, 1024, 3072, 8192 |
| `scrubbers` | scrub engines | 1 | integer 1 – 8 |
| `macsPerByte` | int8 multiply-accumulates per byte of `jobMiB` | 12500 | 1 – 1e7, log |
| `arrayUtil` | share of array MACs doing useful work while a job computes | 1.0 | 0.05 – 1, step 0.01 |
| `jobMiB` | tenant image + data footprint | 1 | 0.0625 – 64, log |
| `hostGBs` | host link bandwidth (GB/s) | 64 | 16 – 256, step 16 |
| `cooling` | `passive`, `air`, `coldplate` | `air` | choice |
| `ambientC` | ambient or coolant temperature | 35 | 15 – 60, step 1 |
| `powerBudgetW` | board power limit | 300 | 25 – 700, step 25 |

## 2. Equations

Node factors, relative to 5 nm:

| | 7 nm | 5 nm | 3 nm |
|---|---:|---:|---:|
| `sramMm2PerMiB` | 1.7 | 1.4 | 1.3 |
| `logicScale` (area) | 1.6 | 1.0 | 0.65 |
| `energyScale` (dynamic) | 1.35 | 1.0 | 0.75 |
| `leakScale` | 0.9 | 1.0 | 1.15 |

Voltage: `V = 0.55 + 0.2·clockGHz`. Dynamic energy scale `e = energyScale · (V / 0.75)²`.

### Organisation

- `dynMiB = sramMiB · (1 − roFraction)`
- `groupMiB = dynMiB / groups`
- `jobTiles = min(tilesPerJob, tiles)`
- `runners = 1` if `single`, else `max(1, min(⌊tiles / jobTiles⌋, groups))`
- `bpc = min(scrubBpc, groupMiB · 256)` (one 64-bit write per 32 KiB macro per clock)

### Time (seconds)

- `tScrub = groupMiB · 2^20 / bpc / (clockGHz·1e9)` (constant window: independent of what the guest touched)
- `tRun = macsPerByte · jobMiB · 2^20 / (jobTiles · 16384 · clockGHz·1e9 · arrayUtil)` (128×128 tiles; linear speed-up assumed). A busy tile draws full compute power whatever `arrayUtil` is; `sramDyn` and `tops` are multiplied by `arrayUtil`. The [ResNet-50 benchmark](2026-12-10-resnet50-int8-benchmark.md) puts it between 0.18 and 0.78

Loading and computing take equal time when `macsPerByte = jobTiles · 16384 · clockGHz·1e9 · arrayUtil / (hostGBs·1e9)`: 4096 at the defaults. Below that, one-job-at-a-time loading leaves the tiles waiting. The default 12500 assumes heavy reuse of on-die weights.
- `tLoad = jobMiB · 2^20 / (hostGBs · 1e9)`
- `latency = tLoad + tRun + tScrub` (ratify happens only after `ZERO_VERIFIED`, so ping-pong does not hide scrub from latency)

### Throughput (jobs/s): the smallest of four bounds

| `bottleneck` | Bound |
|---|---|
| `compute` | `runners / tRun` |
| `scrub` | `scrubbers / tScrub` |
| `chambers` | `groups / (tLoad + tRun + tScrub)` |
| `host-link` | `1 / tLoad` |

`utilisation = throughput · tRun / runners`; `busyTiles = throughput · tRun · jobTiles`; `fabricUtilisation = busyTiles / tiles`. Ties go to the first row.

### Area (mm²)

- `sram = sramMiB · sramMm2PerMiB`
- `compute = 6 · logicScale · tiles`
- `crossbar = 0.25 · groups² · logicScale` (0 when `groups = 1`)
- `scrub = scrubbers · (0.1 + 0.4·max(0, bpc − 64)/3008) · logicScale`
- `io = 64` (PCIe/CXL, micro-chambers, root of trust)
- `dieArea` = sum

### Power (W) at junction temperature `T`

- `computeDyn = tiles · 6.5 · e · clockGHz · fabricUtilisation` (16 tiles busy at 1 GHz, 5 nm ≈ 104 W)
- `sramDyn = busyTiles · clockGHz · 1e9 · 256 · e · 1e-12` (each busy tile streams 256 B/clk at 1 pJ/B)
- `scrubDyn = throughput · (groupMiB · 2^20 / 8) · 10e-12 · e` (10 pJ per 64-bit zero write)
- `clockTree = 0.08 · (compute + crossbar) / logicScale · e · clockGHz`
- `leakage = (0.015 · sramMiB + 0.05 · (compute + crossbar + scrub + io)) · leakScale · (V/0.75) · 2^((T − 60)/30)`
- `power` = sum
- `scrubPeak = min(scrubbers, groups) · bpc / 8 · 10e-12 · e · clockGHz·1e9` (W while all scrubbers write)
- `peakPower = power − scrubDyn + scrubPeak`

### Heat

`thetaJA` (°C/W): passive 1.0, air 0.2, coldplate 0.08. Solve `T = ambientC + thetaJA · power(T)` by fixed-point iteration from `T = ambientC` (tolerance 1e-6 °C, at most 1000 steps). If `T` exceeds 200 or has not converged, report thermal runaway and clamp `T` to 200.

- `tjC = T`
- `hotspotC = tjC + 15 · 6.5·e·clockGHz / (6·logicScale)`: 15 °C·mm²/W times the power density of one busy tile
- `powerDensity = power / dieArea` (W/mm²)

### Derived

- `tops = tiles · 32.768 · clockGHz · fabricUtilisation` (effective INT8 TOPS; 16 tiles = 524 peak at 1 GHz)
- `topsPerW = tops / power`, `topsPerMm2 = tops / dieArea`
- `energyPerJobMJ = power / throughput · 1000`
- `sramTax`: share of chamber groups being scrubbed on average, `min(1, throughput · tScrub / groups)`
- `energyPerJobMJ` is in millijoules
- `crosspoints = groups · runners` (isolation surface to verify; 0 when `groups = 1`)

## 3. Feasibility flags

| Condition | Flag text |
|---|---|
| `jobMiB > groupMiB` | `job does not fit in a chamber group` |
| `dieArea > 858` | `die exceeds reticle limit (858 mm²)` |
| `power > powerBudgetW` | `over power budget` |
| `peakPower > 1.5 · powerBudgetW` | `scrub peak exceeds 1.5× power budget` |
| `tjC > 105` or runaway | `junction over 105 °C` |
| `concurrency = per-tile` | note only: `needs a per-tile mutex (not in the current spec)` |

`feasible` is false if any of the first five hold. The note does not affect it.

## 4. JavaScript interface

`docs/assets/js/crucible-model.js`, no dependencies, usable from `<script src>` (sets `globalThis.CrucibleModel`) and from Node via `require` (CommonJS `module.exports`).

```js
CrucibleModel.DEFAULTS            // {key: value} for every input
CrucibleModel.PARAMS              // [{key,label,unit,type:'range'|'int'|'choice',min,max,step,log,choices}]
CrucibleModel.METRICS             // [{key,label,unit,better:'low'|'high'}]
CrucibleModel.evaluate(params)    // params may be partial; missing keys take defaults
```

`evaluate` returns a flat object holding every metric key, plus `areaBreakdown` `{sram,compute,crossbar,scrub,io}`, `powerBreakdown` `{computeDyn,sramDyn,scrubDyn,clockTree,leakage}`, `bottleneck`, `flags` (array of strings), `feasible` (boolean), `runners`, `bpc`.

Metric keys: `dieArea`, `power`, `peakPower`, `tjC`, `hotspotC`, `powerDensity`, `latencyUs`, `scrubUs`, `loadUs`, `throughput`, `utilisation`, `tops`, `topsPerW`, `topsPerMm2`, `energyPerJobMJ`, `sramTax`, `groupMiB`, `crosspoints`. `utilisation` and `sramTax` are fractions 0–1.

## 5. Not modelled

Wire delay and timing closure, IR drop and `di/dt`, spatial thermal maps, queueing under variable run times (all times are fixed here), memory-bound workloads, off-chip HBM, manufacturing yield and cost. `thetaJA` does not improve with die area. Per-bound formulas ignore queueing; use `tools/crucible-sim` for that.

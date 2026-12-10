/* Design-space explorer UI over globalThis.CrucibleModel. No dependencies. */
(function () {
  'use strict';
  const M = globalThis.CrucibleModel;
  const $ = (id) => document.getElementById(id);
  if (!M) {
    $('view').textContent = 'Model script assets/js/crucible-model.js did not load.';
    return;
  }

  const P = M.PARAMS, METRICS = M.METRICS;
  const param = (k) => P.find((p) => p.key === k);
  const metric = (k) => METRICS.find((m) => m.key === k);
  const SERIES = ['var(--s1)', 'var(--s2)', 'var(--s3)', 'var(--s4)', 'var(--s5)'];
  const RAMP = ['#0e3d7e', '#1757ac', '#2370cd', '#338ced', '#6aabf1', '#9dc8f7', '#cce3fd'];
  const KPIS = ['dieArea', 'power', 'peakPower', 'tjC', 'runUs', 'latencyUs', 'throughput', 'utilisation', 'topsPerW', 'energyPerJobMJ'];

  // ---------- state ----------
  const VIEW_DEFAULTS = {
    tab: 'sweep',
    sx: 'groups', ss: '', sv: '', sm: 'dieArea,power,latencyUs,tjC,throughput,utilisation',
    hx: 'sramMiB', hy: 'groups', hm: 'throughput',
    ti: 'sramMiB,groups,tiles,scrubBpc,clockGHz', ta: 'dieArea', tb: 'throughput', tn: '2000', ts: '1', tf: '0'
  };
  let design = Object.assign({}, M.DEFAULTS);
  let view = Object.assign({}, VIEW_DEFAULTS);

  // Coerce untrusted text (URL hash, series box) to a legal value of p, or undefined.
  function coerce(p, raw) {
    if (p.type === 'choice') return p.choices.find((c) => String(c) === String(raw).trim());
    const v = Number(raw);
    if (String(raw).trim() === '' || !Number.isFinite(v)) return undefined;
    const c = Math.min(p.max, Math.max(p.min, v));
    return p.type === 'int' ? Math.round(c) : c;
  }

  function readHash() {
    const q = new URLSearchParams(location.hash.slice(1));
    design = Object.assign({}, M.DEFAULTS);
    view = Object.assign({}, VIEW_DEFAULTS);
    for (const p of P) {
      if (!q.has(p.key)) continue;
      const v = coerce(p, q.get(p.key));
      if (v !== undefined) design[p.key] = v;
    }
    for (const k of Object.keys(VIEW_DEFAULTS)) if (q.has(k)) view[k] = q.get(k).slice(0, 300);
    const okParam = (k) => { if (!param(view[k])) view[k] = VIEW_DEFAULTS[k] || ''; };
    const okMetric = (k) => { if (!metric(view[k])) view[k] = VIEW_DEFAULTS[k]; };
    ['sx', 'hx', 'hy'].forEach(okParam);
    if (view.ss && !param(view.ss)) view.ss = '';
    ['hm', 'ta', 'tb'].forEach(okMetric);
    if (!['sweep', 'heat', 'pareto'].includes(view.tab)) view.tab = 'sweep';
    if (!['500', '2000', '5000', '10000'].includes(view.tn)) view.tn = '2000';
  }

  let hashTimer = 0;
  function writeHash() {
    clearTimeout(hashTimer);
    hashTimer = setTimeout(() => {
      const q = new URLSearchParams();
      for (const p of P) if (design[p.key] !== M.DEFAULTS[p.key]) q.set(p.key, design[p.key]);
      for (const k of Object.keys(VIEW_DEFAULTS)) if (view[k] !== VIEW_DEFAULTS[k]) q.set(k, view[k]);
      const s = q.toString().replace(/%2C/g, ',');
      history.replaceState(null, '', s ? '#' + s : location.pathname + location.search);
    }, 200);
  }

  // ---------- helpers ----------
  function num(v) {
    if (!Number.isFinite(v)) return '–';
    const a = Math.abs(v);
    if (a >= 1e9) return +(v / 1e9).toPrecision(3) + 'G';
    if (a >= 1e6) return +(v / 1e6).toPrecision(3) + 'M';
    if (a >= 1e4) return +(v / 1e3).toPrecision(3) + 'k';
    if (a >= 100) return String(Math.round(v));
    return String(+v.toPrecision(3));
  }
  const isFraction = (k) => k === 'utilisation' || k === 'sramTax';
  const fmtM = (k, v, unit) => {
    if (isFraction(k)) return Number.isFinite(v) ? +(v * 100).toFixed(1) + '%' : '–';
    const u = unit === false ? '' : metric(k).unit;
    return num(v) + (u ? ' ' + u : '');
  };
  const fmtP = (p, v) => (p.type === 'choice' ? String(v) : String(+Number(v).toPrecision(4))) + (p.unit ? ' ' + p.unit : '');
  const better = (k) => (metric(k).better === 'high' ? 'higher is better' : 'lower is better');
  const evaluate = (over) => M.evaluate(Object.assign({}, design, over));

  function el(tag, attrs, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (k === 'text') e.textContent = v;
      else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
      else e.setAttribute(k, v);
    }
    e.append(...kids.filter((x) => x !== null && x !== undefined));
    return e;
  }
  function svg(tag, attrs, parent) {
    const e = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (k === 'text') e.textContent = v;
      else e.setAttribute(k, v);
    }
    if (parent) parent.append(e);
    return e;
  }

  const tip = $('tip');
  function showTip(ev, text) {
    tip.textContent = text;
    tip.style.display = 'block';
    const w = tip.offsetWidth, h = tip.offsetHeight;
    const x = ev.clientX + 14 + w > innerWidth ? ev.clientX - 14 - w : ev.clientX + 14;
    const y = ev.clientY + 14 + h > innerHeight ? ev.clientY - 14 - h : ev.clientY + 14;
    tip.style.left = Math.max(4, x) + 'px';
    tip.style.top = Math.max(4, y) + 'px';
  }
  const hideTip = () => { tip.style.display = 'none'; };

  // Representative values of an input, at most about n of them (all ints / choices if few).
  function values(p, n) {
    if (p.type === 'choice') return p.choices.slice();
    const out = [];
    const step = p.type === 'int' ? (p.step || 1) : p.step;
    const snap = (v) => {
      if (step && !p.log) v = p.min + Math.round((v - p.min) / step) * step;
      v = Math.min(p.max, Math.max(p.min, +v.toPrecision(p.log ? 3 : 10)));
      return p.type === 'int' ? Math.round(v) : v;
    };
    const count = step && !p.log ? Math.min(n, Math.round((p.max - p.min) / step) + 1) : n;
    for (let i = 0; i < count; i++) {
      const t = count === 1 ? 0 : i / (count - 1);
      out.push(snap(p.log ? p.min * Math.pow(p.max / p.min, t) : p.min + t * (p.max - p.min)));
    }
    return [...new Set(out)];
  }
  const withCurrent = (p, vals) => (p.type === 'choice' || vals.includes(design[p.key])
    ? vals : vals.concat(design[p.key]).sort((a, b) => a - b));

  // Linear or log scale with ticks. Log only for positive data.
  function scale(lo, hi, a, b, log) {
    if (!(hi > lo)) { const d = Math.abs(lo) * 0.1 || 1; lo -= d; hi += d; log = false; }
    const f = log ? Math.log10 : (v) => v;
    const s = (v) => a + (f(v) - f(lo)) / (f(hi) - f(lo)) * (b - a);
    const ticks = [];
    if (log) {
      for (let e = Math.floor(Math.log10(lo)); e <= Math.ceil(Math.log10(hi)); e++) {
        for (const m of [1, 2, 5]) { const v = m * Math.pow(10, e); if (v >= lo && v <= hi) ticks.push(v); }
      }
      while (ticks.length > 5) for (let i = ticks.length - 2; i >= 0; i -= 2) ticks.splice(i, 1);
    }
    if (ticks.length < 2) {
      ticks.length = 0;
      const raw = (hi - lo) / 4, mag = Math.pow(10, Math.floor(Math.log10(raw)));
      const st = [1, 2, 5, 10].map((m) => m * mag).find((m) => m >= raw);
      for (let v = Math.ceil(lo / st) * st; v <= hi + st * 1e-6; v += st) ticks.push(+v.toPrecision(10));
    }
    s.ticks = ticks;
    return s;
  }
  function extent(vals) {
    let lo = Infinity, hi = -Infinity;
    for (const v of vals) if (Number.isFinite(v)) { if (v < lo) lo = v; if (v > hi) hi = v; }
    return lo <= hi ? [lo, hi] : [0, 1];
  }
  const wide = ([lo, hi]) => lo > 0 && hi / lo > 50;

  // ---------- inputs ----------
  const controls = {};
  const LOG_STEPS = 1000;
  function buildControls() {
    for (const p of P) {
      const id = 'in-' + p.key;
      const out = el('strong');
      let input;
      if (p.type === 'choice') {
        input = el('select', { id }, ...p.choices.map((c) => el('option', { value: String(c), text: String(c) })));
      } else if (p.log) {
        input = el('input', { id, type: 'range', min: 0, max: LOG_STEPS, step: 1 });
      } else {
        input = el('input', { id, type: 'range', min: p.min, max: p.max, step: p.step || (p.type === 'int' ? 1 : 'any') });
      }
      input.addEventListener('input', () => {
        let v;
        if (p.log) v = coerce(p, +(p.min * Math.pow(p.max / p.min, input.value / LOG_STEPS)).toPrecision(3));
        else v = coerce(p, input.value);
        if (v === undefined) return;
        design[p.key] = v;
        out.textContent = fmtP(p, v);
        changed();
      });
      controls[p.key] = { input, out, p };
      $('params').append(el('div', { class: 'field' },
        el('label', { for: id }, el('span', { text: p.label }), out), input));
    }
  }
  function syncControls() {
    for (const { input, out, p } of Object.values(controls)) {
      const v = design[p.key];
      input.value = p.log ? Math.round(Math.log(v / p.min) / Math.log(p.max / p.min) * LOG_STEPS) : String(v);
      out.textContent = fmtP(p, v);
    }
  }
  function adopt(over) {
    Object.assign(design, over);
    syncControls();
    hideTip();
    changed(true);
  }

  // ---------- current design ----------
  function renderCurrent() {
    const r = M.evaluate(design);
    const tile = (k, v) => el('div', { class: 'kpi' }, el('div', { class: 'k', text: k }), el('div', { class: 'v', text: v }));
    $('kpis').replaceChildren(
      ...KPIS.filter(metric).map((k) => tile(metric(k).label, fmtM(k, r[k]))),
      tile('bottleneck', String(r.bottleneck)));
    const badges = [el('span', { class: 'badge ' + (r.feasible ? '' : 'danger'), text: r.feasible ? '✓ feasible' : '✕ infeasible' })];
    for (const f of r.flags) {
      badges.push(el('span', { class: 'badge ' + (r.feasible ? 'info' : 'warn'), text: (r.feasible ? 'ℹ ' : '⚠ ') + f }));
    }
    $('flags').replaceChildren(...badges);
    bars($('areaBars'), r.areaBreakdown, 'mm²');
    bars($('powerBars'), r.powerBreakdown, 'W');
  }
  function bars(box, parts, unit) {
    const entries = Object.entries(parts);
    const total = entries.reduce((s, [, v]) => s + v, 0) || 1;
    const max = Math.max(...entries.map(([, v]) => v)) || 1;
    box.replaceChildren(...entries.map(([k, v]) => {
      const text = `${num(v)} ${unit} (${Math.round(v / total * 100)}%)`;
      const fill = el('div', { class: 'f' });
      fill.style.width = Math.max(0, v / max * 100) + '%';
      return el('div', { class: 'bar-row', title: `${k}: ${text}` },
        el('span', { class: 'n', text: k }), el('div', { class: 't' }, fill), el('span', { class: 'x', text }));
    }));
  }

  // ---------- view controls ----------
  function pick(label, key, options, after) {
    const s = el('select', {}, ...options.map(([v, t]) => el('option', { value: v, text: t })));
    s.value = view[key];
    s.addEventListener('change', () => { view[key] = s.value; if (after) after(); renderView(true); writeHash(); });
    return el('label', {}, label, s);
  }
  const paramOpts = () => P.map((p) => [p.key, p.label]);
  const metricOpts = () => METRICS.map((m) => [m.key, m.label]);
  function checks(title, key, items) {
    const chosen = new Set(view[key].split(','));
    return el('details', { 'data-key': key }, el('summary', { text: title }),
      el('div', { class: 'controls' }, ...items.map(([v, t]) => {
        const c = el('input', { type: 'checkbox' });
        c.checked = chosen.has(v);
        c.addEventListener('change', () => {
          if (c.checked) chosen.add(v); else chosen.delete(v);
          view[key] = items.map(([x]) => x).filter((x) => chosen.has(x)).join(',');
          renderBody();
          writeHash();
        });
        return el('label', {}, c, t);
      })));
  }

  function seriesValues() {
    const p = param(view.ss);
    if (!p || view.ss === view.sx) return null;
    let vals = view.sv.split(',').map((s) => coerce(p, s)).filter((v) => v !== undefined);
    if (!vals.length) {
      const all = values(p, 5);
      vals = all.length <= 5 ? all : [0, 1, 2, 3, 4].map((i) => all[Math.round(i * (all.length - 1) / 4)]);
    }
    return [...new Set(vals)].slice(0, 5);
  }

  const body = el('div');
  function renderView() {
    for (const b of $('tabs').children) b.setAttribute('aria-selected', String(b.dataset.tab === view.tab));
    const head = el('div', { class: 'controls' });
    const extra = [];
    if (view.tab === 'sweep') {
      const vals = el('input', { type: 'text', size: 18, placeholder: 'auto', value: view.sv });
      vals.addEventListener('change', () => { view.sv = vals.value; renderBody(); writeHash(); });
      head.append(
        pick('x axis', 'sx', paramOpts()),
        pick('series', 'ss', [['', '(none)'], ...paramOpts()], () => { view.sv = ''; }),
        el('label', {}, 'series values (max 5)', vals));
      extra.push(checks('metrics', 'sm', metricOpts()));
    } else if (view.tab === 'heat') {
      head.append(pick('x', 'hx', paramOpts()), pick('y', 'hy', paramOpts()), pick('colour', 'hm', metricOpts()));
    } else {
      const f = el('input', { type: 'checkbox' });
      f.checked = view.tf === '1';
      f.addEventListener('change', () => { view.tf = f.checked ? '1' : '0'; renderBody(); writeHash(); });
      const seed = el('input', { type: 'number', min: 0, step: 1, value: view.ts });
      seed.style.width = '6em';
      seed.addEventListener('change', () => { view.ts = String(Math.abs(parseInt(seed.value, 10) || 0)); renderBody(); writeHash(); });
      head.append(pick('x', 'ta', metricOpts()), pick('y', 'tb', metricOpts()),
        pick('samples', 'tn', ['500', '2000', '5000', '10000'].map((n) => [n, n])),
        el('label', {}, 'seed', seed), el('label', {}, f, 'feasible only'));
      extra.push(checks('sampled inputs (others stay at the current design)', 'ti', paramOpts()));
    }
    $('view').replaceChildren(head, ...extra, body);
    renderBody();
  }
  function renderBody() {
    hideTip();
    const open = body.querySelector('details[open]') !== null;
    ({ sweep: renderSweep, heat: renderHeat, pareto: renderPareto })[view.tab]();
    if (open) body.querySelector('details')?.setAttribute('open', '');
  }
  const note = (text) => el('p', { class: 'hint', text });
  const dataTable = (title, headers, rows) => el('details', {}, el('summary', { text: title }),
    el('div', { class: 'scroll' }, el('table', {},
      el('tr', {}, ...headers.map((h) => el('th', { text: h }))),
      ...rows.map((r) => el('tr', {}, ...r.map((c) => el('td', {}, c)))))));

  // ---------- sweep ----------
  function renderSweep() {
    const xp = param(view.sx);
    const xs = withCurrent(xp, values(xp, 64));
    const sv = seriesValues();
    const sp = sv && param(view.ss);
    const series = (sv || [null]).map((v, i) => ({
      v, color: SERIES[i],
      name: sp ? `${sp.label} = ${fmtP(sp, v)}` : 'current design',
      res: xs.map((x) => evaluate(sp ? { [xp.key]: x, [sp.key]: v } : { [xp.key]: x }))
    }));
    const keys = view.sm.split(',').filter(metric);
    const legend = el('div', { class: 'legend' });
    if (sp) for (const s of series) {
      const k = el('i', { class: 'key' });
      k.style.background = s.color;
      legend.append(el('span', {}, k, s.name));
    }
    legend.append(el('span', { text: '× infeasible' }), el('span', { text: '┆ current value' }));
    const grid = el('div', { class: 'multiples' });
    const parts = [legend, grid];
    if (sp && view.ss === view.sx) parts.unshift(note('Series input equals the x input; series ignored.'));
    if (!keys.length) parts.push(note('Select at least one metric above.'));
    body.replaceChildren(...parts);
    for (const key of keys) {
      const box = el('div', { class: 'chart' }, el('h3', { text: `${metric(key).label}${metric(key).unit && !isFraction(key) ? ' (' + metric(key).unit + ')' : ''}` }));
      grid.append(box);
      lineChart(box, key, xp, xs, series);
    }
    if (keys.length) {
      const rows = [];
      for (const s of series) {
        xs.forEach((x, i) => rows.push([sp ? fmtP(sp, s.v) : 'current', fmtP(xp, x),
          ...keys.map((k) => fmtM(k, s.res[i][k], false)), s.res[i].feasible ? 'yes' : 'no']));
      }
      body.append(dataTable('data table', [sp ? sp.label : 'series', xp.label, ...keys.map((k) => metric(k).label), 'feasible'], rows));
    }
  }

  function lineChart(box, key, xp, xs, series) {
    const W = Math.max(240, box.clientWidth - 18), H = 170, L = 46, R = 10, T = 8, B = 30;
    const [lo, hi] = extent(series.flatMap((s) => s.res.map((r) => r[key])));
    const log = wide([lo, hi]);
    const y = scale(log ? lo : Math.min(lo, 0), hi, H - B, T, log);
    let x, xticks;
    if (xp.type === 'choice') {
      x = (v) => L + (xs.indexOf(v) + 0.5) / xs.length * (W - L - R);
      xticks = xs;
    } else {
      x = scale(xs[0], xs[xs.length - 1], L, W - R, xp.log);
      xticks = x.ticks;
    }
    const root = svg('svg', { width: W, height: H, viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': `${metric(key).label} against ${xp.label}` }, box);
    for (const t of y.ticks) {
      svg('line', { x1: L, x2: W - R, y1: y(t), y2: y(t), stroke: 'var(--grid)' }, root);
      svg('text', { x: L - 5, y: y(t) + 3, 'text-anchor': 'end', text: fmtM(key, t, false) }, root);
    }
    for (const t of xticks) svg('text', { x: x(t), y: H - B + 13, 'text-anchor': 'middle', text: xp.type === 'choice' ? String(t) : num(t) }, root);
    svg('text', { x: (L + W - R) / 2, y: H - 3, 'text-anchor': 'middle', text: xp.label + (log ? ' · log y' : '') }, root);
    const cur = x(design[xp.key]);
    svg('line', { x1: cur, x2: cur, y1: T, y2: H - B, stroke: 'var(--bright)', 'stroke-dasharray': '3 3', opacity: 0.7 }, root);
    const cross = svg('line', { y1: T, y2: H - B, stroke: 'var(--muted)', visibility: 'hidden' }, root);
    for (const s of series) {
      let d = '', pen = false, bad = '';
      xs.forEach((v, i) => {
        const val = s.res[i][key];
        if (!Number.isFinite(val)) { pen = false; return; }
        const px = x(v), py = y(val);
        d += `${pen ? 'L' : 'M'}${px.toFixed(1)} ${py.toFixed(1)}`;
        pen = true;
        if (!s.res[i].feasible) bad += `M${px - 3} ${py - 3}l6 6M${px - 3} ${py + 3}l6 -6`;
      });
      svg('path', { d, fill: 'none', stroke: s.color, 'stroke-width': 2, 'stroke-linejoin': 'round' }, root);
      if (xp.type === 'choice') xs.forEach((v, i) => svg('circle', { cx: x(v), cy: y(s.res[i][key]), r: 3, fill: s.color }, root));
      if (bad) svg('path', { d: bad, fill: 'none', stroke: s.color, 'stroke-width': 1.5 }, root);
      const i = xs.indexOf(design[xp.key]);
      if (i >= 0 && Number.isFinite(s.res[i][key])) {
        svg('circle', { cx: cur, cy: y(s.res[i][key]), r: 4, fill: s.color, stroke: 'var(--bg-code)', 'stroke-width': 2 }, root);
      }
    }
    const nearest = (ev) => {
      const px = ev.clientX - root.getBoundingClientRect().left;
      let best = 0;
      xs.forEach((v, i) => { if (Math.abs(x(v) - px) < Math.abs(x(xs[best]) - px)) best = i; });
      return best;
    };
    root.addEventListener('pointermove', (ev) => {
      const i = nearest(ev);
      cross.setAttribute('x1', x(xs[i]));
      cross.setAttribute('x2', x(xs[i]));
      cross.setAttribute('visibility', 'visible');
      showTip(ev, [`${xp.label}: ${fmtP(xp, xs[i])}`, ...series.map((s) =>
        `${s.name}: ${fmtM(key, s.res[i][key])}${s.res[i].feasible ? '' : '  × ' + s.res[i].flags.join('; ')}`)].join('\n'));
    });
    root.addEventListener('pointerleave', () => { cross.setAttribute('visibility', 'hidden'); hideTip(); });
  }

  // ---------- heatmap ----------
  function colour(t) {
    const f = Math.min(1, Math.max(0, t)) * (RAMP.length - 1), i = Math.min(RAMP.length - 2, Math.floor(f));
    const rgb = (h) => [1, 3, 5].map((k) => parseInt(h.slice(k, k + 2), 16));
    const a = rgb(RAMP[i]), b = rgb(RAMP[i + 1]);
    return `rgb(${a.map((v, k) => Math.round(v + (b[k] - v) * (f - i))).join(',')})`;
  }
  function renderHeat() {
    const xp = param(view.hx), yp = param(view.hy), key = view.hm;
    if (xp === yp) { body.replaceChildren(note('Choose two different inputs.')); return; }
    const xs = withCurrent(xp, values(xp, 28)), ys = withCurrent(yp, values(yp, 22));
    const cells = ys.map((yv) => xs.map((xv) => evaluate({ [xp.key]: xv, [yp.key]: yv })));
    const [lo, hi] = extent(cells.flat().map((r) => r[key]));
    const log = wide([lo, hi]);
    const norm = (v) => (hi === lo ? 0.5 : log ? Math.log(v / lo) / Math.log(hi / lo) : (v - lo) / (hi - lo));
    const holder = el('div', { class: 'chart' });
    const bar = el('i');
    bar.style.cssText = `display:inline-block;width:140px;height:10px;border-radius:3px;background:linear-gradient(90deg,${RAMP.join(',')})`;
    const swatch = el('i', { class: 'key' });
    swatch.style.cssText = 'border:1px solid var(--muted);background:repeating-linear-gradient(45deg,var(--bright) 0 1.5px,#04070f 1.5px 4px)';
    const legend = el('div', { class: 'legend' },
      el('span', {}, `${metric(key).label}: ${fmtM(key, lo)}`, bar, fmtM(key, hi) + (log ? ' (log)' : '') + ' · ' + better(key)),
      el('span', {}, swatch, 'infeasible'), el('span', { text: '□ current design' }));
    body.replaceChildren(legend, holder, note('Click a cell to adopt that design.'));

    const W = Math.max(280, holder.clientWidth - 18), L = 58, T = 4, B = 36;
    const cw = (W - L - 4) / xs.length, ch = Math.max(14, Math.min(30, 420 / ys.length));
    const H = T + ys.length * ch + B;
    const root = svg('svg', { width: W, height: H, viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': `${metric(key).label} over ${xp.label} and ${yp.label}` }, holder);
    const pat = svg('pattern', { id: 'hatch', width: 6, height: 6, patternUnits: 'userSpaceOnUse', patternTransform: 'rotate(45)' }, svg('defs', {}, root));
    svg('rect', { width: 2.5, height: 6, fill: '#04070f' }, pat);
    svg('rect', { x: 2.5, width: 1, height: 6, fill: 'rgba(240,246,252,0.55)' }, pat);
    let mark = null;
    cells.forEach((row, j) => {
      const py = T + (ys.length - 1 - j) * ch;
      const every = Math.ceil(14 / ch);
      if (j % every === 0) svg('text', { x: L - 5, y: py + ch / 2 + 3, 'text-anchor': 'end', text: yp.type === 'choice' ? ys[j] : num(ys[j]) }, root);
      row.forEach((r, i) => {
        const at = { x: L + i * cw, y: py, width: Math.max(1, cw - 1), height: ch - 1 };
        const g = svg('g', { cursor: 'pointer' }, root);
        svg('rect', Object.assign({ fill: Number.isFinite(r[key]) ? colour(norm(r[key])) : 'var(--grid)' }, at), g);
        if (!r.feasible) svg('rect', Object.assign({ fill: 'url(#hatch)' }, at), g);
        if (xs[i] === design[xp.key] && ys[j] === design[yp.key]) mark = at;
        g.addEventListener('pointermove', (ev) => showTip(ev,
          `${xp.label}: ${fmtP(xp, xs[i])}\n${yp.label}: ${fmtP(yp, ys[j])}\n${metric(key).label}: ${fmtM(key, r[key])}` +
          (r.feasible ? '' : '\n× ' + r.flags.join('\n× '))));
        g.addEventListener('pointerleave', hideTip);
        g.addEventListener('click', () => adopt({ [xp.key]: xs[i], [yp.key]: ys[j] }));
      });
    });
    if (mark) {
      svg('rect', Object.assign({ fill: 'none', stroke: '#04070f', 'stroke-width': 4, 'pointer-events': 'none' }, mark), root);
      svg('rect', Object.assign({ fill: 'none', stroke: 'var(--bright)', 'stroke-width': 2, 'pointer-events': 'none' }, mark), root);
    }
    const every = Math.max(1, Math.ceil(36 / cw));
    xs.forEach((v, i) => {
      if (i % every === 0) svg('text', { x: L + (i + 0.5) * cw, y: H - B + 13, 'text-anchor': 'middle', text: xp.type === 'choice' ? v : num(v) }, root);
    });
    svg('text', { x: (L + W) / 2, y: H - 6, 'text-anchor': 'middle', text: xp.label + (xp.unit ? ' (' + xp.unit + ')' : '') }, root);
    svg('text', { x: 11, y: T + ys.length * ch / 2, 'text-anchor': 'middle', transform: `rotate(-90 11 ${T + ys.length * ch / 2})`, text: yp.label }, root);
    body.append(dataTable('data table', [yp.label + ' \\ ' + xp.label, ...xs.map((v) => fmtP(xp, v))],
      cells.map((row, j) => [fmtP(yp, ys[j]), ...row.map((r) => fmtM(key, r[key], false) + (r.feasible ? '' : ' ×'))])));
  }

  // ---------- trade-off ----------
  function mulberry32(a) {
    return function () {
      a = (a + 0x6D2B79F5) | 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
  let sampleCache = { id: '', points: [] };
  function samples() {
    const inputs = view.ti.split(',').map(param).filter(Boolean);
    const id = JSON.stringify([design, view.ti, view.tn, view.ts]);
    if (sampleCache.id !== id) {
      const rand = mulberry32(Number(view.ts) >>> 0);
      const lists = inputs.map((p) => values(p, 200));
      const points = [];
      for (let n = 0; inputs.length && n < Number(view.tn); n++) {
        const over = {};
        inputs.forEach((p, i) => { over[p.key] = lists[i][Math.floor(rand() * lists[i].length)]; });
        points.push({ over, r: evaluate(over) });
      }
      sampleCache = { id, points };
    }
    return { inputs, points: sampleCache.points };
  }
  // Non-dominated feasible points for two objectives, ordered by x from best to worst.
  function paretoFront(points, a, b) {
    const sa = metric(a).better === 'high' ? -1 : 1, sb = metric(b).better === 'high' ? -1 : 1;
    const ok = points.filter((p) => p.r.feasible && Number.isFinite(p.r[a]) && Number.isFinite(p.r[b]))
      .sort((p, q) => sa * (p.r[a] - q.r[a]) || sb * (p.r[b] - q.r[b]));
    let best = Infinity;
    return ok.filter((p) => {
      if (sb * p.r[b] < best) { best = sb * p.r[b]; return true; }
      return false;
    });
  }
  function renderPareto() {
    const a = view.ta, b = view.tb;
    const { inputs, points } = samples();
    if (!inputs.length) { body.replaceChildren(note('Select at least one input to sample.')); return; }
    const front = paretoFront(points, a, b);
    const here = { over: {}, r: M.evaluate(design) };
    const shown = points.filter((p) => (view.tf !== '1' || p.r.feasible) && Number.isFinite(p.r[a]) && Number.isFinite(p.r[b]));
    const nFeasible = points.filter((p) => p.r.feasible).length;
    const dot = (c) => { const k = el('i', { class: 'key' }); k.style.cssText = `background:${c};border-radius:50%`; return k; };
    const legend = el('div', { class: 'legend' },
      el('span', {}, dot('var(--s1)'), 'feasible'),
      view.tf === '1' ? null : el('span', { text: '× infeasible' }),
      el('span', {}, dot('var(--s2)'), `Pareto front (${front.length}, feasible only)`),
      el('span', { text: '◎ current design' }),
      el('span', { text: `${nFeasible} of ${points.length} samples feasible` }));
    const holder = el('div', { class: 'chart' });
    body.replaceChildren(legend, holder, note(`Click a point to adopt it. x: ${better(a)}; y: ${better(b)}.`));

    const W = Math.max(280, holder.clientWidth - 18), H = 420, L = 62, R = 12, T = 10, B = 36;
    const all = shown.concat(here);
    const ex = extent(all.map((p) => p.r[a])), ey = extent(all.map((p) => p.r[b]));
    const x = scale(ex[0], ex[1], L, W - R, wide(ex)), y = scale(ey[0], ey[1], H - B, T, wide(ey));
    const dpr = window.devicePixelRatio || 1;
    const canvas = el('canvas', { width: Math.round(W * dpr), height: Math.round(H * dpr), role: 'img', 'aria-label': `${metric(b).label} against ${metric(a).label}` });
    canvas.style.width = W + 'px';
    canvas.style.height = H + 'px';
    holder.append(canvas);
    const css = getComputedStyle(document.documentElement);
    const v = (n) => css.getPropertyValue(n).trim();
    const g = canvas.getContext('2d');
    g.scale(dpr, dpr);
    g.font = '10px ' + v('--mono');
    g.strokeStyle = v('--grid');
    g.fillStyle = v('--muted');
    const line = (x1, y1, x2, y2) => { g.beginPath(); g.moveTo(x1, y1); g.lineTo(x2, y2); g.stroke(); };
    g.textAlign = 'right';
    for (const t of y.ticks) { line(L, y(t), W - R, y(t)); g.fillText(fmtM(b, t, false), L - 5, y(t) + 3); }
    g.textAlign = 'center';
    for (const t of x.ticks) { line(x(t), T, x(t), H - B); g.fillText(fmtM(a, t, false), x(t), H - B + 13); }
    const title = (k, log) => metric(k).label + (metric(k).unit && !isFraction(k) ? ' (' + metric(k).unit + ')' : '') + (log ? ' · log' : '');
    g.fillText(title(a, wide(ex)), (L + W - R) / 2, H - 6);
    g.save(); g.translate(11, (T + H - B) / 2); g.rotate(-Math.PI / 2); g.fillText(title(b, wide(ey)), 0, 0); g.restore();
    const disc = (px, py, r) => { g.beginPath(); g.arc(px, py, r, 0, 2 * Math.PI); g.fill(); };
    g.lineWidth = 1;
    g.strokeStyle = v('--muted');
    for (const p of shown) if (!p.r.feasible) {
      const px = x(p.r[a]), py = y(p.r[b]);
      line(px - 2.5, py - 2.5, px + 2.5, py + 2.5);
      line(px - 2.5, py + 2.5, px + 2.5, py - 2.5);
    }
    g.fillStyle = v('--s1');
    g.globalAlpha = 0.55;
    for (const p of shown) if (p.r.feasible) disc(x(p.r[a]), y(p.r[b]), 2.5);
    g.globalAlpha = 1;
    if (front.length) {
      g.strokeStyle = v('--s2');
      g.lineWidth = 2;
      g.beginPath();
      front.forEach((p, i) => {
        // staircase: nothing between two front points is attainable at the better y
        if (i) { g.lineTo(x(p.r[a]), y(front[i - 1].r[b])); g.lineTo(x(p.r[a]), y(p.r[b])); } else g.moveTo(x(p.r[a]), y(p.r[b]));
      });
      g.stroke();
      g.fillStyle = v('--s2');
      for (const p of front) disc(x(p.r[a]), y(p.r[b]), 4);
    }
    g.strokeStyle = v('--bright');
    g.lineWidth = 2;
    for (const r of [7, 2]) { g.beginPath(); g.arc(x(here.r[a]), y(here.r[b]), r, 0, 2 * Math.PI); g.stroke(); }

    const onFront = new Set(front);
    const hits = shown.map((p) => [x(p.r[a]), y(p.r[b]), p]);
    const nearest = (ev) => {
      const box = canvas.getBoundingClientRect();
      const px = ev.clientX - box.left, py = ev.clientY - box.top;
      let best = null, bd = 100;
      for (const [hx, hy, p] of hits) {
        const d = (hx - px) ** 2 + (hy - py) ** 2 - (onFront.has(p) ? 16 : 0);
        if (d < bd) { bd = d; best = p; }
      }
      return best;
    };
    canvas.addEventListener('pointermove', (ev) => {
      const p = nearest(ev);
      canvas.style.cursor = p ? 'pointer' : 'default';
      if (!p) { hideTip(); return; }
      showTip(ev, [`${metric(a).label}: ${fmtM(a, p.r[a])}`, `${metric(b).label}: ${fmtM(b, p.r[b])}`,
        ...inputs.map((i) => `${i.label}: ${fmtP(i, p.over[i.key])}`),
        ...(p.r.feasible ? [] : p.r.flags.map((f) => '× ' + f))].join('\n'));
    });
    canvas.addEventListener('pointerleave', hideTip);
    canvas.addEventListener('click', (ev) => { const p = nearest(ev); if (p) adopt(p.over); });

    if (!front.length) body.append(note('No feasible sample, so there is no front.'));
    else body.append(dataTable('Pareto front table', [metric(a).label, metric(b).label, ...inputs.map((i) => i.label), ''],
      front.map((p) => [fmtM(a, p.r[a]), fmtM(b, p.r[b]), ...inputs.map((i) => fmtP(i, p.over[i.key])),
        el('button', { type: 'button', class: 'btn', text: 'adopt', onclick: () => adopt(p.over) })])));
  }

  // ---------- wiring ----------
  let frame = 0, viewTimer = 0;
  function scheduleView(now) {
    clearTimeout(viewTimer);
    viewTimer = setTimeout(renderBody, now ? 0 : view.tab === 'pareto' ? 300 : 120);
  }
  function changed(now) {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(renderCurrent);
    scheduleView(now);
    writeHash();
  }
  function refresh() {
    readHash();
    syncControls();
    renderCurrent();
    renderView();
  }

  buildControls();
  $('reset').addEventListener('click', () => { design = Object.assign({}, M.DEFAULTS); syncControls(); changed(true); });
  for (const b of $('tabs').children) {
    b.addEventListener('click', () => { view.tab = b.dataset.tab; renderView(); writeHash(); });
  }
  addEventListener('hashchange', refresh);
  let width = innerWidth;
  addEventListener('resize', () => { if (innerWidth !== width) { width = innerWidth; scheduleView(); } });
  refresh();
})();

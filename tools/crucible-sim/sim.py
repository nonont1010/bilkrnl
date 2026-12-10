#!/usr/bin/env python3
"""Crucible design-space simulator. See README.md."""
import argparse
import csv
import itertools
import json
import math
import multiprocessing
import operator
import random
import shutil
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
import des  # noqa: E402
import model  # noqa: E402

JS_MODEL = Path(__file__).resolve().parents[2] / "docs" / "assets" / "js" / "crucible-model.js"


def parse_assignments(items):
    out = {}
    for item in items or ():
        key, sep, value = item.partition("=")
        if not sep:
            raise ValueError(f"expected key=value, got {item!r}")
        out[key] = model.coerce(key, value)
    return out


def parse_axis(item):
    """key=v1,v2,... or key=start:stop:step (inclusive)."""
    key, sep, text = item.partition("=")
    if not sep:
        raise ValueError(f"expected key=values, got {item!r}")
    if ":" in text:
        start, stop, step = map(float, text.split(":"))
        if step <= 0 or stop < start:
            raise ValueError(f"bad range {text!r}")
        count = int(math.floor((stop - start) / step + 1e-9)) + 1
        if count > 100000:
            raise ValueError(f"range {text!r} has too many points")
        raw = [format(start + i * step, ".12g") for i in range(count)]
    else:
        raw = text.split(",")
    return key, [model.coerce(key, v) for v in raw]


def flat(result):
    row = {k: result[k] for k in model.METRICS}
    row.update(bottleneck=result["bottleneck"], feasible=result["feasible"], flags="; ".join(result["flags"]))
    return row


def open_out(path):
    return open(path, "w", newline="") if path else sys.stdout


def write_rows(rows, path, as_json=False):
    rows = iter(rows)
    first = next(rows, None)
    handle = open_out(path)
    try:
        if as_json:
            json.dump([] if first is None else [first, *rows], handle, indent=1)
            handle.write("\n")
        elif first is not None:
            writer = csv.DictWriter(handle, fieldnames=list(first))
            writer.writeheader()
            writer.writerow(first)
            writer.writerows(rows)
    finally:
        if path:
            handle.close()


# --- eval / des ---

def cmd_eval(args):
    result = model.evaluate(parse_assignments(args.set))
    if args.json:
        print(json.dumps(result, indent=1))
        return
    for key in model.METRICS:
        print(f"{key:16} {result[key]:.6g}")
    print(f"{'bottleneck':16} {result['bottleneck']}")
    print(f"{'feasible':16} {result['feasible']}")
    for flag in result["flags"]:
        print(f"{'flag':16} {flag}")


def cmd_des(args):
    params = parse_assignments(args.set)
    bound = model.evaluate(params)
    kwargs = dict(jobs=args.jobs, seed=args.seed, dist=args.dist, arrivals=args.arrivals,
                  population=args.population)
    if args.arrivals == "poisson":
        kwargs["rate"] = args.rate if args.rate else args.load * bound["throughput"]
    if args.dist == "lognormal":
        kwargs["sigma"] = args.sigma
    if args.dist == "bimodal":
        kwargs.update(long_frac=args.long_frac, long_ratio=args.long_ratio)
    if args.dist == "trace":
        if not args.trace:
            raise ValueError("--dist trace needs --trace FILE")
        kwargs["trace"] = [float(v) for v in Path(args.trace).read_text().split()]
    result = des.simulate(params, **kwargs)
    result["analyticBound"] = bound["throughput"]
    result["analyticBottleneck"] = bound["bottleneck"]
    result["boundRatio"] = result["throughput"] / bound["throughput"]
    if args.dist == "trace":
        # The bound was computed from macsPerByte; restate it for the trace mean.
        mean_us = sum(kwargs["trace"]) / len(kwargs["trace"])
        t = model.times(params)
        macs = mean_us * 1e-6 * t["jobTiles"] * 16384e9 * t["p"]["arrayUtil"] / (t["p"]["jobMiB"] * 2**20)
        again = model.evaluate({**params, "macsPerByte": macs})
        result.update(analyticBound=again["throughput"], analyticBottleneck=again["bottleneck"],
                      boundRatio=result["throughput"] / again["throughput"])
    if args.json:
        print(json.dumps(result, indent=1))
    else:
        for key, value in result.items():
            print(f"{key:18} {value:.6g}" if isinstance(value, float) else f"{key:18} {value}")


# --- sweep ---

def _sweep_one(params):
    return {**params, **flat(model.evaluate(params))}


def sweep(axes, fixed, processes=1):
    keys = list(axes)
    points = [{**fixed, **dict(zip(keys, combo))} for combo in itertools.product(*axes.values())]
    if processes > 1:
        with multiprocessing.Pool(processes) as pool:
            return pool.map(_sweep_one, points, chunksize=max(1, len(points) // (processes * 8)))
    return [_sweep_one(p) for p in points]


def cmd_sweep(args):
    axes = dict(parse_axis(a) for a in args.vary)
    fixed = parse_assignments(args.set)
    size = math.prod(len(v) for v in axes.values())
    if size > args.max_points:
        raise ValueError(f"grid has {size} points, above --max-points {args.max_points}")
    rows = sweep(axes, fixed, args.processes)
    write_rows(({**{k: r[k] for k in [*fixed, *axes]}, **{k: v for k, v in r.items()
                if k not in axes and k not in fixed}} for r in rows), args.out)


# --- sensitivity ---

DEFAULT_CANDIDATES = (
    "concurrency=single,scrubBpc=64",
    "concurrency=single,scrubBpc=1024",
    "concurrency=per-tile,scrubBpc=1024,scrubbers=2",
    "concurrency=per-tile,groups=16,tiles=16,scrubBpc=3072,scrubbers=2",
    "concurrency=per-tile,groups=4,tiles=4,scrubBpc=512",
)


def best_design(designs, metric, coeffs):
    """Index of the best feasible design, or None if none is feasible."""
    sign = 1 if model.METRICS[metric] == "low" else -1
    scored = [(sign * r[metric], i) for i, r in enumerate(model.evaluate(d, coeffs) for d in designs)
              if r["feasible"]]
    return min(scored)[1] if scored else None


def sensitivity(base, designs, metric, factor=1.5, samples=500, seed=1):
    if metric not in model.METRICS:
        raise ValueError(f"unknown metric {metric!r}")
    if not factor > 1:
        raise ValueError("--factor must be above 1")
    nominal = model.evaluate(base)[metric]
    nominal_best = best_design(designs, metric, None)
    tornado = []
    for name, value in model.COEFFS.items():
        low_c, high_c = {name: value / factor}, {name: value * factor}
        low = model.evaluate(base, low_c)[metric]
        high = model.evaluate(base, high_c)[metric]
        bests = [best_design(designs, metric, c) for c in (low_c, high_c)]
        tornado.append({"coefficient": name, "low": low, "high": high,
                        "swing": max(low, high, nominal) - min(low, high, nominal),
                        "bestLow": bests[0], "bestHigh": bests[1],
                        "changesBest": any(b != nominal_best for b in bests)})
    tornado.sort(key=lambda r: -r["swing"])
    rng = random.Random(seed)
    wins = {}
    for _ in range(samples):
        coeffs = {n: v * factor ** rng.uniform(-1, 1) for n, v in model.COEFFS.items()}
        winner = best_design(designs, metric, coeffs)
        wins[winner] = wins.get(winner, 0) + 1
    return {
        "metric": metric, "factor": factor, "nominal": nominal, "nominalBest": nominal_best,
        "designs": designs, "tornado": tornado,
        "monteCarlo": {"samples": samples,
                       "winShare": {("none feasible" if k is None else str(k)): v / samples
                                    for k, v in sorted(wins.items(), key=lambda kv: -kv[1])}},
    }


def cmd_sensitivity(args):
    base = parse_assignments(args.set)
    texts = args.candidate or DEFAULT_CANDIDATES
    designs = [{**base, **parse_assignments(t.split(","))} for t in texts]
    report = sensitivity(base, designs, args.metric, args.factor, args.samples, args.seed)
    if args.json:
        print(json.dumps(report, indent=1))
        return
    print(f"metric {args.metric}, factor {args.factor}, baseline value {report['nominal']:.6g}")
    for i, text in enumerate(texts):
        mark = "  <- best" if i == report["nominalBest"] else ""
        print(f"  design {i}: {text}{mark}")
    print(f"\n{'coefficient':18} {'/factor':>11} {'*factor':>11} {'swing':>11}  best design")
    for row in report["tornado"]:
        change = f"changes to {row['bestLow']}/{row['bestHigh']}" if row["changesBest"] else "unchanged"
        print(f"{row['coefficient']:18} {row['low']:11.5g} {row['high']:11.5g} {row['swing']:11.4g}  {change}")
    print(f"\nMonte Carlo ({args.samples} samples), share of wins:")
    for key, share in report["monteCarlo"]["winShare"].items():
        print(f"  design {key}: {share:.1%}")


# --- optimise ---

DEFAULT_SPACE = (
    "groups=1,2,4,8,12,16", "tiles=1,2,4,8,16,32,64", "concurrency=single,per-tile",
    "scrubBpc=64,128,256,512,1024,3072,8192", "scrubbers=1,2,4,8",
    "clockGHz=0.5,0.75,1.0,1.25,1.5", "sramMiB=64,128,160,256",
)
OPS = {"<=": operator.le, ">=": operator.ge}


def parse_constraint(text):
    for symbol, fn in OPS.items():
        key, sep, value = text.partition(symbol)
        if sep:
            if key not in model.METRICS:
                raise ValueError(f"unknown metric {key!r}")
            return key, fn, float(value)
    raise ValueError(f"constraint must be metric<=value or metric>=value, got {text!r}")


def pareto(rows, objectives):
    """Non-dominated rows; rows with identical objective vectors are reported once."""
    signs = [1 if model.METRICS[o] == "low" else -1 for o in objectives]
    keyed = sorted(((tuple(s * r[o] for s, o in zip(signs, objectives)), i) for i, r in enumerate(rows)))
    front = []
    for vec, i in keyed:  # lexicographic order: a later vector can never dominate an earlier one
        for other, _ in reversed(front):
            if all(a <= b for a, b in zip(other, vec)):
                break
        else:
            front.append((vec, i))
    return [rows[i] for _, i in front]


def optimise(axes, fixed, objectives, constraints=(), max_evals=200000, seed=1, processes=1):
    for o in objectives:
        if o not in model.METRICS:
            raise ValueError(f"unknown metric {o!r}")
    keys = list(axes)
    size = math.prod(len(v) for v in axes.values())
    if size <= max_evals:
        rows = sweep(axes, fixed, processes)
    else:
        picks = random.Random(seed).sample(range(size), max_evals)
        points = []
        for index in picks:
            point = dict(fixed)
            for key in keys:
                index, j = divmod(index, len(axes[key]))
                point[key] = axes[key][j]
            points.append(point)
        rows = [_sweep_one(p) for p in points]
    ok = [r for r in rows if r["feasible"] and all(fn(r[k], v) for k, fn, v in constraints)]
    return pareto(ok, objectives), len(rows), size


def cmd_optimise(args):
    fixed = parse_assignments(args.set)
    axes = dict(parse_axis(a) for a in DEFAULT_SPACE)
    axes.update(parse_axis(a) for a in args.vary or ())
    for key in fixed:
        axes.pop(key, None)
    objectives = args.objectives.split(",")
    front, evaluated, size = optimise(axes, fixed, objectives, [parse_constraint(c) for c in args.constraint or ()],
                                      args.max_evals, args.seed, args.processes)
    columns = [*fixed, *axes]
    columns += [k for k in front[0] if k not in columns] if front else []
    write_rows(({k: r[k] for k in columns} for r in front), args.out, args.format == "json")
    note = "" if evaluated == size else f" (random sample of {size})"
    print(f"{len(front)} Pareto designs from {evaluated} evaluated{note}", file=sys.stderr)


# --- parity ---

NODE_SCRIPT = """
const m = require(process.argv[1]);
let s = '';
process.stdin.on('data', d => s += d);
process.stdin.on('end', () => process.stdout.write(JSON.stringify(JSON.parse(s).map(p => m.evaluate(p)))));
"""


def random_params(rng):
    out = {}
    for key, (_, kind, lo, hi, choices) in model.PARAMS.items():
        if kind == "choice":
            out[key] = rng.choice(choices)
        elif kind == "int":
            out[key] = rng.randint(lo, hi)
        else:
            out[key] = rng.uniform(lo, hi)
    return out


def differences(py, js, tol):
    out = []

    def close(name, a, b):
        if not (isinstance(b, (int, float)) and math.isclose(a, b, rel_tol=tol, abs_tol=tol)):
            out.append((name, a, b))

    for key in [*model.METRICS, "runners", "bpc"]:
        close(key, py[key], js.get(key))
    for group in ("areaBreakdown", "powerBreakdown"):
        for key, value in py[group].items():
            close(f"{group}.{key}", value, (js.get(group) or {}).get(key))
    for key in ("bottleneck", "feasible", "flags"):
        a, b = py[key], js.get(key)
        if (sorted(a) != sorted(b or []) if key == "flags" else a != b):
            out.append((key, a, b))
    return out


def parity(samples=500, seed=1, tol=1e-6, js_path=JS_MODEL):
    """Return None if node or the JS model is missing, else a list of (params, differences)."""
    node = shutil.which("node")
    if not node or not Path(js_path).is_file():
        return None
    rng = random.Random(seed)
    cases = [dict(model.DEFAULTS)] + [random_params(rng) for _ in range(samples)]
    proc = subprocess.run([node, "-e", NODE_SCRIPT, str(Path(js_path).resolve())], input=json.dumps(cases),
                          capture_output=True, text=True, timeout=300)
    if proc.returncode:
        raise RuntimeError(f"node failed: {proc.stderr.strip()[-2000:]}")
    results = json.loads(proc.stdout)
    if len(results) != len(cases):
        raise RuntimeError("node returned the wrong number of results")
    return [(p, d) for p, js in zip(cases, results) if (d := differences(model.evaluate(p), js, tol))]


def cmd_parity(args):
    bad = parity(args.samples, args.seed, args.tol, args.js)
    if bad is None:
        print(f"parity skipped: need node and {args.js}")
        return 0
    print(f"parity: {args.samples + 1} cases, {len(bad)} mismatching")
    fields = {}
    for params, diffs in bad:
        for name, a, b in diffs:
            fields.setdefault(name, [0, a, b, params])[0] += 1
    for name, (count, a, b, params) in sorted(fields.items(), key=lambda kv: -kv[1][0]):
        print(f"  {name}: {count} cases, e.g. python={a!r} js={b!r}\n    params={json.dumps(params)}")
    return 1 if bad else 0


def build_parser():
    ap = argparse.ArgumentParser(description="Crucible design-space simulator")
    sub = ap.add_subparsers(dest="cmd", required=True)

    def command(name, fn, help_text):
        p = sub.add_parser(name, help=help_text)
        p.set_defaults(fn=fn)
        return p

    def with_set(p):
        p.add_argument("--set", action="append", metavar="key=value")
        return p

    p = with_set(command("eval", cmd_eval, "analytic model"))
    p.add_argument("--json", action="store_true")

    p = with_set(command("des", cmd_des, "discrete-event simulation"))
    p.add_argument("--jobs", type=int, default=20000)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--dist", default="fixed", choices=["fixed", "exponential", "lognormal", "bimodal", "trace"])
    p.add_argument("--sigma", type=float, default=1.0, help="lognormal sigma")
    p.add_argument("--long-frac", type=float, default=0.1)
    p.add_argument("--long-ratio", type=float, default=10.0)
    p.add_argument("--trace", help="file of run times in µs at 1 GHz")
    p.add_argument("--arrivals", default="closed", choices=["closed", "poisson"])
    p.add_argument("--population", type=int, help="closed-loop clients (default 4*groups)")
    p.add_argument("--rate", type=float, help="Poisson jobs/s")
    p.add_argument("--load", type=float, default=0.8, help="Poisson rate as a share of the analytic bound")
    p.add_argument("--json", action="store_true")

    p = with_set(command("sweep", cmd_sweep, "grid to CSV"))
    p.add_argument("--vary", action="append", required=True, metavar="key=a,b|start:stop:step")
    p.add_argument("--processes", type=int, default=1)
    p.add_argument("--max-points", type=int, default=1000000)
    p.add_argument("--out")

    p = with_set(command("sensitivity", cmd_sensitivity, "perturb assumed coefficients"))
    p.add_argument("--metric", default="topsPerW", choices=list(model.METRICS))
    p.add_argument("--factor", type=float, default=1.5)
    p.add_argument("--samples", type=int, default=500)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--candidate", action="append", metavar="k=v,k=v")
    p.add_argument("--json", action="store_true")

    p = with_set(command("optimise", cmd_optimise, "Pareto search"))
    p.add_argument("--vary", action="append", metavar="key=values", help="override a search axis")
    p.add_argument("--objectives", default="throughput,power,dieArea")
    p.add_argument("--constraint", action="append", metavar="metric<=value")
    p.add_argument("--max-evals", type=int, default=200000)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--processes", type=int, default=1)
    p.add_argument("--format", default="csv", choices=["csv", "json"])
    p.add_argument("--out")

    p = command("parity", cmd_parity, "compare with the JS model")
    p.add_argument("--samples", type=int, default=500)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--tol", type=float, default=1e-6)
    p.add_argument("--js", default=str(JS_MODEL))
    return ap


def main(argv=None):
    args = build_parser().parse_args(argv)
    try:
        return args.fn(args) or 0
    except (ValueError, OSError, RuntimeError, subprocess.TimeoutExpired) as err:
        print(f"error: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())

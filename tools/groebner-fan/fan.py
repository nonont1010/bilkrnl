#!/usr/bin/env python3
"""Toy Groebner-fan model of Crucible chamber-cluster "tile types". Stdlib only.

IP:  min c.x   s.t.  M x - u = b,  x, u >= 0 integer
     x = number of clusters of each type, u = unused slots, b = demanded run slots.
c = alpha*area + beta*scrub_peak_power + gamma*crosspoints  (each scaled to 0..1000).

The reduced Groebner basis of the toric ideal is the set of improving moves for
every b at once; the weights (alpha,beta,gamma) that share a basis form a
"regime" (a 2-D slice of one Groebner-fan cone).

All physical numbers below are ASSUMPTIONS for a toy model, not measurements.

Usage:  fan.py            run checks, print report
        fan.py --embed    also rewrite the data block in docs/crucible-simulator.html
"""
from __future__ import annotations

import itertools
import json
import math
import sys
from pathlib import Path

GROUP_MIB = 12            # bank-group size (reticle floorplan, K=8)
MM2_PER_MIB = 1.4         # 224 mm^2 / 160 MiB (reticle floorplan)
CLK_HZ = 1e9
PJ_PER_WORD = 10.0        # energy per 64-bit zero write (assumed)
NARROW_BPC = 8 * 8        # 8 lanes x 64 bit
WIDE_BPC = 384 * 8        # every 32 KiB macro of a 12 MiB group at once
SCRUB_MM2 = {"narrow": 0.1, "wide": 0.5}      # assumed
XBAR_MM2 = {2: 1.0, 4: 4.0, 8: 16.0}          # assumed (8 matches the ~4 % crossbar)

# name, bank groups, short slots, long slots, scrub width
CLUSTERS = [
    ("pair-narrow", 2, 0, 1, "narrow"),
    ("pool4-narrow", 4, 0, 3, "narrow"),
    ("pool8-narrow", 8, 0, 7, "narrow"),
    ("pair-wide", 2, 1, 0, "wide"),
    ("pool4-wide", 4, 3, 0, "wide"),
    ("pool8-wide", 8, 7, 0, "wide"),
    ("pool8-mixed", 8, 3, 4, "wide"),
]
T_RUN = {"short": 50e-6, "long": 2e-3}        # tenant run time per class


def scrub_seconds(width: str) -> float:
    bpc = NARROW_BPC if width == "narrow" else WIDE_BPC
    return GROUP_MIB * 2**20 / bpc / CLK_HZ


def raw_features(c):
    _, groups, short, long_, width = c
    area = groups * GROUP_MIB * MM2_PER_MIB + XBAR_MM2[groups] + SCRUB_MM2[width]
    energy = GROUP_MIB * 2**20 / 8 * PJ_PER_WORD * 1e-12
    power = energy / scrub_seconds(width)
    return area, power, groups * (short + long_)


RAW = [raw_features(c) for c in CLUSTERS]
FEAT = [tuple(round(1000 * v / max(col)) for v, col in zip(r, zip(*RAW))) for r in RAW]
M = [[c[2] for c in CLUSTERS], [c[3] for c in CLUSTERS]]
N = len(CLUSTERS)
NV = N + len(M)           # tiles then one slack per row
ONE = (0,) * NV


# ---------- binomial Buchberger -------------------------------------------
def key(cost, e):
    """Term order: weight, then total degree, then lex. cost >= 0 so it is a term order."""
    return (sum(c * x for c, x in zip(cost, e)), sum(e), e)


def divides(a, b):
    return all(x <= y for x, y in zip(a, b))


def normal_form(e, basis):
    moved = True
    while moved:
        moved = False
        for lead, trail in basis:
            if divides(lead, e):
                e = tuple(x - l + t for x, l, t in zip(e, lead, trail))
                moved = True
                break
    return e


def orient(a, b, cost):
    g = tuple(map(min, a, b))                  # toric ideals are saturated
    a = tuple(x - y for x, y in zip(a, g))
    b = tuple(x - y for x, y in zip(b, g))
    return (a, b) if key(cost, a) > key(cost, b) else (b, a)


def reduced_basis(cost):
    full = tuple(cost) + (0,) * len(M)
    gens = []
    for j in range(N):                         # x_j * u^(M_j) - 1 lies in ker[M | -I]
        e = [0] * NV
        e[j] = 1
        for r in range(len(M)):
            e[N + r] = M[r][j]
        gens.append((tuple(e), ONE))
    basis, pairs = [], []

    def add(a, b):
        a, b = normal_form(a, basis), normal_form(b, basis)
        if a != b:
            pairs.extend((len(basis), i) for i in range(len(basis)))
            basis.append(orient(a, b, full))

    for a, b in gens:
        add(a, b)
    while pairs:
        i, j = pairs.pop(0)
        (a, b), (c, d) = basis[i], basis[j]
        if not any(x and y for x, y in zip(a, c)):
            continue                           # coprime leads
        lcm = tuple(map(max, a, c))
        add(tuple(l - x + y for l, x, y in zip(lcm, a, b)),
            tuple(l - x + y for l, x, y in zip(lcm, c, d)))
    minimal = []
    for g in sorted(basis, key=lambda g: key(full, g[0])):
        if not any(divides(h[0], g[0]) for h in minimal):
            minimal.append(g)
    return tuple(sorted((a, normal_form(b, minimal)) for a, b in minimal))


def optimise(basis, short, long_):
    start = [0] * NV
    start[3], start[0] = short, long_          # pair-wide / pair-narrow only
    return normal_form(tuple(start), basis)[:N]


def dp_cost(cost, bmax):
    """Independent oracle: unbounded covering knapsack."""
    f = {}
    for s in range(bmax + 1):
        for l in range(bmax + 1):
            f[s, l] = 0 if s == l == 0 else min(
                cost[j] + f[max(0, s - M[0][j]), max(0, l - M[1][j])]
                for j in range(N)
                if (M[0][j] and s) or (M[1][j] and l))
    return f


# ---------- regimes over the weight simplex --------------------------------
def clip(poly, h):
    """Keep the part of a polygon (barycentric points) with h.p >= 0."""
    out = []
    for p, q in zip(poly, poly[1:] + poly[:1]):
        dp = sum(a * b for a, b in zip(h, p))
        dq = sum(a * b for a, b in zip(h, q))
        if dp >= 0:
            out.append(p)
        if dp * dq < 0:
            t = dp / (dp - dq)
            out.append(tuple(a + t * (b - a) for a, b in zip(p, q)))
    return out


def area(poly):                                # fraction of the whole simplex
    pts = [(p[1], p[2]) for p in poly]
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(pts, pts[1:] + pts[:1])))


def costs(w):
    return [sum(a * b for a, b in zip(w, f)) for f in FEAT]


def region(w):
    basis = reduced_basis(costs(w))
    ineq = sorted({tuple(sum((a[k] - b[k]) * FEAT[k][d] for k in range(N)) for d in range(3))
                   for a, b in basis})
    poly = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)]
    for h in ineq:
        poly = clip(poly, h) if poly else poly
    return {"basis": basis, "ineq": ineq, "poly": poly,
            "area": area(poly) if poly else 0.0, "w": w}


def regimes():
    """Flip walk: step just across every edge of every region until nothing new appears."""
    found, todo = {}, [(1000003, 999983, 999979)]
    seen = set()
    while todo:
        w = todo.pop()
        p = [x / sum(w) for x in w]
        if any(all(sum(a * b for a, b in zip(h, p)) > 0 for h in r["ineq"])
               for r in found.values()):
            continue
        r = region(w)
        if r["basis"] in seen:
            continue
        seen.add(r["basis"])
        if r["area"] <= 1e-12:
            continue
        found[r["basis"]] = r
        poly = r["poly"]
        mid = [sum(q[d] for q in poly) / len(poly) for d in range(3)]
        for a, b in zip(poly, poly[1:] + poly[:1]):
            for t in (0.1337, 0.5113, 0.8871):
                e = [x + t * (y - x) for x, y in zip(a, b)]
                out = [x + 1e-5 * (x - m) for x, m in zip(e, mid)]
                if min(out) > 0:
                    todo.append(tuple(round(v * 10**9) + 1 for v in out))
    return sorted(found.values(), key=lambda r: -r["area"])


def move_text(a, b):
    name = [c[0] for c in CLUSTERS] + ["spare-short", "spare-long"]
    def side(e):
        return " + ".join(f"{n} {name[k]}" if n > 1 else name[k]
                          for k, n in enumerate(e) if n and k < N) or "nothing"
    return f"{side(a)}  ->  {side(b)}"


def feasibility():
    """Every cluster must be able to scrub all its retiring groups within one run."""
    for name, groups, short, long_, width in CLUSTERS:
        ts = scrub_seconds(width)
        # one scrubber per cluster; each class retires its slots once per run
        load = ts * (short / T_RUN["short"] + long_ / T_RUN["long"])
        yield name, ts, load


def designs(regs):
    """How many different answers the regimes actually give, per demand."""
    print("\ndemand (short,long) -> distinct optimal mixes, with share of weight space")
    for s, l in [(1, 1), (3, 4), (7, 0), (0, 7), (14, 14)]:
        tally = {}
        for r in regs:
            x = optimise(r["basis"], s, l)
            mix = " + ".join(f"{n}x {CLUSTERS[k][0]}" for k, n in enumerate(x) if n)
            groups = sum(CLUSTERS[k][1] * n for k, n in enumerate(x))
            tally[mix, groups] = tally.get((mix, groups), 0) + r["area"]
        print(f"  b=({s},{l}):")
        for (mix, groups), share in sorted(tally.items(), key=lambda t: -t[1]):
            print(f"    {100*share:5.1f}%  {groups:2} groups  {mix}")


def sizing():
    """Plain scheduling arithmetic (no Groebner): can the scrubber keep up?"""
    print("\nscrub of one 12 MiB group at 1 GHz")
    print("  bytes/clk  scrub_us  run_us  1 group util  2 group util  "
          "scrubbing groups for 7 runners (share of SRAM)")
    for bpc in (64, 256, WIDE_BPC):
        ts = GROUP_MIB * 2**20 / bpc / CLK_HZ
        for run in (T_RUN["short"], T_RUN["long"]):
            k = math.ceil(7 * ts / run)
            print(f"  {bpc:9}  {ts*1e6:8.1f}  {run*1e6:6.0f}  {run/(run+ts):12.1%}"
                  f"  {min(1, run/ts):12.1%}  {k:3} ({k/(7+k):.1%})")
    print("64 KiB micro-chamber: " + ", ".join(
        f"{b} B/clk = {65536/b/CLK_HZ*1e6:.3f} us" for b in (64, 128, 256)))


def main():
    for name, ts, load in feasibility():
        assert load <= 1.0, f"{name}: one scrubber cannot keep up (load {load:.2f})"
    regs = regimes()
    covered = sum(r["area"] for r in regs)
    assert abs(covered - 1) < 1e-6, f"regimes cover {covered}, not the whole simplex"
    checked = 0
    for r in regs:
        c = costs(r["w"])
        oracle = dp_cost(c, 20)
        for (s, l), best in oracle.items():
            x = optimise(r["basis"], s, l)
            assert sum(M[0][j] * x[j] for j in range(N)) >= s
            assert sum(M[1][j] * x[j] for j in range(N)) >= l
            assert sum(a * b for a, b in zip(c, x)) == best, (r["w"], s, l)
            checked += 1

    print("cluster        groups short long  area_mm2 peak_W xpoints  scrub_us load  feat(a,p,x)")
    for c, raw, f, (_, ts, load) in zip(CLUSTERS, RAW, FEAT, feasibility()):
        print(f"{c[0]:14} {c[1]:6} {c[2]:5} {c[3]:4}  {raw[0]:8.1f} {raw[1]:6.2f} {raw[2]:7}"
              f"  {ts*1e6:8.1f} {load:4.2f}  {f}")
    print(f"\n{len(regs)} regimes; coverage {covered:.6f}; {checked} (regime, demand) optima "
          "matched the brute-force oracle")
    out = []
    for i, r in enumerate(regs):
        x = optimise(r["basis"], 3, 4)
        mix = {CLUSTERS[k][0]: n for k, n in enumerate(x) if n}
        groups = sum(CLUSTERS[k][1] * n for k, n in enumerate(x))
        centre = [sum(p[d] for p in r["poly"]) / len(r["poly"]) for d in range(3)]
        if i < 8:
            print(f"R{i+1:<2} share {100*r['area']:5.1f}%  centre(a,b,g)="
                  f"({centre[0]:.2f},{centre[1]:.2f},{centre[2]:.2f})  "
                  f"moves {len(r['basis']):2}  b=(3,4): {mix} [{groups} groups]")
        out.append({"id": f"R{i+1}", "share": r["area"], "ineq": r["ineq"],
                    "poly": [[round(v, 6) for v in p] for p in r["poly"]],
                    "moves": [move_text(a, b) for a, b in r["basis"] if any(a[:N])],
                    "raw": [[list(a), list(b)] for a, b in r["basis"]]})
    designs(regs)
    sizing()
    data = {"clusters": [{"name": c[0], "groups": c[1], "short": c[2], "long": c[3],
                          "area": round(raw[0], 1), "power": round(raw[1], 2), "xp": raw[2]}
                         for c, raw in zip(CLUSTERS, RAW)],
            "regimes": out}
    if "--moves" in sys.argv:
        for o in out[:4]:
            print(o["id"], *o["moves"], sep="\n  ")
    if "--embed" in sys.argv:
        page = Path(__file__).resolve().parents[2] / "docs" / "crucible-simulator.html"
        a, b = "/*FAN-DATA-BEGIN*/", "/*FAN-DATA-END*/"
        text = page.read_text()
        head, rest = text.split(a, 1)
        tail = rest.split(b, 1)[1]
        page.write_text(f"{head}{a}const FAN = {json.dumps(data, separators=(',', ':'))};{b}{tail}")
        print(f"embedded into {page.name}")


if __name__ == "__main__":
    main()

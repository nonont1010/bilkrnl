#!/usr/bin/env python3
"""Profile and time a QOperator int8 ONNX model, then project it onto the Crucible model.

Optional tool: needs onnx, onnxruntime and numpy (the rest of crucible-sim is stdlib only).
The CPU timing is measured. Everything about Crucible is a projection.

Usage: python3 bench_onnx.py MODEL.onnx [--threads 1,8] [--runs 100]
"""
import argparse
import math
import os
import statistics
import sys
import time

import numpy as np
import onnx
import onnxruntime as ort

sys.path.append(os.path.dirname(os.path.abspath(__file__)))
import model  # noqa: E402  (the Crucible analytic model)

PE = 128                 # array side of one XL_SYS tile
TILES = 16


def session(onnx_model, threads, optimise=True):
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = threads
    opts.log_severity_level = 3
    if not optimise:
        opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_DISABLE_ALL
    return ort.InferenceSession(onnx_model.SerializeToString(), opts, providers=["CPUExecutionProvider"])


def tensor_sizes(m, feed):
    """Run once with every intermediate exposed; return {name: (shape, bytes)}."""
    probe = onnx.ModelProto()
    probe.CopyFrom(m)
    have = {o.name for o in probe.graph.output}
    for node in probe.graph.node:
        for name in node.output:
            if name not in have:
                probe.graph.output.add(name=name)
    s = session(probe, 1, optimise=False)
    names = [o.name for o in s.get_outputs()]
    return {n: (v.shape, v.nbytes) for n, v in zip(names, s.run(names, feed))}


def layer_cycles(rows, cols, positions, groups, tiles, overhead=3 * PE):
    """Weight-stationary array: each pass loads weights (PE clocks), then fills,
    streams `positions` vectors and drains (2*PE + positions). Work is split over
    tiles by pass or by position, whichever is faster."""
    passes = math.ceil(rows / PE) * math.ceil(cols / PE) * groups
    by_pass = math.ceil(passes / tiles) * (positions + overhead)
    by_position = passes * (math.ceil(positions / tiles) + overhead)
    return min(by_pass, by_position)


def profile(m, sizes):
    weights = {i.name: i for i in m.graph.initializer}
    layers, weight_bytes = [], 0
    for node in m.graph.node:
        if node.op_type == "QLinearConv":
            w = weights[node.input[3]].dims          # [c_out, c_in/groups, kh, kw]
            groups = next((a.i for a in node.attribute if a.name == "group"), 1)
            shape = sizes[node.output[0]][0]
            rows, cols, pos = w[1] * w[2] * w[3], w[0] // groups, shape[2] * shape[3]
            wbytes = math.prod(w)
            if len(node.input) > 8:
                wbytes += 4 * math.prod(weights[node.input[8]].dims)
        elif node.op_type == "QLinearMatMul":
            w = weights[node.input[3]].dims          # [in, out]
            groups, rows, cols = 1, w[0], w[1]
            pos = math.prod(sizes[node.output[0]][0][:-1])
            wbytes = math.prod(w)
        elif node.op_type in ("Conv", "MatMul", "Gemm", "MatMulInteger", "ConvInteger"):
            raise SystemExit(f"unsupported multiply op {node.op_type}: expected a QOperator model")
        else:
            continue
        layers.append((rows, cols, pos, groups, rows * cols * pos * groups))
        weight_bytes += wbytes

    # Peak live activations, ignoring the float tensors at either end.
    body = [n for n in m.graph.node if n.op_type not in ("QuantizeLinear", "DequantizeLinear")]
    last_use = {}
    for i, node in enumerate(body):
        for name in node.input:
            last_use[name] = i
    live, peak = {}, 0
    for i, node in enumerate(body):
        for name in node.input:
            if name in sizes and name not in weights and name not in live and sizes[name][0]:
                if sizes[name][1] > 4096 or len(sizes[name][0]) > 1:
                    live[name] = sizes[name][1]
        for name in node.output:
            live[name] = sizes[name][1]
        peak = max(peak, sum(live.values()))
        for name in [n for n in live if last_use.get(n, len(body)) <= i]:
            del live[name]
    return layers, weight_bytes, peak


def time_cpu(m, feed, threads, runs):
    s = session(m, threads)
    for _ in range(5):
        s.run(None, feed)
    ms = []
    for _ in range(runs):
        t0 = time.perf_counter()
        s.run(None, feed)
        ms.append((time.perf_counter() - t0) * 1e3)
    ms.sort()
    return statistics.median(ms), ms[int(0.95 * (len(ms) - 1))]


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("model")
    ap.add_argument("--threads", default="1,8")
    ap.add_argument("--runs", type=int, default=100)
    args = ap.parse_args()

    m = onnx.load(args.model)
    inp = m.graph.input[0]
    shape = [d.dim_value or 1 for d in inp.type.tensor_type.shape.dim]
    inp.type.tensor_type.shape.dim[0].dim_value = 1
    feed = {inp.name: np.random.default_rng(1).uniform(-2, 2, shape).astype(np.float32)}

    layers, weight_bytes, peak = profile(m, tensor_sizes(m, feed))
    macs = sum(x[4] for x in layers)
    input_bytes = math.prod(shape)                    # int8 pixels sent by the host
    cycles = {t: sum(layer_cycles(*x[:4], tiles=t) for x in layers) for t in (1, TILES)}
    util = {t: macs / (c * t * PE * PE) for t, c in cycles.items()}

    mib = 2**20
    print(f"layers with multiplies  {len(layers)}")
    print(f"MACs per image          {macs / 1e9:.2f} G")
    print(f"weights                 {weight_bytes / mib:.1f} MiB")
    print(f"peak activations        {peak / mib:.2f} MiB")
    print(f"input                   {input_bytes / mib:.3f} MiB")
    print(f"MACs per input byte     {macs / input_bytes:.0f}")
    for t in (1, TILES):
        print(f"array utilisation       {util[t]:.1%} on {t} tile(s), {cycles[t] / 1e3:.1f} us at 1 GHz")

    for t in (1, TILES):
        best = macs / (sum(layer_cycles(*x[:4], tiles=t, overhead=0) for x in layers) * t * PE * PE)
        print(f"  upper bound           {best:.1%} on {t} tile(s) with no load/fill/drain overhead")

    print("\nmeasured on this CPU (batch 1)")
    for n in [int(x) for x in args.threads.split(",")]:
        med, p95 = time_cpu(m, feed, n, args.runs)
        print(f"  {n:3} threads  median {med:.2f} ms  p95 {p95:.2f} ms  {1000 / med:.0f} images/s")

    print("\nprojected on Crucible (model coefficients uncalibrated)")
    print("  design                          run_us latency_us  images/s  power_W  mJ/image  limit")
    job_mib = input_bytes / mib
    for name, tiles_per_job, extra in (
        ("single, 8-lane scrub", TILES, {"scrubBpc": 64}),
        ("single, full-width scrub", TILES, {"scrubBpc": 3072}),
        ("per-tile (8 jobs), full scrub", 1, {"scrubBpc": 3072, "concurrency": "per-tile"}),
        ("per-tile (16 jobs), K=16", 1, {"scrubBpc": 3072, "concurrency": "per-tile", "groups": 16}),
    ):
        # Inflate MACs by array utilisation so that run time matches the layer mapping.
        r = model.evaluate({"jobMiB": job_mib, "tilesPerJob": tiles_per_job,
                            "macsPerByte": macs / (job_mib * mib * util[tiles_per_job]), **extra})
        fits = "" if peak / mib <= r["groupMiB"] else "  (activations do not fit)"
        print(f"  {name:31} {r['runUs']:6.1f} {r['latencyUs']:10.1f} {r['throughput']:9.0f} "
              f"{r['power']:8.1f} {r['powerBreakdown'] and r['power'] / r['throughput'] * 1000:9.3f}  "
              f"{r['bottleneck']}{fits}")


if __name__ == "__main__":
    main()

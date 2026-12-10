# crucible-sim

Python (>=3.11, stdlib only) simulator for the [Crucible design-space model](../../docs/research/2026-12-09-crucible-design-space-model.md).
Coefficients are uncalibrated assumptions: compare designs, do not quote watts or mm².

```sh
python3 sim.py eval --set groups=16 --set scrubBpc=1024 [--json]
python3 sim.py des --set concurrency=per-tile --dist lognormal --arrivals poisson --load 0.8
python3 sim.py sweep --vary groups=1:16:1 --vary scrubBpc=64,512,3072 --processes 8 > sweep.csv
python3 sim.py sensitivity --metric topsPerW --factor 1.5 [--candidate groups=4,scrubBpc=512 ...]
python3 sim.py optimise --constraint 'latencyUs<=300' --format json > pareto.json
python3 sim.py parity
python3 -m unittest test_sim
```

Files: `model.py` (analytic model), `des.py` (event simulation), `sim.py` (CLI).

- `des`: a job holds a bank group from load to end of scrub; ratify is instantaneous. Closed loop uses
  `--population` clients (default `4*groups`), so latency includes queueing. Measurement runs from the
  warm-up completion to the last arrival. A Poisson `--load` at or above 1 gives latencies that grow with `--jobs`.
- `--trace FILE`: whitespace-separated run times in µs at 1 GHz, replayed in order.
- `optimise` samples the grid at random (seeded) above `--max-evals`.

`bench_onnx.py` (optional; needs onnx, onnxruntime, numpy) profiles and times a QOperator int8 ONNX model and projects it onto the model. See `docs/research/2026-12-10-resnet50-int8-benchmark.md`.

# ResNet-50 int8: Does a Real Model Fit the Crucible Niche?

**Date:** 2026-12-10 · **Script:** [`tools/crucible-sim/bench_onnx.py`](../../tools/crucible-sim/bench_onnx.py)
**Related:** [Design-space model](2026-12-09-crucible-design-space-model.md)

The model profile and CPU timing are measured. Everything about Crucible is a projection from an uncalibrated model; no Crucible hardware ran.

## Setup

- Model: `resnet50-v1-12-int8.onnx` from the ONNX Model Zoo ([Hugging Face](https://huggingface.co/onnxmodelzoo/resnet50-v1-12-int8)),
  SHA-256 `c234f30975989788b4405f25253275aae247ab6dbdd34aaa69ab0a59ff76f6d0`
- ONNX Runtime 1.32.0, ONNX 1.23.2, Intel Core Ultra 7 270K Plus (desktop CPU), batch 1, 200 runs, random input

## Does it fit?

| Property | Measured | Crucible limit | Verdict |
|---|---:|---:|---|
| Weights | 24.4 MiB | 64 MiB signed read-only store (design only) | fits |
| Peak activations | 2.30 MiB | 12 MiB chamber (design only) | fits |
| Peak activations | 2.30 MiB | 1 MiB guest arena (V1 today) | **does not fit** |
| MACs per input byte | 25,630 | above 4,096 to avoid a host-link limit | passes |
| MACs per image | 3.86 G | — | matches published figures (about 4 G) |

## Array utilisation

Each of the 54 multiply layers is mapped onto 128×128 weight-stationary tiles (channel dimensions on the array, spatial positions streamed).

| Per-pass overhead assumed | 1 tile | 16 tiles |
|---|---:|---:|
| 384 clocks (load weights, fill, drain, no overlap) | 26.0 % | 18.4 % |
| none (upper bound) | 78.4 % | 77.7 % |

The explorer's `arrayUtil` input defaults to 100 %; set it for the model in question. For this model the truth lies below 78 %, and how far below depends on whether weight loading overlaps computing. Double-buffered weights in the array are therefore a design requirement worth specifying. The layer mapping is analytic, not simulated cycle by cycle.

## Measured CPU baseline

| Threads | Median | p95 | Images/s |
|---:|---:|---:|---:|
| 1 | 14.1 ms | 14.2 ms | 71 |
| 8 | 3.17 ms | 5.25 ms | 316 |

More threads did not help: 24 threads gave 161 images/s in an earlier run.

## Projection (384-clock overhead, 1 GHz, 16 tiles, 401 mm² class die)

| Design | Run µs | Latency µs | Images/s | Power W | Limit |
|---|---:|---:|---:|---:|---|
| one job at a time, 8-lane scrub | 79.8 | 279 | 5,086 | 60 | scrub |
| one job at a time, full-width scrub | 79.8 | 86 | 12,535 | 125 | compute |
| 8 jobs, one tile each, full scrub | 906 | 912 | 8,772 | 70 | chambers |
| 16 jobs, one tile each, 16 groups | 906 | 912 | 17,543 | 131 | chambers |

Energy figures inherit the explorer's assumption that a busy tile draws full power, including during overhead clocks.

## Conclusion

ResNet-50 int8 is inside the niche on size and compute intensity, on the **planned** chip only. Projected throughput is far above this desktop CPU, which is expected of any 16-tile accelerator and is not evidence for the chamber design itself.

## Not measured

Accuracy, any other model, power on real silicon, the cost of the other operators (add, pooling), and comparison with a GPU or another accelerator.

## Reproduce

```bash
pip install onnx onnxruntime numpy
python3 tools/crucible-sim/bench_onnx.py resnet50-v1-12-int8.onnx --threads 1,8
```

# Spike differential expand + multi-page C coverage

**Goal:** (1) Expand `scripts/bilisa-spike-diff.sh` beyond single prologue — more `v2_*` cases that fit RAM@0x8000, or document QEMU path. (2) Add multi-page-budget cases to C `test-bilisa` lockstep (M2 gap).

**Owns:** spike_diff harness/scripts, `softcpu/qemu/test_bil_bilisa.c` / fixtures, PARITY notes. Honest SKIP if tools missing. Do not break `--quick`.

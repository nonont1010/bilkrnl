# BilISA Spike/QEMU differential (M2 deferred)

**Goal:** Turn `scripts/bilisa-spike-diff.sh` from SKIP stub into a real RV32I-subset differential against Spike and/or qemu-system-riscv32 for at least one `bilisa2_*` pass image (cycles/out may differ; compare architectural state or documented subset).

**Owns:** `scripts/bilisa-spike-diff.sh`, docs in PARITY, optional CI opt-in. Install/detect riscv toolchain honestly; if tools unavailable, improve SKIP message and document install path — do not fake green.

**Do not** block M3; SoftISA goldens untouched.

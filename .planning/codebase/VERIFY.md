---
last_mapped_commit: a4ca9aa24e2170dc99a1ebabdf0e3fb29d9a79d2
last_mapped_at: 2026-12-01
---
# verify.sh gates

**Mapped:** 2026-12-01. Evidence: `scripts/verify.sh`, `docs/TESTING.md`.

## `./scripts/verify.sh --quick` (the docs/dev gate)

1. `build_core` — `cargo test -p bilkrnl-tests --no-run`
2. `run_unit` — bil1asm tests; cap/budget/outbuf/linear_as/isa_faults/single_enclave/chamber/digest_oracle/lowered_goldens; **addi42 + pack8 + dotpack goldens**; `cargo test -p softcpu`; `make -C softcpu/qemu test-isa`
3. security (`test_image`, `test_no_host_escape`), integration (`test_dispose`, `test_zeroization`)
4. system-host (`test_e2e_harness`, `test_ratify_gate.sh`)
5. kernel build (aarch64 UEFI release), `check_1c_roadmap`, `run_bil_specs` (SKIP w/o `bil`), `refresh_docs` (regenerates graphics)

## Full `./scripts/verify.sh`

Adds: QEMU boot marker, chamber RATIFIED e2e, serial parity (TC-02), `softcpu-qemu` (SKIPs w/o fork), ratify-gate qemu, perf cycle ratchet (TC-15), kill torture (TC-12).

## `--only` tiers

`boot unit-cap unit-isa integration-enclave chamber ratify-gate docs bil-specs softcpu softcpu-qemu`

## Opt-in

`SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu` greps ratify + digest for all seven SoftISA jobs (Done 2026-12-01).

## Notes

- `refresh_docs` rewrites `docs/assets/*`; confirm `git status` is limited to intended files after running.
- Docs-only changes to `.planning/` or `docs/*.md` should leave all gates unaffected.

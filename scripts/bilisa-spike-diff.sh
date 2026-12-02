#!/usr/bin/env bash
# 3A M2 Task 5 — Spike differential for `bilisa/2` (STUB / deferred; see docs/isa/PARITY.md
# "Second body (3A M2)"). Never part of verify.sh.
#
# Intended contract (not implemented): for each fixture in tests/bilisa/fixtures/manifest.txt
# whose image is pure RV32I (no custom-3), assemble it as a freestanding rv32i ELF whose _start
# is the image, run `spike --isa=rv32i -m0x0:0x1000 ...`, and compare the final x0..x31 / pc
# with `bil_bilisa_state_digest` (C) and `state_digest` (Rust). custom-3 / ECALL / EBREAK
# semantics need a Spike extension or a trap-handler shim, so only the RV32I subset is in scope.
#
# Exit codes: 0 = skipped because toolchain absent (honest SKIP), 2 = toolchain present but the
# differential is not implemented yet (so nobody mistakes this stub for coverage).
set -euo pipefail

need=(spike)
gcc=""
for c in riscv32-unknown-elf-gcc riscv64-unknown-elf-gcc riscv64-linux-gnu-gcc; do
  if command -v "$c" >/dev/null 2>&1; then gcc="$c"; break; fi
done

missing=()
for t in "${need[@]}"; do command -v "$t" >/dev/null 2>&1 || missing+=("$t"); done
[[ -n "$gcc" ]] || missing+=("riscv32/64 gcc")

if [[ ${#missing[@]} -gt 0 ]]; then
  echo "SKIP: bilisa Spike differential deferred (missing: ${missing[*]})"
  exit 0
fi

echo "NOT IMPLEMENTED: spike + $gcc found, but the bilisa/2 Spike differential is a stub." >&2
echo "See docs/isa/PARITY.md (Second body, 3A M2) for acceptance criteria." >&2
exit 2

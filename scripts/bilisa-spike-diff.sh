#!/usr/bin/env bash
# BilISA /2 — optional Spike RV32I prologue differential (3A M2 Task 5). Not part of verify.sh.
#
# Compares the C second body (bil_bilisa) with Spike on the RV32I prefix of a bilisa/2 pass
# workload, plus EBREAK (Spike halts on EBREAK; BilISA treats it as Halt). Cycles/out/BKART2 and
# custom-3 semantics are out of scope. Misaligned load/store is not covered by the default case.
#
# Exit codes:
#   0 — SKIP (missing toolchain) or differential passed
#   1 — internal error
#   2 — toolchain present but differential failed / unsupported fixture prefix
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FIXTURE_DIR="$ROOT/tests/bilisa/fixtures"
DIFF_DIR="$ROOT/softcpu/qemu/spike_diff"
HARNESS="$ROOT/softcpu/qemu/spike_diff/bilisa_spike_diff"

# Default: v2_rot4_pass has a 12-byte RV32I-only prologue (three ADDI), no low RAM loads.
CASE_NAME="${BILISA_SPIKE_CASE:-v2_rot4_pass}"

SPIKE=""
GCC=""
if command -v spike >/dev/null 2>&1; then
  SPIKE="$(command -v spike)"
elif [[ -x "$ROOT/.tools/spike/bin/spike" ]]; then
  SPIKE="$ROOT/.tools/spike/bin/spike"
fi
for c in riscv32-unknown-elf-gcc riscv64-unknown-elf-gcc; do
  if command -v "$c" >/dev/null 2>&1; then
    GCC="$(command -v "$c")"
    break
  fi
done
if [[ -z "$GCC" && -x "$ROOT/.tools/riscv-deb/usr/bin/riscv64-unknown-elf-gcc" ]]; then
  GCC="$ROOT/.tools/riscv-deb/usr/bin/riscv64-unknown-elf-gcc"
fi

missing=()
[[ -n "${SPIKE:-}" ]] || missing+=(spike)
[[ -n "${GCC:-}" ]] || missing+=(riscv32/64-unknown-elf-gcc)

if [[ ${#missing[@]} -gt 0 ]]; then
  cat <<EOF
SKIP: bilisa Spike differential (missing: ${missing[*]})

Install (Debian/Ubuntu example):
  sudo apt install gcc-riscv64-unknown-elf binutils-riscv64-unknown-elf
  # Spike is not packaged as riscv-isa-sim; build from source:
  git clone https://github.com/riscv-software-src/riscv-isa-sim.git
  cd riscv-isa-sim && git submodule update --init
  mkdir build && cd build && ../configure --prefix=\$PREFIX && make -j\$(nproc) install

Optional: export PATH so \`spike\` and \`riscv64-unknown-elf-gcc\` are found, or unpack tools under
$ROOT/.tools/spike and $ROOT/.tools/riscv-deb (see softcpu/qemu/spike_diff/README.md).

QEMU: optional future path (qemu-system-riscv); this script uses Spike only today.
EOF
  exit 0
fi

if ! make -C "$ROOT/softcpu/qemu" spike-diff; then
  echo "bilisa-spike-diff: failed to build host harness" >&2
  exit 1
fi

manifest_line() {
  grep -E "^${CASE_NAME} " "$FIXTURE_DIR/manifest.txt" | head -1
}

line="$(manifest_line || true)"
if [[ -z "$line" ]]; then
  echo "bilisa-spike-diff: unknown case $CASE_NAME (not in tests/bilisa/fixtures/manifest.txt)" >&2
  exit 2
fi

read -r _ caps max_cycles max_out pages _rest <<<"$line"
fixture="$FIXTURE_DIR/${CASE_NAME}.bin"
if [[ ! -f "$fixture" ]]; then
  echo "bilisa-spike-diff: missing $fixture" >&2
  exit 2
fi

echo "bilisa-spike-diff: case $CASE_NAME (Spike + $GCC)"
if "$HARNESS" "$SPIKE" "$GCC" "$DIFF_DIR" "$fixture" "$caps" "$max_cycles" "$max_out" "$pages"; then
  echo "PASS: BilISA C oracle matches Spike on RV32I prologue (see docs/isa/PARITY.md)."
  exit 0
fi
echo "FAIL: Spike differential did not match the C oracle (or prefix unsupported)." >&2
exit 2
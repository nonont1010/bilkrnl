#!/usr/bin/env bash
# BilISA /2 — optional Spike RV32I prologue differential (3A M2 Task 5). Not part of verify.sh.
#
# Compares the C second body (bil_bilisa) with Spike on the RV32I prefix of a bilisa/2 pass
# workload, plus EBREAK (Spike halts on EBREAK; BilISA treats it as Halt). Cycles/out/BKART2 and
# custom-3 semantics are out of scope. Misaligned load/store is not covered by the default case.
#
# Env:
#   BILISA_SPIKE_CASE   — single manifest case (default v2_rot4_pass)
#   BILISA_SPIKE_ALL=1  — run softcpu/qemu/spike_diff/cases.txt (PASS/SKIP unsupported quietly)
#   BILISA_SPIKE_PROBE=1 — without Spike/gcc: probe cases.txt for extractable prefixes only
#
# Exit codes:
#   0 — SKIP (missing toolchain) or differential passed (or ALL summary with no hard failures)
#   1 — internal error
#   2 — toolchain present but differential failed / unsupported single-case prefix
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FIXTURE_DIR="$ROOT/tests/bilisa/fixtures"
DIFF_DIR="$ROOT/softcpu/qemu/spike_diff"
HARNESS="$ROOT/softcpu/qemu/spike_diff/bilisa_spike_diff"
CASES_FILE="$DIFF_DIR/cases.txt"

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

if ! make -C "$ROOT/softcpu/qemu" spike-diff >/dev/null 2>&1; then
  echo "bilisa-spike-diff: failed to build host harness" >&2
  exit 1
fi

run_one() {
  local fixture="$1" caps="$2" max_cycles="$3" max_out="$4" pages="$5" label="$6"
  if [[ "${BILISA_SPIKE_PROBE:-}" == "1" || ${#missing[@]} -gt 0 ]]; then
    if "$HARNESS" --probe-only "$fixture"; then
      echo "PROBE: $label — Spike-eligible RV32I prefix"
      return 0
    fi
    echo "PROBE: $label — unsupported for stock Spike@0x8000 (see docs/isa/PARITY.md)" >&2
    return 3
  fi
  echo "bilisa-spike-diff: case $label (Spike + $GCC)"
  set +e
  "$HARNESS" "$SPIKE" "$GCC" "$DIFF_DIR" "$fixture" "$caps" "$max_cycles" "$max_out" "$pages"
  local hrc=$?
  set -e
  if [[ "$hrc" -eq 0 ]]; then
    echo "PASS: $label"
    return 0
  fi
  if [[ "$hrc" -eq 3 ]]; then
    echo "SKIP: $label — unsupported prologue (CFG escape / no prefix); see docs/isa/PARITY.md" >&2
    return 3
  fi
  echo "FAIL: $label" >&2
  return 2
}

manifest_fields() {
  local name="$1"
  grep -E "^${name} " "$FIXTURE_DIR/manifest.txt" | head -1
}

resolve_case() {
  local line="$1"
  local kind arg caps cycles max_out pages fixture label
  kind="$(awk '{print $1}' <<<"$line")"
  if [[ "$kind" == "manifest" ]]; then
    arg="$(awk '{print $2}' <<<"$line")"
    local mline
    mline="$(manifest_fields "$arg" || true)"
    if [[ -z "$mline" ]]; then
      echo "bilisa-spike-diff: unknown manifest case $arg" >&2
      return 1
    fi
    read -r _ caps cycles max_out pages _rest <<<"$mline"
    fixture="$FIXTURE_DIR/${arg}.bin"
    label="$arg"
  elif [[ "$kind" == file:* ]]; then
    arg="${kind#file:}"
    caps="$(awk '{print $2}' <<<"$line")"
    cycles="$(awk '{print $3}' <<<"$line")"
    max_out="$(awk '{print $4}' <<<"$line")"
    pages="$(awk '{print $5}' <<<"$line")"
    fixture="$ROOT/$arg"
    label="$(basename "$fixture" .bin)"
  else
    echo "bilisa-spike-diff: bad cases.txt line: $line" >&2
    return 1
  fi
  if [[ ! -f "$fixture" ]]; then
    echo "bilisa-spike-diff: missing $fixture" >&2
    return 1
  fi
  run_one "$fixture" "$caps" "$cycles" "$max_out" "$pages" "$label"
}

if [[ ${#missing[@]} -gt 0 && "${BILISA_SPIKE_PROBE:-}" != "1" ]]; then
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

QEMU RAM@0 path: scripts/bilisa-qemu-diff.sh (separate opt-in).
Probe without tools: BILISA_SPIKE_PROBE=1 BILISA_SPIKE_ALL=1 $0
EOF
  exit 0
fi

if [[ "${BILISA_SPIKE_ALL:-}" == "1" || "${BILISA_SPIKE_PROBE:-}" == "1" ]]; then
  if [[ ! -f "$CASES_FILE" ]]; then
    echo "bilisa-spike-diff: missing $CASES_FILE" >&2
    exit 1
  fi
  pass=0 unsupported=0 fail=0
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%%#*}"
    line="$(echo "$line" | xargs)"
    [[ -z "$line" ]] && continue
    rc=0
    resolve_case "$line" || rc=$?
    case "$rc" in
      0) pass=$((pass + 1)) ;;
      3) unsupported=$((unsupported + 1)) ;;
      *) fail=$((fail + 1)) ;;
    esac
  done <"$CASES_FILE"
  echo "bilisa-spike-diff summary: $pass passed, $unsupported unsupported, $fail failed"
  if [[ "$fail" -gt 0 ]]; then
    exit 2
  fi
  if [[ "${BILISA_SPIKE_PROBE:-}" == "1" ]]; then
    echo "PROBE complete ($pass Spike-eligible, $unsupported unsupported CFG-escape / no prefix)."
  fi
  exit 0
fi

mline="$(manifest_fields "$CASE_NAME" || true)"
if [[ -z "$mline" ]]; then
  echo "bilisa-spike-diff: unknown case $CASE_NAME (not in tests/bilisa/fixtures/manifest.txt)" >&2
  exit 2
fi
read -r _ caps max_cycles max_out pages _rest <<<"$mline"
fixture="$FIXTURE_DIR/${CASE_NAME}.bin"
if [[ ! -f "$fixture" ]]; then
  echo "bilisa-spike-diff: missing $fixture" >&2
  exit 2
fi

rc=0
run_one "$fixture" "$caps" "$max_cycles" "$max_out" "$pages" "$CASE_NAME" || rc=$?
if [[ "$rc" == "0" ]]; then
  echo "PASS: BilISA C oracle matches Spike on RV32I prologue (see docs/isa/PARITY.md)."
  exit 0
fi
if [[ "$rc" == "3" ]]; then
  echo "FAIL: prefix unsupported (CFG escape or no RV32I prefix); try another case or BILISA_SPIKE_ALL=1." >&2
  exit 2
fi
exit 2
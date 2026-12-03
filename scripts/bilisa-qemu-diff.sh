#!/usr/bin/env bash
# BilISA /2 — optional qemu-system-riscv32 RAM@0 differential. Not part of verify.sh.
#
# Compares the C second body (bil_bilisa) with QEMU on the RV32I prefix of a bilisa/2 pass
# workload (fixture page preserved for DATA@0x100), terminated by EBREAK.
#
# Env:
#   BILISA_QEMU_CASE   — single manifest case (default v2_sum4_pass)
#   BILISA_QEMU_ALL=1  — run softcpu/qemu/qemu_diff/cases.txt
#   BILISA_QEMU_PROBE=1 — without QEMU: probe cases for extractable prefixes only
#
# Exit codes:
#   0 — SKIP (missing qemu) or differential passed / ALL summary with no hard failures
#   1 — internal error
#   2 — qemu present but differential failed
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FIXTURE_DIR="$ROOT/tests/bilisa/fixtures"
DIFF_DIR="$ROOT/softcpu/qemu/qemu_diff"
HARNESS="$ROOT/softcpu/qemu/qemu_diff/bilisa_qemu_diff"
CASES_FILE="$DIFF_DIR/cases.txt"

CASE_NAME="${BILISA_QEMU_CASE:-v2_sum4_pass}"

QEMU=""
if command -v qemu-system-riscv32 >/dev/null 2>&1; then
  QEMU="$(command -v qemu-system-riscv32)"
elif [[ -x "$ROOT/.tools/qemu-riscv-deb/usr/bin/qemu-system-riscv32" ]]; then
  QEMU="$ROOT/.tools/qemu-riscv-deb/usr/bin/qemu-system-riscv32"
elif [[ -x "$ROOT/.tools/qemu-deb/usr/bin/qemu-system-riscv32" ]]; then
  QEMU="$ROOT/.tools/qemu-deb/usr/bin/qemu-system-riscv32"
fi

missing=()
[[ -n "${QEMU:-}" ]] || missing+=(qemu-system-riscv32)

if ! make -C "$ROOT/softcpu/qemu" qemu-diff >/dev/null 2>&1; then
  echo "bilisa-qemu-diff: failed to build host harness" >&2
  exit 1
fi

run_one() {
  local fixture="$1" caps="$2" max_cycles="$3" max_out="$4" pages="$5" label="$6"
  if [[ "${BILISA_QEMU_PROBE:-}" == "1" || ${#missing[@]} -gt 0 ]]; then
    if "$HARNESS" --probe-only "$fixture"; then
      echo "PROBE: $label — QEMU-eligible RV32I prefix (RAM@0)"
      return 0
    fi
    echo "PROBE: $label — no extractable RV32I prefix" >&2
    return 3
  fi
  echo "bilisa-qemu-diff: case $label ($QEMU)"
  set +e
  "$HARNESS" "$QEMU" "$DIFF_DIR" "$fixture" "$caps" "$max_cycles" "$max_out" "$pages"
  local hrc=$?
  set -e
  if [[ "$hrc" -eq 0 ]]; then
    echo "PASS: $label"
    return 0
  fi
  if [[ "$hrc" -eq 3 ]]; then
    echo "SKIP: $label — unsupported prologue (CFG escape / no prefix)" >&2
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
      echo "bilisa-qemu-diff: unknown manifest case $arg" >&2
      return 1
    fi
    read -r _ caps cycles max_out pages _rest <<<"$mline"
    fixture="$FIXTURE_DIR/${arg}.bin"
    label="$arg"
  else
    echo "bilisa-qemu-diff: bad cases.txt line: $line" >&2
    return 1
  fi
  if [[ ! -f "$fixture" ]]; then
    echo "bilisa-qemu-diff: missing $fixture" >&2
    return 1
  fi
  run_one "$fixture" "$caps" "$cycles" "$max_out" "$pages" "$label"
}

if [[ ${#missing[@]} -gt 0 && "${BILISA_QEMU_PROBE:-}" != "1" ]]; then
  cat <<EOF
SKIP: bilisa QEMU differential (missing: ${missing[*]})

Install (Debian/Ubuntu example):
  sudo apt install qemu-system-misc
  # or unpack qemu-system-riscv32 under $ROOT/.tools/qemu-riscv-deb

Probe without QEMU: BILISA_QEMU_PROBE=1 BILISA_QEMU_ALL=1 $0
EOF
  exit 0
fi

if [[ "${BILISA_QEMU_ALL:-}" == "1" || "${BILISA_QEMU_PROBE:-}" == "1" ]]; then
  if [[ ! -f "$CASES_FILE" ]]; then
    echo "bilisa-qemu-diff: missing $CASES_FILE" >&2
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
  echo "bilisa-qemu-diff summary: $pass passed, $unsupported unsupported, $fail failed"
  if [[ "$fail" -gt 0 ]]; then
    exit 2
  fi
  if [[ "${BILISA_QEMU_PROBE:-}" == "1" ]]; then
    echo "PROBE complete ($pass QEMU-eligible, $unsupported no prefix)."
  fi
  exit 0
fi

mline="$(manifest_fields "$CASE_NAME" || true)"
if [[ -z "$mline" ]]; then
  echo "bilisa-qemu-diff: unknown case $CASE_NAME (not in tests/bilisa/fixtures/manifest.txt)" >&2
  exit 2
fi
read -r _ caps max_cycles max_out pages _rest <<<"$mline"
fixture="$FIXTURE_DIR/${CASE_NAME}.bin"
if [[ ! -f "$fixture" ]]; then
  echo "bilisa-qemu-diff: missing $fixture" >&2
  exit 2
fi

rc=0
run_one "$fixture" "$caps" "$max_cycles" "$max_out" "$pages" "$CASE_NAME" || rc=$?
if [[ "$rc" == "0" ]]; then
  echo "PASS: BilISA C oracle matches QEMU on RV32I prologue @RAM 0 (see docs/isa/PARITY.md)."
  exit 0
fi
exit 2

#!/usr/bin/env bash
# BilISA /2 — optional qemu-system-riscv32 RAM@0 differential. Not part of verify.sh.
#
# Default: RV32I prologue of a bilisa/2 pass workload (fixture page for DATA@0x100).
# Sealed (BILISA_QEMU_SEALED=1): full image; QEMU runs custom-3 as NOP; BilISA executes real
# bil.weaken / bil.out / bil.out_buf; compare regs+PC at EBREAK.
#
# Env:
#   BILISA_QEMU_CASE   — single manifest case (default v2_sum4_pass)
#   BILISA_QEMU_ALL=1  — run softcpu/qemu/qemu_diff/cases.txt
#   BILISA_QEMU_SEALED=1 — full sealed mode (custom-3 NOP shim)
#   BILISA_QEMU_PROBE=1 — without QEMU: probe cases for eligibility only
#   BILISA_QEMU_DIR    — user-local install root (default ~/tools/bilisa-qemu)
#   BILISA_QEMU_BIN    — explicit qemu-system-riscv32 path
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
SEALED="${BILISA_QEMU_SEALED:-0}"

CASE_NAME="${BILISA_QEMU_CASE:-v2_sum4_pass}"

# User-local (no sudo) install, mirrors bilisa-spike-diff.sh. Ubuntu/Debian ship riscv in the
# separate `qemu-system-riscv` package (NOT qemu-system-misc). Without root:
#   apt-get download qemu-system-riscv && dpkg -x qemu-system-riscv_*.deb $BILISA_QEMU_DIR/root
# $BILISA_QEMU_DIR defaults to ~/tools/bilisa-qemu (see softcpu/qemu/qemu_diff/README.md).
# Also honoured: $BILISA_QEMU_BIN (explicit path), then ~/tools/bilisa-spike/root, PATH, .tools/.
USER_QEMU="${BILISA_QEMU_DIR:-$HOME/tools/bilisa-qemu}"

# True iff $1 is a real QEMU system emulator that can model RV32 (not an unrelated binary that
# happens to share the name, e.g. a wrapper or the riscv64-only build).
is_qemu_riscv32() {
  local v
  [[ -x "$1" ]] || return 1
  v="$(timeout 10 "$1" --version 2>&1 </dev/null || true)"
  grep -q "QEMU emulator version" <<<"$v" || return 1
  timeout 10 "$1" -cpu help 2>&1 </dev/null | grep -qi "rv32"
}

QEMU=""
QEMU_REJECTED=()
for cand in "${BILISA_QEMU_BIN:-}" \
            "$USER_QEMU/root/usr/bin/qemu-system-riscv32" \
            "$HOME/tools/bilisa-spike/root/usr/bin/qemu-system-riscv32" \
            "$(command -v qemu-system-riscv32 2>/dev/null || true)" \
            "$ROOT/.tools/qemu-riscv-deb/usr/bin/qemu-system-riscv32" \
            "$ROOT/.tools/qemu-deb/usr/bin/qemu-system-riscv32"; do
  [[ -n "$cand" && -x "$cand" ]] || continue
  if is_qemu_riscv32 "$cand"; then
    QEMU="$cand"
    break
  fi
  QEMU_REJECTED+=("$cand")
done
if [[ -n "$QEMU" ]]; then
  # Debs extracted without root: let the loader find bundled data/libs if present.
  qroot="${QEMU%/usr/bin/qemu-system-riscv32}"
  if [[ "$qroot" != "$QEMU" && -d "$qroot/usr/lib/x86_64-linux-gnu" ]]; then
    export LD_LIBRARY_PATH="$qroot/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  fi
fi

missing=()
[[ -n "${QEMU:-}" ]] || missing+=(qemu-system-riscv32)
if [[ ${#QEMU_REJECTED[@]} -gt 0 && -z "$QEMU" ]]; then
  echo "bilisa-qemu-diff: ignoring non-RV32 / non-QEMU binary: ${QEMU_REJECTED[*]}" >&2
fi

if ! make -C "$ROOT/softcpu/qemu" qemu-diff >/dev/null 2>&1; then
  echo "bilisa-qemu-diff: failed to build host harness" >&2
  exit 1
fi

HARNESS_FLAGS=()
if [[ "$SEALED" == "1" ]]; then
  HARNESS_FLAGS+=(--sealed)
fi

run_one() {
  local fixture="$1" caps="$2" max_cycles="$3" max_out="$4" pages="$5" label="$6"
  if [[ "${BILISA_QEMU_PROBE:-}" == "1" || ${#missing[@]} -gt 0 ]]; then
    if "$HARNESS" "${HARNESS_FLAGS[@]}" --probe-only "$fixture"; then
      if [[ "$SEALED" == "1" ]]; then
        echo "PROBE: $label — QEMU-eligible sealed full (custom-3 NOP-shim)"
      else
        echo "PROBE: $label — QEMU-eligible RV32I prefix (RAM@0)"
      fi
      return 0
    fi
    echo "PROBE: $label — no extractable / sealed-eligible image" >&2
    return 3
  fi
  if [[ "$SEALED" == "1" ]]; then
    echo "bilisa-qemu-diff: sealed $label ($QEMU)"
  else
    echo "bilisa-qemu-diff: case $label ($QEMU)"
  fi
  set +e
  "$HARNESS" "${HARNESS_FLAGS[@]}" "$QEMU" "$DIFF_DIR" "$fixture" "$caps" "$max_cycles" "$max_out" "$pages"
  local hrc=$?
  set -e
  if [[ "$hrc" -eq 0 ]]; then
    echo "PASS: $label"
    return 0
  fi
  if [[ "$hrc" -eq 3 ]]; then
    echo "SKIP: $label — unsupported image (CFG escape / no prefix / sealed)" >&2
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

Install without sudo (Debian/Ubuntu):
  mkdir -p ~/tools/bilisa-qemu/debs ~/tools/bilisa-qemu/root && cd ~/tools/bilisa-qemu/debs
  apt-get download qemu-system-riscv && dpkg -x qemu-system-riscv_*.deb ../root
  # -> ~/tools/bilisa-qemu/root/usr/bin/qemu-system-riscv32 (auto-detected; or set BILISA_QEMU_BIN)
Or system-wide: sudo apt install qemu-system-riscv

Sealed full (custom-3 NOP shim): BILISA_QEMU_SEALED=1 $0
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
    echo "PROBE complete ($pass QEMU-eligible, $unsupported unsupported)."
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
  if [[ "$SEALED" == "1" ]]; then
    echo "PASS: BilISA C oracle matches QEMU on sealed full image @RAM 0 (see docs/isa/PARITY.md)."
  else
    echo "PASS: BilISA C oracle matches QEMU on RV32I prologue @RAM 0 (see docs/isa/PARITY.md)."
  fi
  exit 0
fi
exit 2

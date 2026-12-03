#!/usr/bin/env bash
# BilISA /2 — optional Spike differential (3A M2 Task 5). Not part of verify.sh.
#
# Default: RV32I prologue vs bil_bilisa (EBREAK). Cycles/out/BKART2 not compared.
# Sealed (BILISA_SPIKE_SEALED=1): full v2_*_pass image; Spike runs custom-3 as NOP
# (arch-NOP on pass paths); BilISA executes real bil.weaken / bil.out / bil.out_buf;
# compare regs+PC at EBREAK.
#
# Env:
#   BILISA_SPIKE_CASE   — single manifest case (default v2_rot4_pass)
#   BILISA_SPIKE_ALL=1  — run softcpu/qemu/spike_diff/cases.txt (PASS/SKIP unsupported quietly)
#   BILISA_SPIKE_SEALED=1 — full sealed mode (custom-3 NOP shim); uses cases_sealed.txt with ALL
#   BILISA_SPIKE_PROBE=1 — without Spike/gcc: probe cases for eligibility only
#   BILISA_SPIKE_NATIVE=1 — native custom-3: host interceptor EXECUTES bil.weaken/out/out_buf
#       (no Spike/QEMU needed; no upstream patching) and compares regs/PC/out/state/BKART2 vs
#       bil_bilisa.c + Rust manifest/golden. Uses cases_native.txt with ALL (default case
#       v2_rot4_pass). If spike+gcc are present, also runs the sealed NOP-shim cross-check.
#   BILISA_NATIVE_INJECT=1 — with NATIVE: corrupt bil.out (negative control, must FAIL)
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
SEALED="${BILISA_SPIKE_SEALED:-0}"
if [[ "$SEALED" == "1" ]]; then
  CASES_FILE="$DIFF_DIR/cases_sealed.txt"
else
  CASES_FILE="$DIFF_DIR/cases.txt"
fi

CASE_NAME="${BILISA_SPIKE_CASE:-v2_rot4_pass}"

# Vendored tool trees (dtc often required next to spike).
if [[ -d "$ROOT/.tools/spike/bin" ]]; then
  export PATH="$ROOT/.tools/spike/bin:$PATH"
fi
if [[ -d "$ROOT/.tools/riscv-deb/usr/bin" ]]; then
  export PATH="$ROOT/.tools/riscv-deb/usr/bin:$PATH"
fi
if [[ -d "$ROOT/.tools/dtc-deb/usr/bin" ]]; then
  export PATH="$ROOT/.tools/dtc-deb/usr/bin:$PATH"
fi

# User-local (no sudo) toolchain, no root needed (Ubuntu's `spike` apt package is the unrelated
# SPIFFE secrets tool, NOT riscv-isa-sim — see is_riscv_spike below):
#   * gcc/binutils: `apt-get download gcc-riscv64-unknown-elf binutils-riscv64-unknown-elf
#     device-tree-compiler`, `dpkg -x` each into $BILISA_TOOLS_DIR/root
#   * Spike: build riscv-isa-sim from source with --prefix=$BILISA_TOOLS_DIR/spike
# $BILISA_TOOLS_DIR defaults to ~/tools/bilisa-spike (see softcpu/qemu/spike_diff/README.md).
USER_TOOLS="${BILISA_TOOLS_DIR:-$HOME/tools/bilisa-spike}"
for d in "$USER_TOOLS/spike/bin" "$USER_TOOLS/root/usr/bin"; do
  if [[ -d "$d" ]]; then
    export PATH="$PATH:$d"
  fi
done

# True iff $1 is the RISC-V ISA simulator (not an unrelated binary also named `spike`).
is_riscv_spike() {
  local banner
  banner="$(timeout 5 "$1" 2>&1 </dev/null || true)"
  grep -q "RISC-V ISA Simulator" <<<"$banner"
}

SPIKE=""
GCC=""
for cand in "$(command -v spike 2>/dev/null || true)" "$ROOT/.tools/spike/bin/spike" \
            "$USER_TOOLS/spike/bin/spike"; do
  if [[ -n "$cand" && -x "$cand" ]] && is_riscv_spike "$cand"; then
    SPIKE="$cand"
    break
  fi
done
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

if [[ "${BILISA_SPIKE_NATIVE:-0}" == "1" ]]; then
  NATIVE="$DIFF_DIR/bilisa_native_diff"
  if ! make -C "$ROOT/softcpu/qemu" native-diff >/dev/null 2>&1; then
    echo "bilisa-spike-diff: failed to build native harness (need cc)" >&2
    exit 1
  fi
  nflags=()
  [[ "${BILISA_SPIKE_PROBE:-}" == "1" ]] && nflags+=(--probe-only)
  [[ "${BILISA_NATIVE_INJECT:-}" == "1" ]] && nflags+=(--inject-fault)
  ncases=()
  if [[ "${BILISA_SPIKE_ALL:-}" == "1" || "${BILISA_SPIKE_PROBE:-}" == "1" ]]; then
    while IFS= read -r l || [[ -n "$l" ]]; do
      l="${l%%#*}"; l="$(echo "$l" | xargs)"
      [[ -n "$l" ]] && ncases+=("$l")
    done <"$DIFF_DIR/cases_native.txt"
  else
    ncases+=("$CASE_NAME")
  fi
  echo "bilisa-spike-diff: NATIVE custom-3 (host interceptor; ${#ncases[@]} case(s); not a Spike/QEMU run)"
  nrc=0
  out="$("$NATIVE" "${nflags[@]}" "$ROOT/tests/bilisa" "${ncases[@]}")" || nrc=$?
  echo "$out"
  npass="$(grep -c '^PASS:' <<<"$out" || true)"
  nskip="$(grep -c '^SKIP:' <<<"$out" || true)"
  nfail="$(grep -c '^FAIL:' <<<"$out" || true)"
  echo "bilisa-spike-diff native summary: $npass passed, $nskip skipped, $nfail failed"
  if [[ "$nrc" -ne 0 ]]; then
    exit 2
  fi
  if [[ "${BILISA_SPIKE_PROBE:-}" != "1" && -n "${SPIKE:-}" && -n "${GCC:-}" ]]; then
    echo "bilisa-spike-diff: Spike present — running sealed NOP-shim cross-check"
    BILISA_SPIKE_NATIVE=0 BILISA_SPIKE_SEALED=1 BILISA_SPIKE_ALL="${BILISA_SPIKE_ALL:-}" \
      BILISA_SPIKE_CASE="$CASE_NAME" "$0" || exit 2
  else
    echo "SKIP: Spike cross-check of native run (missing: ${missing[*]:-none}); native host interceptor result above stands"
  fi
  exit 0
fi

if ! make -C "$ROOT/softcpu/qemu" spike-diff >/dev/null 2>&1; then
  echo "bilisa-spike-diff: failed to build host harness" >&2
  exit 1
fi

HARNESS_FLAGS=()
if [[ "$SEALED" == "1" ]]; then
  HARNESS_FLAGS+=(--sealed)
fi

run_one() {
  local fixture="$1" caps="$2" max_cycles="$3" max_out="$4" pages="$5" label="$6"
  if [[ "${BILISA_SPIKE_PROBE:-}" == "1" || ${#missing[@]} -gt 0 ]]; then
    if "$HARNESS" "${HARNESS_FLAGS[@]}" --probe-only "$fixture"; then
      if [[ "$SEALED" == "1" ]]; then
        echo "PROBE: $label — Spike-eligible sealed full (custom-3 NOP-shim)"
      else
        echo "PROBE: $label — Spike-eligible RV32I prefix"
      fi
      return 0
    fi
    if [[ "$SEALED" == "1" ]]; then
      echo "PROBE: $label — unsupported sealed (no EBREAK/custom-3); see docs/isa/PARITY.md" >&2
    else
      echo "PROBE: $label — unsupported for stock Spike@0x8000 (see docs/isa/PARITY.md)" >&2
    fi
    return 3
  fi
  if [[ "$SEALED" == "1" ]]; then
    echo "bilisa-spike-diff: sealed $label (Spike + $GCC)"
  else
    echo "bilisa-spike-diff: case $label (Spike + $GCC)"
  fi
  set +e
  "$HARNESS" "${HARNESS_FLAGS[@]}" "$SPIKE" "$GCC" "$DIFF_DIR" "$fixture" "$caps" "$max_cycles" "$max_out" "$pages"
  local hrc=$?
  set -e
  if [[ "$hrc" -eq 0 ]]; then
    echo "PASS: $label"
    return 0
  fi
  if [[ "$hrc" -eq 3 ]]; then
    if [[ "$SEALED" == "1" ]]; then
      echo "SKIP: $label — unsupported sealed image; see docs/isa/PARITY.md" >&2
    else
      echo "SKIP: $label — unsupported prologue (CFG escape / no prefix); see docs/isa/PARITY.md" >&2
    fi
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
    if [[ "$SEALED" == "1" ]]; then
      echo "bilisa-spike-diff: sealed mode skips standalone file: prefixes" >&2
      return 3
    fi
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
  # Ubuntu's `spike` package is NOT riscv-isa-sim (it is SPIFFE SPIKE); build from source:
  git clone https://github.com/riscv-software-src/riscv-isa-sim.git
  cd riscv-isa-sim && git submodule update --init
  mkdir build && cd build && ../configure --prefix=\$PREFIX && make -j\$(nproc) install

Optional: export PATH so \`spike\` and \`riscv64-unknown-elf-gcc\` are found, or unpack tools under
$ROOT/.tools/spike and $ROOT/.tools/riscv-deb, or user-local under \$BILISA_TOOLS_DIR
(default ~/tools/bilisa-spike: spike/bin + root/usr/bin; see softcpu/qemu/spike_diff/README.md).

Sealed full (custom-3 NOP shim): BILISA_SPIKE_SEALED=1 $0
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
    if [[ "$SEALED" == "1" ]]; then
      echo "PROBE complete ($pass sealed-eligible, $unsupported unsupported)."
    else
      echo "PROBE complete ($pass Spike-eligible, $unsupported unsupported CFG-escape / no prefix)."
    fi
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
  if [[ "$SEALED" == "1" ]]; then
    echo "PASS: BilISA C oracle matches Spike on sealed full image (see docs/isa/PARITY.md)."
  else
    echo "PASS: BilISA C oracle matches Spike on RV32I prologue (see docs/isa/PARITY.md)."
  fi
  exit 0
fi
if [[ "$rc" == "3" ]]; then
  if [[ "$SEALED" == "1" ]]; then
    echo "FAIL: sealed image unsupported; try another case or BILISA_SPIKE_ALL=1." >&2
  else
    echo "FAIL: prefix unsupported (CFG escape or no RV32I prefix); try another case or BILISA_SPIKE_ALL=1." >&2
  fi
  exit 2
fi
exit 2

#!/usr/bin/env bash
# DRAFT bilisa64/draft — reference differential vs Spike and qemu-system-riscv64. Not part of
# verify.sh. The C body (bil_bilisa64.c) and the Rust golden state digests in
# tests/bilisa64/fixtures/ are compared against an independent RV64I implementation: x1..x31,
# pc (mepc), trap cause, every guest arena byte, and the reference end state re-digested in the
# state_digest64 shape. See softcpu/qemu/ref64_diff/README.md.
#
# Env:
#   BILISA64_REF=spike|qemu|both   (default both; a missing tool is an honest SKIP)
#   BILISA64_REF_CASE=NAME         single case (manifest name or corpus#N)
#   BILISA64_REF_INJECT=1          negative control: flip one oracle bit, must FAIL (exit 2)
#   BILISA64_REF_PROBE=1           classification only, no reference needed
#   BILISA_TOOLS_DIR / BILISA_QEMU_DIR / BILISA_SPIKE_BIN / BILISA_QEMU64_BIN — tool discovery
# Exit: 0 pass or SKIP (missing tools); 1 internal error; 2 differential failed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FIX="$ROOT/tests/bilisa64/fixtures"
HARNESS="$ROOT/softcpu/qemu/ref64_diff/bilisa64_ref_diff"
WHICH="${BILISA64_REF:-both}"
USER_TOOLS="${BILISA_TOOLS_DIR:-$HOME/tools/bilisa-spike}"
USER_QEMU="${BILISA_QEMU_DIR:-$HOME/tools/bilisa-qemu}"

make -C "$ROOT/softcpu/qemu" ref64-diff >/dev/null || { echo "bilisa64-ref-diff: build failed" >&2; exit 1; }

args=()
[[ -n "${BILISA64_REF_CASE:-}" ]] && args+=(--only "$BILISA64_REF_CASE")
[[ "${BILISA64_REF_INJECT:-0}" == "1" ]] && args+=(--inject)

if [[ "${BILISA64_REF_PROBE:-0}" == "1" ]]; then
  exec "$HARNESS" probe - "$FIX" - "${args[@]}"
fi

# Spike needs Boost at run time on some installs (e.g. ~/tools/boost/lib).
for d in "$HOME/tools/boost/lib"; do
  [[ -d "$d" ]] && export LD_LIBRARY_PATH="$d${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
done

# Capture first, then grep: with pipefail a non-zero tool exit would mask a match.
is_riscv_spike() {
  local b; b="$(timeout 5 "$1" 2>&1 </dev/null || true)"
  grep -q "RISC-V ISA Simulator" <<<"$b"
}
is_qemu_rv64() {
  [[ -x "$1" ]] || return 1
  local v c
  v="$(timeout 10 "$1" --version 2>&1 </dev/null || true)"
  grep -q "QEMU emulator version" <<<"$v" || return 1
  c="$(timeout 10 "$1" -cpu help 2>&1 </dev/null || true)"
  grep -qw "rv64i" <<<"$c"
}

SPIKE=""
for c in "${BILISA_SPIKE_BIN:-}" "$(command -v spike 2>/dev/null || true)" "$USER_TOOLS/spike/bin/spike" \
         "$HOME/tools/spike/bin/spike" "$ROOT/.tools/spike/bin/spike"; do
  if [[ -n "$c" && -x "$c" ]] && is_riscv_spike "$c"; then SPIKE="$c"; break; fi
done
QEMU=""
for c in "${BILISA_QEMU64_BIN:-}" "$USER_QEMU/root/usr/bin/qemu-system-riscv64" \
         "$(command -v qemu-system-riscv64 2>/dev/null || true)"; do
  if [[ -n "$c" ]] && is_qemu_rv64 "$c"; then QEMU="$c"; break; fi
done

# The XL interceptor blob (softcpu/qemu/ref64_diff/xl_intercept_blob.h) is checked in; when a
# bare-metal RISC-V gcc is around, make sure it still matches its sources.
XLGCC="${RISCV_GCC:-$(command -v riscv-none-elf-gcc 2>/dev/null || ls -d "$HOME"/tools/xpack-riscv-none-elf-gcc-*/bin/riscv-none-elf-gcc 2>/dev/null | tail -1 || true)}"
if [[ -n "$XLGCC" && -x "$XLGCC" ]]; then
  RISCV_GCC="$XLGCC" "$ROOT/softcpu/qemu/ref64_diff/xl_intercept/gen_blob.sh" --check || exit 2
else
  echo "bilisa64-ref-diff: no riscv-none-elf-gcc; using the checked-in XL interceptor blob unchecked"
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/bilisa64-ref.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

rc=0 ran=0
run() {
  local kind="$1" bin="$2"
  if [[ -z "$bin" ]]; then
    echo "SKIP: bilisa64 $kind differential (no $kind found; see softcpu/qemu/ref64_diff/README.md)"
    return 0
  fi
  echo "bilisa64-ref-diff: $kind = $bin"
  ran=1
  local r=0
  "$HARNESS" "$kind" "$bin" "$FIX" "$WORK" "${args[@]}" || r=$?
  [[ "$r" -eq 0 ]] || rc="$r"
}
case "$WHICH" in
  spike) run spike "$SPIKE" ;;
  qemu) run qemu "$QEMU" ;;
  both) run spike "$SPIKE"; run qemu "$QEMU" ;;
  *) echo "BILISA64_REF must be spike|qemu|both" >&2; exit 1 ;;
esac
[[ "$ran" -eq 1 ]] || echo "SKIP: no RV64 reference available"
exit "$rc"

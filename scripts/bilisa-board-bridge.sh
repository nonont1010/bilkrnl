#!/usr/bin/env bash
# QEMU <-> board bridge, verified against the Verilator sim of the SoftISA RTL (no board needed).
#   1. host link test : bil_mmio_link (the client QEMU's `backend=` uses) drives all PARITY vectors
#                       over TCP into the Verilator MMIO server, RUN + STEP, + negative control.
#   2. qtest diff     : forked QEMU `-device bil-softcpu` (C model) vs `-device
#                       bil-softcpu,backend=host:port` (forwarded to the Verilator RTL) driven with
#                       identical MMIO scripts; transcripts must match and equal the goldens.
#   3. LiteX shim    : the same two checks routed through the real LiteX stack (bil-softcpu-rtl
#                       tools/litex_mmio_shim.py -> RemoteClient -> litex RemoteServer ->
#                       Verilator): the path a board uses via `litex_server`. Needs litex
#                       (BIL_LITEX_PYTHON, default $RTL/.venv-litex/bin/python); else stage 3 SKIPs.
#   4. BilISA         : `-device bil-bilisa` (C model) vs the same device forwarded to the Verilator
#                       BilISA RTL, plus the pinned tests/bilisa fixtures on the C model.
# Needs the sibling bil-softcpu-rtl checkout (BIL_SOFTCPU_RTL=..., default ../bil-softcpu-rtl),
# verilator, and for step 2 the forked QEMU (./scripts/build-qemu-bil-softcpu.sh). Missing pieces
# SKIP loudly (exit 0, "NO BRIDGE CLAIM"). Sim only: no board has been used (docs/qemu-board-bridge.md).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RTL="${BIL_SOFTCPU_RTL:-$ROOT/../bil-softcpu-rtl}"
QEMU="${QEMU_BIN:-$ROOT/target/qemu-bil-softcpu/bin/qemu-system-aarch64}"
skip() { echo "SKIP: $* -- NO BRIDGE CLAIM"; exit 0; }
[[ -d "$RTL/sim" && -d "$RTL/tb/vectors" ]] || skip "bil-softcpu-rtl not found at $RTL (set BIL_SOFTCPU_RTL)"
command -v verilator >/dev/null || skip "verilator not on PATH"

make -s -C "$RTL/sim" mmio-server >/dev/null
SERVER="$RTL/sim/build-mmio/Vtb_wb_top"
make -s -C "$ROOT/softcpu/qemu" test_mmio_link
LINK="$ROOT/softcpu/qemu/test_mmio_link"
VEC="$RTL/tb/vectors"

serve() { "$SERVER" >"$1" & SRV=$!; for _ in $(seq 50); do grep -q '^PORT' "$1" && break; sleep 0.1; done; PORT=$(awk '/^PORT/{print $2}' "$1"); }
tmp="$(mktemp -d "${TMPDIR:-/tmp}/bil-bridge.XXXXXX")"; trap 'kill ${SRV:-0} 2>/dev/null || true; rm -rf "$tmp"' EXIT

echo "== 1. host link vs Verilator MMIO server =="
serve "$tmp/s1"; "$LINK" "127.0.0.1:$PORT" "$VEC"; kill $SRV 2>/dev/null || true; wait $SRV 2>/dev/null || true

echo "== 1b. negative control (corrupted golden must FAIL) =="
mkdir "$tmp/bad"; cp "$VEC"/*.vec "$tmp/bad/"
sed -i '0,/^out_digest=./s//out_digest=0/' "$tmp/bad/halt.vec"
serve "$tmp/s2"
if "$LINK" "127.0.0.1:$PORT" "$tmp/bad" >"$tmp/bad.log" 2>&1; then echo "FAIL: corrupted vector passed"; exit 1; else echo "ok: corrupted vector rejected ($(grep -c FAIL "$tmp/bad.log") FAIL lines)"; fi
kill $SRV 2>/dev/null || true; wait $SRV 2>/dev/null || true

echo "== 2. QEMU qtest: C model vs Verilator backend =="
if [[ ! -x "$QEMU" ]] || ! "$QEMU" -device help 2>&1 | grep -q 'name "bil-softcpu"'; then
  skip "forked QEMU with bil-softcpu not at $QEMU (./scripts/build-qemu-bil-softcpu.sh)"
fi
"$QEMU" -device bil-softcpu,help 2>&1 | grep -q backend || skip "QEMU lacks the backend property; rebuild with ./scripts/build-qemu-bil-softcpu.sh"
python3 "$ROOT/softcpu/qemu/bridge_diff/qtest_bridge_diff.py" --qemu "$QEMU" --server "$SERVER" --vectors "$VEC"
echo "== 2b. negative control (injected bridge fault must FAIL) =="
if python3 "$ROOT/softcpu/qemu/bridge_diff/qtest_bridge_diff.py" --qemu "$QEMU" --server "$SERVER" --vectors "$VEC" --inject >"$tmp/inj.log" 2>&1; then
  echo "FAIL: injected fault not caught"; exit 1; else echo "ok: injected fault caught"; fi

echo "== 3. LiteX shim path (litex_server stack, Verilator behind it) =="
LXPY="${BIL_LITEX_PYTHON:-$RTL/.venv-litex/bin/python}"
if [[ ! -x "$LXPY" ]] || ! "$LXPY" -c 'import litex' 2>/dev/null; then
  echo "SKIP: litex not importable by $LXPY (set BIL_LITEX_PYTHON) -- NO LITEX-SHIM CLAIM"
else
  "$LXPY" "$RTL/tools/test_litex_shim.py" "$SERVER"
  chain() { # start litex_server_sim + shim; sets CPIDS, SHIMPORT
    "$SERVER" >"$tmp/c.s" & CPIDS="$!"
    for _ in $(seq 50); do grep -q '^PORT' "$tmp/c.s" && break; sleep 0.1; done
    "$LXPY" "$RTL/tools/litex_server_sim.py" --mmio "127.0.0.1:$(awk '/^PORT/{print $2}' "$tmp/c.s")" >"$tmp/c.l" 2>&1 & CPIDS="$CPIDS $!"
    for _ in $(seq 50); do grep -q LITEX_PORT "$tmp/c.l" && break; sleep 0.1; done
    "$LXPY" "$RTL/tools/litex_mmio_shim.py" --litex "127.0.0.1:$(awk '/LITEX_PORT/{print $2}' "$tmp/c.l")" >"$tmp/c.h" 2>/dev/null & CPIDS="$CPIDS $!"
    for _ in $(seq 50); do grep -q '^PORT' "$tmp/c.h" && break; sleep 0.1; done
    SHIMPORT=$(awk '/^PORT/{print $2}' "$tmp/c.h")
  }
  chain; "$LINK" --soft-reset "127.0.0.1:$SHIMPORT" "$VEC"; kill $CPIDS 2>/dev/null || true; wait $CPIDS 2>/dev/null || true
  echo "== 3b. corrupted-vector control through the shim (must FAIL) =="
  chain
  if "$LINK" --soft-reset "127.0.0.1:$SHIMPORT" "$tmp/bad" >"$tmp/bad2.log" 2>&1; then echo "FAIL: corrupted vector passed via shim"; exit 1; else echo "ok: rejected"; fi
  kill $CPIDS 2>/dev/null || true; wait $CPIDS 2>/dev/null || true
  if [[ -x "$QEMU" ]]; then
    python3 "$ROOT/softcpu/qemu/bridge_diff/qtest_bridge_diff.py" --qemu "$QEMU" --server "$SERVER" --vectors "$VEC" \
      --litex-python "$LXPY" --litex-tools "$RTL/tools"
    if python3 "$ROOT/softcpu/qemu/bridge_diff/qtest_bridge_diff.py" --qemu "$QEMU" --server "$SERVER" --vectors "$VEC" \
      --litex-python "$LXPY" --litex-tools "$RTL/tools" --inject >"$tmp/inj2.log" 2>&1; then
      echo "FAIL: injected fault not caught via shim"; exit 1; else echo "ok: injected fault caught via shim"; fi
  fi
fi
echo "== 4. BilISA: QEMU bil-bilisa (C model) vs Verilator BilISA RTL =="
"$QEMU" -device help 2>&1 | grep -q 'name "bil-bilisa"' || skip "QEMU lacks bil-bilisa; rebuild with ./scripts/build-qemu-bil-softcpu.sh"
make -s -C "$RTL/sim" bilisa-mmio-server >"$tmp/bsrv.log" 2>&1 || { cat "$tmp/bsrv.log"; exit 1; }
bdiff=(python3 "$ROOT/softcpu/qemu/bridge_diff/qtest_bilisa_diff.py" --qemu "$QEMU"
  --server "$RTL/sim/build-bilisa-mmio/Vtb_bilisa_wb_top" --vectors "$RTL/tb/bilisa_vectors"
  --fixtures "$ROOT/tests/bilisa/fixtures")
"${bdiff[@]}"
echo "== 4b. negative control (injected bridge fault must FAIL) =="
if "${bdiff[@]}" --inject >"$tmp/binj.log" 2>&1; then
  echo "FAIL: injected fault not caught"; exit 1; else echo "ok: injected fault caught"; fi
echo "BILISA BOARD BRIDGE OK (sim only; no on-silicon claim)"

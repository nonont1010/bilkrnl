# QEMU ↔ board bridge (verified against Verilator)

Status: **sim only.** The QEMU `bil-softcpu` device can forward its MMIO over TCP to the
Verilator simulation of the SoftISA RTL (`bil-softcpu-rtl`). No board is involved and nothing
here is an on-silicon claim; this is the QEMU half of the plan in
[`research/2026-12-03-fpga-devboard-spike.md`](research/2026-12-03-fpga-devboard-spike.md) §12,
built and proven against the sim first so a board only has to speak the same wire protocol.

```
guest ──MMIO──▶ QEMU bil-softcpu ──backend=host:port──▶ TCP ──▶ mmio_server (Verilator)
                (bil_mmio_link.c)                                  └─ Wishbone ─▶ bil_softcpu_wb RTL
      or  ─▶ litex_mmio_shim.py ─▶ litex RemoteClient ─▶ litex_server ─▶ board
```

The shim (`bil-softcpu-rtl/tools/litex_mmio_shim.py`, `docs/litex-shim.md` there) is proven in sim only:
LiteX's real `RemoteServer` with a Verilator-backed comm stands in for the board. Differences from
the Verilator server: RESET is `RESET_ZEROIZE` (no power cycle), Etherbone has no `BUS_ERR`
channel, a timeout drops the link and reports `BUS_ERR`.

## Use

```bash
make -C ../bil-softcpu-rtl/sim mmio-server          # sim/build-mmio/Vtb_wb_top
../bil-softcpu-rtl/sim/build-mmio/Vtb_wb_top --port 4000 &
./scripts/build-qemu-bil-softcpu.sh                 # once; adds the backend property
qemu-system-aarch64 -machine virt ... -device bil-softcpu,backend=127.0.0.1:4000
```

Without `backend=` the device is the unchanged C model. With it, every guest access is forwarded
and the local model is idle; machine reset resets the remote device, and each new TCP connection
starts from a freshly reset device. The server listens on loopback only and has no
authentication (sim).

## Wire protocol

Strict request/response, 8 bytes each way, little-endian.

| | byte 0 | byte 1 | bytes 2–3 | bytes 4–7 |
| :-- | :-- | :-- | :-- | :-- |
| request | `op`: 1 READ, 2 WRITE, 3 RESET, 4 BYE | 0 | `addr` (byte offset, 4-aligned, `< 0x10000`) | `data` (WRITE) |
| response | `status`: 0 OK, 1 BUS_ERR, 2 BAD_REQ | `idle` (core idle) | 0 | `data` (READ) |

The server runs each READ/WRITE as one classic-Wishbone transfer through `tb_wb_top`
(`bil_softcpu_wb`). `RUN` blocks the bus until the core finishes, exactly like the sim parity
harness, so a client needs no polling clock.

## Guest-visible access semantics (`bil_mmio_link_load/store`)

The wire carries 32-bit words only; the library reproduces the C model's sub-word behaviour:

- `OUT_DATA` is a byte stream: a 4-byte read is 4 pops, a 1-byte read is 1 pop, refilled one
  device word at a time (cache dropped on `OUT_READ_IDX`/`CMD` writes).
- Other 1/2-byte reads extract from the aligned word (digest bytes, `CAPS_AT_EXIT`, `MEM_HIGH_WATER`).
- The only sub-word write accepted is a byte to `IMG_FIFO`; every other sub-word write is dropped (as the C model does).
- A bus error reads as 0 and drops the write.

## Proof

`./scripts/bilisa-board-bridge.sh` (opt-in, not in `verify.sh`; SKIPs loudly if `bil-softcpu-rtl`,
Verilator or the forked QEMU is missing):

1. `softcpu/qemu/test_mmio_link` drives all 14 SoftISA PARITY vectors (RUN and STEP) from the
   link library into the Verilator server and checks status, exit, fault, cycles, memory
   high-water, caps, out bytes, code/out digests and the artifact digest. A corrupted vector must
   fail.
2. `softcpu/qemu/bridge_diff/qtest_bridge_diff.py` boots two QEMU `virt` instances under qtest, one with
   the C model and one with `backend=` → Verilator, runs the identical raw-MMIO script on both
   (byte `IMG_FIFO` stores, mixed byte/word `OUT_DATA` pops, byte and word digest reads,
   ZEROIZE), and requires the full read transcripts to be identical *and* equal to the goldens.
   An injected bridge fault must fail.
3. The same two checks routed through the LiteX stack (shim → `RemoteClient` → `RemoteServer` →
   Verilator; `--soft-reset`), plus `test_litex_shim.py` failure modes (hung board ⇒ `BUS_ERR`,
   wrong base, no server) and both negative controls. Needs `litex` (`BIL_LITEX_PYTHON`, default
   `$RTL/.venv-litex/bin/python`); SKIPs loudly otherwise.

## Not covered

- **BilISA / RV64.** `bilisa/2` has a different CSR map (`docs/bilisa-host-bridge.md` in the RTL
  repo) and no QEMU device yet; `bilisa-mmio-server` builds the same server around
  `bil_bilisa_wb` but only a MAGIC probe is exercised. There is still no RV64 BilISA RTL core.
- **A board.** The shim exists and is sim-proven; no physical board, bitstream or `litex_server --uart/--udp` run has happened. Expect a slower link (one Etherbone round trip per word) and a first-contact fix or two.
- **Interrupts / DMA / PCIe passthrough.** None.

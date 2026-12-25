# QEMU Soft-CPU Devices and the Hardware Bridge

A hardware implementation is only useful if software can drive it, and software is only trustworthy against hardware if both obey one register map. The project builds that map first as a device in QEMU, then makes the RTL simulation answer to the same map, and finally connects the two.

## The SoftISA device

`-device bil-softcpu` is a 64 KiB memory-mapped window whose behaviour is the C SoftISA interpreter. The kernel probes it by reading a magic word, `0x314C4942` (`"BIL1"`), and falls back to the in-kernel interpreter if it is absent. It is opt-in: the device requires a patched QEMU built by `scripts/build-qemu-bil-softcpu.sh`.

A job's life over the bus:

```text
CMD = BEGIN_LOAD ; IMG_LEN = n
IMG_FIFO ← the n bytes of the BIL1 image
CMD = COMMIT_LOAD           (LOAD_ERR reports a rejected image)
CMD = RUN  (or STEP repeatedly)
read EXIT_KIND, FAULT_DETAIL, CYCLES, CAPS_AT_EXIT,
     OUT_LEN, OUT_DATA, CODE_DIGEST, OUT_DIGEST
CMD = RESET_ZEROIZE ; read ZERO_VERIFIED
```

The guest kernel computes the artifact digest from the result window itself. The device supplies facts; it does not certify them.

| Offset | Register | Access |
|---|---|---|
| `0x0000` | `MAGIC` | RO |
| `0x0004` | `VERSION` | RO |
| `0x0008` | `HW_CAPS` | RO |
| `0x000C` | `STATUS` | RO |
| `0x0010` | `CMD` | WO |
| `0x0014` | `LOAD_ERR` | RO |
| `0x0018` | `IMG_LEN` | RW |
| `0x001C` | `IMG_FIFO` | WO |
| `0x0020`–`0x003C` | Exit, fault, cycles, high water, caps, output window | |
| `0x0040`–`0x007F` | Code and output digests | RO |
| `0x0080` | `ZERO_VERIFIED` | RO |

The authoritative map, with widths and status codes, is [`softcpu/DEVICE.md`](../../softcpu/DEVICE.md).

One rule in this design generalizes. If the device is present but a load or run fails, the kernel must not quietly replay the job on the in-kernel interpreter and report success. A silent fallback would hide exactly the failure a verifier wants to know about. The threat sketch in [`PURPOSE.md`](../PURPOSE.md) lists "silent replay onto `Vm` after a failed device load" among the things not to be trusted.

## The BilISA device

`-device bil-bilisa` exposes the C `bilisa/2` body through the same register layout as the RTL's host bridge. It was added after the SoftISA device and verified against the RTL simulation.

- 32-bit aligned accesses only.
- No interrupt line; poll `STATUS`.
- Commands complete synchronously, so `RUN` blocks the virtual CPU until the budget ends the run.
- Build parameters `max-pages` and `out-depth` mirror the RTL.

The kernel does not yet drive it. Its consumers today are host tests.

Known differences from the RTL are listed rather than papered over: the device executes `XL_GFX` where the hardware reports an illegal instruction, and a rejected `BEGIN` scrubs immediately in the model but at the next accepted command in hardware.

## A defect this work found

While building the BilISA device's differential test, a residue bug appeared in the RTL: a run configured with fewer pages than its predecessor left the previous run's pages readable through the debug memory port. It was fixed in the hardware repository (pull request 17). This is the clearest example in the project of what a second body is for. The lifecycle specification said dispose clears memory, the RTL passed its vectors, and only a test that compared read-back across two runs of different sizes exposed it.

## Forwarding the bus over TCP

Both devices accept `backend=host:port`. With it, the local model goes idle and each guest access is sent to a server, which may be the Verilator simulation of the RTL.

```text
guest ─MMIO─▶ QEMU device ─TCP─▶ mmio server (Verilator) ─Wishbone─▶ RTL
```

The protocol is strict request and response, 8 bytes each way, little-endian.

| | Byte 0 | Byte 1 | Bytes 2–3 | Bytes 4–7 |
|---|---|---|---|---|
| Request | 1 read, 2 write, 3 reset, 4 bye | 0 | byte offset | data |
| Response | 0 OK, 1 bus error, 2 bad request | core idle | 0 | data |

The wire carries 32-bit words only, so the client library reproduces the device model's sub-word behaviour: `OUT_DATA` is a byte stream that pops as many bytes as the access is wide, and the only narrow write accepted is a byte into `IMG_FIFO`.

The server listens on the loopback address and has no authentication. It is a simulation harness and should not be exposed.

## Toward a real board

LiteX is an open framework for building system-on-chip designs on FPGAs. Its `litex_server` gives host software access to a board's bus over UART or Ethernet. A shim translates the TCP protocol above into LiteX's client calls, so QEMU can drive a board without knowing that it has changed.

The shim has been exercised against LiteX's real server with a Verilator-backed stand-in for the board. **No physical board, bitstream or serial link has been involved.** The QEMU documentation expects first contact to need a fix or two, which is a fair expectation: a UART round trip per word behaves very differently from a function call.

A separate experiment put a small RISC-V core (VexRiscv) inside a LiteX simulation and had firmware on it drive the SoftISA and BilISA devices through a complete load, run, digest and zeroize cycle, checking results against the pinned values. That is the shape of a self-contained board: a host CPU and a chamber on one chip.

## The proof chain, and where it stops

`scripts/bilisa-board-bridge.sh` runs the chain end to end:

1. A C link test drives the 14 SoftISA vectors into the Verilator server. A corrupted vector must fail.
2. Two QEMU instances run the same raw register script, one with the C model and one forwarding to the RTL. Their read transcripts must be identical and must equal the goldens. An injected fault must fail.
3. The same checks run through the LiteX stack, with failure cases: a hung board, a wrong base address, no server.

A further stage does the corresponding comparison for BilISA. The script is opt-in and skips loudly if the hardware repository, Verilator or the patched QEMU is missing.

What it establishes is that three descriptions of one register interface agree in simulation. What it cannot establish is anything about silicon: timing, reset behaviour, memory initialization at power-on, or a flaky cable.

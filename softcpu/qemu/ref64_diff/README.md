# `bilisa64/draft` reference differential (Spike / QEMU, RV64)

`bilisa64/draft` has two bodies, the Rust `BilVm64` oracle and the C [`bil_bilisa64.c`](../bil_bilisa64.c).
Lockstep (`make test-bilisa64`) checks that they **agree with each other**. A bug in both of them
would pass lockstep. This harness compares both against an **independent** RV64IMAC implementation:
[Spike](https://github.com/riscv-software-src/riscv-isa-sim) or `qemu-system-riscv64`.

```sh
./scripts/bilisa64-ref-diff.sh                      # Spike and QEMU (each SKIPs if not installed)
BILISA64_REF=spike ./scripts/bilisa64-ref-diff.sh   # one reference
BILISA64_REF_CASE=d64_wops ./scripts/bilisa64-ref-diff.sh
BILISA64_REF_INJECT=1 ./scripts/bilisa64-ref-diff.sh   # negative control: must exit 2
BILISA64_REF_PROBE=1 ./scripts/bilisa64-ref-diff.sh    # classification only, no tools needed
```

This harness is not part of `verify.sh --quick`. It exits 0 when every case passes or the tools
are missing (honest SKIP), and 2 on any FAIL or XPASS.

## What is compared

The inputs are every case in [`tests/bilisa64/fixtures/`](../../../tests/bilisa64/fixtures/): the 112
named cases in `manifest.txt`, the 480-case corpus in `corpus.txt` and the 1330 XL cases in `xl.txt`
(each with its own `tariff_id`: 1, 2 or `0xD002`). All of them start at entry 0.

1. The C oracle runs the case. It must reproduce the Rust golden `state_digest` and exit kind
   first.
2. The reference runs the **unmodified** guest bytes at physical address 0. Two layouts are used:
   - Spike: RAM is exactly `pages × 4 KiB`, so out-of-arena accesses fault.
   - QEMU: `-machine none` with a large RAM.

   A boot/trap shim sits outside the arena at `0x7ffff000`. At boot it sets `mtvec`, turns the
   FPU off (`mstatus.FS = 0`, so a guest F instruction traps illegal as in the draft), zeroes `t0`
   and jumps to 0. On a trap:
   - `mcause == 2` and `mtval[6:0] == 0x7b`: a custom-3 word the draft retired successfully. The
     shim skips it; successful `bil.weaken` / `bil.out` / `bil.out_buf` change neither `x[]` nor
     memory.
   - `mcause == 2` and `mtval[6:0]` is `0x0b` (custom-0) or `0x5b` (custom-2): the shim jumps to
     the [XL interceptor](#xl-interceptor), which retires the op, leaves the illegal trap, or
     reports MemOob as `mcause = 24`.
   - Any other trap restores `t0` and spins.

   Nothing in the guest image is NOP-patched, so loads always see the real bytes.
3. At the spin the harness reads the following:
   - Spike: `until pc`, then `reg`, `pc` and `mem` in `-d` mode.
   - QEMU: monitor `info registers` and `pmemsave`.

   It then checks all of these:
   - `x1..x31` equal the C oracle.
   - `mepc` equals the oracle pc.
   - `mcause` is the RISC-V trap the draft exit maps to:

     | Draft exit | `mcause` |
     | :--- | :--- |
     | Halt / `EBREAK` | 3 |
     | `EnvCall` | 11 |
     | `IllegalInsn(w)` | 2, with `mtval` = `w` (the 16-bit parcel for a reserved RV64C encoding) |
     | `MemOob` | 5 for a load, 7 for a store; a misaligned `LR` 4 or 5, a misaligned `SC`/`AMO` 6 or 7 (the A spec allows either); 24 for an XL op (set by the interceptor) |
     | `PcOob` (aligned) | 1 |

   - Every arena byte is equal.
   - `SHA-256(x u64 LE ×32 ‖ mepc u64 LE ‖ SHA-256(arena))`, recomputed from the **reference**
     state, equals the **Rust golden** `state_digest`.

Reference configuration:

| Reference | ISA | Notes |
| :--- | :--- | :--- |
| Spike | `--isa=rv64imafc_zicsr_zicclsm --priv=m --no-dm --disable-dtb` | M, A and C because the draft implements RV64IMAC. F and Zicsr are used only by the shim and the XL interceptor. Zicclsm because the draft permits misaligned data access within a page. |
| QEMU | `-cpu rv64i,m=true,a=true,c=true,f=true,zicsr=true,zifencei=false` | QEMU 10.2 and 11.1 both perform misaligned RAM accesses natively. |

## Classes

The class is decided per case from the C oracle run, and the reason is printed.

| Class | Meaning |
| :--- | :--- |
| `PASS` / `FAIL` | Compared as above. |
| `SKIP` | No reference analogue: `BudgetExceeded`, `MissingCap`, `OutOverflow`, custom-3 strict-decode faults, `bil.out_buf` `MemOob`, CSR access (the shim needs Zicsr). On Spike also `FENCE.I`, which Spike decodes regardless of `--isa`. On QEMU also arena faults (`MemOob`, `PcOob`; its RAM is not the arena), **self-modifying code** (see below), and an `SC` on a held reservation that is mixed-width, misaligned or after an intervening store (QEMU's `SC` compares the `LR` data). |
| `XFAIL` | A documented draft-vs-RISC-V deviation ([`PARITY.md`](../../../docs/isa/PARITY.md#bilisa64draft-reference-differential-spike--qemu-rv64)). The case is still run and **must differ**; an `XPASS` is a failure, meaning the table is stale. |

Self-modifying code: the draft's instruction fetch is coherent with stores, and so is Spike's.
RISC-V without `FENCE.I` allows fetch to miss prior stores, and QEMU's translation-block cache
does miss them. The oracle flags any case that executes a word differing from the loaded image.
QEMU skips those cases and Spike checks them.

## XL interceptor

Spike and QEMU have no XL, so [`xl_intercept/`](xl_intercept/) is a small freestanding RV64
program (`xl_entry.S` + `xl_intercept.c`, about 4 KiB) that the harness loads at `0x7ff00000`
(64 KiB: code, tile state, stack), outside the arena. Per case the harness patches its `xl_cfg`
block with the arena size, the case's `tariff_id` and the shim stop address.

- `xl_entry.S` saves `x1..x31`, turns the FPU on only for the call, and calls
  `xl_main(x, mtval)`. On return it retires the op (`mepc += 4`, every GPR restored including a
  result in `t0`, `mret`), or leaves the illegal trap as it is, or sets `mcause = 24` for MemOob.
  The last two end at the shim stop, so the harness reads them like any other trap.
- `xl_intercept.c` implements XL_GFX (`dot4`, `madd4`, `pack_rgba8`, every tariff), the int8
  tile v2 (`tariff_id` 2 and `0xD002`) and the `0xD002` draft ops from the specs
  ([`xl-gfx.md`](../../../docs/isa/xl-gfx.md), [`xl-sys.md`](../../../docs/isa/xl-sys.md)). It is
  a third implementation, not a reference: what the reference contributes is its FPU for the f32
  lanes (`fmul.s` / `fadd.s` / `fcvt.wu.s`; built with `-ffp-contract=off`, so no fused ops), its
  loads and stores for every guest byte, and the surrounding RV64 execution. Cycle surcharges are
  not modelled, so `BudgetExceeded` cases stay `SKIP`.
- The compiled bytes are checked in as [`xl_intercept_blob.h`](xl_intercept_blob.h), so the
  harness still needs no RISC-V toolchain. `xl_intercept/gen_blob.sh` regenerates it with a
  bare-metal `riscv-none-elf-gcc` (`RISCV_GCC=...`). `bilisa64-ref-diff.sh` runs
  `gen_blob.sh --check` whenever that compiler is found, and fails on a stale header (the check
  is skipped when the compiler version differs from the one recorded in the header).

## Last live run (2026-12-04, XL added)

| Host | Reference | Pass | Fail | XFAIL | Skip |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Linux host | Spike 1.1.1-dev | 1457 | 0 | 3 | 462 |
| Linux host | QEMU 11.1.2 | 1333 | 0 | 3 | 586 |

The base cases are unchanged from the RV64A/C run (Spike 406 / QEMU 282 pass). Of the 1330 XL
cases, 1051 pass on both references; the other 279 end `BudgetExceeded` or in a caps/out-channel
fault. The RV64M run (2026-12-04) was Spike 208 / QEMU 145 pass, 12 XFAIL.

The previous run (2026-12-03, RV64I only, 60 named cases) was Spike 204 / QEMU 141 pass, 11 XFAIL,
on two Linux hosts (QEMU 11.1.2 and 10.2.1).

Checks that the harness detects errors:
- `BILISA64_REF_INJECT=1` (one flipped oracle bit) fails on both references.
- A **shared** Rust and C bug also fails, while lockstep stays green. The test: SRAW was
  changed to a logical shift in both `bilisa64.rs` and `bil_bilisa64.c`, and the fixtures were
  re-blessed. Lockstep then still reported 3070/3070. The harness failed `d64_wops` on both
  references and `corpus#295` on Spike.
- A shared RV64M bug (`REM x/0` returning 0 instead of the dividend) in both bodies, re-blessed:
  lockstep 3110/3110, harness fails `d64_m_div` on both references.
- Two shared XL bugs, each in both bodies and re-blessed, with lockstep at 15411/15411: an
  `atomic_add_c` that subtracts (`0xD002`) fails 107 cases on each reference, and a
  `pack_rgba8` that truncates instead of rounding fails 35 on each.

Tool installs are the same user-local ones as the RV32 harnesses: Spike in
[`../spike_diff/README.md`](../spike_diff/README.md#user-local-toolchain-no-sudo), QEMU in
[`../qemu_diff/README.md`](../qemu_diff/README.md#user-local-qemu-no-sudo). The script also looks in
`~/tools/spike/bin` and on `PATH`, and accepts `BILISA_SPIKE_BIN` / `BILISA_QEMU64_BIN`. It adds
`~/tools/boost/lib` to the library path when that directory exists. A RISC-V gcc is **not** needed:
the harness writes the ELF itself.

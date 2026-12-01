# Design: BilISA `bilisa_dotpack` crucible golden

**Status:** Approved  

**Date:** 2026-11-30  
**Choice:** Approach A + nuance (ExactBytes empty out; pin `artifact_digest`; defer Sha256Eq)

## Problem

`xl-gfx.md` open item asks for a minimal golden that exercises both `gfx.dot4` and `gfx.pack_rgba8`. `bilisa_pack8` already covers pack alone. There is still no BilISA path that writes GFX results into crucible `out` without borrowing XL_SYS `drain_acc`.

## Decision

Ship one sealed fixture **`bilisa_dotpack`** that chains:

1. `dot4` over sealed vec4 A × B → scalar `f32` in a GPR  
2. `SW` that scalar into four lane slots  
3. `pack_rgba8` those lanes → packed rgba in a GPR  
4. `EBREAK` / Halt  

Ratify with **`OutPred::ExactBytes(b"")`** and pin **`artifact_digest`** (plus code/out digests like `pack8`). Update the open item to “combo golden landed”; reserve **`Sha256Eq`** for a later milestone when GFX (or an explicit SYS-drain-of-packed-word convention) actually produces `out`.

## Why empty out is still a real golden

Crucible trust after dispose is not “did a register look right on the host.” Ratify checks exit, budgets, caps ceiling, and `OutPred`. Separately, goldens pin digests:

| Digest | Binds |
|--------|--------|
| `code_digest` | SHA-256 of the **entire sealed image** (code + descriptors + float lanes) |
| `out_digest` | SHA-256 of disposed `out` (empty → SHA-256 of `""`) |
| `artifact_digest` | SHA-256 over `exit_tag ‖ cycles ‖ out_len ‖ out ‖ code_digest ‖ out_digest` |

Mutating any sealed float or instruction changes `code_digest`, hence `artifact_digest`. Host unit tests additionally assert GPR results (`x5` packed, `x6` dot bits) for developer clarity; the **attestation pin** is the digests, same as SoftISA sealed payloads and `bilisa_pack8`.

`ExactBytes(b"")` means: this job is not allowed to emit out bytes. That matches V1 BilISA GFX demos (no GFX→out opcode) and matches `xl-gfx.md` guidance that **ExactBytes** is for tiny rgba demos — here the rgba lives in a GPR / sealed story, not in `out`.

## Why not Sha256Eq yet

`Sha256Eq` compares `sha256(out)` to an expected digest. It is the right default for **large tensor/image buffers in `out`**. Today:

- SoftISA uses `Out` + ExactBytes for small payloads.  
- BilISA GFX writes scalars/packs to GPRs (and RAM via SW), not to `out`.  
- The only BilISA `out` writer is `sys.drain_acc` (needs `IoOutBounded`, tile cfg, pulse). Wiring that just to satisfy Sha256Eq would fake a GFX tensor out via SYS.

Defer Sha256Eq until there is an honest out producer for the bytes under test.

## Normative fixture sketch

- **Name:** `bilisa_dotpack`  
- **Caps:** `Compute`; budget `max_cycles=64`, `max_out_bytes=8`  
- **Exit:** Halt; `out` empty  
- **Sealed A** (vec4 f32): `(1, 0, 0, 0)`  
- **Sealed B** (vec4 f32): `(0.5, 0, 0, 0)`  
- **`dot4` → `x6`:** `f32` bits of `0.5` (`0.5f32.to_bits()`)  
- **Lane buffer:** four stores of that bit-pattern  
- **`pack_rgba8` → `x5`:** `0x80808080` (each lane 0.5 → byte `0x80` under existing clamp/`*255+0.5` rounding)  
- **Registry:** append after `bilisa_pack8` → 10 jobs  
- **Goldens:** `tests/bilisa/golden/dotpack_pass.{code,out,artifact}_digest`  
- **Wiring:** PolicyStore, `job_list`, monitor blast, bilvis load, `verify.sh` gate, PARITY + open-item doc update  

Self-contained little-endian image (hand-built words like `fixture_pack8_ebreak`); no new assembler required.

## Non-goals

- SoftISA changes / digest churn  
- Changing `addi42` or `pack8` goldens  
- New Cap discriminants  
- SYS drain / `IoOutBounded` for this job  
- Further GFX ops beyond what’s needed for this chain  

## Success criteria

1. Host golden test pins digests; `chamber_ratify` → Ratified.  
2. Unit assert `x5 == 0x80808080` and `x6 == 0.5f32.to_bits()`.  
3. `./scripts/verify.sh --quick` green; protected SoftISA/`addi42`/`pack8` digests unchanged.  
4. `xl-gfx.md` open item updated: combo golden landed; Sha256Eq deferred as above.

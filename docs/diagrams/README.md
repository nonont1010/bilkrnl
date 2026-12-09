# Diagrams catalog

Rendered SVG/PNG live in [`../assets/examples/`](../assets/examples/). Sources here feed [`scripts/render-graphics.py`](../../scripts/render-graphics.py) ([diagrams-as-code](https://github.com/bsommers/diagrams-as-code), `cyber_slate`).

| Stem | Script | Shows |
|------|--------|--------|
| `architecture` | [`architecture.py`](architecture.py) | Host → UEFI → TCB → SoftISA / Enclave / Chamber |
| `blast-chamber` | [`blast_chamber.py`](blast_chamber.py) | Load → Run → Dispose → Ratify sequence |
| `verify-tiers` | [`verify_tiers.py`](verify_tiers.py) | `scripts/verify.sh` gates |
| `cap-ratchet` | [`cap_ratchet.py`](cap_ratchet.py) | Capability weaken-only poset |
| `softisa` | [`softisa.py`](softisa.py) | 1A `Vm` · host MMIO wrap · 1C `bil_isa.c` |
| `bilisa-cpu-model` | [`bilisa_cpu_model.py`](bilisa_cpu_model.py) | `BilVm` state · budget/caps · XL tile · Crucible order |
| `bilisa-isa-map` | [`bilisa_isa_map.py`](bilisa_isa_map.py) | RV32I base · custom-0..3 · SoftISA vs BilISA path tags |
| `bilisa-architecture` | [`bilisa_architecture.py`](bilisa_architecture.py) | Monitor · PolicyStore · BilVm · ratify · digests · SoftISA sibling |
| `bilisa-microarchitecture` | [`bilisa_microarchitecture.py`](bilisa_microarchitecture.py) | **Target** µarch (not RTL): retire-time tariff, post-commit XL, base+bound SRAM |
| `cpu-layout-pipelined-core` | [`cpu_layouts.py`](cpu_layouts.py) | Phase 3 non-speculative `IF → EX/COMMIT → WB` core + Burch–Dill + streaming SHA-256 |
| `cpu-layout-xl-compute-tile` | [`cpu_layouts.py`](cpu_layouts.py) | Post-commit `XL_SYS` banked DP16KD systolic tile & `XL_GFX` pinned-FP SIMD |
| `cpu-layout-dual-chamber-soc` | [`cpu_layouts.py`](cpu_layouts.py) | Dual-chamber ping-pong, constant-window scrub, & 64 KiB micro-chamber SoC |
| `cpu-layout-reticle-die` | [`cpu_layouts.py`](cpu_layouts.py) | Scaled 400 mm² @ 5 nm `K=8` rotating-pool die floorplan + signed RO weights |

Shared helpers for the BilISA set: [`_bilisa_style.py`](_bilisa_style.py). Gallery page: [`../isa/BILISA-GRAPHICS.md`](../isa/BILISA-GRAPHICS.md).

Also: ASCII [`ascii_architecture.txt`](ascii_architecture.txt), Mermaid [`*.mmd`](.), draw.io [`*.drawio`](.).

```bash
python3 scripts/render-graphics.py
./scripts/verify.sh --only docs
```

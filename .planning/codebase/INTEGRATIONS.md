---
last_mapped_commit: a4ca9aa24e2170dc99a1ebabdf0e3fb29d9a79d2
last_mapped_at: 2026-12-01
---
# Integrations

**Mapped:** 2026-12-01.

| Integration | Role | Required for stock verify? |
|-------------|------|------------------------------|
| QEMU aarch64 + AAVMF | Guest boot / serial capture | Full verify only; `--quick` builds kernel but does not boot |
| Forked QEMU + `bil-softcpu` | C SoftISA MMIO device | No — opt-in `SOFTCPU=1` (SKIPs if fork missing) |
| `bil` CLI (bsommers/bil) | `specs/bil` check/model-check; `bil1asm lower` | No — SKIPs if absent |
| python3 diagrams | `refresh_docs` (`render-graphics.py`) | Yes (quick + full) |
| Out-of-tree RTL ([bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl)) | Future FPGA SoftISA | No — never in stock TCB path |

## Serial consumers

External gates may grep `chamber: RATIFIED <policy digest>` (TC-16 / `ratify-gate.sh`). Named jobs use `chamber:<name>: RATIFIED <digest>`.

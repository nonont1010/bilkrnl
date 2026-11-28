---
last_mapped_commit: 6c58a15dd42ca021a26d614734222b09333ac03b
last_mapped_at: 2026-11-28
---
# Integrations

**Mapped:** 2026-11-28 (fast onboard)

| Integration | Role | Required for stock verify? |
|-------------|------|------------------------------|
| QEMU aarch64 + AAVMF | Guest boot / serial capture | Yes (full verify); `--quick` builds kernel without full QEMU e2e depending on tier |
| Forked QEMU + `bil-softcpu` | C SoftISA MMIO device | No — opt-in `SOFTCPU=1` |
| bil CLI | Optional for `bil1asm lower` on `.bil` | No — `.bc.txt` offline path |
| diagrams-as-code | Docs graphics | Yes for `--only docs` / quick docs refresh |
| Out-of-tree RTL (`bil-softcpu-rtl`) | Future FPGA SoftISA | No — never in stock TCB path |

## Serial consumers

External gates may grep `chamber: RATIFIED <policy digest>` (TC-16 / `ratify-gate.sh`). Named sealed jobs use `chamber:<name>: RATIFIED <digest>`.

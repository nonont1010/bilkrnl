"""CPU layout & microarchitecture SVG/PNG diagram generator for bilkrnl.

Generates four publication-grade `cyber_slate` technical diagrams (zero external
Python dependencies — stdlib XML/SVG + `rsvg-convert` / `resvg_py` PNG output):
  1. cpu-layout-pipelined-core  : Phase 3 non-speculative IF -> EX/COMMIT -> WB core
  2. cpu-layout-xl-compute-tile : Post-commit XL_SYS (banked BRAM + systolic) & XL_GFX (pinned-FP SIMD)
  3. cpu-layout-dual-chamber-soc: Dual-chamber ping-pong + 64 KiB micro-chamber SoC layout
  4. cpu-layout-reticle-die     : Scaled 400 mm^2 @ 5 nm K=8 rotating-pool silicon floorplan

Run standalone:
  python3 docs/diagrams/cpu_layouts.py
"""
from __future__ import annotations

import html
import shutil
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

# Shared cyber_slate / bilkrnl HUD palette
BG = "#141821"
BG_DARK = "#0D1119"
PANEL = "#1C222E"
NODE = "#242C3B"
NODE_DEEP = "#181F2C"
GREEN = "#00E5A3"
CYAN = "#4CC9F0"
BLUE = "#38BDF8"
AMBER = "#FFC857"
MAGENTA = "#FF5D9E"
VIOLET = "#A78BFA"
INK = "#F0F4F8"
BODY = "#D0D9E6"
MUTED = "#8E9AAF"
GRID = "#1E2636"

FONT_SANS = "DejaVu Sans, -apple-system, BlinkMacSystemFont, Segoe UI, Helvetica, Arial, sans-serif"
FONT_MONO = "DejaVu Sans Mono, Menlo, Consolas, ui-monospace, monospace"


class SvgCanvas:
    def __init__(self, width: int, height: int, title: str, subtitle: str = ""):
        self.w = width
        self.h = height
        self.parts: list[str] = []
        self.parts.append(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
            f'viewBox="0 0 {width} {height}">'
        )
        self.parts.append(
            "<defs>"
            f'<pattern id="grid" width="24" height="24" patternUnits="userSpaceOnUse">'
            f'<path d="M 24 0 L 0 0 0 24" fill="none" stroke="{GRID}" stroke-width="0.6"/>'
            "</pattern>"
            + self._marker("arr-cyan", CYAN)
            + self._marker("arr-green", GREEN)
            + self._marker("arr-amber", AMBER)
            + self._marker("arr-magenta", MAGENTA)
            + self._marker("arr-violet", VIOLET)
            + self._marker("arr-muted", MUTED)
            + "</defs>"
        )
        # Background + subtle engineering grid
        self.parts.append(f'<rect x="0" y="0" width="{width}" height="{height}" fill="{BG}"/>')
        self.parts.append(f'<rect x="0" y="0" width="{width}" height="{height}" fill="url(#grid)" opacity="0.55"/>')
        # Header bar
        self.parts.append(f'<rect x="0" y="0" width="{width}" height="64" fill="{BG_DARK}"/>')
        self.parts.append(f'<line x1="0" y1="64" x2="{width}" y2="64" stroke="{CYAN}" stroke-width="1.4" opacity="0.6"/>')
        self.text(28, 30, title, size=18, color=INK, weight="700", mono=True)
        if subtitle:
            self.text(28, 50, subtitle, size=11.5, color=MUTED, mono=False)

    @staticmethod
    def _marker(mid: str, color: str) -> str:
        return (
            f'<marker id="{mid}" viewBox="0 0 10 10" refX="8.5" refY="5" '
            f'markerWidth="7" markerHeight="7" orient="auto-start-reverse">'
            f'<path d="M 0 1.2 L 9 5 L 0 8.8 z" fill="{color}"/></marker>'
        )

    def rect(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        *,
        fill: str = NODE,
        stroke: str = CYAN,
        sw: float = 1.4,
        rx: float = 7,
        dash: str | None = None,
        opacity: float = 1.0,
    ) -> None:
        d = f' stroke-dasharray="{dash}"' if dash else ""
        op = f' fill-opacity="{opacity}"' if opacity != 1.0 else ""
        self.parts.append(
            f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" '
            f'fill="{fill}"{op} stroke="{stroke}" stroke-width="{sw}"{d}/>'
        )

    def panel(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        title: str,
        *,
        accent: str = CYAN,
        dash: str | None = None,
        fill: str = PANEL,
    ) -> None:
        self.rect(x, y, w, h, fill=fill, stroke=accent, sw=1.5, rx=9, dash=dash)
        self.parts.append(
            f'<rect x="{x}" y="{y}" width="{w}" height="28" rx="9" fill="{BG_DARK}" fill-opacity="0.78"/>'
        )
        self.parts.append(
            f'<line x1="{x}" y1="{y + 28}" x2="{x + w}" y2="{y + 28}" stroke="{accent}" stroke-width="1" opacity="0.5"/>'
        )
        self.text(x + 12, y + 19, title, size=11.5, color=accent, weight="700", mono=True)

    def box(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        title: str,
        lines: list[str],
        *,
        accent: str = CYAN,
        fill: str = NODE,
        dash: str | None = None,
        title_size: float = 11.5,
        body_size: float = 10.2,
    ) -> None:
        self.rect(x, y, w, h, fill=fill, stroke=accent, sw=1.4, rx=6, dash=dash)
        self.text(x + 10, y + 19, title, size=title_size, color=INK, weight="700", mono=True)
        for i, line in enumerate(lines):
            self.text(x + 10, y + 36 + i * 15, line, size=body_size, color=BODY, mono=False)

    def badge(self, x: float, y: float, text: str, *, accent: str = GREEN, w: float | None = None) -> None:
        bw = w if w is not None else max(80, len(text) * 6.8 + 18)
        self.rect(x, y, bw, 22, fill=BG_DARK, stroke=accent, sw=1.1, rx=11)
        self.text(x + bw / 2, y + 14.5, text, size=10, color=accent, weight="700", anchor="middle", mono=True)

    def text(
        self,
        x: float,
        y: float,
        txt: str,
        *,
        size: float = 11,
        color: str = BODY,
        weight: str = "400",
        anchor: str = "start",
        mono: bool = False,
    ) -> None:
        fam = FONT_MONO if mono else FONT_SANS
        esc = html.escape(txt)
        self.parts.append(
            f'<text x="{x}" y="{y}" font-family="{fam}" font-size="{size}" '
            f'font-weight="{weight}" fill="{color}" text-anchor="{anchor}">{esc}</text>'
        )

    def arrow(
        self,
        points: list[tuple[float, float]],
        *,
        color: str = CYAN,
        marker: str = "arr-cyan",
        sw: float = 1.8,
        dash: str | None = None,
        label: str | None = None,
        lx: float = 0,
        ly: float = 0,
        label_anchor: str = "middle",
    ) -> None:
        pts = " ".join(f"{px},{py}" for px, py in points)
        d = f' stroke-dasharray="{dash}"' if dash else ""
        self.parts.append(
            f'<polyline points="{pts}" fill="none" stroke="{color}" stroke-width="{sw}"{d} '
            f'marker-end="url(#{marker})"/>'
        )
        if label:
            self.text(lx, ly, label, size=9.8, color=color, weight="600", anchor=label_anchor, mono=True)

    def to_svg(self) -> str:
        return "\n".join(self.parts) + "\n</svg>\n"


# =============================================================================
# 1. Phase 3 Non-Speculative Pipelined Scalar Core Layout
# =============================================================================
def build_pipelined_core() -> str:
    c = SvgCanvas(
        1280,
        740,
        "BILISA PHASE 3 — NON-SPECULATIVE PIPELINED SCALAR CORE LAYOUT",
        "Zero-speculation IF -> EX/COMMIT -> WB datapath (bil_bilisa_core.sv) · Proved via Burch-Dill refinement in PipelinedCoreBurchDill.lean",
    )

    # Top invariant banner
    c.badge(910, 21, "0 BTB / 0 SPECULATION", accent=GREEN, w=170)
    c.badge(1090, 21, "BURCH-DILL PROVED", accent=CYAN, w=162)

    # ---- Stage 1: IF ----
    c.panel(28, 86, 250, 395, "STAGE 1: IF (NON-SPECULATIVE)", accent=CYAN)
    c.box(44, 128, 218, 84, "fetchPc Next-PC Mux", [
        "• Sequential prefetch: ifEx.pc + 1",
        "• Taken branch redirect (from EX)",
        "• Fault / EBREAK halt freeze",
    ], accent=CYAN)
    c.box(44, 228, 218, 92, "Guest Code BRAM Port", [
        "• Dedicated sync-read port (if_addr_o)",
        "• Base+Bound check: pc < codeLen",
        "• No I-Cache · No TLB · No BTB",
        "• Out-of-bounds -> F_PC_OOB",
    ], accent=BLUE)
    c.box(44, 336, 218, 72, "ifEx Pipeline Latch", [
        "• { valid, pc } (non-committed slot)",
        "• Squashed on taken branch / fault",
    ], accent=AMBER, fill=NODE_DEEP)
    c.badge(56, 424, "RESET_ZEROIZE CLEARS LATCH", accent=MAGENTA, w=194)

    # ---- Stage 2: EX / COMMIT ----
    c.panel(312, 86, 560, 395, "STAGE 2: EX / COMMIT (SINGLE RETIRE BOUNDARY)", accent=GREEN)
    c.box(328, 128, 256, 98, "Strict Decode + Forwarding", [
        "• RV32I + custom-0/2/3 (strict illegal)",
        "• fwdRead(rs1/rs2): bypass exWb -> EX",
        "• 1-cycle loadStall RAW interlock",
        "• Stall bubbles add 0 tariff cycles!",
    ], accent=CYAN)
    c.box(600, 128, 256, 98, "Retire-Time Accounting (ADR-0002)", [
        "1. Charge tariff (cycles + 1) & Budget",
        "2. Check CapLattice (Compute/IoOut)",
        "3. Check PcOob -> Decode -> MemOob",
        "• Sole writer of BKART2.cycles!",
    ], accent=GREEN)
    c.box(328, 242, 256, 106, "ALU + Branch + Base/Bound LSU", [
        "• 32-bit ALU (ADDI, ADD, shifts, logic)",
        "• Exact branch resolve in EX (0 BTB)",
        "• Taken: squash ifEx, redirect fetchPc",
        "• Base+Bound addr check -> F_MEM_OOB",
        "• Dedicated data BRAM port (rd/wr)",
    ], accent=BLUE)
    c.box(600, 242, 256, 106, "Post-Commit XL Dispatch Gate", [
        "• Validates 16B u32 descriptor BEFORE",
        "  commit (non-truncating on RV64)",
        "• Checks SysCompute / GfxCompute cap",
        "• Dispatches non-faulting XL_SYS / GFX",
        "• Stalls EX only on tile RAW hazard",
    ], accent=VIOLET)
    c.box(328, 364, 528, 100, "Precise Exception & Squash Controller", [
        "• Faults: PC_OOB(2), MEM_OOB(3), CAP(5), OUT_OVF(6), ECALL(7), ILLEGAL(8)",
        "• On fault / EBREAK: drop ifEx.valid <= 0, drain exWb, assert retire_o + done_o",
        "• Theorem: flush(stepImpl prog s) = specStepN prog (retireCount prog s) (flush s)",
    ], accent=MAGENTA, fill=NODE_DEEP, body_size=9.8)

    # ---- Stage 3: WB ----
    c.panel(906, 86, 346, 395, "STAGE 3: WB & REGFILE", accent=AMBER)
    c.box(922, 128, 314, 88, "exWb Pipeline Latch", [
        "• { valid, rd, val } (committed write)",
        "• Also feeds EX fwdRead bypass mux",
        "• Cleared synchronously on RESET_ZEROIZE",
    ], accent=AMBER, fill=NODE_DEEP)
    c.box(922, 232, 314, 106, "32 x 32-bit Register File", [
        "• x0 hardwired 0 (write-ignored)",
        "• 2R1W sync/async read + WB commit",
        "• Zero inter-run forwarding residue",
        "• Debug tap (dbg_reg_i/o) for lockstep",
    ], accent=GREEN)
    c.box(922, 354, 314, 110, "Crucible Dispose & MICRORESET", [
        "• RESET_ZEROIZE sweeps:",
        "  - Guest SRAM (constant-window)",
        "  - x1..x31 + ifEx + exWb + loadStall",
        "  - XL tile BRAMs + output buffer",
        "• Asserts ZERO_VERIFIED -> opens RATIFY",
    ], accent=MAGENTA)

    # ---- Bottom Row: Memory + Streaming SHA-256 + Verification Proof Strip ----
    c.panel(28, 504, 410, 210, "BANKED ON-DIE GUEST SRAM (NO CACHE / NO MMU)", accent=BLUE)
    c.box(44, 544, 182, 152, "Code + Data Arena", [
        "• Linear LE SRAM/BRAM",
        "• <= 256 pages (1 MiB V1)",
        "• 2 independent BRAM ports",
        "  (IF fetch + EX load/store)",
        "• Dirty-page bitmap",
        "• Bank-parallel clear",
    ], accent=BLUE)
    c.box(240, 544, 182, 152, "Bounded Output FIFO", [
        "• 4-bank sync-read BRAM",
        "  (OutBufBanking.lean)",
        "• Appended by bil.out,",
        "  bil.out_buf, drain_acc",
        "• Gated by IoOutBounded",
        "• Overflow -> F_OUT_OVF",
    ], accent=CYAN)

    c.panel(462, 504, 410, 210, "STREAMING SHA-256 SIDECAR (ZERO-BLK_Q)", accent=GREEN)
    c.box(478, 544, 378, 152, "bil_sha256.sv (Sha256ZeroBlk.lean)", [
        "• Unified win_q[0:15] circular-rotate schedule (saves 512 FF + 64:4 mux)",
        "• Snoops BEGIN_LOAD stream -> code_digest ready at CMD_RUN",
        "• Snoops out_we_o writes -> out_digest ready on final EBREAK cycle",
        "• Seals BKART2 = hash(isa_id || tariff_id || exit || cycles || out_len || digests)",
        "• Host RATIFY gate locked until ZERO_VERIFIED = 1 (HostBusZeroize)",
    ], accent=GREEN)

    c.panel(896, 504, 356, 210, "FORMAL VERIFICATION EVIDENCE", accent=VIOLET)
    c.box(912, 544, 324, 152, "Lean 4 + bil Coverage (0 sorry)", [
        "• PipelinedCoreBurchDill.lean: 14 theorems",
        "  - pipe_inv_preserved (inductive)",
        "  - burch_dill_commutes (single-cycle)",
        "  - burch_dill_trace (arbitrary n clocks)",
        "  - zeroize_clears_pipeline_latches",
        "• RTL parity lockstep via retire_o pulse",
    ], accent=VIOLET)

    # ---- Inter-stage arrows ----
    # IF -> EX
    c.arrow([(262, 372), (304, 372), (304, 177), (328, 177)], color=CYAN, marker="arr-cyan", label="ifEx", lx=290, ly=260)
    # EX -> WB
    c.arrow([(872, 177), (922, 177)], color=AMBER, marker="arr-amber", label="exWb", lx=890, ly=166)
    # WB -> EX forwarding loop (clean clearance above panels)
    c.arrow(
        [(1078, 128), (1078, 76), (456, 76), (456, 128)],
        color=GREEN,
        marker="arr-green",
        dash="5,3",
        label="EX/WB -> EX fwdRead bypass (1.0 CPI ALU)",
        lx=760,
        ly=72,
    )
    # Taken branch redirect EX -> IF
    c.arrow(
        [(328, 286), (294, 286), (294, 165), (262, 165)],
        color=MAGENTA,
        marker="arr-magenta",
        dash="4,3",
        label="redirect",
        lx=294,
        ly=150,
    )
    # LSU <-> Guest SRAM (routed cleanly via gutter, no box overlap)
    c.arrow([(328, 328), (298, 328), (298, 490), (135, 490), (135, 544)], color=BLUE, marker="arr-cyan", label="rd/wr BRAM", lx=220, ly=485)
    # Output FIFO -> SHA-256
    c.arrow([(422, 620), (478, 620)], color=GREEN, marker="arr-green", label="out_we", lx=450, ly=610)
    # RESET_ZEROIZE line
    c.arrow([(922, 410), (888, 410), (888, 496), (44, 496), (44, 446)], color=MAGENTA, marker="arr-magenta", dash="6,3")

    return c.to_svg()


# =============================================================================
# 2. Post-Commit XL_SYS (Banked BRAM + Systolic) & XL_GFX (Pinned-FP SIMD) Layout
# =============================================================================
def build_xl_compute_tile() -> str:
    c = SvgCanvas(
        1280,
        740,
        "POST-COMMIT XL_SYS (BANKED BRAM SYSTOLIC) & XL_GFX (PINNED-FP SIMD) LAYOUT",
        "Descriptor-gated post-commit accelerators · Proved bit-exact across PE/SIMD widths (XlArrayTiling.lean, XlBramTile.lean, XlGfxPinnedFp.lean)",
    )
    c.badge(860, 21, "ADR-0002 TARIFF INVARIANT", accent=GREEN, w=196)
    c.badge(1066, 21, "XL_BRAM=1 + PINNED F32", accent=VIOLET, w=186)

    # Top Commit Boundary Strip
    c.panel(28, 86, 1224, 114, "PRE-COMMIT ADMISSION & DESCRIPTOR GATE (NO POST-COMMIT FAULTS POSSIBLE)", accent=AMBER)
    c.box(46, 124, 376, 62, "16-Byte Frozen XL Descriptor Reader", [
        "• Read order: +0 base, +4 len, +8 stride, +12 width (u32 arena offsets)",
        "• bilisa64 rule: 64-bit reg >= 2^32 faults MemOob (never truncated)",
    ], accent=AMBER)
    c.box(444, 124, 386, 62, "CapLattice Gate (CapLattice.lean)", [
        "• XL_SYS (custom-2, 0x5B): requires SysCompute & M*N*K <= max_vol",
        "• XL_GFX (custom-0, 0x0B): requires GfxCompute & lane bounds valid",
    ], accent=GREEN)
    c.box(852, 124, 382, 62, "ADR-0002 Tariff Accounting", [
        "• XL_SYS tariff_id=2 surcharge debited at commit (shape-only)",
        "• Physical PE count, BRAM banking, SIMD width change wall time ONLY",
    ], accent=CYAN)

    # ---- Left Half: XL_SYS ----
    c.panel(28, 224, 628, 490, "XL_SYS ENGINE (bil_bilisa_xl_bram.sv + bil_bilisa_xl_array.sv)", accent=CYAN)

    # A Tile BRAM (left of PE grid)
    c.box(46, 272, 168, 178, "A Tile BRAM Banks", [
        "• 16x64 int8 activations",
        "• PE_R sync-read banks",
        "  (r % PE_R banking)",
        "• Zero-aliasing proof:",
        "  aAddr_inj (Lean 4)",
        "• DP16KD inferable",
        "• 1-clk sync read -> PE",
    ], accent=BLUE)

    # B Tile BRAM (above PE grid)
    c.box(238, 266, 398, 84, "B Tile BRAM Banks (Weight Stationary / Column Stream)", [
        "• 16x64 int8 weights across PE_C DP16KD banks (c % PE_C)",
        "• Parallel PE_C weight stream every beat; 0 port conflict",
    ], accent=BLUE, body_size=9.8)

    # 4x4 Systolic PE Grid
    c.rect(238, 368, 398, 196, fill=NODE_DEEP, stroke=GREEN, sw=1.8, rx=8)
    c.text(252, 390, "PE_R x PE_C INT8 SYSTOLIC ARRAY (2x2 .. 128x128)", size=10.5, color=GREEN, weight="700", mono=True)
    for r in range(4):
        for col in range(4):
            px = 258 + col * 92
            py = 402 + r * 36
            c.rect(px, py, 78, 28, fill=NODE, stroke=CYAN, sw=1.1, rx=4)
            c.text(px + 39, py + 18, f"PE[{r},{col}] MAC", size=9.5, color=INK, weight="600", anchor="middle", mono=True)

    # Acc Tile BRAM (bottom of XL_SYS)
    c.box(46, 582, 590, 114, "Acc Tile BRAM Banks (16x16 Signed i32 Accumulators — 2-Phase Sync RMW)", [
        "• Partitioned into PE_R x PE_C independent banks: exact 16-entry bank depth -> replaces 24,576 flops with DP16KD!",
        "• Phase 0 (ACC_RD): read PE_R*PE_C accumulators in parallel; Phase 1 (ACC_WR): accumulate int8*int8 -> i32 & writeback",
        "• Exact wrapping 32-bit integer arithmetic is associative & commutative -> bit-identical BKART2 for ANY PE_R x PE_C",
        "• Safe no-overflow bound proved in XlArrayTiling.lean: for K <= 64, |acc| <= 64 * 128^2 = 1,048,576 < 2^20 << 2^31",
    ], accent=GREEN)

    # Arrows inside XL_SYS
    c.arrow([(214, 445), (238, 445)], color=CYAN, marker="arr-cyan")
    c.arrow([(437, 350), (437, 368)], color=CYAN, marker="arr-cyan")
    c.arrow([(437, 564), (437, 582)], color=GREEN, marker="arr-green")

    # ---- Right Half: XL_GFX ----
    c.panel(680, 224, 572, 490, "XL_GFX ENGINE — PINNED IEEE-754 BINARY32 SIMD (XlGfxPinnedFp.lean)", accent=VIOLET)

    c.box(698, 266, 536, 86, "1. Snapshot-Before-Store Strided Lane Buffer (Aliasing Safety)", [
        "• Reads all 4 lanes of srcA, srcB, and old dst BEFORE writing any destination lane",
        "• Proved (madd4_mem_aliasing_invariant): overlapping src/dst matches Rust scalar oracle",
        "• Supports arbitrary byte stride (stride=0 -> dense 4B) with checked MemOob",
    ], accent=CYAN)

    # 4-lane SIMD unit
    c.rect(698, 368, 536, 152, fill=NODE_DEEP, stroke=VIOLET, sw=1.6, rx=8)
    c.text(712, 390, "2. W-LANE VECTOR ARITHMETIC UNIT (W = 1, 2, 4, OR CHUNKED)", size=11, color=VIOLET, weight="700", mono=True)
    for lane in range(4):
        ly = 402 + lane * 27
        c.rect(712, ly, 228, 21, fill=NODE, stroke=VIOLET, sw=1.0, rx=4)
        c.text(722, ly + 14, f"Lane {lane}: fmul_rne(a[{lane}], b[{lane}]) -> p{lane}", size=9.8, color=INK, mono=True)
        c.rect(960, ly, 260, 21, fill=NODE, stroke=GREEN, sw=1.0, rx=4)
        c.text(970, ly + 14, f"Non-fused fadd_rne(p{lane}, c[{lane}]) [NO FMA]", size=9.8, color=BODY, mono=True)
        c.arrow([(940, ly + 10.5), (960, ly + 10.5)], color=VIOLET, marker="arr-violet", sw=1.3)

    # Fixed reduction tree
    c.box(698, 536, 536, 86, "3. Pinned Left-Fold Reduction Tree & Canonical NaN Gate", [
        "• dot4 / mat4_mul ALWAYS reduce as (((p0 + p1) + p2) + p3) — NEVER unpinned vfredusum!",
        "• Constructive counterexample (unpinned_reduction_diverges) proves pairwise != left-fold",
        "• Every NaN result canonicalized to 0x7fc00000 (canonicalizeNaN_idempotent)",
    ], accent=AMBER)

    c.box(698, 636, 536, 62, "Formal Lane-Width Invariance (0 sorry)", [
        "• Proved: dot4_simdW, madd4_simdW, mat4MulVec4_simd, mat4MulMat4_simd == scalar",
        "• Future bilisa/3: explicit mandatory gfx.fma4 (never optional compiler contraction)",
    ], accent=GREEN, fill=NODE_DEEP, body_size=9.6)

    # Arrows from commit strip down to XL_SYS & XL_GFX
    c.arrow([(340, 200), (340, 224)], color=CYAN, marker="arr-cyan", label="custom-2", lx=376, ly=215)
    c.arrow([(960, 200), (960, 224)], color=VIOLET, marker="arr-violet", label="custom-0", lx=998, ly=215)
    c.arrow([(966, 352), (966, 368)], color=VIOLET, marker="arr-violet")
    c.arrow([(966, 520), (966, 536)], color=AMBER, marker="arr-amber")

    return c.to_svg()


# =============================================================================
# 3. Dual-Chamber Ping-Pong & Micro-Chamber SoC Layout
# =============================================================================
def build_dual_chamber_soc() -> str:
    c = SvgCanvas(
        1280,
        740,
        "DUAL-CHAMBER PING-PONG & MICRO-CHAMBER CRUCIBLE SoC LAYOUT",
        "Closing both the zeroize throughput wall and the speculative GP host gap (dual_chamber_pingpong.bil + host_bus_zeroize.bil)",
    )
    c.badge(854, 21, "CONSTANT-WINDOW SCRUB", accent=GREEN, w=186)
    c.badge(1050, 21, "ZERO CROSS-LEAKAGE", accent=CYAN, w=202)

    # Top Host Untrusted Zone
    c.panel(28, 86, 1224, 118, "UNTRUSTED / SPECULATIVE GP HOST DOMAIN (x86 / ARM / OoO RISC-V — OUTSIDE CRUCIBLE TCB)", accent=MAGENTA, dash="7,4")
    c.box(46, 124, 376, 66, "Residual Host Threat Surface", [
        "• Spectre v1/v2/v4, BHI, MDS, cache timing, Rowhammer",
        "• Compromised OS / scheduler / network stack / drivers",
    ], accent=MAGENTA, fill=NODE_DEEP)
    c.box(444, 124, 386, 66, "Host Mitigation Boundary", [
        "• Host handles ONLY opaque AEAD ciphertext & scheduling",
        "• Async Poll/IRQ CSR bridge (non-blocking; no bus stall)",
    ], accent=AMBER)
    c.box(852, 124, 382, 66, "Remote Attestation & E2E Channel", [
        "• Client encrypts prompt/input to Crucible hardware key",
        "• Verifier checks signed BKART2 + code_digest + policy",
    ], accent=CYAN)

    # Trust Boundary Dashed Line
    c.parts.append(f'<line x1="28" y1="224" x2="1252" y2="224" stroke="{MAGENTA}" stroke-width="2" stroke-dasharray="10,6"/>')
    c.badge(56, 213, "HARDWARE TRUST & ZERO-SPECULATION BOUNDARY", accent=MAGENTA, w=320)

    # Middle-Top: 64 KiB Micro-Chamber Control Plane (mitigates speculative GP non-math ops!)
    c.panel(28, 244, 1224, 116, "NON-SPECULATIVE 64 KiB MICRO-CHAMBER TIER (CLOSES GP NON-MATH HOST GAP)", accent=GREEN)
    c.box(46, 282, 378, 64, "Untrusted Input Parsing & Tokenization", [
        "• Runs JSON/HTTP/media parsers & prompt tokenizers",
        "• Non-speculative RV32I/RV64I (zero BTB/cache leaks)",
    ], accent=GREEN)
    c.box(446, 282, 384, 64, "E2E AEAD Crypto & Policy Ratchet", [
        "• Terminates client encryption inside blast chamber",
        "• Enforces CapLattice weaken-only before XL dispatch",
    ], accent=CYAN)
    c.box(852, 282, 382, 64, "Sub-Microsecond Dispose (< 0.5 us @ 1 GHz)", [
        "• 64 KiB bank-parallel scrub completes in < 500 ns",
        "• Constant-time scalar idioms / optional padded tariff",
    ], accent=AMBER)

    # Bottom Row: Chamber A | Shared Compute Fabric | Chamber B
    c.panel(28, 384, 382, 330, "CHAMBER A (ISOLATED SRAM ARENA)", accent=CYAN)
    c.box(44, 424, 350, 86, "Guest Arena A + Dirty-Page Bitmap", [
        "• Physically isolated banked SRAM group",
        "• Hardware dirty-page tracker (clean_intact_a)",
        "• Phase: ZEROIZING (hidden behind B run!)",
        "• Zero shared state with Chamber B",
    ], accent=CYAN)
    c.box(44, 524, 350, 90, "Constant-Window Padded Scrub FSM A", [
        "• Always runs full fixed window (pad_rem_a >= dirty_a)",
        "• Closes dirty-page timing side channel!",
        "• Z3 proved: padded_scrub_noninterfering(d1, d2)",
        "• Asserts zv_a = 1 -> enables Ratify A",
    ], accent=AMBER)
    c.badge(56, 632, "NoResidualStateA: PROVED", accent=GREEN, w=164)
    c.badge(228, 632, "RatifyAfterZeroizeA", accent=GREEN, w=156)
    c.text(219, 692, "Single-flight isolation · ZeroizeCompletesA (LTL)", size=10, color=MUTED, anchor="middle", mono=True)

    # Center: Shared Compute Fabric
    c.panel(434, 384, 412, 330, "SHARED STATELESS COMPUTE FABRIC", accent=GREEN)
    c.box(450, 424, 380, 74, "Hardware Fabric Arbiter (ComputeFabricMutex)", [
        "• Strict mutual exclusion: !(Run_A && Run_B)",
        "• Owner token: OwnerNone | OwnerA | OwnerB",
        "• Zero-cycle handoff when active chamber hits DONE",
    ], accent=GREEN)
    c.box(450, 512, 380, 92, "High-Throughput Compute Engines (Shared)", [
        "• XL_SYS Systolic Array + XL_GFX Pinned-FP SIMD",
        "• Pipelined RV32I/RV64I Core + Streaming SHA-256",
        "• Stateless across tenants: accumulators & latches",
        "  cleared in < 10 clocks on every chamber switch",
    ], accent=CYAN)
    c.box(450, 618, 380, 80, "BKART2 Ratify & Attestation Gate", [
        "• Releases Chamber A digest ONLY after zv_a = 1",
        "• Releases Chamber B digest ONLY after zv_b = 1",
        "• Model-checked: 247 states, 0 deadlocks, 11 invariants",
    ], accent=VIOLET, fill=NODE_DEEP)

    # Right: Chamber B
    c.panel(870, 384, 382, 330, "CHAMBER B (ISOLATED SRAM ARENA)", accent=GREEN)
    c.box(886, 424, 350, 86, "Guest Arena B + Dirty-Page Bitmap", [
        "• Physically isolated banked SRAM group",
        "• Hardware dirty-page tracker (clean_intact_b)",
        "• Phase: RUNNING (owns shared fabric!)",
        "• Hides Chamber A's entire dispose window",
    ], accent=GREEN)
    c.box(886, 524, 350, 90, "Constant-Window Padded Scrub FSM B", [
        "• Fixed scrub ceiling independent of dirty_b",
        "• 8x-16x bank-parallel clear on DONE",
        "• Independent clock progress while A executes",
        "• Asserts zv_b = 1 -> enables Ratify B",
    ], accent=AMBER)
    c.badge(898, 632, "NoResidualStateB: PROVED", accent=GREEN, w=164)
    c.badge(1070, 632, "RatifyAfterZeroizeB", accent=GREEN, w=156)
    c.text(1061, 692, "Single-flight isolation · ZeroizeCompletesB (LTL)", size=10, color=MUTED, anchor="middle", mono=True)

    # Arrows
    c.arrow([(640, 204), (640, 244)], color=AMBER, marker="arr-amber", label="ciphertext + CSR", lx=712, ly=236)
    c.arrow([(640, 360), (640, 384)], color=GREEN, marker="arr-green")
    c.arrow([(410, 520), (434, 520)], color=AMBER, marker="arr-amber", dash="4,3")
    c.arrow([(870, 520), (846, 520)], color=GREEN, marker="arr-green", sw=2.6)

    return c.to_svg()


# =============================================================================
# 4. Scaled 400 mm^2 @ 5 nm K=8 Rotating-Pool Silicon Die Floorplan
# =============================================================================
def build_reticle_die() -> str:
    c = SvgCanvas(
        1280,
        760,
        "CRUCIBLE ACCELERATOR DIE FLOORPLAN (400 mm² @ 5 nm · K=8 POOL)",
        "Eliminates the 50% naive 2x ping-pong SRAM tax: 12.5% dynamic scrub overhead + signed RO weight SRAM + explicit HBM3e TCB boundary",
    )
    c.badge(842, 21, "512 PEAK INT8 TOPS", accent=GREEN, w=154)
    c.badge(1006, 21, "140 / 160 MiB USABLE SRAM", accent=CYAN, w=246)

    # Outer Silicon Die Package Border
    c.rect(28, 84, 1224, 650, fill=BG_DARK, stroke=CYAN, sw=2.2, rx=12)
    c.text(44, 106, "SILICON DIE BOUNDARY — 20 mm x 20 mm (400 mm², 5 nm) · ~160 MiB ON-DIE SRAM · 16 x (128x128) XL_SYS TILES", size=11, color=CYAN, weight="700", mono=True)

    # Top I/O & Control Strip
    c.panel(44, 120, 1192, 92, "TOP PERIMETER: HOST PCIe GEN5 / CXL + 4x 64 KiB MICRO-CHAMBERS + ATTESTATION ROOT (~64 mm² / 16%)", accent=BLUE)
    c.box(60, 156, 260, 44, "PCIe Gen5 x16 / Async CSR", ["Non-blocking Poll/IRQ + IOMMU"], accent=BLUE, body_size=9.6)
    c.box(336, 156, 300, 44, "4x 64 KiB RV32I/RV64I Micro-Chambers", ["Parsers · E2E AEAD · Policy (<0.5 us scrub)"], accent=GREEN, body_size=9.6)
    c.box(652, 156, 276, 44, "Streaming SHA-256 + Root Key", ["Hardware BKART2 seal + RoT attestation"], accent=CYAN, body_size=9.6)
    c.box(944, 156, 276, 44, "Global Constant-Window Arbiter", ["Enforces timing-non-interfering scrub"], accent=AMBER, body_size=9.6)

    # Left-Center: Shared Compute Fabric (16 XL_SYS + XL_GFX tiles)
    c.panel(44, 228, 454, 372, "SHARED COMPUTE FABRIC (~96 mm² / 24%)", accent=GREEN)
    c.text(60, 274, "16 x XL_SYS (128x128 INT8 MAC @ 1 GHz = 512 TOPS)", size=10.5, color=GREEN, weight="700", mono=True)
    for r in range(4):
        for col in range(4):
            tx = 60 + col * 106
            ty = 288 + r * 54
            c.rect(tx, ty, 96, 44, fill=NODE, stroke=GREEN, sw=1.2, rx=5)
            c.text(tx + 48, ty + 19, f"XL_SYS #{r*4 + col}", size=9.8, color=INK, weight="700", anchor="middle", mono=True)
            c.text(tx + 48, ty + 35, "128x128 INT8", size=8.8, color=GREEN, anchor="middle", mono=True)
    c.box(60, 514, 422, 72, "Interleaved XL_GFX Pinned-FP Vector Units", [
        "• 4x 16-lane binary32 RNE units (dot4 / madd4 / mat4 / cosine)",
        "• Stateless across chambers: all tile/pipeline flops cleared in < 10 clocks",
    ], accent=VIOLET)

    # Middle Vertical Strip: K=8 Non-Blocking Bank Crossbar
    c.rect(510, 228, 66, 372, fill=NODE_DEEP, stroke=AMBER, sw=1.6, rx=8)
    c.text(543, 385, "K=8", size=12, color=AMBER, weight="700", anchor="middle", mono=True)
    c.text(543, 405, "BANK", size=11, color=AMBER, weight="700", anchor="middle", mono=True)
    c.text(543, 423, "XBAR", size=11, color=AMBER, weight="700", anchor="middle", mono=True)
    c.text(543, 448, "(~4%", size=9.5, color=MUTED, anchor="middle", mono=True)
    c.text(543, 462, "area)", size=9.5, color=MUTED, anchor="middle", mono=True)

    # Right Half: On-Die SRAM (Signed RO Weights + K=8 Rotating Pool)
    c.panel(588, 228, 648, 372, "ON-DIE BANKED SRAM — 160 MiB (~224 mm² / 56% OF DIE)", accent=CYAN)

    # Signed RO Weight Partition (40% = 64 MiB)
    c.box(604, 268, 616, 86, "SIGNED READ-ONLY WEIGHT PARTITION — 64 MiB (40% OF SRAM · NOT SCRUBBED!)", [
        "• Model weights / static high-dim embedding projections loaded & SHA-256 hash-verified once at boot",
        "• Strictly read-only to all chambers -> zero cross-tenant write channel, zero reload tax between runs",
        "• Eliminates weight-zeroize bottleneck on LLM prefill, batched GEMM, and dense vector workloads",
    ], accent=VIOLET, fill=NODE_DEEP)

    # K=8 Rotating Dynamic Pool (60% = 96 MiB -> 7 active = 84 MiB, 1 scrub = 12 MiB)
    c.text(606, 376, "K=8 ROTATING EPHEMERAL CHAMBER POOL — 96 MiB (7 ACTIVE = 84 MiB · 1 SCRUBBING = 12 MiB)", size=10.2, color=CYAN, weight="700", mono=True)
    for b in range(8):
        col = b % 4
        row = b // 4
        bx = 604 + col * 156
        by = 388 + row * 98
        is_scrub = b == 7
        accent = AMBER if is_scrub else CYAN
        fill = "#332610" if is_scrub else NODE
        c.rect(bx, by, 146, 86, fill=fill, stroke=accent, sw=1.8 if is_scrub else 1.3, rx=6)
        c.text(bx + 73, by + 22, f"BANK GROUP B{b}", size=10.5, color=INK, weight="700", anchor="middle", mono=True)
        c.text(bx + 73, by + 40, "12 MiB (8x banks)", size=9.5, color=BODY, anchor="middle", mono=True)
        if is_scrub:
            c.text(bx + 73, by + 58, "SCRUBBING (12.5%)", size=9.5, color=AMBER, weight="700", anchor="middle", mono=True)
            c.text(bx + 73, by + 74, "const-win: ~196 us", size=9, color=AMBER, anchor="middle", mono=True)
        else:
            c.text(bx + 73, by + 58, "ACTIVE CHAMBER", size=9.5, color=GREEN, weight="700", anchor="middle", mono=True)
            c.text(bx + 73, by + 74, "Base+Bound + DirtyBM", size=8.8, color=MUTED, anchor="middle", mono=True)

    # Bottom Strip: Optional Off-Chip HBM3e AEAD Boundary (Honest TCB warning!)
    c.panel(44, 616, 1192, 102, "BOTTOM PERIMETER: OPTIONAL AEAD-ENCRYPTED HBM3e CONTROLLERS (WIDENED TCB FOR TRAINING / LONG KV-CACHE)", accent=MAGENTA, dash="7,4")
    c.box(60, 652, 560, 54, "Pure On-Die Blast Chamber Mode (Minimal TCB — Recommended)", [
        "• LLM Prefill / Batched GEMM / High-Dim Math / Parsers run 100% inside on-die SRAM (zero HBM TCB)",
    ], accent=GREEN)
    c.box(636, 652, 584, 54, "Epoch/Session-Scoped HBM3e Mode (Explicitly Widened TCB)", [
        "• Training Adam state & multi-GB KV cache stream via inline AEAD + Merkle root (not per-step zeroized)",
    ], accent=MAGENTA, fill=NODE_DEEP)

    # Crossbar arrows
    c.arrow([(498, 414), (510, 414)], color=GREEN, marker="arr-green")
    c.arrow([(576, 414), (588, 414)], color=CYAN, marker="arr-cyan")
    c.arrow([(576, 310), (588, 310)], color=VIOLET, marker="arr-violet")

    return c.to_svg()


FIGURES = [
    ("cpu-layout-pipelined-core", build_pipelined_core),
    ("cpu-layout-xl-compute-tile", build_xl_compute_tile),
    ("cpu-layout-dual-chamber-soc", build_dual_chamber_soc),
    ("cpu-layout-reticle-die", build_reticle_die),
]


def _rasterize_svg_to_png(svg_path: Path, png_path: Path) -> None:
    # Prefer resvg_py if running inside .venv-docs, else fall back to rsvg-convert (2x HiDPI).
    try:
        import resvg_py  # type: ignore

        png_bytes = resvg_py.svg_to_bytes(svg_path=str(svg_path), zoom=2)
        png_path.write_bytes(png_bytes)
        return
    except ImportError:
        pass

    rsvg = shutil.which("rsvg-convert")
    if not rsvg:
        raise RuntimeError("Neither resvg_py nor rsvg-convert is available to rasterize PNG")
    subprocess.check_call([rsvg, "-z", "2", "-o", str(png_path), str(svg_path)])


def render_all_cpu_layouts(out_dir: Path) -> list[tuple[Path, Path]]:
    out_dir.mkdir(parents=True, exist_ok=True)
    written: list[tuple[Path, Path]] = []
    for stem, builder in FIGURES:
        svg_path = out_dir / f"{stem}.svg"
        png_path = out_dir / f"{stem}.png"
        svg_text = builder()
        ET.fromstring(svg_text)  # validate well-formed XML
        svg_path.write_text(svg_text, encoding="utf-8")
        _rasterize_svg_to_png(svg_path, png_path)
        data = png_path.read_bytes()
        if not data.startswith(b"\x89PNG\r\n\x1a\n"):
            raise RuntimeError(f"Invalid PNG magic: {png_path}")
        written.append((svg_path, png_path))
    return written


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[2]
    examples = root / "docs" / "assets" / "examples"
    outputs = render_all_cpu_layouts(examples)
    for sp, pp in outputs:
        print(f"Wrote {sp.relative_to(root)} ({sp.stat().st_size} B) + {pp.relative_to(root)} ({pp.stat().st_size} B)")

"""Target sealed BilISA microarchitecture (TARGET MODEL, not shipped RTL).

Sources: `docs/adr/0002-architectural-time-tariff.md`,
`docs/research/2026-11-30-bilisa-crucible-isa-microarch.md`,
`docs/roadmap/3a-bilisa-crucible-evolution.md` (M4 RTL sim, M5 FPGA, M7 ASIC-class).
Domain pattern: computer_science pipeline datapath (cf. 06_cpu_pipeline_hazards) + semiconductor
time-domain separation (cf. 11_clock_domains_and_cdc), cyber_slate theme.
"""
from __future__ import annotations

from diagrams_as_code import Diagram
from diagrams_as_code.output import render_all

from ._bilisa_style import AMBER, CYAN, DEEP, GREEN, MAGENTA, MUTED, THEME, node, note, panel

STAGES = [
    "**IF**\nfetch at PC\n(PcOob check)",
    "**ID**\ndecode, strict\n(IllegalOpcode)",
    "**EX**\nALU, branch,\nXL decode",
    "**MEM**\nld/st to\nbase+bound SRAM",
    "**WB / commit**\nregister write,\nin-order retire",
]


def diagram() -> Diagram:
    with Diagram("BilISA target microarchitecture (model, not shipped RTL)", theme=THEME) as diag:
        node(
            diag,
            "**TARGET MODEL, not shipped RTL.** Derived from ADR-0002 + 3A research; RTL sim (M4), FPGA (M5) and "
            "ASIC-class (M7) are future milestones. Reference body today: the BilVm interpreter.",
            1150,
            48,
            x=40,
            y=24,
            accent=AMBER,
            dash="6,4",
            font_size=12,
        )

        # ---- in-order core ------------------------------------------------------------
        core = panel(diag, "In-order, non-speculative scalar core (stage depth illustrative)", 40, 100, 1150, 200, accent=CYAN)
        stage_nodes = []
        for i, label in enumerate(STAGES):
            stage_nodes.append(node(diag, label, 140, 76, parent=core, dx=20 + i * 170, dy=48, accent=CYAN, font_size=11))
        for a, b in zip(stage_nodes, stage_nodes[1:]):
            a.anchor("right", 0.5) >> diag.edge(routing="direct", width=1.4) >> b.anchor("left", 0.5)
        retire = node(
            diag,
            "**Retire-time accounting**\nsole writer of cycles, mem_high_water,\nout_bytes, caps (never at fetch)",
            230,
            76,
            parent=core,
            dx=900,
            dy=48,
            accent=GREEN,
            font_size=11,
        )
        stage_nodes[4].anchor("right", 0.5) >> diag.edge("retire", routing="direct", width=1.6, color=GREEN) >> retire.anchor("left", 0.5)
        node(
            diag,
            "**By design: none of**\ncache · MMU/TLB · branch predictor · OoO\n(OoO only M7+, own path tag)",
            230,
            56,
            parent=core,
            dx=900,
            dy=134,
            accent=MAGENTA,
            dash="6,4",
            font_size=11,
        )
        note(diag, "per-insn tariff order (every body): charge -> cap >= Compute -> fetch -> decode -> execute", 60, 244, size=11)
        note(diag, "faulting insns still pay the charge · V1 tariff = flat 1/insn · non-flat XL cost = new tariff_id", 60, 262, size=11)

        # ---- row 2: dispose | memory | XL engines ----------------------------------------
        disp = panel(diag, "Dispose (Crucible)", 40, 330, 370, 200, accent=MAGENTA)
        micro = node(
            diag,
            "**MICRORESET**\nreset every non-architectural flop\n(research: < 1% perf cost)",
            330,
            70,
            parent=disp,
            dx=20,
            dy=48,
            accent=MAGENTA,
        )
        zero = node(
            diag,
            "**Zeroize**\nper-page dirty bits (<= 256 pages),\nbank-parallel clear · ZERO_VERIFIED\nmust cover non-architectural state",
            330,
            86,
            parent=disp,
            dx=20,
            dy=128,
            accent=MAGENTA,
        )

        memp = panel(diag, "Guest memory", 430, 330, 420, 200, accent=CYAN)
        sram = node(
            diag,
            "**Base + bound on-die SRAM/BRAM**\nOOB: one adder + one comparator\nhigh-water: one max-register\nbanked for XL bandwidth: conflicts\nadd latency, never tariff cycles",
            380,
            130,
            parent=memp,
            dx=20,
            dy=48,
            accent=CYAN,
        )
        note(diag, "no MMU, no TLB, no cache: 1 MiB linear LE arena", 450, 512, size=11)

        xlp = panel(diag, "Post-commit XL engines", 870, 330, 320, 200, accent=GREEN)
        gfxe = node(
            diag,
            "**XL_GFX engine**\nvec4 f32 lanes; pinned RNE,\nno FMA contraction",
            280,
            62,
            parent=xlp,
            dx=20,
            dy=48,
            accent=GREEN,
            font_size=11,
        )
        syse = node(
            diag,
            "**XL_SYS tile**\ninteger MAC array sketch\n(V1: scalar wrapping u32 stub)",
            280,
            62,
            parent=xlp,
            dx=20,
            dy=120,
            accent=GREEN,
            font_size=11,
        )

        stage_nodes[3].anchor("bottom", 0.5) >> diag.edge("ld / st", routing="direct", width=1.4) >> sram.anchor("top", 0.55)
        retire.anchor("bottom", 0.5) >> diag.edge("issue at commit", routing="direct", width=1.4, color=GREEN) >> xlp.anchor("top", 0.7)
        gfxe.anchor("left", 0.5) >> diag.edge("lanes", routing="direct", width=1.2, color=GREEN) >> sram.anchor("right", 0.3)
        syse.anchor("left", 0.5) >> diag.edge("tile I/O", routing="direct", width=1.2, color=GREEN) >> sram.anchor("right", 0.8)
        zero.anchor("right", 0.5) >> diag.edge("clear", routing="direct", width=1.2, style="dashed", color=MAGENTA) >> sram.anchor("left", 0.8)
        micro.anchor("top", 0.08) >> diag.edge(routing="direct", width=1.2, style="dashed", color=MAGENTA) >> core.anchor("bottom", 0.04)

        # ---- row 3: architectural vs physical time -----------------------------------------
        time_p = panel(diag, "Architectural time is not physical time (ADR-0002)", 40, 560, 1150, 150, accent=AMBER)
        phys = node(
            diag,
            "**Wall clock (physical)**\nstalls, bank conflicts, array width,\nzeroize bandwidth, clock frequency",
            300,
            80,
            parent=time_p,
            dx=20,
            dy=48,
            accent=MUTED,
            fill=DEEP,
            dash="2,4",
        )
        tariff = node(
            diag,
            "**Tariff cycles (architectural)**\ncounted at retire from the instruction\nstream + descriptor shapes only",
            340,
            80,
            parent=time_p,
            dx=400,
            dy=48,
            accent=AMBER,
        )
        digest = node(
            diag,
            "**Sealed digests**\nexit, cycles, out, code_digest,\nout_digest -> artifact_digest",
            310,
            80,
            parent=time_p,
            dx=820,
            dy=48,
            accent=GREEN,
        )
        phys.anchor("right", 0.5) >> diag.edge("decoupled", routing="direct", width=1.2, style="dashed", color=MAGENTA) >> tariff.anchor("left", 0.5)
        tariff.anchor("right", 0.5) >> diag.edge("feeds", routing="direct", width=1.6, color=GREEN) >> digest.anchor("left", 0.5)

        diag.caption(
            "Pipelining, banking and array width may speed up wall time; they must never change cycles, out or digests",
            small_caps=True,
        )
    return diag


def render(out_dir, stem: str = "bilisa-microarchitecture") -> dict:
    return render_all(diagram(), out_dir, stem, formats=("svg", "png"))

"""BilVm machine model: architectural state, budget/cap accounting, XL tile state, Crucible lifecycle.

Facts: `bilkrnl-core/src/bilisa/mod.rs`, `docs/isa/bilisa-rv32i.md` §2–§3, `xl-gfx.md`, `xl-sys.md`.
Domain pattern: computer_science CPU datapath (cf. 06_cpu_pipeline_hazards), cyber_slate theme.
"""
from __future__ import annotations

from diagrams_as_code import Diagram
from diagrams_as_code.output import render_all

from ._bilisa_style import AMBER, CYAN, GREEN, MAGENTA, THEME, node, note, panel


def diagram() -> Diagram:
    with Diagram("BilISA CPU model: BilVm V1 (RV32I + XL customs)", theme=THEME) as diag:
        # ---- architectural state ------------------------------------------------
        arch = panel(diag, "Architectural state", 40, 50, 560, 290)
        regs = node(diag, "**x0-x31**\nu32 GPRs · x0 hard-wired 0", 260, 58, parent=arch, dx=20, dy=48)
        pc = node(diag, "**PC** (u32)\n4-byte aligned fetch, LE", 240, 58, parent=arch, dx=300, dy=48)
        mem = node(
            diag,
            "**Guest RAM** · linear little-endian byte array\n"
            "max_mem_pages x 4 KiB, hard cap 256 pages = 1 MiB\n"
            "code + data share one arena · misaligned OK · OOB = MemOob",
            520,
            86,
            parent=arch,
            dx=20,
            dy=150,
            accent=CYAN,
        )
        note(diag, "high-water = highest touched page + 1 (first and last byte of every access)", 60, 318, size=11)

        # ---- accounting / policy -------------------------------------------------
        acct = panel(diag, "Accounting + policy (Crucible)", 640, 50, 520, 290, accent=AMBER)
        account = node(
            diag,
            "**BudgetAccount**\ncycles u64 · out_bytes u32\nmem_high_water_pages u16",
            240,
            80,
            parent=acct,
            dx=20,
            dy=48,
            accent=AMBER,
        )
        budget = node(
            diag,
            "**ResourceBudget**\nmax_cycles · max_out_bytes\nmax_mem_pages",
            240,
            80,
            parent=acct,
            dx=260,
            dy=48,
            accent=AMBER,
        )
        caps = node(
            diag,
            "**Cap poset** (weaken-only)\nNone < Compute < IoOutBounded\ngates every step: needs >= Compute\nbilisa/2: bil.weaken (custom-3)",
            240,
            96,
            parent=acct,
            dx=20,
            dy=150,
            accent=AMBER,
        )
        out = node(
            diag,
            "**out** bounded byte FIFO\nwriters: bil.out / bil.out_buf\n(bilisa/2 custom-3) · sys.drain_acc\n(needs IoOutBounded)",
            240,
            96,
            parent=acct,
            dx=260,
            dy=150,
            accent=AMBER,
        )
        note(diag, "tariff: flat 1 cycle/insn, charged first (ADR-0002)", 660, 318, size=11)

        # ---- XL customs ----------------------------------------------------------
        xl = panel(diag, "XL custom state", 40, 380, 560, 190, accent=MAGENTA)
        gfx = node(
            diag,
            "**XL_GFX** (custom-0)\nstateless: 16 B descriptors\ndot4 · madd4 · pack_rgba8",
            250,
            84,
            parent=xl,
            dx=20,
            dy=48,
            accent=MAGENTA,
        )
        tile = node(
            diag,
            "**xl_sys tile** (custom-2)\nM,N,K u16 · accum_w=32 · a_base u32\npulse_ctr u64 · acc wrapping u32",
            250,
            84,
            parent=xl,
            dx=290,
            dy=48,
            accent=MAGENTA,
        )
        note(diag, "all XL pointers are u32 arena offsets, never host pointers", 60, 552, size=11)

        # ---- Crucible lifecycle ---------------------------------------------------
        life = panel(diag, "Crucible trust order", 640, 380, 520, 190, accent=GREEN)
        steps = [
            ("**1 load**", "image + budget\n+ caps ceiling"),
            ("**2 run**", "step until Halt,\nfault or budget"),
            ("**3 dispose**", "zeroize mem, out,\nx, pc, caps, tile"),
            ("**4 ratify**", "chamber_ratify\n-> artifact_digest"),
        ]
        boxes = []
        for i, (head, body) in enumerate(steps):
            boxes.append(
                node(diag, f"{head}\n{body}", 114, 84, parent=life, dx=16 + i * 125, dy=48, font_size=11)
            )
        for a, b in zip(boxes, boxes[1:]):
            a.anchor("right", 0.5) >> diag.edge(routing="direct", width=1.6) >> b.anchor("left", 0.5)
        note(diag, "never trust-on-halt: ratify only sees the disposed result", 660, 552, size=11)

        # ---- data / control flow --------------------------------------------------
        pc.anchor("bottom", 0.5) >> diag.edge("fetch", routing="orthogonal", width=1.4) >> mem.anchor("top", 0.8)
        regs.anchor("bottom", 0.5) >> diag.edge("ld / st", routing="orthogonal", width=1.4) >> mem.anchor("top", 0.2)
        mem.anchor("right", 0.5) >> diag.edge(
            "note_addr", routing="orthogonal", width=1.2, style="dashed", color=AMBER
        ) >> account.anchor("left", 0.8)
        gfx.anchor("top", 0.5) >> diag.edge("desc + lanes", routing="direct", width=1.2, color=MAGENTA) >> mem.anchor("bottom", 0.24)
        diag.connect(
            tile.anchor("top", 0.5),
            out.anchor("bottom", 0.9),
            label="drain_acc",
            via=[(455, 360), (1116, 360)],
            width=1.2,
            color=MAGENTA,
        )

        diag.caption(
            "Sequential commit, no speculation · cycles = architectural tariff, not wall clock · digests tagged PATH_TAG=bilisa",
            small_caps=True,
        )
    return diag


def render(out_dir, stem: str = "bilisa-cpu-model") -> dict:
    return render_all(diagram(), out_dir, stem, formats=("svg", "png"))

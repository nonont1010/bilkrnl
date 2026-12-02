"""BilISA system architecture: monitor, PolicyStore, BilVm, chamber_ratify, digests, SoftISA sibling path.

Facts: `kernel/src/cli.rs` (`do_bilisa`), `bilkrnl-core/src/{policy_store,chamber,enclave}.rs`,
`docs/isa/PARITY.md`. The BilISA kernel path runs `BilVm` then `zeroize()`; it does not use
`EnclaveSlot` yet (3A M2).
"""
from __future__ import annotations

from diagrams_as_code import Diagram
from diagrams_as_code.output import render_all

from ._bilisa_style import AMBER, CYAN, DEEP, GREEN, MAGENTA, MUTED, THEME, node, note, panel


def diagram() -> Diagram:
    with Diagram("BilISA architecture: monitor to ratified digest", theme=THEME) as diag:
        # ---- platform ---------------------------------------------------------------
        plat = panel(diag, "Platform", 40, 50, 230, 320, accent=MUTED)
        uefi = node(diag, "**UEFI firmware**\nAAVMF (aarch64 virt)\nloads BOOTAA64.EFI", 190, 80, parent=plat, dx=20, dy=48, accent=MUTED)
        mon = node(
            diag,
            "**bilkrnl monitor**\nserial CLI (kernel/src/cli.rs)\njobs: bilisa_addi42\nbilisa_pack8 · bilisa_dotpack",
            190,
            110,
            parent=plat,
            dx=20,
            dy=170,
            accent=GREEN,
        )
        uefi.anchor("bottom", 0.5) >> diag.edge("boot", routing="direct", width=1.4) >> mon.anchor("top", 0.5)

        # ---- job inputs -----------------------------------------------------------------
        inputs = panel(diag, "Sealed inputs (TCB, bilkrnl-core)", 310, 50, 250, 320, accent=AMBER)
        image = node(
            diag,
            "**Sealed image**\nfixture_*_ebreak()\ncode bytes + entry\n(4-byte aligned)",
            210,
            92,
            parent=inputs,
            dx=20,
            dy=48,
            accent=AMBER,
        )
        policy = node(
            diag,
            "**PolicyStore**\nnamed RatifySpec registry\npolicy_digest (BKPOL1)\nlookup(job)",
            210,
            92,
            parent=inputs,
            dx=20,
            dy=190,
            accent=AMBER,
        )
        mon.anchor("right", 0.25) >> diag.edge("image", routing="orthogonal", width=1.4) >> image.anchor("left", 0.5)
        mon.anchor("right", 0.8) >> diag.edge("lookup", routing="orthogonal", width=1.4) >> policy.anchor("left", 0.5)

        # ---- body ----------------------------------------------------------------------
        body = panel(diag, "BilISA body: PATH_TAG=bilisa", 600, 50, 250, 320, accent=CYAN)
        vm = node(
            diag,
            "**BilVm::new + run()**\nRV32I + XL_GFX + XL_SYS\nbudget (cycles, out, pages)\ncaps = Compute",
            210,
            110,
            parent=body,
            dx=20,
            dy=48,
            accent=CYAN,
        )
        zero = node(
            diag,
            "**BilVm::zeroize()**\ndispose before ratify:\nmem, out, regs, pc, caps,\naccount, xl_sys tile",
            210,
            100,
            parent=body,
            dx=20,
            dy=190,
            accent=CYAN,
        )
        image.anchor("right", 0.5) >> diag.edge("load", routing="direct", width=1.4) >> vm.anchor("left", 0.35)
        vm.anchor("bottom", 0.5) >> diag.edge("EnclaveResult", routing="direct", width=1.4) >> zero.anchor("top", 0.5)

        # ---- ratify ---------------------------------------------------------------------
        rat = panel(diag, "Ratify + digests", 890, 50, 300, 320, accent=GREEN)
        chamber = node(
            diag,
            "**chamber_ratify**\nRatifySpec: allowed exits, cycle/out\nceilings, caps ceiling, OutPred\n(ExactBytes demos)",
            260,
            92,
            parent=rat,
            dx=20,
            dy=48,
        )
        digests = node(
            diag,
            "**Digests (SHA-256)**\ncode_digest = code bytes only\nout_digest · artifact_digest\n(exit, cycles, out, digests)",
            260,
            86,
            parent=rat,
            dx=20,
            dy=150,
        )
        result = node(
            diag,
            "**RATIFIED / Reject**\nAttestationLog record: image,\npolicy, artifact digest",
            260,
            66,
            parent=rat,
            dx=20,
            dy=246,
        )
        zero.anchor("right", 0.5) >> diag.edge("disposed result", routing="orthogonal", width=1.4) >> chamber.anchor("left", 0.5)
        chamber.anchor("bottom", 0.5) >> diag.edge(routing="direct", width=1.4) >> digests.anchor("top", 0.5)
        digests.anchor("bottom", 0.5) >> diag.edge(routing="direct", width=1.4) >> result.anchor("top", 0.5)
        diag.connect(
            policy.anchor("bottom", 0.5),
            chamber.anchor("right", 0.5),
            label="RatifySpec",
            via=[(435, 392), (1210, 392), (1210, 142)],
            width=1.2,
            style="dashed",
            color=AMBER,
        )

        # ---- sibling path ---------------------------------------------------------------
        soft = panel(diag, "SoftISA sibling path (sealed default, PATH softisa)", 40, 430, 1150, 140, accent=MAGENTA)
        sv = node(diag, "**SoftISA body**\nVm::step (Rust 1A oracle)\nbil_isa.c (1C), BIL1 image", 300, 70, parent=soft, dx=20, dy=48, accent=MAGENTA)
        es = node(diag, "**EnclaveSlot**\nload / run / dispose\n(single-flight lifecycle)", 300, 70, parent=soft, dx=350, dy=48, accent=MAGENTA)
        node(
            diag,
            "same chamber_ratify, same digest composition;\ngoldens kept apart: softisa/ vs bilisa/ (PARITY.md)",
            430,
            70,
            parent=soft,
            dx=690,
            dy=48,
            accent=MUTED,
            fill=DEEP,
            dash="2,4",
            font_size=11,
        )
        sv.anchor("right", 0.5) >> diag.edge(routing="direct", width=1.4, color=MAGENTA) >> es.anchor("left", 0.5)
        note(diag, "BilISA kernel path today: BilVm -> zeroize -> ratify · M2 adds BilISA EnclaveSlot lifecycle", 60, 405, size=11)

        diag.caption(
            "Dispose before ratify on both paths · no trust-on-halt · SoftISA remains the sealed default",
            small_caps=True,
        )
    return diag


def render(out_dir, stem: str = "bilisa-architecture") -> dict:
    return render_all(diagram(), out_dir, stem, formats=("svg", "png"))

"""BilISA V1 opcode / ISA map: RV32I base, custom-0..3 quadrants, SoftISA vs BilISA path tags.

Facts: `docs/isa/bilisa-rv32i.md` §4–§9, `xl-gfx.md`, `xl-sys.md`, `docs/isa/PARITY.md`.
Domain pattern: computer_science ISA/encoding-space map, cyber_slate theme.
"""
from __future__ import annotations

from diagrams_as_code import Diagram
from diagrams_as_code.output import render_all

from ._bilisa_style import AMBER, CYAN, DEEP, GREEN, MAGENTA, MUTED, THEME, node, note, panel


def diagram() -> Diagram:
    with Diagram("BilISA ISA map: RV32I base + custom-0..3", theme=THEME) as diag:
        # ---- RV32I base -------------------------------------------------------------
        base = panel(diag, "RV32I base (V1, strict decode): major opcode inst[6:0]", 40, 50, 1150, 218, accent=CYAN)
        tiles = [
            "**LUI / AUIPC**\n0x37 · 0x17",
            "**JAL / JALR**\n0x6F · 0x67",
            "**BRANCH**\n0x63\nBEQ BNE BLT\nBGE BLTU BGEU",
            "**LOAD**\n0x03\nLB LH LW\nLBU LHU",
            "**STORE**\n0x23\nSB SH SW",
            "**OP-IMM**\n0x13\nADDI..ANDI\nSLLI SRLI SRAI",
            "**OP (R-type)**\n0x33\nADD SUB SLL SLT\nSLTU XOR SRL SRA\nOR AND",
            "**MISC-MEM / SYSTEM**\n0x0F FENCE (nop)\n0x73 ECALL/EBREAK\n= Halt in V1 stub",
        ]
        for i, label in enumerate(tiles):
            node(diag, label, 130, 100, parent=base, dx=20 + i * 140, dy=46, accent=CYAN, font_size=11)
        node(
            diag,
            "**Everything else = IllegalOpcode** · no M A F D C V · no Zicsr/Zifencei · no RV64/H/B/K/P · "
            "no pause, fence.tso, fence.i · no 16-bit insns",
            1110,
            44,
            parent=base,
            dx=20,
            dy=160,
            accent=MAGENTA,
            dash="6,4",
            font_size=11,
        )

        # ---- custom quadrants -----------------------------------------------------------
        cust = panel(diag, "Custom opcode quadrants (frozen table, bilisa-rv32i.md §7)", 40, 300, 1150, 262, accent=GREEN)
        quads = [
            (
                "**custom-0 · 0x0B**\n**XL_GFX** · LIVE\ndot4 funct7=0000001\nmadd4 funct7=0000010\npack_rgba8 funct7=0000101\nneeds caps >= Compute\nother funct7 -> illegal",
                GREEN,
                None,
            ),
            (
                "**custom-1 · 0x2B**\n**AME collision reserve**\nRESERVED · illegal in V1\ndraft AME also uses 0x2B\nintentionally empty;\nnever XL_GFX overflow",
                AMBER,
                "6,4",
            ),
            (
                "**custom-2 · 0x5B**\n**XL_SYS** · LIVE\ncfg_tile funct7=1000001\npulse_mac funct7=1000100\ndrain_acc funct7=1000101\n(drain needs IoOutBounded)\nother funct7 -> illegal",
                GREEN,
                None,
            ),
            (
                "**custom-3 · 0x7B**\n**Crucible control** · LIVE\nbilisa/2 (`PATH_TAG_V2`)\nbil.weaken funct7=0000001\nbil.out funct7=0000010\nbil.out_buf funct7=0000011\nV1 (`bilisa`): illegal\nother funct7 -> illegal",
                GREEN,
                None,
            ),
        ]
        for i, (label, accent, dash) in enumerate(quads):
            node(diag, label, 268, 150, parent=cust, dx=20 + i * 280, dy=48, accent=accent, dash=dash, font_size=12)
        note(diag, "solid green = decoded (V1 XL + bilisa/2 custom-3) · dashed amber = reserved/empty · V1 custom-3 illegal · all other funct fields: IllegalOpcode", 60, 532, size=11)
        note(diag, "all XL operands are u32 arena offsets (16 B GFX descriptors / 16 B tile cfg); funct3 = 000 for every XL op", 60, 550, size=11)

        # ---- path tags ---------------------------------------------------------------
        paths = panel(diag, "Two bodies, two path tags (digests never alias)", 40, 594, 1150, 150, accent=AMBER)
        soft = node(
            diag,
            "**SoftISA** (sealed default)\nACC u8 · 11 opcodes + Weaken · BIL1 image\ngoldens: softisa/ (softcpu/PARITY.md)",
            400,
            84,
            parent=paths,
            dx=20,
            dy=46,
            accent=AMBER,
        )
        bil = node(
            diag,
            "**BilISA V1** (research Crucible)\nx0-x31 u32 · RV32I + XL customs\nPATH_TAG=bilisa · goldens: bilisa/ (isa/PARITY.md)",
            400,
            84,
            parent=paths,
            dx=730,
            dy=46,
            accent=GREEN,
        )
        node(
            diag,
            "shared framing: code_digest · out_digest · artifact_digest\nsame trust order: load > run > dispose > ratify",
            280,
            84,
            parent=paths,
            dx=435,
            dy=46,
            accent=MUTED,
            fill=DEEP,
            dash="2,4",
            font_size=11,
        )

        diag.caption(
            "Strict decode: undefined encodings are never NOPs · SoftISA stays the sealed default until PARITY-class",
            small_caps=True,
        )
    return diag


def render(out_dir, stem: str = "bilisa-isa-map") -> dict:
    return render_all(diagram(), out_dir, stem, formats=("svg", "png"))

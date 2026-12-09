"""TRON-neon glossy silicon-wafer & golden kernel brand marks for bilkrnl.

Self-contained SVG (no webfonts — GitHub camo / offline safe). Wordmark is a
geometric TRON angular path font. Emblem: a faceted golden-neon compute kernel
mounted inside an octagonal blast-chamber containment ring on a glossy,
iridescent silicon wafer with etched micro-die lithography grid and specular
glass reflection; banner rail encodes isolate -> step -> dispose -> ratify.
"""
from __future__ import annotations

import math
import shutil
import subprocess
from pathlib import Path
from xml.sax.saxutils import escape

# Palette — TRON neon grid + glossy silicon + golden kernel
OBSIDIAN = "#04070f"
SLATE = "#0b1326"
CYAN = "#00e5ff"
SKY = "#38bdf8"
PLASMA = "#0284c7"
AMBER = "#ffb800"
GOLD = "#ffe066"
GOLD_DEEP = "#d97706"
MAGENTA = "#ff2a85"
EMERALD = "#00ff9d"
ICE = "#f0f6fc"
MUTED = "#94a3b8"


# ---------------------------------------------------------------------------
# Geometric retro wordmark (TRON angular capitals)
# Each glyph: list of closed polygons in a 5x7 unit cell.
# ---------------------------------------------------------------------------
_GLYPHS: dict[str, list[list[tuple[float, float]]]] = {
    "b": [
        [(0, 0), (3.2, 0), (4.2, 1), (4.2, 2.6), (3.4, 3.2), (4.2, 3.8), (4.2, 6), (3.2, 7), (0, 7)],
        [(1.2, 1.1), (2.8, 1.1), (3.1, 1.5), (3.1, 2.7), (2.8, 3.1), (1.2, 3.1)],
        [(1.2, 3.9), (2.9, 3.9), (3.2, 4.3), (3.2, 5.7), (2.8, 6.0), (1.2, 6.0)],
    ],
    "i": [
        [(0.8, 0), (3.2, 0), (3.2, 1.1), (2.6, 1.1), (2.6, 5.9), (3.2, 5.9), (3.2, 7), (0.8, 7), (0.8, 5.9), (1.4, 5.9), (1.4, 1.1), (0.8, 1.1)],
    ],
    "l": [
        [(0.5, 0), (2.0, 0), (2.0, 5.7), (3.8, 5.7), (3.8, 7), (0.5, 7)],
    ],
    "k": [
        [(0.3, 0), (1.5, 0), (1.5, 7), (0.3, 7)],
        [(1.5, 3.2), (3.5, 0.2), (4.5, 0.2), (2.3, 3.5)],
        [(1.5, 3.5), (2.3, 3.5), (4.5, 6.8), (3.5, 6.8)],
    ],
    "r": [
        [(0.3, 0), (1.5, 0), (1.5, 7), (0.3, 7)],
        [(1.5, 0), (3.3, 0), (4.2, 0.9), (4.2, 2.6), (3.3, 3.5), (1.5, 3.5)],
        [(1.5, 1.15), (3.0, 1.15), (3.15, 1.4), (3.15, 2.4), (3.0, 2.65), (1.5, 2.65)],
        [(2.2, 3.5), (3.3, 3.5), (4.5, 6.8), (3.3, 6.8)],
    ],
    "n": [
        [(0.3, 0), (1.4, 0), (1.4, 7), (0.3, 7)],
        [(3.4, 0), (4.5, 0), (4.5, 7), (3.4, 7)],
        [(1.4, 0.0), (2.25, 0.0), (3.4, 5.2), (3.4, 7.0), (2.55, 7.0), (1.4, 1.8)],
    ],
}


def _poly(points: list[tuple[float, float]], *, fill: str, opacity: float = 1.0) -> str:
    pts = " ".join(f"{x:.2f},{y:.2f}" for x, y in points)
    op = f' fill-opacity="{opacity}"' if opacity < 1.0 else ""
    return f'<polygon points="{pts}" fill="{fill}"{op}/>'


def wordmark_svg(
    text: str = "bilkrnl",
    *,
    x: float,
    y: float,
    cell_w: float = 62.0,
    cell_h: float = 52.0,
    tracking: float = 12.0,
    fill: str = "url(#wmGrad)",
    glow_id: str = "wmGlow",
) -> tuple[str, float]:
    """Return (svg fragment, total width)."""
    parts: list[str] = [f'<g transform="translate({x:.1f},{y:.1f})" filter="url(#{glow_id})">']
    cursor = 0.0
    for ch in text.lower():
        glyphs = _GLYPHS.get(ch)
        if not glyphs:
            cursor += cell_w * 0.4
            continue
        sx = cell_w / 5.0
        sy = cell_h / 7.0
        parts.append(f'<g transform="translate({cursor:.1f},0) scale({sx:.3f},{sy:.3f})">')
        # For letters with holes ('b', 'r'), paint hole polygons in dark bg so counterforms stay crisp
        for idx, poly in enumerate(glyphs):
            is_hole = (ch == "b" and idx in (1, 2)) or (ch == "r" and idx == 2)
            parts.append(_poly(poly, fill=OBSIDIAN if is_hole else fill))
        parts.append("</g>")
        cursor += cell_w + tracking
    parts.append("</g>")
    total_w = cursor - tracking
    bar_y = y + cell_h + 10
    parts.append(
        f'<rect x="{x:.1f}" y="{bar_y:.1f}" width="{total_w:.1f}" height="2.6" '
        f'fill="url(#railGrad)" filter="url(#{glow_id})"/>'
    )
    parts.append(
        f'<rect x="{x:.1f}" y="{bar_y + 5.5:.1f}" width="{total_w * 0.44:.1f}" height="1.6" '
        f'fill="{MAGENTA}" opacity="0.8"/>'
    )
    return "\n".join(parts), total_w


def _defs() -> str:
    return f"""
  <defs>
    <linearGradient id="bgGrad" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#03060d"/>
      <stop offset="52%" stop-color="#071022"/>
      <stop offset="100%" stop-color="#050b18"/>
    </linearGradient>

    <radialGradient id="ambientHalo" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="{CYAN}" stop-opacity="0.32"/>
      <stop offset="55%" stop-color="#1d4ed8" stop-opacity="0.12"/>
      <stop offset="100%" stop-color="{OBSIDIAN}" stop-opacity="0"/>
    </radialGradient>

    <!-- Glossy iridescent silicon wafer base -->
    <linearGradient id="waferBase" x1="12%" y1="8%" x2="88%" y2="92%">
      <stop offset="0%" stop-color="#1e3a5f"/>
      <stop offset="22%" stop-color="#0f1d36"/>
      <stop offset="46%" stop-color="#1b4d78"/>
      <stop offset="68%" stop-color="#0b1528"/>
      <stop offset="86%" stop-color="#183b66"/>
      <stop offset="100%" stop-color="#080f1f"/>
    </linearGradient>

    <!-- Rainbow-cyan semiconductor thin-film sheen -->
    <linearGradient id="waferSheen" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#ffffff" stop-opacity="0.0"/>
      <stop offset="28%" stop-color="{CYAN}" stop-opacity="0.16"/>
      <stop offset="44%" stop-color="#a78bfa" stop-opacity="0.14"/>
      <stop offset="54%" stop-color="{EMERALD}" stop-opacity="0.18"/>
      <stop offset="70%" stop-color="{MAGENTA}" stop-opacity="0.09"/>
      <stop offset="100%" stop-color="#ffffff" stop-opacity="0.0"/>
    </linearGradient>

    <!-- Diagonal mirror-gloss glass reflection streak -->
    <linearGradient id="waferGloss" x1="15%" y1="0%" x2="85%" y2="100%">
      <stop offset="0%" stop-color="#ffffff" stop-opacity="0.46"/>
      <stop offset="32%" stop-color="#d8f8ff" stop-opacity="0.16"/>
      <stop offset="55%" stop-color="{CYAN}" stop-opacity="0.02"/>
      <stop offset="100%" stop-color="#ffffff" stop-opacity="0.0"/>
    </linearGradient>

    <!-- Crisp bevel rim gradient -->
    <linearGradient id="waferRim" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#a5f3fc"/>
      <stop offset="35%" stop-color="{CYAN}"/>
      <stop offset="70%" stop-color="#3b82f6"/>
      <stop offset="100%" stop-color="{EMERALD}"/>
    </linearGradient>

    <!-- Faceted golden-neon kernel gradients -->
    <linearGradient id="kernelCore" x1="20%" y1="5%" x2="80%" y2="95%">
      <stop offset="0%" stop-color="#fff7cc"/>
      <stop offset="28%" stop-color="{GOLD}"/>
      <stop offset="65%" stop-color="{AMBER}"/>
      <stop offset="100%" stop-color="{GOLD_DEEP}"/>
    </linearGradient>
    <linearGradient id="kernelFacetL" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#ffffff" stop-opacity="0.72"/>
      <stop offset="55%" stop-color="{GOLD}" stop-opacity="0.22"/>
      <stop offset="100%" stop-color="{AMBER}" stop-opacity="0.0"/>
    </linearGradient>
    <linearGradient id="kernelFacetR" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="{GOLD_DEEP}" stop-opacity="0.1"/>
      <stop offset="100%" stop-color="#7c2d12" stop-opacity="0.58"/>
    </linearGradient>

    <!-- Wordmark & rail gradients -->
    <linearGradient id="wmGrad" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#e0faff"/>
      <stop offset="45%" stop-color="{CYAN}"/>
      <stop offset="100%" stop-color="{SKY}"/>
    </linearGradient>
    <linearGradient id="railGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{CYAN}"/>
      <stop offset="50%" stop-color="{EMERALD}"/>
      <stop offset="100%" stop-color="{AMBER}"/>
    </linearGradient>

    <pattern id="tronGrid" width="32" height="32" patternUnits="userSpaceOnUse">
      <path d="M 32 0 L 0 0 0 32" fill="none" stroke="{CYAN}" stroke-opacity="0.075" stroke-width="0.9"/>
    </pattern>

    <filter id="wmGlow" x="-15%" y="-25%" width="130%" height="150%">
      <feGaussianBlur stdDeviation="2.4" result="b"/>
      <feMerge>
        <feMergeNode in="b"/>
        <feMergeNode in="SourceGraphic"/>
      </feMerge>
    </filter>
    <filter id="neonGlow" x="-30%" y="-30%" width="160%" height="160%">
      <feGaussianBlur stdDeviation="4.0" result="b"/>
      <feMerge>
        <feMergeNode in="b"/>
        <feMergeNode in="SourceGraphic"/>
      </feMerge>
    </filter>
    <filter id="kernelGlow" x="-35%" y="-35%" width="170%" height="170%">
      <feGaussianBlur stdDeviation="6.0" result="b"/>
      <feMerge>
        <feMergeNode in="b"/>
        <feMergeNode in="SourceGraphic"/>
      </feMerge>
    </filter>
  </defs>
"""


def _svg_doc(w: int, h: int, body: str, *, title: str) -> str:
    return (
        f'<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img">\n'
        f"  <title>{escape(title)}</title>\n"
        f"{_defs()}\n"
        f'  <rect width="{w}" height="{h}" fill="url(#bgGrad)"/>\n'
        f'  <rect width="{w}" height="{h}" fill="url(#tronGrid)"/>\n'
        f"{body}\n"
        f"</svg>\n"
    )


def wafer_kernel_emblem(
    *,
    cx: float,
    cy: float,
    scale: float = 1.0,
    chamber_ring: bool = False,
    clip_id: str = "waferClip",
) -> str:
    """Glossy silicon wafer + TRON circuit dies + faceted golden-neon kernel."""
    r = 126.0
    # Silicon wafer outline with flat orientation notch at bottom (SEMI wafer flat)
    flat_y = 113.5
    flat_x = math.sqrt(max(0.0, r * r - flat_y * flat_y))
    wafer_path = (
        f"M {-flat_x:.2f},{flat_y:.2f} "
        f"A {r:.2f},{r:.2f} 0 1,1 {flat_x:.2f},{flat_y:.2f} "
        f"L {-flat_x:.2f},{flat_y:.2f} Z"
    )

    parts: list[str] = [f'<g transform="translate({cx:.1f},{cy:.1f}) scale({scale:.3f})">']
    parts.append(f'<defs><clipPath id="{clip_id}"><path d="{wafer_path}"/></clipPath></defs>')

    # Ambient neon halo behind wafer
    parts.append('<circle cx="0" cy="0" r="158" fill="url(#ambientHalo)"/>')

    # Optional outer Crucible containment ring (square icon)
    if chamber_ring:
        parts.append(
            f'<circle cx="0" cy="0" r="142" fill="none" stroke="{CYAN}" '
            f'stroke-width="2.2" stroke-dasharray="18 8 4 8" opacity="0.72" filter="url(#neonGlow)"/>'
        )
        parts.append(
            f'<circle cx="0" cy="0" r="150" fill="none" stroke="{EMERALD}" '
            f'stroke-width="1.1" stroke-dasharray="6 14" opacity="0.48"/>'
        )

    # Wafer body + thin-film sheen
    parts.append(f'<path d="{wafer_path}" fill="url(#waferBase)" stroke="url(#waferRim)" stroke-width="3.2"/>')
    parts.append(f'<path d="{wafer_path}" fill="url(#waferSheen)"/>')

    # Clipped silicon lithography micro-dies + neon circuit traces
    parts.append(f'<g clip-path="url(#{clip_id})">')
    die = 22.0
    for gx in range(-6, 7):
        for gy in range(-6, 7):
            dx = gx * die - die / 2
            dy = gy * die - die / 2
            dist = math.hypot(dx + die / 2, dy + die / 2)
            if dist > r + 10:
                continue
            # Subtle die shimmer variations
            tint_idx = (gx * 3 + gy * 5) % 7
            fill_col = "#162d4d" if tint_idx == 0 else ("#0e223d" if tint_idx in (1, 2) else "#0a172b")
            stroke_col = CYAN if tint_idx == 0 else SKY
            parts.append(
                f'<rect x="{dx + 1.4:.1f}" y="{dy + 1.4:.1f}" width="{die - 2.8:.1f}" height="{die - 2.8:.1f}" '
                f'rx="1.5" fill="{fill_col}" fill-opacity="0.58" stroke="{stroke_col}" stroke-opacity="0.28" stroke-width="0.75"/>'
            )
            # Tiny internal sub-array ticks on select dies
            if tint_idx in (0, 3) and dist > 48:
                parts.append(
                    f'<line x1="{dx + 4:.1f}" y1="{dy + 7:.1f}" x2="{dx + die - 4:.1f}" y2="{dy + 7:.1f}" '
                    f'stroke="{EMERALD}" stroke-opacity="0.32" stroke-width="0.8"/>'
                )
                parts.append(
                    f'<line x1="{dx + 4:.1f}" y1="{dy + 13:.1f}" x2="{dx + die - 6:.1f}" y2="{dy + 13:.1f}" '
                    f'stroke="{CYAN}" stroke-opacity="0.28" stroke-width="0.8"/>'
                )

    # Diagonal glossy reflection sweep across upper-left wafer surface
    parts.append(
        '<path d="M -140,-45 C -65,-135 55,-145 145,-55 L 95,12 C 25,-55 -55,-52 -132,26 Z" '
        'fill="url(#waferGloss)"/>'
    )
    # Crisp secondary specular rim arc
    parts.append(
        '<path d="M -98,-72 A 118,118 0 0,1 68,-98" fill="none" stroke="#ffffff" '
        'stroke-width="2.4" stroke-linecap="round" opacity="0.45"/>'
    )
    # Radiating TRON neon bus traces from central Crucible socket out to wafer dies
    for angle_deg, col in [
        (-155, CYAN), (-135, EMERALD), (-45, CYAN), (-25, SKY),
        (25, EMERALD), (45, CYAN), (135, MAGENTA), (155, CYAN),
    ]:
        rad = math.radians(angle_deg)
        x1, y1 = 44 * math.cos(rad), 44 * math.sin(rad)
        x2, y2 = 92 * math.cos(rad), 92 * math.sin(rad)
        x3, y3 = 114 * math.cos(rad), 114 * math.sin(rad)
        parts.append(
            f'<polyline points="{x1:.1f},{y1:.1f} {x2:.1f},{y2:.1f} {x3:.1f},{y3:.1f}" '
            f'fill="none" stroke="{col}" stroke-width="2.0" opacity="0.82" filter="url(#wmGlow)"/>'
        )
        parts.append(f'<circle cx="{x2:.1f}" cy="{y2:.1f}" r="2.8" fill="{col}" opacity="0.95"/>')
    parts.append("</g>")

    # Central Crucible Octagonal Blast-Chamber Socket
    oct_pts = []
    for k in range(8):
        a = math.radians(22.5 + k * 45)
        oct_pts.append((54 * math.cos(a), 54 * math.sin(a)))
    oct_str = " ".join(f"{px:.2f},{py:.2f}" for px, py in oct_pts)
    parts.append(
        f'<polygon points="{oct_str}" fill="#050b16" fill-opacity="0.93" '
        f'stroke="{CYAN}" stroke-width="2.6" filter="url(#neonGlow)"/>'
    )
    oct_in = " ".join(f"{px * 0.84:.2f},{py * 0.84:.2f}" for px, py in oct_pts)
    parts.append(
        f'<polygon points="{oct_in}" fill="#081326" stroke="{EMERALD}" '
        f'stroke-width="1.3" stroke-dasharray="6 4" opacity="0.88"/>'
    )

    # Faceted Glossy Golden-Neon Compute Kernel in the exact center
    parts.append('<g filter="url(#kernelGlow)">')
    # Sleek tapered golden kernel silhouette (golden corn kernel + silicon core emblem)
    kernel_body = "M -12,-35 C -4,-37 4,-37 12,-35 C 24,-31 30,-14 27,8 C 24,25 13,35 0,36 C -13,35 -24,25 -27,8 C -30,-14 -24,-31 -12,-35 Z"
    parts.append(f'<path d="{kernel_body}" fill="url(#kernelCore)" stroke="#fff3b0" stroke-width="1.8"/>')
    # Left glossy glass facet + right bevel facet
    parts.append(
        '<path d="M 0,-36 C -14,-35 -26,-16 -24,7 C -22,22 -12,32 -1,35 L -1,-36 Z" fill="url(#kernelFacetL)"/>'
    )
    parts.append(
        '<path d="M 1,-36 C 14,-35 26,-16 24,7 C 22,22 12,32 1,35 L 1,-36 Z" fill="url(#kernelFacetR)"/>'
    )
    # Recessed glowing micro-die core etched inside the golden kernel (clearly silicon/compute, not botanical!)
    parts.append(
        f'<rect x="-11" y="-11" width="22" height="22" rx="4" fill="#0b1528" fill-opacity="0.72" '
        f'stroke="{CYAN}" stroke-width="1.6"/>'
    )
    parts.append(
        f'<rect x="-5.5" y="-5.5" width="11" height="11" rx="2" fill="{CYAN}" fill-opacity="0.88"/>'
    )
    # Four tiny circuit bond pins radiating from inner die across the golden kernel
    for px1, py1, px2, py2 in [
        (-11, -5, -19, -5), (-11, 5, -19, 5),
        (11, -5, 19, -5),   (11, 5, 19, 5),
        (-5, -11, -5, -21), (5, -11, 5, -21),
        (-5, 11, -5, 22),   (5, 11, 5, 22),
    ]:
        parts.append(
            f'<line x1="{px1}" y1="{py1}" x2="{px2}" y2="{py2}" stroke="#fffbeb" stroke-width="1.5" stroke-linecap="round" opacity="0.88"/>'
        )
    # Crisp upper-left glossy glass highlight crescent
    parts.append('<ellipse cx="-11" cy="-21" rx="5.2" ry="9.5" transform="rotate(-24 -11 -21)" fill="#ffffff" opacity="0.68"/>')
    parts.append("</g>")

    # Bright wafer inner ring highlight
    parts.append(f'<path d="{wafer_path}" fill="none" stroke="{CYAN}" stroke-width="1.2" opacity="0.55"/>')
    parts.append("</g>")
    return "\n".join(parts)


def architecture_rail(*, x: float, y: float) -> str:
    """Four-stage TRON neon Crucible rail: LOAD -> RUN -> ZEROIZE -> RATIFY."""
    stages = [
        ("LOAD", CYAN),
        ("RUN", EMERALD),
        ("ZEROIZE", AMBER),
        ("RATIFY", MAGENTA),
    ]
    parts: list[str] = [f'<g transform="translate({x:.1f},{y:.1f})">']
    box_w = 136.0
    gap = 42.0
    for idx, (label, col) in enumerate(stages):
        bx = idx * (box_w + gap)
        parts.append(
            f'<rect x="{bx:.1f}" y="0" width="{box_w:.1f}" height="42" rx="7" '
            f'fill="#071226" fill-opacity="0.92" stroke="{col}" stroke-width="1.8" filter="url(#wmGlow)"/>'
        )
        parts.append(
            f'<text x="{bx + box_w / 2:.1f}" y="26.5" text-anchor="middle" fill="{col}" '
            f'font-family="ui-monospace, SFMono-Regular, Menlo, Consolas, monospace" '
            f'font-size="14" font-weight="700" letter-spacing="2.4">{label}</text>'
        )
        if idx < len(stages) - 1:
            ax1 = bx + box_w + 5
            ax2 = bx + box_w + gap - 7
            parts.append(
                f'<line x1="{ax1:.1f}" y1="21" x2="{ax2:.1f}" y2="21" stroke="{SKY}" stroke-width="2.0"/>'
            )
            parts.append(
                f'<polygon points="{ax2:.1f},16 {ax2 + 7:.1f},21 {ax2:.1f},26" fill="{SKY}"/>'
            )
    parts.append("</g>")
    return "\n".join(parts)


def logo_banner_svg() -> str:
    """Wide hero banner: glossy silicon wafer + golden kernel + TRON wordmark + rail (1200x360)."""
    w, h = 1200, 360
    emblem = wafer_kernel_emblem(cx=196, cy=180, scale=1.08, chamber_ring=False, clip_id="bannerWaferClip")
    wm, _ = wordmark_svg("bilkrnl", x=380, y=82, cell_w=62, cell_h=52, tracking=12)
    tag = (
        f'<text x="382" y="176" fill="{ICE}" opacity="0.88" '
        f'font-family="ui-monospace, SFMono-Regular, Menlo, Consolas, monospace" '
        f'font-size="15.5" letter-spacing="2.2">'
        f"Isolate. Step. Dispose. Ratify. Zero-Trust Silicon.</text>"
    )
    rail = architecture_rail(x=382, y=224)
    # Subtle HUD corner brackets
    hud = (
        f'<path d="M 18,46 L 18,18 L 46,18 M 1154,18 L 1182,18 L 1182,46 '
        f'M 18,314 L 18,342 L 46,342 M 1154,342 L 1182,342 L 1182,314" '
        f'fill="none" stroke="{CYAN}" stroke-width="2" opacity="0.55"/>'
    )
    ticks = "\n".join(
        f'<rect x="{1110 + (i % 3) * 8}" y="{48 + i * 24}" width="18" height="2" '
        f'fill="{CYAN}" opacity="{0.25 + (i % 4) * 0.14:.2f}"/>'
        for i in range(11)
    )
    body = f"{hud}\n{emblem}\n{wm}\n{tag}\n{rail}\n{ticks}"
    return _svg_doc(w, h, body, title="bilkrnl — glossy silicon wafer & golden kernel")


def icon_svg() -> str:
    """Square silicon-wafer + chamber-sealed golden kernel icon (512x512)."""
    w = h = 512
    emblem = wafer_kernel_emblem(cx=256, cy=256, scale=1.52, chamber_ring=True, clip_id="iconWaferClip")
    return _svg_doc(w, h, emblem, title="bilkrnl silicon wafer icon")


def category_icon_svg(kind: str) -> str:
    """Small 256x256 category badges with wafer-kernel emblem + neon label."""
    w = h = 256
    emblem = wafer_kernel_emblem(cx=128, cy=108, scale=0.72, chamber_ring=False, clip_id=f"cat_{kind}")
    labels = {
        "icon-isa": ("ISA", CYAN),
        "icon-enclave": ("ENC", EMERALD),
        "icon-chamber": ("BLST", AMBER),
        "icon-uefi": ("UEFI", MAGENTA),
    }
    label, color = labels.get(kind, ("BIL", CYAN))
    tag = (
        f'<text x="128" y="232" text-anchor="middle" fill="{color}" '
        f'font-family="ui-monospace, SFMono-Regular, Menlo, Consolas, monospace" '
        f'font-size="22" font-weight="700" letter-spacing="4" filter="url(#wmGlow)">{escape(label)}</text>'
    )
    return _svg_doc(w, h, f"{emblem}\n{tag}", title=f"bilkrnl {label}")


def _svg_to_png(svg_path: Path, png_path: Path, *, density: int = 144) -> None:
    """Rasterize brand SVG to crisp PNG using resvg_py, rsvg-convert, or ImageMagick."""
    zoom = max(1.0, density / 72.0)
    try:
        import resvg_py  # type: ignore

        png_path.write_bytes(resvg_py.svg_to_bytes(svg_path=str(svg_path), zoom=zoom))
        return
    except ImportError:
        pass

    rsvg = shutil.which("rsvg-convert")
    if rsvg:
        subprocess.check_call([rsvg, "-z", f"{zoom:.2f}", "-o", str(png_path), str(svg_path)])
        return

    magick = shutil.which("magick") or shutil.which("convert")
    if magick:
        subprocess.check_call(
            [magick, "-background", "none", "-density", str(density), str(svg_path), str(png_path)]
        )
        return

    raise SystemExit("resvg-py, rsvg-convert, or ImageMagick is required to rasterize brand SVGs")


def write_pair(svg_text: str, out_dir: Path, stem: str, *, density: int = 144) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    svg_path = out_dir / f"{stem}.svg"
    png_path = out_dir / f"{stem}.png"
    svg_path.write_text(svg_text, encoding="utf-8")
    _svg_to_png(svg_path, png_path, density=density)


def render_brand(assets: Path, root_assets: Path, icons: Path) -> None:
    """Emit logo banner, square icon, root copy, and category badges."""
    write_pair(logo_banner_svg(), assets, "logo", density=144)
    write_pair(icon_svg(), assets, "icon", density=144)
    write_pair(icon_svg(), root_assets, "logo", density=144)
    for name in ("icon-isa", "icon-enclave", "icon-chamber", "icon-uefi"):
        write_pair(category_icon_svg(name), icons, name, density=128)


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[2]
    render_brand(root / "docs" / "assets", root / "assets", root / "docs" / "assets" / "icons")
    print("brand_tron_corn: wrote glossy silicon-wafer + golden kernel logo/icon/category assets")

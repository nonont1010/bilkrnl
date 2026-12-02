"""Shared cyber_slate helpers for the BilISA figures (free-form placement)."""
from __future__ import annotations

from diagrams_as_code import Diagram, Style

THEME = "cyber_slate"

# cyber_slate palette (bg #181B20, panel #22262E, node #2B313B, accent #00E5A3)
GREEN = "#00E5A3"
CYAN = "#4CC9F0"
AMBER = "#FFC857"
MAGENTA = "#FF5D9E"
MUTED = "#8A93A3"
INK = "#F0F3F6"
PANEL = "#22262E"
NODE = "#2B313B"
DEEP = "#1C2027"


def panel(diag: Diagram, title: str, x: float, y: float, w: float, h: float, accent: str = GREEN):
    """Titled container; place children with `.inside(panel, "top_left", dx, dy)`."""
    return diag.shape(
        f"**{title}**",
        w,
        h,
        label_position="top",
        fit_label=False,
        style=Style(fill=PANEL, stroke=accent, stroke_width=1.2, radius=8, font_size=13),
    ).at(x, y)


def node(
    diag: Diagram,
    label: str,
    w: float,
    h: float,
    *,
    parent=None,
    dx: float = 0.0,
    dy: float = 0.0,
    x: float | None = None,
    y: float | None = None,
    accent: str = GREEN,
    fill: str = NODE,
    dash: str | None = None,
    font_size: float = 12,
):
    """A tile. Give `parent`+`dx`/`dy` (relative) or absolute `x`/`y`."""
    shp = diag.shape(
        label,
        w,
        h,
        fit_label=False,
        style=Style(
            fill=fill,
            stroke=accent,
            stroke_width=1.5,
            radius=6,
            font_size=font_size,
            dash=dash,
        ),
    )
    if parent is not None:
        return shp.inside(parent, "top_left", dx, dy)
    return shp.at(x, y)


def note(diag: Diagram, text: str, x: float, y: float, *, color: str = MUTED, size: float = 11, anchor: str = "left_center"):
    return diag.text(text, size=size, color=color).at(x, y, anchor=anchor)

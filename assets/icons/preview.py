#!/usr/bin/env python3
"""Validate Quetzal pixel (16x16) and line (24x24) SVG icons and render assets/icons-preview.png.

Requires Python 3.11+ and Pillow (offline, no network).
Validates both assets/icons/ (pixel) and assets/icons-stroke/ (line) and renders
a side-by-side contact sheet at 16px and 24px (plus 2x zoom) on dark and light
backgrounds with icon names.
"""

from __future__ import annotations

import math
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

EXPECTED_CATEGORIES: list[tuple[str, list[str]]] = [
    (
        "Bóveda y notas",
        [
            "vault",
            "note-memory",
            "note-txt",
            "daily-note",
            "folder-mounted",
            "project",
            "attachment",
        ],
    ),
    (
        "Grafo y enlaces",
        [
            "graph",
            "focus-node",
            "backlinks",
            "wikilink",
            "unlinked-mention",
            "filter",
        ],
    ),
    (
        "Ecosistema",
        [
            "send-to",
            "open-in-app",
            "link-dronte",
            "link-selachi",
        ],
    ),
    (
        "Tareas y planificación",
        [
            "task",
            "task-done",
            "task-blocked",
            "claimed",
            "board",
            "plan",
            "document",
            "review",
            "changes-requested",
            "priority",
            "due",
        ],
    ),
    (
        "Tablas, plantillas y lienzo",
        [
            "template",
            "table-add-row",
            "table-add-column",
            "canvas",
        ],
    ),
    (
        "Formato y editor",
        [
            "bold",
            "italic",
            "strikethrough",
            "heading",
            "quote",
            "checklist",
            "inline-code",
        ],
    ),
    (
        "Pizarra — Herramientas",
        [
            "tool-select",
            "tool-hand",
            "shape-rectangle",
            "shape-diamond",
            "shape-ellipse",
            "shape-arrow",
            "shape-line",
            "tool-pencil",
            "tool-text",
            "tool-card",
            "tool-eraser",
        ],
    ),
    (
        "Pizarra — Estilo de trazo",
        [
            "stroke-clean",
            "stroke-hand",
        ],
    ),
    (
        "Pizarra — Bordes y líneas",
        [
            "edge-solid",
            "edge-dashed",
            "edge-dotted",
            "corner-sharp",
            "corner-round",
            "arrow-straight",
            "arrow-curved",
            "arrow-elbow",
        ],
    ),
    (
        "Pizarra — Relleno",
        [
            "fill-none",
            "fill-solid",
            "fill-hachure",
            "fill-cross-hatch",
            "fill-zigzag",
        ],
    ),
    (
        "Pizarra — Capas",
        [
            "layer-front",
            "layer-back",
            "layer-forward",
            "layer-backward",
        ],
    ),
    (
        "Pizarra — Alineación y distribución",
        [
            "align-left",
            "align-center",
            "align-right",
            "align-top",
            "align-middle",
            "align-bottom",
            "distribute-horizontal",
            "distribute-vertical",
        ],
    ),
    (
        "Pizarra — Otros",
        [
            "undo",
            "redo",
            "group",
            "ungroup",
            "unlock",
            "fit-all",
            "fit-selection",
            "snap-grid",
            "convert-to-tasks",
        ],
    ),
    (
        "Pizarra — Grosor de trazo",
        [
            "width-thin",
            "width-bold",
            "width-extra-bold",
        ],
    ),
    (
        "Pizarra — Extremos de flecha",
        [
            "head-none",
            "head-arrow",
            "head-bar",
            "head-dot",
            "head-circle-outline",
            "head-triangle",
            "head-triangle-outline",
            "head-diamond",
            "head-diamond-outline",
            "head-crowfoot-one",
            "head-crowfoot-many",
            "head-crowfoot-one-or-many",
        ],
    ),
    (
        "Pizarra — Texto y tipografía",
        [
            "text-align-left",
            "text-align-center",
            "text-align-right",
            "text-top",
            "text-middle",
            "text-bottom",
            "font-hand",
            "font-normal",
            "font-code",
        ],
    ),
    (
        "Pizarra — Color y opacidad",
        [
            "opacity",
            "palette",
        ],
    ),
    (
        "Pizarra — Acciones",
        [
            "duplicate",
            "cut",
            "paste",
            "link-shape",
            "flip-horizontal",
            "flip-vertical",
            "export-image",
            "export-svg",
            "import",
            "smart-guides",
        ],
    ),
]

EXPECTED_ICONS: list[str] = [
    name for _, names in EXPECTED_CATEGORIES for name in names
]

REUSED_FROM_MK_ICONS: list[tuple[str, str]] = [
    ("note", "mk_icons::Icon::Note"),
    ("graph-node", "mk_icons::Icon::Node"),
    ("tag", "mk_icons::Icon::Tag"),
]

PIXEL_HEADER = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" '
    'width="16" height="16" fill="#fff" shape-rendering="crispEdges">'
)
STROKE_HEADER = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" '
    'width="24" height="24" fill="none" stroke="#fff" stroke-width="1.75" '
    'stroke-linecap="round" stroke-linejoin="round">'
)

SVG_NS = "{http://www.w3.org/2000/svg}"
INT_RE = re.compile(r"^\d+$")
ALLOWED_PIXEL_SVG_ATTRS = {"viewBox", "width", "height", "fill", "shape-rendering"}
ALLOWED_PIXEL_RECT_ATTRS = {"x", "y", "width", "height"}

ALLOWED_STROKE_SVG_ATTRS = {
    "viewBox",
    "width",
    "height",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
}
ALLOWED_STROKE_TAGS = {
    f"{SVG_NS}path",
    f"{SVG_NS}rect",
    f"{SVG_NS}circle",
    f"{SVG_NS}ellipse",
    f"{SVG_NS}line",
    f"{SVG_NS}polyline",
    f"{SVG_NS}polygon",
}
FORBIDDEN_STROKE_TAGS = {
    f"{SVG_NS}text",
    f"{SVG_NS}tspan",
    f"{SVG_NS}style",
    f"{SVG_NS}linearGradient",
    f"{SVG_NS}radialGradient",
    f"{SVG_NS}defs",
    f"{SVG_NS}image",
}

DARK_BG = (0x12, 0x12, 0x12)
DARK_FG = (0xFF, 0xFF, 0xFF)
DARK_FRAME = (0x2A, 0x2A, 0x30)
DARK_SUB = (0x7A, 0x7A, 0x8A)

LIGHT_BG = (0xFB, 0xF9, 0xFC)
LIGHT_FG = (0x12, 0x12, 0x12)
LIGHT_FRAME = (0xDF, 0xDA, 0xE6)
LIGHT_SUB = (0x76, 0x70, 0x82)

CANVAS_BG = (0x1B, 0x1B, 0x1F)
HEADER_TEXT = (0xEE, 0xEE, 0xF4)
SUB_TEXT = (0x9A, 0x9A, 0xAA)
LABEL_BG = (0x24, 0x24, 0x2B)
LABEL_TEXT = (0xE4, 0xE4, 0xEC)
DIVIDER = (0x34, 0x34, 0x3E)

COLS = 3
PANEL_W = 216
PANEL_H = 62
LABEL_H = 26
CELL_W = PANEL_W * 2  # 432
CELL_H = PANEL_H + LABEL_H  # 88
CELL_GAP_X = 14
CELL_GAP_Y = 12
OUTER_PAD = 24
SECTION_HEADER_H = 34
SECTION_GAP = 14


def load_font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = (
        [
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\consolab.ttf",
            r"C:\Windows\Fonts\arialbd.ttf",
        ]
        if bold
        else [
            r"C:\Windows\Fonts\consola.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
        ]
    )
    for font_path in candidates:
        if Path(font_path).exists():
            try:
                return ImageFont.truetype(font_path, size)
            except OSError:
                pass
    return ImageFont.load_default()


# ---------------------------------------------------------------------------
# Pixel SVG validation & rendering
# ---------------------------------------------------------------------------


def validate_pixel_svg(
    path: Path,
) -> tuple[list[str], list[tuple[int, int, int, int]], bytes | None, int]:
    errors: list[str] = []
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        return [f"pixel/{path.name}: cannot read file ({exc})"], [], None, 0

    lines = [line.strip() for line in raw.splitlines() if line.strip()]
    if not lines or lines[0] != PIXEL_HEADER:
        errors.append(
            f"pixel/{path.name}: first line must be exact header:\n"
            f"  expected: {PIXEL_HEADER}\n"
            f"  actual:   {lines[0] if lines else '<empty>'}"
        )

    try:
        root = ET.fromstring(raw)
    except ET.ParseError as exc:
        return [f"pixel/{path.name}: invalid XML ({exc})"], [], None, 0

    if root.tag != f"{SVG_NS}svg":
        errors.append(f"pixel/{path.name}: root element must be <svg>")
        return errors, [], None, 0

    extra_svg = set(root.attrib) - ALLOWED_PIXEL_SVG_ATTRS
    if extra_svg:
        errors.append(f"pixel/{path.name}: disallowed <svg> attributes: {sorted(extra_svg)}")

    if root.attrib.get("viewBox") != "0 0 16 16":
        errors.append(f"pixel/{path.name}: viewBox must be '0 0 16 16'")
    if root.attrib.get("width") != "16" or root.attrib.get("height") != "16":
        errors.append(f"pixel/{path.name}: width and height must be '16'")
    if root.attrib.get("fill") != "#fff":
        errors.append(f"pixel/{path.name}: fill must be '#fff'")
    if root.attrib.get("shape-rendering") != "crispEdges":
        errors.append(f"pixel/{path.name}: shape-rendering must be 'crispEdges'")

    grid = bytearray(16 * 16)
    rects: list[tuple[int, int, int, int]] = []
    min_x, min_y = 16, 16
    max_x, max_y = -1, -1

    for idx, child in enumerate(list(root), start=1):
        if child.tag != f"{SVG_NS}rect":
            errors.append(f"pixel/{path.name}: child #{idx} is <{child.tag}>, only <rect> allowed")
            continue
        if list(child):
            errors.append(f"pixel/{path.name}: <rect> #{idx} must not have child elements")

        attrs = set(child.attrib)
        if attrs != ALLOWED_PIXEL_RECT_ATTRS:
            errors.append(f"pixel/{path.name}: <rect> #{idx} invalid attributes {sorted(attrs)}")
            continue

        vals: dict[str, int] = {}
        bad_int = False
        for key in ("x", "y", "width", "height"):
            raw_val = child.attrib[key]
            if not INT_RE.match(raw_val):
                errors.append(f"pixel/{path.name}: <rect> #{idx} {key}='{raw_val}' is not an integer")
                bad_int = True
            else:
                vals[key] = int(raw_val)
        if bad_int:
            continue

        x, y, w, h = vals["x"], vals["y"], vals["width"], vals["height"]
        if w < 1 or h < 1 or x < 0 or y < 0 or x + w > 16 or y + h > 16:
            errors.append(f"pixel/{path.name}: <rect> #{idx} ({x},{y},{w},{h}) out of 16x16 bounds")
            continue

        rects.append((x, y, w, h))
        min_x = min(min_x, x)
        min_y = min(min_y, y)
        max_x = max(max_x, x + w - 1)
        max_y = max(max_y, y + h - 1)

        for py in range(y, y + h):
            row_offset = py * 16
            for px in range(x, x + w):
                grid[row_offset + px] = 1

    pixel_count = sum(grid)
    if pixel_count == 0:
        errors.append(f"pixel/{path.name}: renders zero pixels")
    elif min_x < 1 or min_y < 1 or max_x > 14 or max_y > 14:
        errors.append(
            f"pixel/{path.name}: breaks 1px margin rule (bounds x={min_x}..{max_x}, y={min_y}..{max_y})"
        )

    return errors, rects, bytes(grid), pixel_count


def render_pixel_icon(
    rects: list[tuple[int, int, int, int]],
    size: int,
    fg: tuple[int, int, int],
) -> Image.Image:
    """Render 16x16 pixel icon at exact target size (16, 24, 32, etc.)."""
    # Render at 48x48 (exact 3x of 16) when target is 24 so 1.5x scaling stays crisp and balanced
    if size % 16 == 0:
        scale = size // 16
        mask = Image.new("L", (size, size), 0)
        d = ImageDraw.Draw(mask)
        for x, y, w, h in rects:
            d.rectangle((x * scale, y * scale, (x + w) * scale - 1, (y + h) * scale - 1), fill=255)
    else:
        hi = 16 * 6  # 96x96 -> exact 4x downscale to 24px
        mask_hi = Image.new("L", (hi, hi), 0)
        d = ImageDraw.Draw(mask_hi)
        s = hi // 16
        for x, y, w, h in rects:
            d.rectangle((x * s, y * s, (x + w) * s - 1, (y + h) * s - 1), fill=255)
        mask = mask_hi.resize((size, size), Image.Resampling.BOX)

    rgba = Image.new("RGBA", (size, size), (*fg, 0))
    rgba.putalpha(mask)
    return rgba


# ---------------------------------------------------------------------------
# Stroke SVG path parser, validator & supersampled rasterizer
# ---------------------------------------------------------------------------

PATH_TOKEN_RE = re.compile(
    r"[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?"
)


def _sample_cubic(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    p3: tuple[float, float],
    steps: int = 24,
) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for i in range(1, steps + 1):
        t = i / steps
        mt = 1.0 - t
        x = (
            mt * mt * mt * p0[0]
            + 3 * mt * mt * t * p1[0]
            + 3 * mt * t * t * p2[0]
            + t * t * t * p3[0]
        )
        y = (
            mt * mt * mt * p0[1]
            + 3 * mt * mt * t * p1[1]
            + 3 * mt * t * t * p2[1]
            + t * t * t * p3[1]
        )
        pts.append((x, y))
    return pts


def _sample_quad(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    steps: int = 18,
) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for i in range(1, steps + 1):
        t = i / steps
        mt = 1.0 - t
        x = mt * mt * p0[0] + 2 * mt * t * p1[0] + t * t * p2[0]
        y = mt * mt * p0[1] + 2 * mt * t * p1[1] + t * t * p2[1]
        pts.append((x, y))
    return pts


def _sample_arc(
    p0: tuple[float, float],
    rx: float,
    ry: float,
    x_rot_deg: float,
    large_arc: int,
    sweep: int,
    p1: tuple[float, float],
    steps: int = 24,
) -> list[tuple[float, float]]:
    x1, y1 = p0
    x2, y2 = p1
    if math.hypot(x2 - x1, y2 - y1) < 1e-9:
        return []
    rx = abs(rx)
    ry = abs(ry)
    if rx < 1e-9 or ry < 1e-9:
        return [p1]

    phi = math.radians(x_rot_deg % 360.0)
    cos_phi, sin_phi = math.cos(phi), math.sin(phi)
    dx2 = (x1 - x2) / 2.0
    dy2 = (y1 - y2) / 2.0
    x1p = cos_phi * dx2 + sin_phi * dy2
    y1p = -sin_phi * dx2 + cos_phi * dy2

    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1.0:
        s = math.sqrt(lam)
        rx *= s
        ry *= s

    rx2, ry2 = rx * rx, ry * ry
    x1p2, y1p2 = x1p * x1p, y1p * y1p
    num = max(0.0, rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2)
    den = rx2 * y1p2 + ry2 * x1p2
    coef = math.sqrt(num / den) if den > 1e-12 else 0.0
    if bool(large_arc) == bool(sweep):
        coef = -coef

    cxp = coef * (rx * y1p / ry)
    cyp = coef * (-ry * x1p / rx)
    cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) / 2.0
    cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) / 2.0

    def angle(ux: float, uy: float, vx: float, vy: float) -> float:
        dot = ux * vx + uy * vy
        mag = math.hypot(ux, uy) * math.hypot(vx, vy)
        val = max(-1.0, min(1.0, dot / mag)) if mag > 1e-12 else 1.0
        ang = math.acos(val)
        return -ang if (ux * vy - uy * vx) < 0 else ang

    vx1, vy1 = (x1p - cxp) / rx, (y1p - cyp) / ry
    vx2, vy2 = (-x1p - cxp) / rx, (-y1p - cyp) / ry
    theta1 = angle(1.0, 0.0, vx1, vy1)
    dtheta = angle(vx1, vy1, vx2, vy2)
    if not sweep and dtheta > 0:
        dtheta -= 2.0 * math.pi
    elif sweep and dtheta < 0:
        dtheta += 2.0 * math.pi

    n = max(8, int(math.ceil(abs(dtheta) / (math.pi / 16.0))))
    pts: list[tuple[float, float]] = []
    for i in range(1, n + 1):
        th = theta1 + dtheta * (i / n)
        c, s = math.cos(th), math.sin(th)
        px = cos_phi * rx * c - sin_phi * ry * s + cx
        py = sin_phi * rx * c + cos_phi * ry * s + cy
        pts.append((px, py))
    return pts


def parse_svg_path(d: str) -> list[tuple[list[tuple[float, float]], bool]]:
    """Parse SVG path 'd' attribute into list of (polyline_points, closed)."""
    tokens = PATH_TOKEN_RE.findall(d)
    idx = 0
    n = len(tokens)
    subpaths: list[tuple[list[tuple[float, float]], bool]] = []
    curr_pts: list[tuple[float, float]] = []
    cx, cy = 0.0, 0.0
    sx, sy = 0.0, 0.0
    last_cmd = ""
    last_ctrl: tuple[float, float] | None = None

    def is_cmd(tok: str) -> bool:
        return len(tok) == 1 and tok.isalpha()

    def next_f() -> float:
        nonlocal idx
        val = float(tokens[idx])
        idx += 1
        return val

    def next_flag() -> int:
        nonlocal idx
        val = int(float(tokens[idx]))
        idx += 1
        return val

    cmd = ""
    while idx < n:
        if is_cmd(tokens[idx]):
            cmd = tokens[idx]
            idx += 1
        elif not cmd:
            break

        if cmd in ("M", "m"):
            if curr_pts:
                subpaths.append((curr_pts, False))
                curr_pts = []
            x, y = next_f(), next_f()
            if cmd == "m":
                x += cx
                y += cy
            cx, cy = x, y
            sx, sy = x, y
            curr_pts = [(cx, cy)]
            last_ctrl = None
            last_cmd = cmd
            cmd = "L" if cmd == "M" else "l"
        elif cmd in ("L", "l"):
            x, y = next_f(), next_f()
            if cmd == "l":
                x += cx
                y += cy
            cx, cy = x, y
            curr_pts.append((cx, cy))
            last_ctrl = None
            last_cmd = cmd
        elif cmd in ("H", "h"):
            x = next_f()
            if cmd == "h":
                x += cx
            cx = x
            curr_pts.append((cx, cy))
            last_ctrl = None
            last_cmd = cmd
        elif cmd in ("V", "v"):
            y = next_f()
            if cmd == "v":
                y += cy
            cy = y
            curr_pts.append((cx, cy))
            last_ctrl = None
            last_cmd = cmd
        elif cmd in ("C", "c"):
            x1, y1 = next_f(), next_f()
            x2, y2 = next_f(), next_f()
            x, y = next_f(), next_f()
            if cmd == "c":
                x1 += cx
                y1 += cy
                x2 += cx
                y2 += cy
                x += cx
                y += cy
            curr_pts.extend(_sample_cubic((cx, cy), (x1, y1), (x2, y2), (x, y)))
            last_ctrl = (x2, y2)
            cx, cy = x, y
            last_cmd = cmd
        elif cmd in ("S", "s"):
            if last_cmd in ("C", "c", "S", "s") and last_ctrl is not None:
                x1, y1 = 2 * cx - last_ctrl[0], 2 * cy - last_ctrl[1]
            else:
                x1, y1 = cx, cy
            x2, y2 = next_f(), next_f()
            x, y = next_f(), next_f()
            if cmd == "s":
                x2 += cx
                y2 += cy
                x += cx
                y += cy
            curr_pts.extend(_sample_cubic((cx, cy), (x1, y1), (x2, y2), (x, y)))
            last_ctrl = (x2, y2)
            cx, cy = x, y
            last_cmd = cmd
        elif cmd in ("Q", "q"):
            x1, y1 = next_f(), next_f()
            x, y = next_f(), next_f()
            if cmd == "q":
                x1 += cx
                y1 += cy
                x += cx
                y += cy
            curr_pts.extend(_sample_quad((cx, cy), (x1, y1), (x, y)))
            last_ctrl = (x1, y1)
            cx, cy = x, y
            last_cmd = cmd
        elif cmd in ("T", "t"):
            if last_cmd in ("Q", "q", "T", "t") and last_ctrl is not None:
                x1, y1 = 2 * cx - last_ctrl[0], 2 * cy - last_ctrl[1]
            else:
                x1, y1 = cx, cy
            x, y = next_f(), next_f()
            if cmd == "t":
                x += cx
                y += cy
            curr_pts.extend(_sample_quad((cx, cy), (x1, y1), (x, y)))
            last_ctrl = (x1, y1)
            cx, cy = x, y
            last_cmd = cmd
        elif cmd in ("A", "a"):
            rx, ry = next_f(), next_f()
            rot = next_f()
            large = next_flag()
            sweep = next_flag()
            x, y = next_f(), next_f()
            if cmd == "a":
                x += cx
                y += cy
            curr_pts.extend(_sample_arc((cx, cy), rx, ry, rot, large, sweep, (x, y)))
            cx, cy = x, y
            last_ctrl = None
            last_cmd = cmd
        elif cmd in ("Z", "z"):
            if curr_pts:
                if math.hypot(curr_pts[-1][0] - sx, curr_pts[-1][1] - sy) > 1e-6:
                    curr_pts.append((sx, sy))
                subpaths.append((curr_pts, True))
                curr_pts = []
            cx, cy = sx, sy
            last_ctrl = None
            last_cmd = cmd
        else:
            break

    if curr_pts:
        subpaths.append((curr_pts, False))
    return subpaths


def element_to_polylines(elem: ET.Element) -> list[tuple[list[tuple[float, float]], bool]]:
    tag = elem.tag
    if tag == f"{SVG_NS}path":
        return parse_svg_path(elem.attrib.get("d", ""))
    if tag == f"{SVG_NS}rect":
        x = float(elem.attrib.get("x", "0"))
        y = float(elem.attrib.get("y", "0"))
        w = float(elem.attrib.get("width", "0"))
        h = float(elem.attrib.get("height", "0"))
        rx = float(elem.attrib.get("rx", elem.attrib.get("ry", "0")))
        ry = float(elem.attrib.get("ry", elem.attrib.get("rx", "0")))
        rx = min(rx, w / 2.0)
        ry = min(ry, h / 2.0)
        if rx <= 1e-6 and ry <= 1e-6:
            pts = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]
            return [(pts, True)]
        d = (
            f"M{x + rx} {y} H{x + w - rx} "
            f"A{rx} {ry} 0 0 1 {x + w} {y + ry} V{y + h - ry} "
            f"A{rx} {ry} 0 0 1 {x + w - rx} {y + h} H{x + rx} "
            f"A{rx} {ry} 0 0 1 {x} {y + h - ry} V{y + ry} "
            f"A{rx} {ry} 0 0 1 {x + rx} {y} Z"
        )
        return parse_svg_path(d)
    if tag == f"{SVG_NS}circle":
        cx = float(elem.attrib.get("cx", "0"))
        cy = float(elem.attrib.get("cy", "0"))
        r = float(elem.attrib.get("r", "0"))
        steps = 48
        pts = [
            (cx + r * math.cos(2 * math.pi * i / steps), cy + r * math.sin(2 * math.pi * i / steps))
            for i in range(steps + 1)
        ]
        return [(pts, True)]
    if tag == f"{SVG_NS}ellipse":
        cx = float(elem.attrib.get("cx", "0"))
        cy = float(elem.attrib.get("cy", "0"))
        rx = float(elem.attrib.get("rx", "0"))
        ry = float(elem.attrib.get("ry", "0"))
        steps = 48
        pts = [
            (cx + rx * math.cos(2 * math.pi * i / steps), cy + ry * math.sin(2 * math.pi * i / steps))
            for i in range(steps + 1)
        ]
        return [(pts, True)]
    if tag == f"{SVG_NS}line":
        x1 = float(elem.attrib.get("x1", "0"))
        y1 = float(elem.attrib.get("y1", "0"))
        x2 = float(elem.attrib.get("x2", "0"))
        y2 = float(elem.attrib.get("y2", "0"))
        return [([(x1, y1), (x2, y2)], False)]
    if tag in (f"{SVG_NS}polyline", f"{SVG_NS}polygon"):
        nums = [float(v) for v in re.findall(r"[-+]?(?:\d*\.\d+|\d+\.?)", elem.attrib.get("points", ""))]
        pts = [(nums[i], nums[i + 1]) for i in range(0, len(nums) - 1, 2)]
        closed = tag == f"{SVG_NS}polygon"
        if closed and pts:
            pts.append(pts[0])
        return [(pts, closed)]
    return []


def validate_stroke_svg(
    path: Path,
) -> tuple[list[str], list[tuple[list[tuple[float, float]], bool]], float]:
    errors: list[str] = []
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        return [f"stroke/{path.name}: cannot read file ({exc})"], [], 0.0

    lines = [line.strip() for line in raw.splitlines() if line.strip()]
    if not lines or lines[0] != STROKE_HEADER:
        errors.append(
            f"stroke/{path.name}: first line must be exact header:\n"
            f"  expected: {STROKE_HEADER}\n"
            f"  actual:   {lines[0] if lines else '<empty>'}"
        )

    try:
        root = ET.fromstring(raw)
    except ET.ParseError as exc:
        return [f"stroke/{path.name}: invalid XML ({exc})"], [], 0.0

    if root.tag != f"{SVG_NS}svg":
        errors.append(f"stroke/{path.name}: root element must be <svg>")
        return errors, [], 0.0

    extra_svg = set(root.attrib) - ALLOWED_STROKE_SVG_ATTRS
    if extra_svg:
        errors.append(f"stroke/{path.name}: disallowed <svg> attributes: {sorted(extra_svg)}")

    expected_attrs = {
        "viewBox": "0 0 24 24",
        "width": "24",
        "height": "24",
        "fill": "none",
        "stroke": "#fff",
        "stroke-width": "1.75",
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
    }
    for k, v in expected_attrs.items():
        if root.attrib.get(k) != v:
            errors.append(f"stroke/{path.name}: {k} must be '{v}', got '{root.attrib.get(k)}'")

    polylines: list[tuple[list[tuple[float, float]], bool]] = []
    for elem in root.iter():
        if elem is root:
            continue
        if elem.tag in FORBIDDEN_STROKE_TAGS:
            errors.append(f"stroke/{path.name}: forbidden element <{elem.tag}>")
            continue
        if elem.tag not in ALLOWED_STROKE_TAGS:
            errors.append(f"stroke/{path.name}: unexpected element <{elem.tag}>")
            continue
        for attr in ("opacity", "fill-opacity", "stroke-opacity", "style"):
            if attr in elem.attrib:
                errors.append(f"stroke/{path.name}: forbidden attribute '{attr}' on <{elem.tag}>")
        if "url(" in " ".join(elem.attrib.values()):
            errors.append(f"stroke/{path.name}: gradient/url reference forbidden")

        polylines.extend(element_to_polylines(elem))

    if not polylines:
        errors.append(f"stroke/{path.name}: renders zero geometry")
        return errors, [], 0.0

    min_x, min_y = 999.0, 999.0
    max_x, max_y = -999.0, -999.0
    total_len = 0.0
    for pts, _ in polylines:
        for i, (x, y) in enumerate(pts):
            min_x = min(min_x, x)
            min_y = min(min_y, y)
            max_x = max(max_x, x)
            max_y = max(max_y, y)
            if i > 0:
                total_len += math.hypot(x - pts[i - 1][0], y - pts[i - 1][1])

    # Margin check: ~3px outer margin on 24x24 -> geometry stays safely inside [2.0..22.0]
    if min_x < 2.0 or min_y < 2.0 or max_x > 22.0 or max_y > 22.0:
        errors.append(
            f"stroke/{path.name}: geometry exceeds safe margin "
            f"(bounds x={min_x:.2f}..{max_x:.2f}, y={min_y:.2f}..{max_y:.2f})"
        )

    return errors, polylines, total_len


def render_stroke_icon(
    polylines: list[tuple[list[tuple[float, float]], bool]],
    size: int,
    fg: tuple[int, int, int],
    stroke_width: float = 1.75,
) -> Image.Image:
    """Supersampled rasterizer with exact round linecaps and round linejoins."""
    ss = 8
    hi = size * ss
    scale = hi / 24.0
    r = (stroke_width * scale) / 2.0

    mask_hi = Image.new("L", (hi, hi), 0)
    d = ImageDraw.Draw(mask_hi)

    def draw_cap(x: float, y: float) -> None:
        d.ellipse((x - r, y - r, x + r, y + r), fill=255)

    for pts, _ in polylines:
        if not pts:
            continue
        scaled = [(x * scale, y * scale) for x, y in pts]
        if len(scaled) == 1:
            draw_cap(scaled[0][0], scaled[0][1])
            continue
        for i in range(len(scaled) - 1):
            x0, y0 = scaled[i]
            x1, y1 = scaled[i + 1]
            dx, dy = x1 - x0, y1 - y0
            dist = math.hypot(dx, dy)
            draw_cap(x0, y0)
            if dist > 1e-4:
                nx = -dy / dist * r
                ny = dx / dist * r
                d.polygon(
                    [
                        (x0 + nx, y0 + ny),
                        (x1 + nx, y1 + ny),
                        (x1 - nx, y1 - ny),
                        (x0 - nx, y0 - ny),
                    ],
                    fill=255,
                )
        draw_cap(scaled[-1][0], scaled[-1][1])

    mask = mask_hi.resize((size, size), Image.Resampling.LANCZOS)
    rgba = Image.new("RGBA", (size, size), (*fg, 0))
    rgba.putalpha(mask)
    return rgba


# ---------------------------------------------------------------------------
# Contact sheet generation
# ---------------------------------------------------------------------------


def paste_alpha(canvas: Image.Image, icon: Image.Image, x: int, y: int) -> None:
    canvas.paste(icon, (x, y), icon)


def main() -> int:
    pixel_dir = Path(__file__).resolve().parent
    assets_dir = pixel_dir.parent
    stroke_dir = assets_dir / "icons-stroke"
    out_path = assets_dir / "icons-preview.png"

    errors: list[str] = []

    if not stroke_dir.is_dir():
        print(f"VALIDATION FAILED: missing directory {stroke_dir}")
        return 1

    pixel_svgs = sorted(pixel_dir.glob("*.svg"))
    stroke_svgs = sorted(stroke_dir.glob("*.svg"))
    pixel_names = [p.stem for p in pixel_svgs]
    stroke_names = [p.stem for p in stroke_svgs]
    expected_set = set(EXPECTED_ICONS)

    if pixel_names != stroke_names:
        only_pix = sorted(set(pixel_names) - set(stroke_names))
        only_str = sorted(set(stroke_names) - set(pixel_names))
        if only_pix:
            errors.append(f"Only in assets/icons/: {', '.join(only_pix)}")
        if only_str:
            errors.append(f"Only in assets/icons-stroke/: {', '.join(only_str)}")

    missing_pix = [name for name in EXPECTED_ICONS if name not in set(pixel_names)]
    extra_pix = sorted(set(pixel_names) - expected_set)
    if missing_pix:
        errors.append(f"Missing pixel icon(s): {', '.join(missing_pix)}")
    if extra_pix:
        errors.append(f"Unexpected pixel icon(s): {', '.join(extra_pix)}")

    parsed_pixel: dict[str, list[tuple[int, int, int, int]]] = {}
    pixel_bitmaps: dict[bytes, list[str]] = {}
    pixel_weights: dict[str, int] = {}

    for svg_path in pixel_svgs:
        file_errors, rects, bitmap, px_count = validate_pixel_svg(svg_path)
        errors.extend(file_errors)
        parsed_pixel[svg_path.stem] = rects
        pixel_weights[svg_path.stem] = px_count
        if bitmap is not None:
            pixel_bitmaps.setdefault(bitmap, []).append(svg_path.stem)

    for names in pixel_bitmaps.values():
        if len(names) > 1:
            errors.append(f"Duplicate rendered pixel icons: {', '.join(sorted(names))}")

    parsed_stroke: dict[str, list[tuple[list[tuple[float, float]], bool]]] = {}
    stroke_lengths: dict[str, float] = {}
    for svg_path in stroke_svgs:
        file_errors, polylines, total_len = validate_stroke_svg(svg_path)
        errors.extend(file_errors)
        parsed_stroke[svg_path.stem] = polylines
        stroke_lengths[svg_path.stem] = total_len

    if errors:
        print(f"VALIDATION FAILED ({len(errors)} issue(s)):")
        for err in errors:
            print(f"  - {err}")
        return 1

    p_counts = list(pixel_weights.values())
    min_p_name = min(pixel_weights, key=pixel_weights.get)  # type: ignore[arg-type]
    max_p_name = max(pixel_weights, key=pixel_weights.get)  # type: ignore[arg-type]
    avg_p = sum(p_counts) / len(p_counts) if p_counts else 0.0

    s_lens = list(stroke_lengths.values())
    min_s_name = min(stroke_lengths, key=stroke_lengths.get)  # type: ignore[arg-type]
    max_s_name = max(stroke_lengths, key=stroke_lengths.get)  # type: ignore[arg-type]
    avg_s = sum(s_lens) / len(s_lens) if s_lens else 0.0

    print(
        f"OK: {len(pixel_svgs)} pixel + {len(stroke_svgs)} stroke icons valid, "
        f"identical name lists, 0 duplicates."
    )
    print(
        f"  Pixel weight:  min={pixel_weights[min_p_name]}px ({min_p_name}), "
        f"max={pixel_weights[max_p_name]}px ({max_p_name}), avg={avg_p:.1f}px"
    )
    print(
        f"  Stroke length: min={stroke_lengths[min_s_name]:.1f} ({min_s_name}), "
        f"max={stroke_lengths[max_s_name]:.1f} ({max_s_name}), avg={avg_s:.1f}"
    )

    title_font = load_font(20, bold=True)
    subtitle_font = load_font(12, bold=False)
    section_font = load_font(14, bold=True)
    label_font = load_font(12, bold=False)
    tiny_font = load_font(9, bold=False)

    total_w = OUTER_PAD * 2 + COLS * CELL_W + (COLS - 1) * CELL_GAP_X
    top_banner_h = 54
    footer_h = 28
    total_h = OUTER_PAD * 2 + top_banner_h + footer_h
    for _, names in EXPECTED_CATEGORIES:
        rows = (len(names) + COLS - 1) // COLS
        total_h += SECTION_HEADER_H + rows * CELL_H + (rows - 1) * CELL_GAP_Y + SECTION_GAP

    img = Image.new("RGB", (total_w, total_h), CANVAS_BG)
    draw = ImageDraw.Draw(img)

    draw.text(
        (OUTER_PAD, OUTER_PAD),
        f"Quetzal UI Icons ({len(EXPECTED_ICONS)} icons x 2 styles) — Pixel (16x16) vs Line (24x24)",
        fill=HEADER_TEXT,
        font=title_font,
    )
    draw.text(
        (OUTER_PAD, OUTER_PAD + 28),
        "Each tile: Dark (#FFF on #121212) | Light (#121212 on #FBF9FC) — left: PIXEL (32 / 24 / 16px)  |  right: LINE (32 / 24 / 16px)",
        fill=SUB_TEXT,
        font=subtitle_font,
    )

    cursor_y = OUTER_PAD + top_banner_h

    for category, names in EXPECTED_CATEGORIES:
        draw.text(
            (OUTER_PAD, cursor_y + 4),
            f"{category} ({len(names)})",
            fill=HEADER_TEXT,
            font=section_font,
        )
        draw.line(
            (OUTER_PAD, cursor_y + SECTION_HEADER_H - 6, total_w - OUTER_PAD, cursor_y + SECTION_HEADER_H - 6),
            fill=DIVIDER,
            width=1,
        )
        cursor_y += SECTION_HEADER_H

        for idx, name in enumerate(names):
            col = idx % COLS
            row = idx // COLS
            cx = OUTER_PAD + col * (CELL_W + CELL_GAP_X)
            cy = cursor_y + row * (CELL_H + CELL_GAP_Y)

            rects = parsed_pixel[name]
            polylines = parsed_stroke[name]

            for theme_idx, (bg, fg, frame, sub) in enumerate(
                [
                    (DARK_BG, DARK_FG, DARK_FRAME, DARK_SUB),
                    (LIGHT_BG, LIGHT_FG, LIGHT_FRAME, LIGHT_SUB),
                ]
            ):
                px = cx + theme_idx * PANEL_W
                draw.rectangle((px, cy, px + PANEL_W - 1, cy + PANEL_H - 1), fill=bg)

                # Vertical separator between pixel (left half) and line (right half)
                mid_x = px + PANEL_W // 2
                draw.line((mid_x, cy + 8, mid_x, cy + PANEL_H - 8), fill=frame, width=1)

                # Left half: PIXEL at 32px, 24px, 16px
                p32 = render_pixel_icon(rects, 32, fg)
                p24 = render_pixel_icon(rects, 24, fg)
                p16 = render_pixel_icon(rects, 16, fg)

                x_p32 = px + 8
                y_p32 = cy + 10
                draw.rectangle((x_p32 - 1, y_p32 - 1, x_p32 + 32, y_p32 + 32), outline=frame)
                paste_alpha(img, p32, x_p32, y_p32)
                draw.text((x_p32 + 9, y_p32 + 35), "32", fill=sub, font=tiny_font)

                x_p24 = x_p32 + 39
                y_p24 = cy + 14
                paste_alpha(img, p24, x_p24, y_p24)
                draw.text((x_p24 + 6, y_p32 + 35), "24", fill=sub, font=tiny_font)

                x_p16 = x_p24 + 31
                y_p16 = cy + 18
                paste_alpha(img, p16, x_p16, y_p16)
                draw.text((x_p16 + 2, y_p32 + 35), "16", fill=sub, font=tiny_font)

                # Right half: LINE at 32px, 24px, 16px
                s32 = render_stroke_icon(polylines, 32, fg)
                s24 = render_stroke_icon(polylines, 24, fg)
                s16 = render_stroke_icon(polylines, 16, fg)

                x_s32 = mid_x + 8
                y_s32 = cy + 10
                draw.rectangle((x_s32 - 1, y_s32 - 1, x_s32 + 32, y_s32 + 32), outline=frame)
                paste_alpha(img, s32, x_s32, y_s32)
                draw.text((x_s32 + 9, y_s32 + 35), "32", fill=sub, font=tiny_font)

                x_s24 = x_s32 + 39
                y_s24 = cy + 14
                paste_alpha(img, s24, x_s24, y_s24)
                draw.text((x_s24 + 6, y_s32 + 35), "24", fill=sub, font=tiny_font)

                x_s16 = x_s24 + 31
                y_s16 = cy + 18
                paste_alpha(img, s16, x_s16, y_s16)
                draw.text((x_s16 + 2, y_s32 + 35), "16", fill=sub, font=tiny_font)

            # Label bar
            draw.rectangle(
                (cx, cy + PANEL_H, cx + CELL_W - 1, cy + CELL_H - 1),
                fill=LABEL_BG,
            )
            draw.text((cx + 10, cy + PANEL_H + 6), name, fill=LABEL_TEXT, font=label_font)
            meta = f"pix {pixel_weights[name]}px  |  line {stroke_lengths[name]:.0f}u"
            draw.text((cx + CELL_W - 148, cy + PANEL_H + 7), meta, fill=SUB_TEXT, font=tiny_font)

        rows = (len(names) + COLS - 1) // COLS
        cursor_y += rows * CELL_H + (rows - 1) * CELL_GAP_Y + SECTION_GAP

    reused_summary = "Reutilizados de mk_icons (no duplicados): " + "  |  ".join(
        f"{k} -> {v}" for k, v in REUSED_FROM_MK_ICONS
    )
    draw.text((OUTER_PAD, cursor_y + 4), reused_summary, fill=SUB_TEXT, font=subtitle_font)

    img.save(out_path)
    print(f"Generated {out_path} ({total_w}x{total_h}px)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

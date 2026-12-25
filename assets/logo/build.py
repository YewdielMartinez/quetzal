#!/usr/bin/env python3
"""Deterministic generator for Quetzal logo SVGs, PNGs, ICOs, app-icon assets, and preview sheet.

Sources of truth:
  - bars.json: master vertical-bar Quetzalcoatlus (bar_width=10, bar_step=15)
  - bars-16.json, bars-24.json, bars-32.json: pixel-aligned small-size bar specs

Dependencies: Python 3.11+ and Pillow only (no network, no external renderers).
"""

from __future__ import annotations

import argparse
import io
import json
import struct
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw, ImageFont

LOGO_DIR = Path(__file__).resolve().parent
ASSETS_DIR = LOGO_DIR.parent
APP_ICON_DIR = ASSETS_DIR / "app-icon"
REPO_PARENT = ASSETS_DIR.parent.parent
SELACHI_ASSETS = REPO_PARENT / "assets"
DRONTE_LOGO = REPO_PARENT / "dronte" / "assets" / "logo"

SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
PIXEL_BAR_SIZES = {16, 24, 32}
MEDIUM_SIZES = {48, 64}

THEMES: dict[str, dict[str, Any]] = {
    "dark": {
        "bg": "#14161c",
        "stroke": "#2d323e",
        "stroke_width": 6,
        "colors": {
            "w": "#eceef2",
            "l": "#b8bbc2",
            "m": "#9fa2aa",
            "d": "#7a7d85",
        },
    },
    "light": {
        "bg": "#f5f6f9",
        "stroke": "#ced3de",
        "stroke_width": 7,
        "colors": {
            "w": "#181b22",
            "l": "#424854",
            "m": "#5e6573",
            "d": "#828998",
        },
    },
}

FRAME_512 = {
    "x": 26,
    "y": 26,
    "size": 460,
    "rx": 108,
}


def hex_to_rgba(color: str) -> tuple[int, int, int, int]:
    color = color.lstrip("#")
    return (
        int(color[0:2], 16),
        int(color[2:4], 16),
        int(color[4:6], 16),
        255,
    )


def load_bars(path: Path) -> dict[str, Any]:
    with path.open("r", encoding="utf-8") as fh:
        return json.load(fh)


def format_num(value: float) -> str:
    if float(value).is_integer():
        return str(int(value))
    return f"{value:g}"


def render_bar_rects(data: dict[str, Any], indent: str = "    ") -> list[str]:
    bar_width = data["bar_width"]
    lines: list[str] = []
    for col in data["columns"]:
        x = format_num(col["x"])
        w = format_num(bar_width)
        for seg in col["segments"]:
            cls = seg["class"]
            y = format_num(seg["y"])
            h = format_num(seg["height"])
            lines.append(
                f'{indent}<rect class="{cls}" x="{x}" y="{y}" width="{w}" height="{h}" />'
            )
    return lines


def build_framed_svg(data: dict[str, Any], theme_name: str) -> str:
    theme = THEMES[theme_name]
    colors = theme["colors"]
    tf = data["framed_transform"]
    transform = (
        f"translate({format_num(tf['tx'])}, {format_num(tf['ty'])}) "
        f"scale({format_num(tf['scale'])})"
    )
    rects = "\n".join(render_bar_rects(data))
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" '
        'width="512" height="512" shape-rendering="crispEdges">\n'
        "  <defs>\n"
        "    <style>\n"
        f"      .w {{ fill: {colors['w']}; }}\n"
        f"      .l {{ fill: {colors['l']}; }}\n"
        f"      .m {{ fill: {colors['m']}; }}\n"
        f"      .d {{ fill: {colors['d']}; }}\n"
        "    </style>\n"
        "  </defs>\n"
        f'  <rect x="{FRAME_512["x"]}" y="{FRAME_512["y"]}" '
        f'width="{FRAME_512["size"]}" height="{FRAME_512["size"]}" '
        f'rx="{FRAME_512["rx"]}" ry="{FRAME_512["rx"]}" '
        f'fill="{theme["bg"]}" stroke="{theme["stroke"]}" '
        f'stroke-width="{theme["stroke_width"]}" '
        'shape-rendering="geometricPrecision" />\n'
        f'  <g transform="{transform}">\n'
        f"{rects}\n"
        "  </g>\n"
        "</svg>\n"
    )


def build_mark_svg(data: dict[str, Any]) -> str:
    colors = THEMES["dark"]["colors"]
    tf = data["mark_transform"]
    transform = (
        f"translate({format_num(tf['tx'])}, {format_num(tf['ty'])}) "
        f"scale({format_num(tf['scale'])})"
    )
    rects = "\n".join(render_bar_rects(data))
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" '
        'width="512" height="512" shape-rendering="crispEdges">\n'
        "  <defs>\n"
        "    <style>\n"
        f"      .w {{ fill: {colors['w']}; }}\n"
        f"      .l {{ fill: {colors['l']}; }}\n"
        f"      .m {{ fill: {colors['m']}; }}\n"
        f"      .d {{ fill: {colors['d']}; }}\n"
        "    </style>\n"
        "  </defs>\n"
        f'  <g transform="{transform}">\n'
        f"{rects}\n"
        "  </g>\n"
        "</svg>\n"
    )


def build_mark_adaptive_svg(data: dict[str, Any]) -> str:
    light_colors = THEMES["light"]["colors"]
    dark_colors = THEMES["dark"]["colors"]
    tf = data["mark_transform"]
    transform = (
        f"translate({format_num(tf['tx'])}, {format_num(tf['ty'])}) "
        f"scale({format_num(tf['scale'])})"
    )
    rects = "\n".join(render_bar_rects(data))
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" '
        'width="512" height="512" shape-rendering="crispEdges">\n'
        "  <defs>\n"
        "    <style>\n"
        "      /* Default: light mode (dark charcoal Quetzalcoatlus) */\n"
        f"      .w {{ fill: {light_colors['w']}; }}\n"
        f"      .l {{ fill: {light_colors['l']}; }}\n"
        f"      .m {{ fill: {light_colors['m']}; }}\n"
        f"      .d {{ fill: {light_colors['d']}; }}\n"
        "\n"
        "      /* Dark mode (light gray Quetzalcoatlus) */\n"
        "      @media (prefers-color-scheme: dark) {\n"
        f"        .w {{ fill: {dark_colors['w']}; }}\n"
        f"        .l {{ fill: {dark_colors['l']}; }}\n"
        f"        .m {{ fill: {dark_colors['m']}; }}\n"
        f"        .d {{ fill: {dark_colors['d']}; }}\n"
        "      }\n"
        "    </style>\n"
        "  </defs>\n"
        f'  <g transform="{transform}">\n'
        f"{rects}\n"
        "  </g>\n"
        "</svg>\n"
    )


def render_rounded_frame(
    size: int,
    x: float,
    y: float,
    frame_size: float,
    rx: float,
    stroke_width: float,
    bg_hex: str,
    stroke_hex: str,
    ss: int = 4,
) -> Image.Image:
    """Render an anti-aliased rounded square frame via supersampling."""
    hi = size * ss
    img = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    half_sw = stroke_width / 2.0
    x0 = (x - half_sw) * ss
    y0 = (y - half_sw) * ss
    x1 = (x + frame_size + half_sw) * ss - 1
    y1 = (y + frame_size + half_sw) * ss - 1
    rad = (rx + half_sw) * ss
    sw = max(1, round(stroke_width * ss))

    draw.rounded_rectangle(
        [x0, y0, x1, y1],
        radius=rad,
        fill=hex_to_rgba(bg_hex),
        outline=hex_to_rgba(stroke_hex),
        width=sw,
    )
    if ss == 1:
        return img
    return img.resize((size, size), Image.Resampling.LANCZOS)


def render_pixel_small_png(small_data: dict[str, Any], theme_name: str) -> Image.Image:
    """Render 16, 24, or 32 directly from its pixel-aligned bars-{size}.json."""
    theme = THEMES[theme_name]
    size = int(small_data["canvas"])
    frame = small_data["frame"]
    img = render_rounded_frame(
        size=size,
        x=frame["x"],
        y=frame["y"],
        frame_size=frame["size"],
        rx=frame["rx"],
        stroke_width=frame["stroke_width"],
        bg_hex=theme["bg"],
        stroke_hex=theme["stroke"],
        ss=4,
    )
    bar_w = int(small_data["bar_width"])
    palette = {k: hex_to_rgba(v) for k, v in theme["colors"].items()}
    draw = ImageDraw.Draw(img)
    for col in small_data["columns"]:
        x0 = int(col["x"])
        x1 = x0 + bar_w - 1
        for seg in col["segments"]:
            y0 = int(seg["y"])
            y1 = y0 + int(seg["height"]) - 1
            if y1 >= y0 and x1 >= x0:
                draw.rectangle([x0, y0, x1, y1], fill=palette[seg["class"]])
    return img


def render_medium_png(data: dict[str, Any], size: int, theme_name: str) -> Image.Image:
    """Render 48 and 64 cleanly from bars.json using supersampled bars without moire."""
    theme = THEMES[theme_name]
    ratio = size / 512.0
    frame_img = render_rounded_frame(
        size=size,
        x=FRAME_512["x"] * ratio,
        y=FRAME_512["y"] * ratio,
        frame_size=FRAME_512["size"] * ratio,
        rx=FRAME_512["rx"] * ratio,
        stroke_width=max(1.0, theme["stroke_width"] * ratio),
        bg_hex=theme["bg"],
        stroke_hex=theme["stroke"],
        ss=4,
    )

    tf = data["framed_transform"]
    tx = tf["tx"] * ratio
    ty = tf["ty"] * ratio
    sc = tf["scale"] * ratio
    # At 48px, bridge the tiny bar gaps so the silhouette stays crisp like Selachi/Dronte.
    # At 64px, use slight bar texture (width 13/15) so it hints at bars without moire.
    eff_w = data["bar_step"] if size <= 48 else 12.5
    ss = 8
    hi = size * ss
    layer = Image.new("RGBA", (hi, hi), hex_to_rgba(theme["colors"]["w"])[:3] + (0,))
    draw = ImageDraw.Draw(layer)
    palette = {k: hex_to_rgba(v) for k, v in theme["colors"].items()}
    for col in data["columns"]:
        x0 = (tx + col["x"] * sc) * ss
        x1 = (tx + (col["x"] + eff_w) * sc) * ss - 1
        for seg in col["segments"]:
            y0 = (ty + seg["y"] * sc) * ss
            y1 = (ty + (seg["y"] + seg["height"]) * sc) * ss - 1
            if y1 >= y0 and x1 >= x0:
                draw.rectangle([x0, y0, x1, y1], fill=palette[seg["class"]])
    down = layer.resize((size, size), Image.Resampling.BOX)
    return Image.alpha_composite(frame_img, down)


def render_large_png(data: dict[str, Any], size: int, theme_name: str) -> Image.Image:
    """Render a framed icon at 128..1024 from bars.json on exact integer pixels."""
    theme = THEMES[theme_name]
    ratio = size / 512.0
    ss = 2 if size >= 1024 else 4

    frame_img = render_rounded_frame(
        size=size,
        x=FRAME_512["x"] * ratio,
        y=FRAME_512["y"] * ratio,
        frame_size=FRAME_512["size"] * ratio,
        rx=FRAME_512["rx"] * ratio,
        stroke_width=theme["stroke_width"] * ratio,
        bg_hex=theme["bg"],
        stroke_hex=theme["stroke"],
        ss=ss,
    )

    tf = data["framed_transform"]
    tx = tf["tx"] * ratio
    ty = tf["ty"] * ratio
    sc = tf["scale"] * ratio
    bar_w = data["bar_width"]
    palette = {k: hex_to_rgba(v) for k, v in theme["colors"].items()}

    draw = ImageDraw.Draw(frame_img)
    for col in data["columns"]:
        x0 = round(tx + col["x"] * sc)
        x1 = round(tx + (col["x"] + bar_w) * sc) - 1
        for seg in col["segments"]:
            y0 = round(ty + seg["y"] * sc)
            y1 = round(ty + (seg["y"] + seg["height"]) * sc) - 1
            if y1 >= y0 and x1 >= x0:
                draw.rectangle([x0, y0, x1, y1], fill=palette[seg["class"]])
    return frame_img


def png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, format="PNG", compress_level=9)
    return buf.getvalue()


def write_ico(images_by_size: dict[int, Image.Image], dest: Path) -> None:
    """Write a deterministic multi-size Windows ICO embedding exact PNG frames."""
    entries: list[tuple[int, bytes]] = [(s, png_bytes(images_by_size[s])) for s in ICO_SIZES]
    count = len(entries)
    header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    directory = bytearray()
    payload = bytearray()

    for s, data in entries:
        dim = 0 if s >= 256 else s
        directory.extend(
            struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        )
        payload.extend(data)
        offset += len(data)

    dest.write_bytes(header + bytes(directory) + bytes(payload))


def load_selachi_png(theme_name: str, size: int) -> Image.Image | None:
    folder = "app-icon" if theme_name == "dark" else "app-icon-light"
    path = SELACHI_ASSETS / folder / "png" / f"{size}x{size}.png"
    if not path.is_file():
        return None
    return Image.open(path).convert("RGBA")


def load_dronte_png(theme_name: str, size: int) -> Image.Image | None:
    path = DRONTE_LOGO / theme_name / f"{size}x{size}.png"
    if not path.is_file():
        return None
    return Image.open(path).convert("RGBA")


def build_preview(
    rendered: dict[str, dict[int, Image.Image]], label: str = "QUETZAL"
) -> Image.Image:
    """Build preview.png with both themes, 8x zooms of 16/24/32, and all 3 siblings."""
    font = ImageFont.load_default()
    pad = 24
    gap = 18
    row_sizes = [16, 24, 32, 48, 64, 128, 256, 512]

    strip_w = sum(row_sizes) + gap * (len(row_sizes) - 1) + pad * 2
    small_8x_w = (16 + 24 + 32) * 8 * 2 + gap * 5 + 48 + pad * 2
    comp_sizes = [256, 64, 32, 16]
    # Each theme row shows 3 siblings side-by-side at 256, 64, 32, 16
    comp_row_w = sum(s * 3 + 12 * 2 for s in comp_sizes) + gap * (len(comp_sizes) - 1) + pad * 2
    big_1024_w = 1024 * 2 + 32 + pad * 2

    canvas_w = max(strip_w, small_8x_w, comp_row_w, big_1024_w)

    h_strip = 512 + 54
    h_small = 32 * 8 + 64
    h_comp = 256 + 76
    h_1024 = 1024 + 60
    canvas_h = (
        pad
        + h_strip
        + pad
        + h_strip
        + pad
        + h_small
        + pad
        + h_comp
        + pad
        + h_comp
        + pad
        + h_1024
        + pad
    )

    canvas = Image.new("RGBA", (canvas_w, canvas_h), (42, 46, 56, 255))
    draw = ImageDraw.Draw(canvas)

    def draw_section_box(
        y_top: int,
        height: int,
        bg: tuple[int, int, int, int],
        title: str,
        fg: tuple[int, int, int, int],
    ) -> None:
        draw.rounded_rectangle(
            [pad // 2, y_top, canvas_w - pad // 2, y_top + height],
            radius=12,
            fill=bg,
        )
        draw.text((pad, y_top + 10), title, fill=fg, font=font)

    cursor_y = pad

    # 1. Dark theme 1x (16..512)
    draw_section_box(
        cursor_y,
        h_strip,
        (28, 31, 39, 255),
        f"{label} DARK - 1x (16, 24, 32, 48, 64, 128, 256, 512)",
        (220, 224, 232, 255),
    )
    cx = pad
    base_y = cursor_y + 34
    for s in row_sizes:
        im = rendered["dark"][s]
        iy = base_y + (512 - s) // 2
        canvas.alpha_composite(im, (cx, iy))
        draw.text((cx, base_y + 512 + 2), f"{s}", fill=(160, 166, 178, 255), font=font)
        cx += s + gap
    cursor_y += h_strip + pad

    # 2. Light theme 1x (16..512)
    draw_section_box(
        cursor_y,
        h_strip,
        (226, 230, 238, 255),
        f"{label} LIGHT - 1x (16, 24, 32, 48, 64, 128, 256, 512)",
        (32, 36, 46, 255),
    )
    cx = pad
    base_y = cursor_y + 34
    for s in row_sizes:
        im = rendered["light"][s]
        iy = base_y + (512 - s) // 2
        canvas.alpha_composite(im, (cx, iy))
        draw.text((cx, base_y + 512 + 2), f"{s}", fill=(72, 78, 92, 255), font=font)
        cx += s + gap
    cursor_y += h_strip + pad

    # 3. Small sizes at 8x (nearest-neighbor pixel inspection)
    draw_section_box(
        cursor_y,
        h_small,
        (56, 61, 74, 255),
        "SMALL SIZES AT 8x (PIXEL-ALIGNED: 16x8=128, 24x8=192, 32x8=256) - DARK & LIGHT",
        (236, 238, 242, 255),
    )
    cx = pad
    base_y = cursor_y + 36
    for theme_name in ("dark", "light"):
        for s in (16, 24, 32):
            zoom = rendered[theme_name][s].resize((s * 8, s * 8), Image.Resampling.NEAREST)
            iy = base_y + (256 - s * 8) // 2
            canvas.alpha_composite(zoom, (cx, iy))
            draw.text(
                (cx, base_y + 256 + 4),
                f"{theme_name} {s}px (8x)",
                fill=(210, 214, 224, 255),
                font=font,
            )
            cx += s * 8 + gap
        cx += 36
    cursor_y += h_small + pad

    # 4 & 5. Family comparison: Selachi vs Dronte vs Quetzal (Dark & Light)
    for theme_name, box_bg, title_fg, label_fg in (
        ("dark", (34, 38, 48, 255), (236, 238, 242, 255), (210, 214, 224, 255)),
        ("light", (226, 230, 238, 255), (32, 36, 46, 255), (56, 62, 74, 255)),
    ):
        draw_section_box(
            cursor_y,
            h_comp,
            box_bg,
            f"FAMILY COMPARISON ({theme_name.upper()}): SELACHI / DRONTE / {label} (256, 64, 32, 16)",
            title_fg,
        )
        cx = pad
        base_y = cursor_y + 38
        for s in comp_sizes:
            sel = load_selachi_png(theme_name, s)
            dro = load_dronte_png(theme_name, s)
            que = rendered[theme_name][s]
            iy = base_y + (256 - s) // 2
            if sel is not None:
                canvas.alpha_composite(sel, (cx, iy))
            if dro is not None:
                canvas.alpha_composite(dro, (cx + s + 12, iy))
            canvas.alpha_composite(que, (cx + (s + 12) * 2, iy))
            draw.text((cx, base_y + 256 + 6), f"S / D / Q ({s}px)", fill=label_fg, font=font)
            cx += s * 3 + 24 + gap + 12
        cursor_y += h_comp + pad

    # 6. 1024x1024 at 1x (Dark & Light)
    draw_section_box(
        cursor_y,
        h_1024,
        (48, 53, 64, 255),
        "1024x1024 AT 1x - DARK & LIGHT",
        (236, 238, 242, 255),
    )
    base_y = cursor_y + 36
    canvas.alpha_composite(rendered["dark"][1024], (pad, base_y))
    canvas.alpha_composite(rendered["light"][1024], (pad + 1024 + 32, base_y))

    return canvas


def build_logo(
    logo_dir: Path, app_icon_dir: Path, label: str = "QUETZAL"
) -> dict[str, dict[int, Image.Image]]:
    master = load_bars(logo_dir / "bars.json")
    small_specs = {
        s: load_bars(logo_dir / f"bars-{s}.json") for s in sorted(PIXEL_BAR_SIZES)
    }

    # Write SVGs
    (logo_dir / "icon-dark.svg").write_text(
        build_framed_svg(master, "dark"), encoding="utf-8", newline="\n"
    )
    (logo_dir / "icon-light.svg").write_text(
        build_framed_svg(master, "light"), encoding="utf-8", newline="\n"
    )
    (logo_dir / "mark.svg").write_text(
        build_mark_svg(master), encoding="utf-8", newline="\n"
    )
    (logo_dir / "mark-adaptive.svg").write_text(
        build_mark_adaptive_svg(master), encoding="utf-8", newline="\n"
    )

    # Write dark/ and light/ PNGs + ICOs
    rendered: dict[str, dict[int, Image.Image]] = {"dark": {}, "light": {}}
    for theme_name in ("dark", "light"):
        out_dir = logo_dir / theme_name
        out_dir.mkdir(parents=True, exist_ok=True)
        for s in SIZES:
            if s in PIXEL_BAR_SIZES:
                img = render_pixel_small_png(small_specs[s], theme_name)
            elif s in MEDIUM_SIZES:
                img = render_medium_png(master, s, theme_name)
            else:
                img = render_large_png(master, s, theme_name)
            rendered[theme_name][s] = img
            (out_dir / f"{s}x{s}.png").write_bytes(png_bytes(img))
        write_ico(rendered[theme_name], out_dir / "icon.ico")

    # Write app-icon files (quetzal-16.png .. quetzal-256.png + quetzal.ico)
    app_icon_dir.mkdir(parents=True, exist_ok=True)
    for s in ICO_SIZES:
        (app_icon_dir / f"quetzal-{s}.png").write_bytes(png_bytes(rendered["dark"][s]))
    write_ico(rendered["dark"], app_icon_dir / "quetzal.ico")

    # Write preview.png
    preview = build_preview(rendered, label=label)
    (logo_dir / "preview.png").write_bytes(png_bytes(preview))
    return rendered


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Build Quetzal family logo SVGs, PNGs, ICOs, app icons, and preview sheet."
    )
    parser.add_argument(
        "--dir",
        type=Path,
        default=None,
        help="Input/output directory containing bars.json and bars-{16,24,32}.json (default: assets/logo).",
    )
    parser.add_argument(
        "--app-icon-dir",
        type=Path,
        default=None,
        help="Directory for quetzal-{16..256}.png and quetzal.ico (default: assets/app-icon for default --dir, or --dir otherwise).",
    )
    parser.add_argument(
        "--label",
        type=str,
        default="QUETZAL",
        help="Label used in preview.png headings (default: QUETZAL).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> None:
    args = parse_args(argv)
    if args.dir is None:
        logo_dir = LOGO_DIR
        app_icon_dir = args.app_icon_dir.resolve() if args.app_icon_dir else APP_ICON_DIR
    else:
        logo_dir = args.dir.resolve()
        app_icon_dir = args.app_icon_dir.resolve() if args.app_icon_dir else logo_dir

    build_logo(logo_dir, app_icon_dir, label=args.label)
    print(f"Built {args.label} logo assets in {logo_dir} and app icons in {app_icon_dir}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Generate assets/logo-alt/comparativa.png comparing:
  1. Quetzalcoatlus (current assets/logo/)
  2. Serpiente (assets/logo-alt/serpiente/)
  3. Serpiente emplumada / Quetzalcoatl (assets/logo-alt/serpiente-alada/)

Includes:
  - 3 options side-by-side in Dark and Light at 256, 64, 32, and 16 px
  - 8x pixel-aligned zoom strip (16, 24, 32 px) for all 3 options
  - Family rows: Selachi / Dronte / each option in Dark and Light at 128, 64, 32, 16 px
"""

from __future__ import annotations

import io
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ALT_DIR = Path(__file__).resolve().parent
ASSETS_DIR = ALT_DIR.parent
REPO_PARENT = ASSETS_DIR.parent.parent

SELACHI_ASSETS = REPO_PARENT / "assets"
DRONTE_LOGO = REPO_PARENT / "dronte" / "assets" / "logo"

OPTIONS = [
    ("Quetzalcoatlus (actual)", ASSETS_DIR / "logo"),
    ("Serpiente", ALT_DIR / "serpiente"),
    ("Serpiente emplumada", ALT_DIR / "serpiente-alada"),
]


def load_png(path: Path) -> Image.Image | None:
    if not path.is_file():
        return None
    return Image.open(path).convert("RGBA")


def load_selachi(theme: str, size: int) -> Image.Image | None:
    folder = "app-icon" if theme == "dark" else "app-icon-light"
    return load_png(SELACHI_ASSETS / folder / "png" / f"{size}x{size}.png")


def load_dronte(theme: str, size: int) -> Image.Image | None:
    return load_png(DRONTE_LOGO / theme / f"{size}x{size}.png")


def load_option(base_dir: Path, theme: str, size: int) -> Image.Image:
    im = load_png(base_dir / theme / f"{size}x{size}.png")
    assert im is not None, f"Missing {base_dir / theme / f'{size}x{size}.png'}"
    return im


def load_font(size: int) -> ImageFont.ImageFont | ImageFont.FreeTypeFont:
    for candidate in (
        "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "C:/Windows/Fonts/consola.ttf",
    ):
        p = Path(candidate)
        if p.is_file():
            return ImageFont.truetype(str(p), size)
    return ImageFont.load_default()


def build_comparativa() -> Image.Image:
    font_title = load_font(20)
    font_sec = load_font(15)
    font_lbl = load_font(13)
    font_sm = load_font(12)

    pad = 28
    gap = 20
    inner_gap = 14

    # Section widths calculation
    # Options side-by-side row: 3 options at 256, 64, 32, 16
    opt_sizes = [256, 64, 32, 16]
    opt_groups_w = (
        sum(s * 3 + inner_gap * 2 for s in opt_sizes) + 38 * (len(opt_sizes) - 1)
    )

    # 8x zoom row: 3 options x (16*8 + 24*8 + 32*8) in Dark, or stacked Dark + Light
    # Let's do 3 options side-by-side, each showing 16(8x), 24(8x), 32(8x) -> per option width = 128+192+256 + 2*12 = 600
    # 3 options x 600 + 2*36 = 1872 -> fits nicely!
    zoom_per_opt_w = (16 + 24 + 32) * 8 + 12 * 2  # 600
    zoom_row_w = zoom_per_opt_w * 3 + 36 * 2  # 1872

    # Family rows: each row has label col (220px) + groups for [128, 64, 32, 16] of (Selachi, Dronte, Option)
    fam_sizes = [128, 64, 32, 16]
    fam_label_w = 230
    fam_groups_w = (
        fam_label_w
        + sum(s * 3 + 12 * 2 for s in fam_sizes)
        + 36 * (len(fam_sizes) - 1)
    )

    canvas_w = max(opt_groups_w, zoom_row_w, fam_groups_w) + pad * 2

    # Section heights
    h_header = 54
    h_opt_sec = 256 + 88  # title + 256 icon + captions
    h_zoom_sec = 256 + 92  # one theme per 8x section? Let's show Dark 8x AND Light 8x cleanly!
    h_fam_sec = 46 + 3 * (128 + 34) + 12  # title + 3 rows

    canvas_h = (
        pad
        + h_header
        + 18
        + h_opt_sec
        + 20
        + h_opt_sec
        + 20
        + h_zoom_sec
        + 20
        + h_zoom_sec
        + 20
        + h_fam_sec
        + 20
        + h_fam_sec
        + pad
    )

    canvas = Image.new("RGBA", (canvas_w, canvas_h), (34, 38, 48, 255))
    draw = ImageDraw.Draw(canvas)

    def draw_box(y: int, h: int, bg: tuple[int, int, int, int]) -> None:
        draw.rounded_rectangle([pad // 2, y, canvas_w - pad // 2, y + h], radius=14, fill=bg)

    y = pad

    # Header
    draw_box(y, h_header, (22, 25, 33, 255))
    draw.text(
        (pad, y + 15),
        "QUETZAL — COMPARATIVA DE LOGOS:  1. Quetzalcoatlus (actual)   |   2. Serpiente   |   3. Serpiente emplumada (Quetzalcoatl)",
        fill=(236, 238, 242, 255),
        font=font_title,
    )
    y += h_header + 18

    # Sections 1 & 2: 3 options side-by-side at 256, 64, 32, 16 (Dark & Light)
    for theme, bg, fg_title, fg_sub in (
        ("dark", (24, 27, 35, 255), (236, 238, 242, 255), (168, 174, 188, 255)),
        ("light", (228, 232, 240, 255), (26, 30, 40, 255), (72, 78, 92, 255)),
    ):
        draw_box(y, h_opt_sec, bg)
        draw.text(
            (pad, y + 14),
            f"OPCIONES LADO A LADO — TEMA {'OSCURO' if theme == 'dark' else 'CLARO'} (256, 64, 32, 16 px)",
            fill=fg_title,
            font=font_sec,
        )
        cx = pad
        base_y = y + 48
        for s in opt_sizes:
            for idx, (name, base_dir) in enumerate(OPTIONS):
                im = load_option(base_dir, theme, s)
                iy = base_y + (256 - s) // 2
                canvas.alpha_composite(im, (cx, iy))
                if s == 256:
                    draw.text((cx + 4, base_y + 256 + 8), f"{idx + 1}. {name}", fill=fg_sub, font=font_lbl)
                cx += s + inner_gap
            if s != 256:
                gx = cx - (s + inner_gap) * 3
                draw.text((gx, base_y + 256 + 8), f"1 / 2 / 3  ({s} px)", fill=fg_sub, font=font_sm)
            cx += 38 - inner_gap
        y += h_opt_sec + 20

    # Sections 3 & 4: 8x pixel-aligned inspection (16, 24, 32 px) for all 3 options (Dark & Light)
    for theme, bg, fg_title, fg_sub in (
        ("dark", (46, 50, 62, 255), (236, 238, 242, 255), (206, 210, 222, 255)),
        ("light", (214, 219, 230, 255), (26, 30, 40, 255), (62, 68, 82, 255)),
    ):
        draw_box(y, h_zoom_sec, bg)
        draw.text(
            (pad, y + 14),
            f"INSPECCION PIXEL-ALIGNED A 8x (16, 24, 32 px) — TEMA {'OSCURO' if theme == 'dark' else 'CLARO'}",
            fill=fg_title,
            font=font_sec,
        )
        cx = pad
        base_y = y + 48
        for idx, (name, base_dir) in enumerate(OPTIONS):
            opt_start_x = cx
            for s in (16, 24, 32):
                im = load_option(base_dir, theme, s)
                zoom = im.resize((s * 8, s * 8), Image.Resampling.NEAREST)
                iy = base_y + (256 - s * 8) // 2
                canvas.alpha_composite(zoom, (cx, iy))
                cx += s * 8 + 12
            draw.text(
                (opt_start_x, base_y + 256 + 8),
                f"{idx + 1}. {name} — 16 / 24 / 32 px (8x)",
                fill=fg_sub,
                font=font_lbl,
            )
            cx += 36 - 12
        y += h_zoom_sec + 20

    # Sections 5 & 6: Family rows (Selachi / Dronte / each option) in Dark & Light
    for theme, bg, row_bg, fg_title, fg_sub in (
        ("dark", (24, 27, 35, 255), (32, 36, 46, 255), (236, 238, 242, 255), (186, 192, 206, 255)),
        ("light", (228, 232, 240, 255), (216, 221, 232, 255), (26, 30, 40, 255), (56, 62, 74, 255)),
    ):
        draw_box(y, h_fam_sec, bg)
        draw.text(
            (pad, y + 14),
            f"FILA DE FAMILIA ({'OSCURO' if theme == 'dark' else 'CLARO'}): SELACHI / DRONTE / CADA OPCION (128, 64, 32, 16 px)",
            fill=fg_title,
            font=font_sec,
        )
        ry = y + 46
        for idx, (name, base_dir) in enumerate(OPTIONS):
            draw.rounded_rectangle(
                [pad - 6, ry, canvas_w - pad + 6, ry + 128 + 24],
                radius=10,
                fill=row_bg,
            )
            draw.text((pad + 6, ry + 42), f"Opcion {idx + 1}:", fill=fg_sub, font=font_sm)
            draw.text((pad + 6, ry + 60), name, fill=fg_title, font=font_lbl)
            draw.text((pad + 6, ry + 82), "Selachi / Dronte / Quetzal", fill=fg_sub, font=font_sm)

            cx = pad + fam_label_w
            for s in fam_sizes:
                sel = load_selachi(theme, s)
                dro = load_dronte(theme, s)
                opt = load_option(base_dir, theme, s)
                iy = ry + 6 + (128 - s) // 2
                if sel is not None:
                    canvas.alpha_composite(sel, (cx, iy))
                if dro is not None:
                    canvas.alpha_composite(dro, (cx + s + 12, iy))
                canvas.alpha_composite(opt, (cx + (s + 12) * 2, iy))
                draw.text((cx, ry + 128 + 8), f"S / D / Q ({s}px)", fill=fg_sub, font=font_sm)
                cx += s * 3 + 24 + 36
            ry += 128 + 34
        y += h_fam_sec + 20

    return canvas


def main() -> None:
    img = build_comparativa()
    out_path = ALT_DIR / "comparativa.png"
    buf = io.BytesIO()
    img.save(buf, format="PNG", compress_level=9)
    out_path.write_bytes(buf.getvalue())
    print(f"Wrote {out_path} ({img.size[0]}x{img.size[1]})")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Validation script for Quetzal logo and app-icon assets.

Checks:
  1. JSON schemas, allowed classes (w/l/m/d), non-overlapping sorted segments.
  2. SVG files contain only <rect> shape elements, crispEdges, and allowed palette colors.
  3. All PNG sizes exist with exact dimensions and RGBA mode.
  4. ICO files contain exact expected frames (16..256).
  5. assets/app-icon/quetzal-{16..256}.png and quetzal.ico exist and match dark renders.
  6. Deterministic rebuild check (optional --determinism flag or run twice).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

LOGO_DIR = Path(__file__).resolve().parent
APP_ICON_DIR = LOGO_DIR.parent / "app-icon"

ALLOWED_CLASSES = {"w", "l", "m", "d"}
ALLOWED_HEX = {
    "#14161c",
    "#2d323e",
    "#eceef2",
    "#b8bbc2",
    "#9fa2aa",
    "#7a7d85",
    "#f5f6f9",
    "#ced3de",
    "#181b22",
    "#424854",
    "#5e6573",
    "#828998",
}
SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
ALLOWED_SVG_TAGS = {"svg", "defs", "style", "g", "rect"}


def check_bars_json(path: Path, expected_canvas: int, expect_master: bool) -> list[str]:
    errors: list[str] = []
    if not path.is_file():
        return [f"Missing {path.name}"]
    data = json.loads(path.read_text(encoding="utf-8"))
    if data.get("canvas") != expected_canvas:
        errors.append(f"{path.name}: canvas={data.get('canvas')} != {expected_canvas}")
    if expect_master:
        if data.get("bar_width") != 10 or data.get("bar_step") != 15:
            errors.append(f"{path.name}: expected bar_width=10, bar_step=15")

    prev_x = None
    for col in data.get("columns", []):
        x = col["x"]
        if prev_x is not None and x <= prev_x:
            errors.append(f"{path.name}: column x={x} not strictly increasing after {prev_x}")
        if expect_master and prev_x is not None and (x - prev_x) % 15 != 0:
            errors.append(f"{path.name}: column x={x} not on 15-unit pitch")
        prev_x = x

        prev_end = None
        for seg in col.get("segments", []):
            y = seg["y"]
            h = seg["height"]
            cls = seg["class"]
            if cls not in ALLOWED_CLASSES:
                errors.append(f"{path.name}: invalid class {cls!r} at x={x}")
            if h <= 0:
                errors.append(f"{path.name}: non-positive height {h} at x={x}, y={y}")
            if prev_end is not None and y < prev_end:
                errors.append(
                    f"{path.name}: overlapping segments at x={x}: prev_end={prev_end} > y={y}"
                )
            if not expect_master:
                if not (0 <= x < expected_canvas and 0 <= y and y + h <= expected_canvas):
                    errors.append(
                        f"{path.name}: out of bounds rect x={x} y={y} h={h} on {expected_canvas}"
                    )
            prev_end = y + h
    return errors


def check_svg(path: Path) -> list[str]:
    errors: list[str] = []
    if not path.is_file():
        return [f"Missing {path.name}"]
    text = path.read_text(encoding="utf-8")
    root = ET.fromstring(text)
    if root.attrib.get("shape-rendering") != "crispEdges":
        errors.append(f"{path.name}: root missing shape-rendering='crispEdges'")
    for elem in root.iter():
        tag = elem.tag.split("}", 1)[-1]
        if tag not in ALLOWED_SVG_TAGS:
            errors.append(f"{path.name}: disallowed SVG element <{tag}>")
    hexes = {h.lower() for h in re.findall(r"#[0-9a-fA-F]{6}", text)}
    bad = hexes - ALLOWED_HEX
    if bad:
        errors.append(f"{path.name}: disallowed colors {sorted(bad)}")
    return errors


def check_ico(path: Path) -> list[str]:
    errors: list[str] = []
    if not path.is_file():
        return [f"Missing {path}"]
    raw = path.read_bytes()
    reserved, typ, count = struct.unpack("<HHH", raw[:6])
    if (reserved, typ) != (0, 1):
        return [f"{path}: invalid ICO header"]
    found_sizes: list[int] = []
    for i in range(count):
        w, h, _, _, _, bpp, size, offset = struct.unpack(
            "<BBBBHHII", raw[6 + i * 16 : 6 + (i + 1) * 16]
        )
        dim = 256 if w == 0 else w
        found_sizes.append(dim)
        if bpp != 32:
            errors.append(f"{path}: frame {dim} has bpp={bpp} != 32")
        frame_bytes = raw[offset : offset + size]
        if not frame_bytes.startswith(b"\x89PNG\r\n\x1a\n"):
            errors.append(f"{path}: frame {dim} is not PNG-encoded")
    if found_sizes != ICO_SIZES:
        errors.append(f"{path}: ICO frames {found_sizes} != {ICO_SIZES}")
    return errors


def hash_outputs(logo_dir: Path, app_icon_dir: Path) -> dict[str, str]:
    files = [
        logo_dir / "icon-dark.svg",
        logo_dir / "icon-light.svg",
        logo_dir / "mark.svg",
        logo_dir / "mark-adaptive.svg",
        logo_dir / "preview.png",
        logo_dir / "dark" / "icon.ico",
        logo_dir / "light" / "icon.ico",
        app_icon_dir / "quetzal.ico",
    ]
    for theme in ("dark", "light"):
        for s in SIZES:
            files.append(logo_dir / theme / f"{s}x{s}.png")
    for s in ICO_SIZES:
        files.append(app_icon_dir / f"quetzal-{s}.png")
    base = logo_dir.parent
    result: dict[str, str] = {}
    for p in files:
        if p.is_file():
            try:
                key = str(p.relative_to(base))
            except ValueError:
                key = str(p)
            result[key] = hashlib.sha256(p.read_bytes()).hexdigest()
    return result


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Validate Quetzal family logo assets and deterministic build."
    )
    parser.add_argument(
        "--dir",
        type=Path,
        default=None,
        help="Logo directory to validate (default: assets/logo).",
    )
    parser.add_argument(
        "--app-icon-dir",
        type=Path,
        default=None,
        help="App icon directory to validate (default: assets/app-icon for default --dir, or --dir otherwise).",
    )
    parser.add_argument(
        "--label",
        type=str,
        default="QUETZAL",
        help="Label passed to build.py during determinism re-run (default: QUETZAL).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.dir is None:
        logo_dir = LOGO_DIR
        app_icon_dir = args.app_icon_dir.resolve() if args.app_icon_dir else APP_ICON_DIR
        build_cmd = [sys.executable, str(LOGO_DIR / "build.py")]
    else:
        logo_dir = args.dir.resolve()
        app_icon_dir = args.app_icon_dir.resolve() if args.app_icon_dir else logo_dir
        build_cmd = [
            sys.executable,
            str(LOGO_DIR / "build.py"),
            "--dir",
            str(logo_dir),
            "--app-icon-dir",
            str(app_icon_dir),
            "--label",
            args.label,
        ]

    errors: list[str] = []

    errors.extend(check_bars_json(logo_dir / "bars.json", 512, expect_master=True))
    for s in (16, 24, 32):
        errors.extend(check_bars_json(logo_dir / f"bars-{s}.json", s, expect_master=False))

    for svg_name in ("icon-dark.svg", "icon-light.svg", "mark.svg", "mark-adaptive.svg"):
        errors.extend(check_svg(logo_dir / svg_name))

    for theme in ("dark", "light"):
        for s in SIZES:
            p = logo_dir / theme / f"{s}x{s}.png"
            if not p.is_file():
                errors.append(f"Missing {theme}/{s}x{s}.png")
                continue
            with Image.open(p) as im:
                if im.size != (s, s):
                    errors.append(f"{theme}/{s}x{s}.png: size {im.size} != {(s, s)}")
                if im.mode != "RGBA":
                    errors.append(f"{theme}/{s}x{s}.png: mode {im.mode} != RGBA")
        errors.extend(check_ico(logo_dir / theme / "icon.ico"))

    for s in ICO_SIZES:
        p = app_icon_dir / f"quetzal-{s}.png"
        if not p.is_file():
            errors.append(f"Missing quetzal-{s}.png in {app_icon_dir}")
            continue
        with Image.open(p) as im:
            if im.size != (s, s):
                errors.append(f"quetzal-{s}.png: size {im.size} != {(s, s)}")
        dark_p = logo_dir / "dark" / f"{s}x{s}.png"
        if dark_p.is_file() and p.read_bytes() != dark_p.read_bytes():
            errors.append(f"quetzal-{s}.png differs from dark/{s}x{s}.png")
    errors.extend(check_ico(app_icon_dir / "quetzal.ico"))

    if not (logo_dir / "preview.png").is_file():
        errors.append("Missing preview.png")

    # Determinism check: rebuild once and confirm byte-identical outputs
    before = hash_outputs(logo_dir, app_icon_dir)
    proc = subprocess.run(
        build_cmd,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        errors.append(f"build.py failed on determinism re-run: {proc.stderr}")
    else:
        after = hash_outputs(logo_dir, app_icon_dir)
        if before != after:
            diffs = [k for k in set(before) | set(after) if before.get(k) != after.get(k)]
            errors.append(f"Non-deterministic outputs: {sorted(diffs)}")

    if errors:
        for e in errors:
            print(f"FAIL: {e}")
        return 1

    print(f"OK: all {len(before)} generated files validated and deterministic.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

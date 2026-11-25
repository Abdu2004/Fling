#!/usr/bin/env python3
"""Generate Fling brand tokens and all platform icon assets from assets/logo/logo.png.

Deterministic: re-running produces identical output. Requires Pillow.
Usage: python3 scripts/gen-assets.py
"""
from __future__ import annotations

import json
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
LOGO = ROOT / "assets" / "logo" / "logo.png"
OUT = ROOT / "assets" / "generated"
DESIGN = ROOT / "design"

BRAND = {
    "name": "Fling",
    "tagline": "Fast, private, offline file sharing",
    "colors": {
        "primary": "#00D8F0",
        "primaryStrong": "#00F0F0",
        "accent": "#2E7CF6",
        "accentDeep": "#1E5FC8",
        "background": "#000B18",
        "surface": "#07131F",
        "surfaceAlt": "#0E1F31",
        "text": "#EAF6FF",
        "textMuted": "#8CA3B8",
        "success": "#31D0A0",
        "warning": "#F0B429",
        "danger": "#F0554D",
    },
    "gradient": ["#00F0F0", "#00A8F0", "#1E5FC8"],
}

ANDROID_DENSITIES = {  # legacy launcher icon size px
    "mdpi": 48,
    "hdpi": 72,
    "xhdpi": 96,
    "xxhdpi": 144,
    "xxxhdpi": 192,
}

ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]


def logo_rgba() -> Image.Image:
    im = Image.open(LOGO).convert("RGBA")
    side = max(im.size)
    square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    square.paste(im, ((side - im.width) // 2, (side - im.height) // 2))
    return square


def rounded(im: Image.Image, radius_ratio: float = 0.22) -> Image.Image:
    """Mask an image to a rounded square (transparent outside)."""
    size = im.width
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, size - 1, size - 1), radius=int(size * radius_ratio), fill=255
    )
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    out.paste(im, (0, 0), mask)
    return out


def main() -> None:
    if not LOGO.exists():
        raise SystemExit(f"logo not found: {LOGO}")
    OUT.mkdir(parents=True, exist_ok=True)
    DESIGN.mkdir(parents=True, exist_ok=True)

    (DESIGN / "brand.json").write_text(json.dumps(BRAND, indent=2) + "\n")

    base = logo_rgba()
    master = base.resize((1024, 1024), Image.LANCZOS)
    master.save(OUT / "icon-1024.png")

    # Windows .ico (multi-resolution)
    master.save(OUT / "app.ico", sizes=[(s, s) for s in ICO_SIZES])

    # Play Store 512px icon (opaque, square, no rounding per Play guidance)
    play = Image.new("RGBA", (512, 512), BRAND["colors"]["background"])
    play.alpha_composite(master.resize((512, 512), Image.LANCZOS).convert("RGBA"))
    play.convert("RGB").save(OUT / "play-icon-512.png")

    # Favicon
    master.resize((64, 64), Image.LANCZOS).save(OUT / "favicon-64.png")
    master.save(OUT / "favicon.ico", sizes=[(16, 16), (32, 32), (48, 48)])

    # Android legacy mipmaps (rounded, like launcher tiles)
    tile = rounded(master)
    for density, px in ANDROID_DENSITIES.items():
        d = OUT / "android" / f"mipmap-{density}"
        d.mkdir(parents=True, exist_ok=True)
        tile.resize((px, px), Image.LANCZOS).save(d / "ic_launcher.png")
        round_ = Image.new("RGBA", (px, px), (0, 0, 0, 0))
        mask = Image.new("L", (px, px), 0)
        ImageDraw.Draw(mask).ellipse((0, 0, px - 1, px - 1), fill=255)
        round_.paste(tile.resize((px, px), Image.LANCZOS), (0, 0), mask)
        round_.save(d / "ic_launcher_round.png")

    # Android adaptive icon: 432dp canvas, 108dp visible centre / 72dp safe zone.
    # The source art already contains its dark backdrop, so we treat it as the
    # background layer and ship a transparent foreground (see docs/reports).
    bg_dir = OUT / "android" / "ic_launcher_background.png"
    canvas = 432
    visible = int(canvas * 0.66)  # art sits in the 72/108 safe zone
    background = Image.new("RGBA", (canvas, canvas), BRAND["colors"]["background"])
    art = master.resize((visible, visible), Image.LANCZOS)
    background.alpha_composite(art, ((canvas - visible) // 2, (canvas - visible) // 2))
    background.convert("RGB").save(bg_dir)

    foreground = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    foreground.save(OUT / "android" / "ic_launcher_foreground.png")

    # Monochrome (Android 13 themed icon): luminance alpha mask of the art.
    mono = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    small = master.resize((visible, visible), Image.LANCZOS).convert("L")
    alpha = small.point(lambda v: 255 if v > 140 else 0)
    tint = Image.new("RGBA", (visible, visible), (255, 255, 255, 255))
    mono.paste(tint, ((canvas - visible) // 2, (canvas - visible) // 2), alpha)
    mono.save(OUT / "android" / "ic_launcher_monochrome.png")

    # Tray / window icons for desktop
    master.resize((32, 32), Image.LANCZOS).save(OUT / "tray-32.png")
    master.resize((256, 256), Image.LANCZOS).save(OUT / "icon-256.png")

    print("brand.json + icons written to", OUT)


if __name__ == "__main__":
    main()

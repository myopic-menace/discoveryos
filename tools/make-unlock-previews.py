#!/usr/bin/env python3
"""Draws a still picture of each unlock screen design, for Ground Control's
Settings, so a design can be seen before it is picked. It lays out the
theme's own pictures the way its Plymouth script does, at 1920x1200, with
four dots typed, and saves a smaller copy:

    python3 tools/make-unlock-previews.py

Needs Pillow. Run again after changing a theme's pictures or layout.
"""
import math
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent.parent
THEMES = HERE / "iso/airootfs/usr/share/plymouth/themes"
OUT = HERE / "iso/airootfs/usr/share/discovery/unlock-previews"
SW, SH = 1920, 1200
K = SH / 1800
SAVE_W = 720


def load(theme, name):
    img = Image.open(THEMES / theme / name).convert("RGBA")
    return img.resize((max(1, int(img.width * K)), max(1, int(img.height * K))), Image.LANCZOS)


def canvas(theme):
    bg = Image.open(THEMES / theme / "background.png").convert("RGBA")
    r = bg.width / bg.height
    w, h = (SW, int(SW / r)) if SW / SH > r else (int(SH * r), SH)
    bg = bg.resize((w, h), Image.LANCZOS)
    out = Image.new("RGBA", (SW, SH), (0, 0, 0, 255))
    out.alpha_composite(bg, ((SW - w) // 2, (SH - h) // 2))
    return out


def centre(out, img, cx, cy):
    out.alpha_composite(img, (int(cx - img.width / 2), int(cy - img.height / 2)))


def keyboard(out, theme):
    kb = load(theme, "keyboard.png")
    out.alpha_composite(kb, (int(SW * 0.04), int(SH * 0.955 - kb.height)))


def field_with_dots(out, theme, cy, dots=4):
    field = load(theme, "field.png")
    centre(out, field, SW / 2, cy)
    bullet = load(theme, "bullet.png")
    gap = bullet.width * 1.5
    x0 = SW / 2 - gap * (dots - 1) / 2
    for i in range(dots):
        centre(out, bullet, x0 + i * gap, cy)


def orbit():
    t = "discovery-orbit"
    out = canvas(t)
    cx, cy = SW / 2, SH * 0.44
    ring = load(t, "ring.png")
    centre(out, ring, cx, cy)
    centre(out, load(t, "mark.png"), cx, cy)
    dot = load(t, "dot.png")
    r = ring.width * 0.42
    for i in range(4):
        a = -math.pi / 2 + i * 2 * math.pi / 12
        centre(out, dot, cx + r * math.cos(a), cy + r * math.sin(a))
    centre(out, load(t, "prompt.png"), cx, SH * 0.74)
    keyboard(out, t)
    return out


def horizon():
    t = "discovery"
    out = canvas(t)
    centre(out, load(t, "wordmark.png"), SW / 2, SH * 0.24)
    centre(out, load(t, "star.png"), SW / 2, SH * 0.42)
    centre(out, load(t, "prompt.png"), SW / 2, SH * 0.61)
    field_with_dots(out, t, SH * 0.61 + 78 * K * 2)
    keyboard(out, t)
    return out


def koi():
    # Koi shows its koi only after the right password, so the picture is the
    # finished screen: the stars home and the two koi drawn in. Positions come
    # from the generated part of its script (tools/make-koi-art.py).
    import re
    t = "discovery-koi"
    script = (THEMES / t / f"{t}.script").read_text()
    at = {m[0]: (int(m[1]), int(m[2])) for m in re.findall(r"at\.(\w+)\.x = (\d+); at\.\1\.y = (\d+);", script)}
    out = Image.open(THEMES / t / "background.png").convert("RGBA").resize((SW, SH), Image.LANCZOS)
    for name in ("halo", "fish", "pisces", "msg_unlocking"):
        out.alpha_composite(Image.open(THEMES / t / f"{name.replace('_', '-')}.png").convert("RGBA"), at[name])
    glow = Image.open(THEMES / t / "star-glow.png").convert("RGBA")
    core = Image.open(THEMES / t / "star-core.png").convert("RGBA")
    for hx, hy, r, eye in re.findall(r"stars\.hx\[\d+\] = ([\d.]+); stars\.hy\[\d+\] = ([\d.]+);.*?stars\.r\[\d+\] = ([\d.]+); stars\.eye\[\d+\] = (\d)", script):
        x, y, r = float(hx), float(hy), float(r)
        g = glow.resize((int(r * 10 * 1.2), int(r * 10 * 1.2)), Image.LANCZOS)
        if eye == "0":
            g.putalpha(g.getchannel("A").point(lambda a: a // 2))
        centre(out, g, x, y)
        c = core.resize((max(2, int(r * 2 * 1.2)),) * 2, Image.LANCZOS)
        if eye == "0":
            c.putalpha(c.getchannel("A").point(lambda a: int(a * 0.55)))
        centre(out, c, x, y)
    return out


OUT.mkdir(parents=True, exist_ok=True)
for name, draw in [("orbit", orbit), ("horizon", horizon), ("koi", koi)]:
    img = draw().convert("RGB")
    img = img.resize((SAVE_W, int(SAVE_W * SH / SW)), Image.LANCZOS)
    img.save(OUT / f"{name}.png", optimize=True)
    print(f"{name}: {(OUT / f'{name}.png').stat().st_size // 1024} KB")

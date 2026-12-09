#!/usr/bin/env python3
"""Draws the unlock-screen pictures (the wallpapers are made by make-wallpapers.py).

The results are checked in, so building the ISO does not need this script.
Run it again only to change the artwork:  python3 tools/make-art.py
Needs: numpy, Pillow.
"""
import math
import os
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONTS = os.path.join(ROOT, "assets", "fonts")
THEME = os.path.join(ROOT, "iso", "airootfs", "usr", "share", "plymouth", "themes", "discovery")
WALL = os.path.join(ROOT, "iso", "airootfs", "usr", "share", "backgrounds", "discovery")

TEXT, TEXT2, MUTED = (240, 244, 250), (202, 212, 229), (169, 181, 202)
AQUA, PERI, TEAL, VIOLET, ROSE = (168, 228, 242), (191, 210, 255), (134, 220, 203), (179, 164, 232), (239, 168, 200)
RED, AMBER, DIVIDER, VOID = (255, 160, 154), (242, 211, 160), (67, 84, 107), (15, 22, 38)
GREEN = (94, 219, 140)


def lerp(a, b, t):
    return a + (b - a) * t


def text_png(text, font_file, size, color, path):
    font = ImageFont.truetype(os.path.join(FONTS, font_file), size)
    box = font.getbbox(text)
    w, h = box[2] + 8, font.getmetrics()[0] + font.getmetrics()[1] + 8
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(img).text((4, 4), text, font=font, fill=color + (255,))
    img.save(path)


def pill(w, h, outline, path, fill=(15, 22, 38, 184)):
    s = 4
    big = Image.new("RGBA", (w * s, h * s), (0, 0, 0, 0))
    ImageDraw.Draw(big).rounded_rectangle([s, s, w * s - s - 1, h * s - s - 1], radius=h * s // 2, fill=fill, outline=outline + (255,), width=2 * s)
    big.resize((w, h), Image.LANCZOS).save(path)


def star(size, path):
    s = 4
    n = size * s
    c, r = n / 2, n * 0.36
    k = r * 0.16
    big = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(big)
    pts = []
    corners = [((c, c - r), (c + k, c - k), (c + r, c)), ((c + r, c), (c + k, c + k), (c, c + r)),
               ((c, c + r), (c - k, c + k), (c - r, c)), ((c - r, c), (c - k, c - k), (c, c - r))]
    for p0, ctrl, p1 in corners:
        for i in range(24):
            t = i / 24
            pts.append(((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * ctrl[0] + t * t * p1[0],
                        (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * ctrl[1] + t * t * p1[1]))
    d.polygon(pts, fill=TEXT + (255,))
    glow = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([c - r * 0.9, c - r * 0.9, c + r * 0.9, c + r * 0.9], fill=AQUA + (120,))
    glow = glow.filter(ImageFilter.GaussianBlur(n * 0.09))
    Image.alpha_composite(glow, big).resize((size, size), Image.LANCZOS).save(path)


def main():
    os.makedirs(THEME, exist_ok=True)
    os.makedirs(WALL, exist_ok=True)

    # The wallpapers come from tools/make-wallpapers.py (run it first). The
    # unlock screens use the default one, Aurora, as their background.
    aurora().resize((1600, 900), Image.LANCZOS).save(os.path.join(THEME, "background.png"), optimize=True)

    # Everything below is drawn at twice its display size; the script scales it to the screen.
    lockup(84, os.path.join(THEME, "wordmark.png"))
    text_png("Type your password to unlock this computer", "Inter-Regular.ttf", 38, TEXT2, os.path.join(THEME, "prompt.png"))
    text_png("Type your PIN to unlock this computer", "Inter-Regular.ttf", 38, TEXT2, os.path.join(THEME, "prompt-pin.png"))
    text_png("That wasn't right. Try again.", "Inter-Regular.ttf", 34, RED, os.path.join(THEME, "wrong.png"))
    text_png("Starting DiscoveryOS", "Inter-Regular.ttf", 38, TEXT2, os.path.join(THEME, "starting.png"))
    text_png("Caps Lock is on", "Inter-Regular.ttf", 34, AMBER, os.path.join(THEME, "capslock.png"))
    text_png("Keyboard: English (US)", "Inter-Regular.ttf", 34, MUTED, os.path.join(THEME, "keyboard.png"))
    pill(760, 104, DIVIDER, os.path.join(THEME, "field.png"))
    pill(760, 104, RED, os.path.join(THEME, "field-wrong.png"))
    b = Image.new("RGBA", (80, 80), (0, 0, 0, 0))
    ImageDraw.Draw(b).ellipse([8, 8, 71, 71], fill=TEXT + (255,))
    b.resize((20, 20), Image.LANCZOS).save(os.path.join(THEME, "bullet.png"))
    star(120, os.path.join(THEME, "star.png"))
    for f in sorted(os.listdir(THEME)):
        print(f, os.path.getsize(os.path.join(THEME, f)))


def aurora():
    """The default wallpaper, which the unlock screens share."""
    return Image.open(os.path.join(WALL, "aurora.jpg")).convert("RGB")


LOGO_STOPS = [(134, 220, 203), (191, 210, 255), (179, 164, 232)]  # Brand/Logo.md
WORDMARK, WORD_ACCENT = (230, 236, 248), (191, 210, 255)


def logo_gradient(n, x0=40, x1=160):
    """The logo's diagonal gradient on an n-by-n picture (200-unit geometry)."""
    u = n / 200
    yy, xx = np.mgrid[0:n, 0:n].astype(np.float32)
    t = np.clip(((xx + yy) / u - 2 * x0) / (2 * (x1 - x0)), 0, 1)
    out = np.zeros((n, n, 3), np.float32)
    for i in range(3):
        out[..., i] = np.interp(t, [0, 0.5, 1], [c[i] for c in LOGO_STOPS])
    return out.astype(np.uint8)


def logo_mark(size, stroke=12, sat=10, core=24, parts=("orbit", "sat", "core")):
    """The Orbit logo without its tile: open ring, satellite in the gap, solid core."""
    s = 4
    n = size * s
    u = n / 200
    mask = Image.new("L", (n, n), 0)
    d = ImageDraw.Draw(mask)
    if "orbit" in parts:
        # PIL draws an arc's stroke inward from its box, so the box is half a stroke larger.
        r_out = 70 + stroke / 2
        box = [(100 - r_out) * u, (100 - r_out) * u, (100 + r_out) * u, (100 + r_out) * u]
        d.arc(box, start=-23, end=293, fill=255, width=int(round(stroke * u)))
        for ang in (-23, 293):  # round caps
            cx, cy = 100 + 70 * math.cos(math.radians(ang)), 100 + 70 * math.sin(math.radians(ang))
            d.ellipse([(cx - stroke / 2) * u, (cy - stroke / 2) * u, (cx + stroke / 2) * u, (cy + stroke / 2) * u], fill=255)
    if "sat" in parts:
        d.ellipse([(149.5 - sat) * u, (50.5 - sat) * u, (149.5 + sat) * u, (50.5 + sat) * u], fill=255)
    if "core" in parts:
        d.ellipse([(100 - core) * u, (100 - core) * u, (100 + core) * u, (100 + core) * u], fill=255)
    img = Image.fromarray(logo_gradient(n)).convert("RGBA")
    img.putalpha(mask)
    return img.resize((size, size), Image.LANCZOS)


def lockup(cap_px, path):
    """Mark and wordmark side by side: "Discovery" medium, "OS" light in the accent colour."""
    medium = ImageFont.truetype(os.path.join(FONTS, "SpaceGrotesk-Medium.ttf"), cap_px)
    light = ImageFont.truetype(os.path.join(FONTS, "SpaceGrotesk-Light.ttf"), cap_px)
    cap_h = medium.getbbox("D")[3] - medium.getbbox("D")[1]
    mark = logo_mark(int(cap_h * 1.7))
    gap = int(mark.width * 0.45)
    w1 = medium.getlength("Discovery")
    w2 = light.getlength("OS")
    asc, desc = medium.getmetrics()
    h = max(mark.height, asc + desc) + 8
    img = Image.new("RGBA", (int(mark.width + gap + w1 + w2) + 8, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # Centre the mark on the capital letters.
    text_y = (h - (asc + desc)) // 2
    cap_mid = text_y + medium.getbbox("D")[1] + cap_h / 2
    img.alpha_composite(mark, (4, int(cap_mid - mark.height / 2)))
    x = 4 + mark.width + gap
    d.text((x, text_y), "Discovery", font=medium, fill=WORDMARK + (255,))
    d.text((x + w1, text_y), "OS", font=light, fill=WORD_ACCENT + (255,))
    img.save(path)


def ring(size, color, path, stroke=4):
    """A thin glowing circle on a transparent background."""
    s = 4
    n = size * s
    pad = n * 0.08
    line = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    ImageDraw.Draw(line).ellipse([pad, pad, n - pad, n - pad], outline=color + (255,), width=stroke * s)
    glow = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([pad, pad, n - pad, n - pad], outline=color + (150,), width=stroke * s * 3)
    glow = glow.filter(ImageFilter.GaussianBlur(n * 0.02))
    Image.alpha_composite(glow, line).resize((size, size), Image.LANCZOS).save(path)


def dot(size, color, path, glow_color=None, glow_alpha=110):
    s = 4
    n = size * s
    core = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    ImageDraw.Draw(core).ellipse([n * 0.25, n * 0.25, n * 0.75, n * 0.75], fill=color + (255,))
    glow = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([n * 0.15, n * 0.15, n * 0.85, n * 0.85], fill=(glow_color or color) + (glow_alpha,))
    glow = glow.filter(ImageFilter.GaussianBlur(n * 0.08))
    Image.alpha_composite(glow, core).resize((size, size), Image.LANCZOS).save(path)


def card(w, h, radius, path):
    """Glass card: a translucent panel with a light edge and a soft shadow."""
    s = 2
    m = 60  # room for the shadow
    W, H = (w + 2 * m) * s, (h + 2 * m) * s
    shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle([m * s, (m + 14) * s, (m + w) * s, (m + h + 14) * s], radius=radius * s, fill=(3, 6, 14, 150))
    shadow = shadow.filter(ImageFilter.GaussianBlur(22 * s))
    panel = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(panel)
    d.rounded_rectangle([m * s, m * s, (m + w) * s, (m + h) * s], radius=radius * s, fill=(34, 43, 66, 196), outline=(255, 255, 255, 46), width=2 * s)
    out = Image.alpha_composite(shadow, panel)
    out.resize((w + 2 * m, h + 2 * m), Image.LANCZOS).save(path)


def common_text(theme, prompt, prompt_size):
    text_png(prompt, "Inter-Regular.ttf", prompt_size, TEXT2, os.path.join(theme, "prompt.png"))
    text_png(prompt.replace("password", "PIN"), "Inter-Regular.ttf", prompt_size, TEXT2, os.path.join(theme, "prompt-pin.png"))
    text_png("That wasn't right. Try again.", "Inter-Regular.ttf", 32, RED, os.path.join(theme, "wrong.png"))
    text_png("Starting DiscoveryOS", "Inter-Regular.ttf", prompt_size, TEXT2, os.path.join(theme, "starting.png"))
    text_png("Caps Lock is on", "Inter-Regular.ttf", 32, AMBER, os.path.join(theme, "capslock.png"))
    text_png("Keyboard: English (US)", "Inter-Regular.ttf", 34, MUTED, os.path.join(theme, "keyboard.png"))


def more_themes():
    themes = os.path.dirname(THEME)

    # Orbit: a ring; each key pressed adds a dot around it.
    orbit = os.path.join(themes, "discovery-orbit")
    os.makedirs(orbit, exist_ok=True)
    # Aurora, dimmed and softened so the ring and its dots stay the brightest things on screen.
    dim = aurora().resize((1280, 720), Image.LANCZOS).filter(ImageFilter.GaussianBlur(2))
    Image.blend(dim, Image.new("RGB", dim.size, (5, 8, 17)), 0.5).save(os.path.join(orbit, "background.png"), optimize=True)
    ring(480, AQUA, os.path.join(orbit, "ring.png"))
    ring(480, AMBER, os.path.join(orbit, "ring-wrong.png"))
    ring(480, GREEN, os.path.join(orbit, "ring-open.png"))
    dot(44, VIOLET, os.path.join(orbit, "dot.png"))
    # A new dot: thrown from the centre with a tail, bright when it lands, with a ripple.
    dot(44, TEXT, os.path.join(orbit, "dot-hot.png"), glow_color=AQUA, glow_alpha=230)
    dot(30, AQUA, os.path.join(orbit, "tail.png"))
    ring(480, (0xD3, 0xEF, 0xF7), os.path.join(orbit, "ring-bright.png"), stroke=6)
    for i in range(8):
        ring(40 + i * 14, AQUA, os.path.join(orbit, f"ripple-{i}.png"), stroke=2)
    # The centre of the ring is the logo's core, so ring, dots and core together echo the logo.
    logo_mark(300, parts=("core",)).crop((90, 90, 210, 210)).save(os.path.join(orbit, "mark.png"))
    common_text(orbit, "Type your password", 36)

    for t in (orbit,):
        print(os.path.basename(t), sum(os.path.getsize(os.path.join(t, f)) for f in os.listdir(t)) // 1024, "KB")


if __name__ == "__main__":
    main()
    more_themes()

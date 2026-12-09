#!/usr/bin/env python3
"""Draws the DiscoveryOS wallpapers (3840 x 2160) in the Noctilucent colours.

    python3 tools/make-wallpapers.py OUTPUT_FOLDER [name ...]

Needs: numpy, Pillow. The results are checked in; run this only to change them.
"""
import math
import os
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

W, H = 3840, 2160
AQUA, PERI, TEAL, VIOLET, ROSE = (168, 228, 242), (191, 210, 255), (134, 220, 203), (179, 164, 232), (239, 168, 200)
AMBER = (242, 211, 160)
LOGO = [TEAL, PERI, VIOLET]


def vertical(stops):
    """A top-to-bottom gradient from (position, colour) stops."""
    y = np.linspace(0, 1, H)
    img = np.zeros((H, W, 3), np.float32)
    for i in range(3):
        img[..., i] = np.interp(y, [s[0] for s in stops], [s[1][i] for s in stops])[:, None]
    return img


def ramp(t, colours):
    """Colour for each value of t (0..1) along a list of colours."""
    xs = np.linspace(0, 1, len(colours))
    return np.stack([np.interp(t, xs, [c[i] for c in colours]) for i in range(3)], axis=-1).astype(np.float32)


def stars(img, rng, count, top=0.0, bottom=1.0, lean=1.8, bright=1.0, glints=0):
    """Small soft stars between two heights; `lean` above 1 gathers them toward the top."""
    for n in range(count):
        sx = rng.random() * W
        sy = (top + (rng.random() ** lean) * (bottom - top)) * H
        b = (90 + rng.random() * 150) * bright
        r = 0.7 + rng.random() * 1.6
        big = n < glints
        if big:
            b, r = 250, 2.6 + rng.random() * 1.2
        reach = int(r * 3) + 1
        x0, y0 = int(sx), int(sy)
        for dy in range(-reach, reach + 1):
            for dx in range(-reach, reach + 1):
                px, py = x0 + dx, y0 + dy
                if 0 <= px < W and 0 <= py < H:
                    img[py, px] += b * math.exp(-(dx * dx + dy * dy) / (r * r))
        if big:  # a faint four-point glint
            for k in range(-26, 27):
                f = 110 * math.exp(-abs(k) / 7.0)
                if 0 <= x0 + k < W and 0 <= y0 < H:
                    img[y0, x0 + k] += f
                if 0 <= y0 + k < H and 0 <= x0 < W:
                    img[y0 + k, x0] += f


def cloud(rng, octaves=(6, 12, 24, 48)):
    """Smooth random texture, 0..1."""
    out = np.zeros((H, W), np.float32)
    amp, total = 1.0, 0.0
    for n in octaves:
        small = Image.fromarray((rng.random((max(2, n * 9 // 16), n)) * 255).astype(np.uint8))
        out += amp * np.asarray(small.resize((W, H), Image.BICUBIC), np.float32) / 255
        total += amp
        amp *= 0.55
    return out / total


def horizon_line(img, hz, strength=0.7):
    xs = np.linspace(0, 1, W)
    col = ramp(xs, [TEAL, AQUA, PERI, VIOLET, ROSE])
    edge = np.clip(np.minimum(xs, 1 - xs) / 0.18, 0, 1)[:, None] * strength
    hy = int(H * hz)
    for k in range(-2, 3):
        img[hy + k] = img[hy + k] * (1 - edge) + col * edge


def waves(rng, hz, bands):
    """Rippled lines of light from the horizon to the bottom edge, with
    perspective: fine and close together far away, broad and slow up close."""
    layer = Image.new("RGB", (W, H), (0, 0, 0))
    d = ImageDraw.Draw(layer)
    tints = [AQUA, PERI, TEAL, VIOLET, AQUA, PERI]
    for _ in range(bands):
        t = rng.random() ** 1.7                      # 0 at the horizon, 1 at the bottom
        y0 = H * (hz + 0.004 + t * (1.0 - hz) * 1.03)
        amp = H * (0.0012 + 0.011 * t) * (0.6 + rng.random() * 0.8)
        length = W * (0.03 + 0.24 * t) * (0.7 + rng.random() * 0.6)
        reach = W * (0.10 + 0.55 * (0.3 + 0.7 * t) * rng.random() + 0.08)
        x0 = -0.1 * W + rng.random() * 1.1 * W
        x1 = x0 + reach
        phase = rng.random() * 6.28
        tint = tints[int(rng.random() * len(tints))]
        a = (0.10 + rng.random() * 0.24) * (1.0 - 0.45 * t)
        width = max(1, int(round(1.5 + 5.0 * t * rng.random() + 1.5 * t)))
        steps = 140
        pts = []
        for s in range(steps + 1):
            x = x0 + (x1 - x0) * s / steps
            pts.append((x, y0 + math.sin(x / length * 6.28 + phase) * amp + math.sin(x / (length * 0.23) + phase * 2) * amp * 0.18))
        for s in range(steps):
            fade = math.sin((s + 0.5) / steps * math.pi) ** 1.5 * a
            d.line([pts[s], pts[s + 1]], fill=tuple(int(c * fade) for c in tint), width=width)
    soft = np.asarray(layer.filter(ImageFilter.GaussianBlur(2.6)), np.float32)
    haze = np.asarray(layer.filter(ImageFilter.GaussianBlur(26)), np.float32)
    return soft + haze * 0.7


def finish(img, rng, path):
    img += rng.uniform(-1.3, 1.3, img.shape)  # a little grain so gradients do not band
    Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).save(path, quality=91, optimize=True)
    print(os.path.basename(path), os.path.getsize(path) // 1024, "KB")


def ocean(path, moon=False, seed=20261203):
    """A starry sky over a sea of light: the waves fill the whole lower half."""
    rng = np.random.default_rng(seed)
    hz = 0.5
    img = vertical([(0.0, (6, 10, 20)), (hz * 0.8, (13, 20, 36)), (hz, (27, 38, 68)), (hz + 0.001, (19, 28, 52)), (0.78, (12, 18, 36)), (1.0, (7, 10, 22))])
    y = np.linspace(0, 1, H)[:, None]
    x = np.linspace(-1, 1, W)[None, :]
    glow = np.exp(-((y - hz) / 0.10) ** 2) * np.exp(-(x / 0.8) ** 2)
    glow = np.where(y <= hz, glow, glow * 0.45)
    img += glow[..., None] * np.array(AQUA, np.float32) * 0.17
    stars(img, rng, 1500, 0.0, hz * 0.97, lean=1.5, glints=5)

    sea = waves(rng, hz, 620)
    if moon:
        # The logo's core as a rising moon, with its light laid across the water.
        cx, cy, r = W * 0.5, H * (hz - 0.115), H * 0.047
        yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
        dist = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
        disc = np.clip((r - dist) / 2.0 + 0.5, 0, 1)
        tint = ramp(np.clip(((xx - cx) + (yy - cy)) / (2.4 * r) + 0.5, 0, 1), LOGO)
        halo = np.exp(-(np.maximum(dist - r, 0) / (r * 2.6)) ** 1.1) * 0.20 * (yy < H * hz)
        img = img * (1 - disc[..., None]) + tint * disc[..., None] * 0.96
        img += halo[..., None] * np.array(PERI, np.float32) * (1 - disc[..., None])
        depth = np.clip((yy / H - hz) / (1 - hz), 0, 1)
        path_w = W * (0.022 + 0.085 * depth)
        lane = np.exp(-((xx - cx) / path_w) ** 2) * (yy > H * hz)
        sea = sea * (1 + 3.4 * lane[..., None]) + lane[..., None] * np.array(PERI, np.float32) * 0.05 * (1 - depth[..., None])
    img += sea
    horizon_line(img, hz)
    finish(img, rng, path)


def aurora(path, seed=77):
    """Curtains of northern lights over dark hills."""
    rng = np.random.default_rng(seed)
    img = vertical([(0.0, (5, 8, 18)), (0.6, (12, 19, 36)), (0.86, (22, 32, 58)), (1.0, (20, 26, 50))])
    stars(img, rng, 1700, 0.0, 0.86, lean=1.2, glints=4)
    yy = np.linspace(0, 1, H, dtype=np.float32)[:, None]
    xx = np.linspace(0, 1, W, dtype=np.float32)[None, :]
    light = np.zeros((H, W, 3), np.float32)
    for base, tall, power, tints in [(0.52, 0.36, 1.0, [TEAL, AQUA, PERI, VIOLET]), (0.38, 0.28, 0.7, [AQUA, PERI, VIOLET, ROSE]), (0.64, 0.22, 0.6, [TEAL, TEAL, AQUA, PERI])]:
        p1, p2, p3 = rng.random(3) * 6.28
        edge = base + 0.07 * np.sin(xx * 5.1 + p1) + 0.035 * np.sin(xx * 11.3 + p2) + 0.012 * np.sin(xx * 31 + p3)
        # Fine vertical rays, and broad patches where the curtain is stronger.
        rays = np.asarray(Image.fromarray((rng.random((1, 700)) * 255).astype(np.uint8)).resize((W, 1), Image.BICUBIC), np.float32)[0] / 255
        broad = np.asarray(Image.fromarray((rng.random((1, 9)) * 255).astype(np.uint8)).resize((W, 1), Image.BICUBIC), np.float32)[0] / 255
        strength = (0.45 + 0.55 * rays) * np.clip(broad * 1.6 - 0.25, 0, 1) ** 1.3
        up = np.clip(edge - yy, 0, None) / tall                 # 0 at the lower edge, growing upward
        # Brightest along the lower edge, fading slowly upward and softly below.
        body = np.where(yy <= edge, np.exp(-up * 3.0), np.exp(-((yy - edge) / 0.022) ** 2))
        light += (body * strength[None, :] * power)[..., None] * ramp(np.clip(up * 1.5, 0, 1), tints) * 0.72
    soft = Image.fromarray(np.clip(light, 0, 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(9))
    img += np.asarray(soft, np.float32)
    # Hills in front.
    for level, rough, shade in [(0.87, 0.030, (11, 16, 30)), (0.93, 0.022, (6, 9, 18))]:
        p = rng.random(4) * 6.28
        ridge = level + rough * np.sin(xx * 4.2 + p[0]) + rough * 0.5 * np.sin(xx * 9.7 + p[1]) + rough * 0.2 * np.sin(xx * 23 + p[2]) + rough * 0.07 * np.sin(xx * 61 + p[3])
        mask = np.clip((yy - ridge) * H / 2.0, 0, 1)[..., None]
        img = img * (1 - mask) + np.array(shade, np.float32) * mask
    finish(img, rng, path)


def orbit(path, seed=5):
    """The logo, opened up: wide rings of light around a glowing core."""
    rng = np.random.default_rng(seed)
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    cx, cy = W * 0.66, H * 0.60
    far = np.sqrt(((xx - cx) / W) ** 2 + ((yy - cy) / H) ** 2)
    img = ramp(np.clip(far / 0.95, 0, 1), [(30, 40, 72), (17, 25, 46), (9, 13, 26), (6, 9, 18)])
    stars(img, rng, 1900, 0.0, 1.0, lean=1.0, bright=0.85, glints=5)
    tilt = math.radians(-18)
    xr = (xx - cx) * math.cos(tilt) + (yy - cy) * math.sin(tilt)
    yr = -(xx - cx) * math.sin(tilt) + (yy - cy) * math.cos(tilt)
    angle = np.arctan2(yr / 0.34, xr)
    tint = ramp(np.clip(((xx - cx) + (yy - cy)) / (W * 0.9) + 0.5, 0, 1), LOGO)
    for a, gap_at, thick, power in [(0.17, 0.6, 5.0, 0.95), (0.29, 2.5, 4.0, 0.8), (0.43, -1.1, 3.2, 0.62), (0.60, 1.5, 2.6, 0.45), (0.80, -2.4, 2.2, 0.32)]:
        a_px = a * W
        radial = np.sqrt((xr / a_px) ** 2 + (yr / (a_px * 0.34)) ** 2)
        d = np.abs(radial - 1.0) * a_px * 0.5
        turn = np.abs(np.angle(np.exp(1j * (angle - gap_at))))
        gap = np.clip((turn - 0.16) / 0.03, 0, 1)                    # a small opening, like the logo's
        line = (np.exp(-(d / thick) ** 2) * gap + 0.14 * np.exp(-(d / (thick * 9)) ** 2)) * power
        img += line[..., None] * tint
        # The satellite sitting in the gap.
        sx = cx + a_px * math.cos(gap_at) * math.cos(tilt) - a_px * 0.34 * math.sin(gap_at) * math.sin(tilt)
        sy = cy + a_px * math.cos(gap_at) * math.sin(tilt) + a_px * 0.34 * math.sin(gap_at) * math.cos(tilt)
        sd = np.sqrt((xx - sx) ** 2 + (yy - sy) ** 2)
        sr = 9 + 30 * a * power
        img += (np.clip((sr - sd) / 2 + 0.5, 0, 1) * 0.95 + 0.25 * np.exp(-(sd / (sr * 3)) ** 2))[..., None] * tint * power
    core = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
    r = H * 0.052
    disc = np.clip((r - core) / 2 + 0.5, 0, 1)[..., None]
    img = img * (1 - disc) + ramp(np.clip(((xx - cx) + (yy - cy)) / (2.4 * r) + 0.5, 0, 1), LOGO) * disc
    img += (np.exp(-(np.maximum(core - r, 0) / (r * 2.2)) ** 1.1) * 0.22)[..., None] * np.array(PERI, np.float32) * (1 - disc)
    finish(img, rng, path)


def deep_field(path, seed=11):
    """Quiet and dark: drifting colour and a great many stars."""
    rng = np.random.default_rng(seed)
    img = vertical([(0.0, (6, 9, 19)), (0.55, (12, 18, 34)), (1.0, (19, 23, 46))])
    a, b, c = cloud(rng), cloud(rng), cloud(rng, (3, 6, 12, 24))
    yy = np.linspace(0, 1, H, dtype=np.float32)[:, None]
    xx = np.linspace(0, 1, W, dtype=np.float32)[None, :]
    band = np.exp(-(((yy - 0.62) + (xx - 0.5) * 0.42) / 0.26) ** 2)       # a soft diagonal river of colour
    img += (np.clip(a - 0.42, 0, 1) * band * 2.0)[..., None] * np.array(VIOLET, np.float32) * 0.46
    img += (np.clip(b - 0.46, 0, 1) * band * 2.0)[..., None] * np.array(TEAL, np.float32) * 0.40
    img += (np.clip(c - 0.50, 0, 1) * band * 1.6)[..., None] * np.array(ROSE, np.float32) * 0.24
    stars(img, rng, 3400, 0.0, 1.0, lean=1.0, bright=0.9, glints=9)
    finish(img, rng, path)


WALLPAPERS = {
    "night-ocean": lambda p: ocean(p),
    "moonrise": lambda p: ocean(p, moon=True, seed=41),
    "aurora": aurora,
    "orbit": orbit,
    "deep-field": deep_field,
}

if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(out, exist_ok=True)
    for name in sys.argv[2:] or WALLPAPERS:
        WALLPAPERS[name](os.path.join(out, name + ".jpg"))

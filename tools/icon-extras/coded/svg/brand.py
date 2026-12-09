"""brand.py SRC_DIR OUT_DIR [SIZE] : fit ChatGPT's brand icons (1024 px, transparent) into the Calculator language.

What it does to each picture, and nothing else:
  1. sizes and centres it on the keyline grid (nothing outside the centred 864 px square, heavy shapes a little smaller);
  2. adds the same front edge the coded icons have (the silhouette pushed down 40 px, in the front-edge colours);
  3. adds the crisp lit rim (top-left) and the soft violet shade (bottom-right) of the coded glass;
  4. a touch of the violet "blush" toward the bottom-right, as on the coded bodies.
Run it with python3 -I; the pictures are data, nothing in SRC_DIR is executed.
"""
import os, sys
import numpy as np
from PIL import Image, ImageFilter

NAMES = ['brave', 'firefox', 'thunderbird', 'gimp', 'inkscape', 'lutris', 'blender', 'discord', 'krita', 'grayjay', 'obsidian']
N = 1024
KEY = 864            # keyline square
LIP = 40             # front edge
TARGET = 0.42        # share of the canvas a heavy shape may cover
L0, L1, L2 = (0x8E, 0x88, 0xE2), (0xB9, 0xB5, 0xF6), (0x9C, 0x96, 0xEA)     # front-edge gradient, top to bottom
SCALE = {}           # per-icon overrides, if one needs it


def shift(a, dx, dy):
    """a moved by (dx, dy), zero filled."""
    out = np.zeros_like(a)
    h, w = a.shape
    ys, yd = (slice(0, h - dy), slice(dy, h)) if dy >= 0 else (slice(-dy, h), slice(0, h + dy))
    xs, xd = (slice(0, w - dx), slice(dx, w)) if dx >= 0 else (slice(-dx, w), slice(0, w + dx))
    out[yd, xd] = a[ys, xs]
    return out


def blur(a, r):
    return np.asarray(Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(r))).astype(np.float32) / 255


def over(dst, rgb, alpha):
    """Composite a flat colour with its own alpha over a premultiplied RGBA float image."""
    a = alpha[..., None]
    dst[..., :3] = dst[..., :3] * (1 - a) + np.array(rgb, np.float32) / 255 * a
    dst[..., 3:] = dst[..., 3:] * (1 - a) + a
    return dst


def process(src, name):
    im = Image.open(src).convert('RGBA')
    if im.size != (N, N): im = im.resize((N, N), Image.LANCZOS)
    a = np.asarray(im).astype(np.float32) / 255
    al = a[..., 3]
    ys, xs = np.where(al > 0.03)
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    w, h = x1 - x0, y1 - y0
    cov = float((al > 0.5).mean())
    s = SCALE.get(name) or min(KEY / w, (KEY - LIP) / h, (TARGET / cov) ** 0.5)
    s = max(0.88, min(1.14, s))

    # 1. scale (premultiplied, so no dark fringe) and centre: the shape plus its front edge sits in the middle
    pm = a.copy(); pm[..., :3] *= pm[..., 3:]
    crop = Image.fromarray((pm[y0:y1, x0:x1] * 255 + 0.5).astype(np.uint8), 'RGBa')
    nw, nh = round(w * s), round(h * s)
    crop = crop.resize((nw, nh), Image.LANCZOS)
    cv = Image.new('RGBa', (N, N))
    ox, oy = (N - nw) // 2, (N - (nh + LIP)) // 2
    cv.paste(crop, (ox, oy))
    p = np.asarray(cv).astype(np.float32) / 255          # premultiplied
    al = p[..., 3].copy()
    yy, xx = np.mgrid[0:N, 0:N].astype(np.float32)
    u, v = (xx - ox) / nw, (yy - oy) / nh                 # 0..1 across the shape

    # 4. blush: violet toward the bottom-right, only as strong as the pixel is opaque
    d = np.sqrt((u - .88) ** 2 + (v - .92) ** 2) / .7
    bl = np.clip(1 - d, 0, 1) * .22 * al
    p[..., :3] = p[..., :3] * (1 - bl[..., None]) + np.array([0xB0, 0x7C, 0xF2], np.float32) / 255 * bl[..., None]

    # 3. the coded glass edge: lit rim on the top-left edges, violet shade on the bottom-right edges
    hi = blur(np.clip(al - shift(al, 5, 6), 0, 1), 1.6) * al * .55
    sh = blur(np.clip(al - shift(al, -5, -6), 0, 1), 2.4) * al * .30
    p[..., :3] = p[..., :3] * (1 - sh[..., None]) + np.array([0x5A, 0x48, 0xD2], np.float32) / 255 * sh[..., None]
    p[..., :3] = p[..., :3] * (1 - hi[..., None]) + hi[..., None]

    # 2. front edge: the silhouette pushed down by LIP. Under the pale glass it takes the front-edge gradient;
    #    under a dark or coloured part (a brush tip, an ink drop) it is a deeper shade of that part instead.
    soft_a = blur(al, 5)
    near = np.stack([blur(p[..., i], 5) for i in range(3)], -1) / np.maximum(soft_a, 1e-3)[..., None]   # local colour, edges averaged in
    ext = al.copy(); srcc = np.zeros((N, N, 3), np.float32); got = np.zeros((N, N), bool)
    for k in range(1, LIP + 1):
        sa = shift(al, 0, k)
        take = (sa > 0.5) & ~got
        if take.any():
            for i in range(3): srcc[..., i][take] = shift(near[..., i], 0, k + 4)[take]
            got |= take
        ext = np.maximum(ext, sa)
    lum = srcc @ np.array([.2126, .7152, .0722], np.float32)
    sat = srcc.max(-1) - srcc.min(-1)
    pale = np.clip((lum - .56) / .10, 0, 1) * np.clip((.42 - sat) / .12, 0, 1)        # 1 where the part above is the pale body
    pale = blur(pale, 3)[..., None]
    t = np.clip((yy - (oy + LIP)) / nh, 0, 1)[..., None]
    c0, c1, c2 = (np.array(c, np.float32) / 255 for c in (L0, L1, L2))
    lipc = np.where(t < .45, c0 + (c1 - c0) * (t / .45), c1 + (c2 - c1) * ((t - .45) / .55))
    deep = srcc * np.array([.70, .68, .80], np.float32)
    lipc = lipc * pale + deep * (1 - pale)
    out = np.zeros((N, N, 4), np.float32)
    out[..., :3] = lipc * ext[..., None]; out[..., 3] = ext
    # a fine light line along the bottom of the front edge, as on the coded slabs
    edge = blur(np.clip(ext - shift(ext, 0, -3), 0, 1), 1.0) * ext * .28
    out[..., :3] = out[..., :3] * (1 - edge[..., None]) + edge[..., None] * ext[..., None]
    # the picture on top
    out[..., :3] = p[..., :3] + out[..., :3] * (1 - al[..., None])
    out[..., 3] = al + out[..., 3] * (1 - al)

    res = Image.fromarray((np.clip(out, 0, 1) * 255 + 0.5).astype(np.uint8), 'RGBa').convert('RGBA')
    return res, dict(scale=round(s, 3), cover=round(cov, 2), box=(nw, nh + LIP))


if __name__ == '__main__':
    src, dst = sys.argv[1], sys.argv[2]
    size = int(sys.argv[3]) if len(sys.argv) > 3 else 512
    os.makedirs(dst, exist_ok=True)
    for n in NAMES:
        res, info = process(os.path.join(src, n + '.png'), n)
        (res if size == N else res.resize((size, size), Image.LANCZOS)).save(os.path.join(dst, n + '.png'))
        print(n, info)

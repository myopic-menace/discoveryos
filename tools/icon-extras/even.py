"""Discovery icon 'evening out' step (2026-12-06: direction B).
even(im, pic) -> 256px RGBA: same optical size, calmer colour, one shared soft shadow.
Meant to run in make-icon-theme.py after drift(); shadow only for sizes >= 48 px."""
import numpy as np
from PIL import Image, ImageEnhance, ImageFilter
KEEP = {"calculator","cosmic-text-editor","tweaks-for-cosmic","printer","cosmic-files","system-monitor"}
TARGET = 0.50   # share of the canvas the drawing covers (favourites sit at 0.60-0.64 now)
MAXDIM = 0.86   # the longest side never passes 86% of the canvas
SAT = 0.46      # mean saturation ceiling (favourites: 0.36-0.49)
def _st(im):
    a = np.asarray(im)[..., 3] > 127; ys, xs = np.where(a)
    return a.mean(), (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
def calm(im):
    arr = np.asarray(im).astype(float) / 255; m = arr[..., 3] > .5; rgb = arr[..., :3]
    mx, mn = rgb.max(2), rgb.min(2); s = ((mx - mn) / (mx + 1e-6))[m].mean()
    if s > SAT: im = ImageEnhance.Color(im).enhance(max(.72, SAT / s))
    return im
def even(im, pic="", size=256, shadow=True):
    im = im.convert("RGBA").resize((256, 256), Image.LANCZOS)
    if pic not in KEEP: im = calm(im)
    cov, box = _st(im); c = im.crop(box); w, h = c.size
    s = min((TARGET / cov) ** .5, MAXDIM * 256 / max(w, h), 1.4)
    c = c.resize((max(1, round(w * s)), max(1, round(h * s))), Image.LANCZOS)
    cv = Image.new("RGBA", (256, 256)); x, y = (256 - c.width) // 2, (256 - c.height) // 2 - 4
    if shadow:
        a = c.getchannel("A").point(lambda v: v * .42)
        sh = Image.new("RGBA", c.size, (8, 12, 30, 0)); sh.putalpha(a)
        layer = Image.new("RGBA", (256, 256)); layer.alpha_composite(sh, (x, y + 7))
        cv.alpha_composite(layer.filter(ImageFilter.GaussianBlur(7)))
    cv.alpha_composite(c, (x, y))
    return cv if size == 256 else cv.resize((size, size), Image.LANCZOS)

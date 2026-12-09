#!/usr/bin/env python3
"""Build the Discovery Xcursor theme from src/*.svg.
Usage: python3 build-cursors.py THEME_SRC_DIR OUT_DIR
Renders each SVG at 24, 32, 48 and 64 px (cairosvg if installed, else rsvg-convert),
packs Xcursor files itself (no xcursorgen needed) and makes the alias symlinks."""
import io, os, shutil, struct, subprocess, sys
SIZES = [24, 32, 48, 64]
FRAMES, DELAY = 24, 40  # busy orbit turns once a second
src, out = sys.argv[1], sys.argv[2]
def png(svg, px):
    try:
        import cairosvg
        return cairosvg.svg2png(url=svg, output_width=px, output_height=px)
    except ImportError:
        return subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), svg], check=True, capture_output=True).stdout
def argb(data):
    from PIL import Image
    im = Image.open(io.BytesIO(data)).convert('RGBA')
    raw = im.tobytes(); px = []
    for i in range(0, len(raw), 4):  # Xcursor wants premultiplied ARGB
        r, g, b, a = raw[i:i + 4]
        px.append((a << 24) | ((r * a // 255) << 16) | ((g * a // 255) << 8) | (b * a // 255))
    return im.size, struct.pack('<%dI' % len(px), *px)
def xcursor(path, images):  # images: list of (nominal, w, h, xhot, yhot, delay, pixels)
    n = len(images); pos = 16 + 12 * n; toc = b''; body = b''
    for nom, w, h, xh, yh, dl, pix in images:
        toc += struct.pack('<III', 0xfffd0002, nom, pos + len(body))
        body += struct.pack('<IIIIIIIII', 36, 0xfffd0002, nom, 1, w, h, xh, yh, dl) + pix
    with open(path, 'wb') as f:
        f.write(b'Xcur' + struct.pack('<III', 16, 0x10000, n) + toc + body)
hot = {}
for line in open(os.path.join(src, 'hotspots.txt')):
    if line.strip() and not line.startswith('#'):
        n, x, y = line.split(); hot[n] = (float(x), float(y))
cdir = os.path.join(out, 'cursors'); os.makedirs(cdir, exist_ok=True)
for name, (hx, hy) in hot.items():
    frames = [f'{name}-{i:02d}.svg' for i in range(FRAMES)] if name in ('wait', 'progress') else [name + '.svg']
    imgs = []
    for s in SIZES:
        for fr in frames:
            (w, h), pix = argb(png(os.path.join(src, 'src', fr), s))
            imgs.append((s, w, h, round(hx * s / 32), round(hy * s / 32), DELAY if len(frames) > 1 else 0, pix))
    xcursor(os.path.join(cdir, name), imgs)
for line in open(os.path.join(src, 'aliases.txt')):
    if line.strip() and not line.startswith('#'):
        tgt, *names = line.split()
        for a in names:
            p = os.path.join(cdir, a)
            if os.path.lexists(p): os.remove(p)
            os.symlink(tgt, p)
shutil.copy(os.path.join(src, 'index.theme'), out)
print('built', len(hot), 'cursors into', out)

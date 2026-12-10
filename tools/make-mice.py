#!/usr/bin/env python3
"""Draws the mouse pictures of Ground Control > Settings > Mouse buttons.

    python3 tools/make-mice.py [OUT_DIR]

Writes mx3.svg and mx4.svg and, when Chrome or Chromium is installed, the
mx3.png and mx4.png the app shows (595x600, transparent). Without OUT_DIR
they go to iso/airootfs/usr/share/discovery/mice (PNG only).

The mice are seen from above with the front at the top, shaped after
photos of the real ones: the wheel sits near the middle of the whole
width, the palm side on the right is the wide one, and the thumb rest is a
low wing on the left that holds the gesture button (MX Master 3) or the
haptic pad (MX Master 4) inside its edge.
"""
import os
import shutil
import subprocess
import sys
import tempfile

W, H, SCALE = 397, 400, 1.5  # drawn at 397x400, saved at 595x600

# The whole mouse as seen from above, traced from a photo taken straight
# down: a long nose, the palm side swelling out to the right, and the thumb
# rest stepping out on the left just behind the left button.
RIGHT = ("M134 29C170 24 235 25 266 32C274 34 278 40 280 48C286 85 292 120 296 150"
         "C304 190 315 225 314 262C313 310 290 352 250 368C232 375 214 374 196 366")
NOSE = "C126 110 126 70 127 42C127 35 129 30 134 29Z"
BODY = (RIGHT + "C160 350 120 325 97 300C88 290 85 280 85 268C84 240 84 215 86 196"
        "C87 182 96 172 110 164C118 160 124 156 126 150" + NOSE)
# The top shell: the two buttons and the palm rest. Its left edge is the
# ridge the thumb wheel sits on; the thumb rest lies lower, left of it.
RIDGE = "C158 335 143 295 137 262C131 230 128 190 126 150"
TOP = RIGHT + RIDGE + NOSE
# The left and right buttons reach a third of the way down the mouse. The
# strip between them holds the wheel and the SmartShift button and runs on
# into the palm rest.
LEFT_BTN = "M182 27L189 133C170 141 148 150 126 157"
RIGHT_BTN = "M224 26L234 133C254 137 276 144 295 151"
# Haptic pad of the MX Master 4, and the gesture button of the 3.
PAD4 = ("M93 252C93 247 96 244 101 244L123 242C128 242 131 245 132 250"
        "L140 316C141 324 135 328 129 324L99 300C95 297 93 293 93 288Z")
PAD3 = ("M93 250C93 245 96 242 101 242L122 240C127 240 130 243 131 248"
        "L138 312C139 320 133 324 127 320L99 298C95 295 93 291 93 286Z")

LINE = "#BFD2FF"
SOFT = "rgba(191,210,255,.5)"
TEAL = "#86DCCB"

DEFS = """<defs>
<linearGradient id="top" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#34436d"/><stop offset=".55" stop-color="#242f4e"/><stop offset="1" stop-color="#1a2340"/></linearGradient>
<linearGradient id="side" gradientUnits="userSpaceOnUse" x1="118" y1="0" x2="185" y2="0"><stop offset="0" stop-color="#0d1322" stop-opacity="0"/><stop offset=".5" stop-color="#0d1322" stop-opacity=".75"/></linearGradient>
<linearGradient id="wing" gradientUnits="userSpaceOnUse" x1="85" y1="160" x2="170" y2="360"><stop offset="0" stop-color="#2a3658"/><stop offset="1" stop-color="#161e35"/></linearGradient>
<linearGradient id="metal" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#5d6b8f"/><stop offset=".45" stop-color="#c9d3ea"/><stop offset="1" stop-color="#5d6b8f"/></linearGradient>
<radialGradient id="palm" cx=".45" cy=".4" r=".6"><stop offset="0" stop-color="#fff" stop-opacity=".11"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
<radialGradient id="shadow"><stop offset="0" stop-color="#000" stop-opacity=".45"/><stop offset="1" stop-color="#000" stop-opacity="0"/></radialGradient>
<clipPath id="pad"><path d="%s"/></clipPath>
<clipPath id="body"><path d="%s"/></clipPath>
</defs>""" % (PAD4, BODY)


def wheel(x, y, w, h):
    ribs = "".join('<path d="M%g %gh%g" stroke="#0f1626" stroke-opacity=".55" stroke-width="1.2"/>' % (x + 3, y + 6 + i * 6, w - 6)
                   for i in range(int(h // 6) - 1))
    return '<rect x="%g" y="%g" width="%g" height="%g" rx="%g" fill="url(#metal)" stroke="%s" stroke-width="1.4"/>%s' % (x, y, w, h, w / 2, LINE, ribs)


def pill(x, y, h):
    return '<rect x="%g" y="%g" width="9.5" height="%g" rx="4.75" fill="#1a2238" stroke="%s" stroke-width="1.3"/>' % (x, y, h, LINE)


def callout(n, x, y, px, py):
    """A numbered dot at (x, y) with a line to the button at (px, py)."""
    ex = x + 13 if px > x else x - 13
    mid = (ex + px) / 2
    return ('<path d="M%g %gH%gL%g %g" fill="none" stroke="rgba(168,228,242,.85)" stroke-width="1.3" stroke-linejoin="round"/>'
            '<circle cx="%g" cy="%g" r="2.6" fill="#A8E4F2"/>'
            '<circle cx="%g" cy="%g" r="14.5" fill="rgba(134,220,203,.22)"/>'
            '<circle cx="%g" cy="%g" r="12" fill="#0f1626" stroke="%s" stroke-width="1.8"/>'
            '<text x="%g" y="%g" text-anchor="middle" font-family="Inter,Noto Sans,DejaVu Sans,sans-serif" font-weight="700" font-size="14" fill="#fff">%d</text>'
            % (ex, y, mid, px, py, px, py, x, y, x, y, TEAL, x, y + 5, n))


def art(four):
    s = ['<ellipse cx="205" cy="378" rx="120" ry="14" fill="url(#shadow)"/>',
         # the thumb side, with the shade the top shell throws on it
         '<path d="%s" fill="url(#wing)"/>' % BODY,
         '<path d="M196 366%s" fill="none" stroke="url(#side)" stroke-width="18" clip-path="url(#body)"/>' % RIDGE,
         '<path d="%s" fill="url(#top)"/>' % TOP,
         '<path d="M196 366%s" fill="none" stroke="%s" stroke-width="1.4" stroke-linecap="round"/>' % (RIDGE, SOFT),
         '<ellipse cx="232" cy="262" rx="56" ry="80" fill="url(#palm)"/>',
         # a soft light along the right edge
         '<path d="M305 205C311 238 309 270 303 296C295 326 279 348 256 361" fill="none" stroke="rgba(255,255,255,.09)" stroke-width="3" stroke-linecap="round"/>',
         # the two buttons
         '<path d="%s" fill="none" stroke="%s" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>' % (LEFT_BTN, SOFT),
         '<path d="%s" fill="none" stroke="%s" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>' % (RIGHT_BTN, SOFT),
         '<rect x="188.5" y="44" width="31" height="70" rx="6" fill="#10182a" stroke="rgba(191,210,255,.25)"/>',
         wheel(195.5, 52, 17, 54),
         '<rect x="203.5" y="134" width="17" height="21" rx="4" fill="#1d2944" stroke="%s" stroke-width="1.4"/>' % LINE]
    if four:
        rings = "".join('<circle cx="110" cy="260" r="%d"/>' % r for r in (13, 22, 31, 40, 49, 58, 67, 77))
        s += ['<path d="%s" fill="#141b2e" stroke="%s" stroke-width="1.6"/>' % (PAD4, TEAL),
              '<g clip-path="url(#pad)" fill="none" stroke="rgba(168,228,242,.22)" stroke-width="1.2">%s</g>' % rings,
              '<circle cx="110" cy="260" r="5.5" fill="none" stroke="#A8E4F2" stroke-width="1.6" stroke-dasharray="1.4 2.4" stroke-linecap="round"/>',
              pill(106, 176, 16), pill(106, 195, 16), pill(106, 214, 16),
              wheel(119.5, 166, 15, 54),
              '<ellipse cx="127.5" cy="227" rx="8" ry="9" fill="#1a2238" stroke="%s" stroke-width="1.3"/>' % LINE]
    else:
        s += ['<path d="%s" fill="rgba(191,210,255,.07)" stroke="%s" stroke-width="1.4"/>' % (PAD3, LINE),
              '<path d="M101 256v12" stroke="%s" stroke-width="1.6" stroke-linecap="round"/>' % SOFT,
              pill(106, 182, 21), pill(106, 207, 21),
              wheel(120, 168, 14, 52)]
    s.append('<path d="%s" fill="none" stroke="%s" stroke-width="2" stroke-linejoin="round"/>' % (BODY, LINE))
    s += [callout(1, 372, 50, 204, 79), callout(2, 372, 124, 219, 144.5)]
    if four:
        s += [callout(3, 25, 128, 110.5, 184), callout(4, 25, 172, 110.5, 203), callout(5, 25, 216, 110.5, 222)]
    else:
        s += [callout(3, 25, 140, 110.5, 192.5), callout(4, 25, 190, 110.5, 217.5), callout(5, 25, 300, 114, 286)]
    return "".join(s)


def svg(four):
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 %d %d" width="%g" height="%g">%s%s</svg>'
            % (W, H, W * SCALE, H * SCALE, DEFS, art(four)))


def render(svg_text, png):
    chrome = next((c for c in ("chromium", "google-chrome", "google-chrome-stable", "chromium-browser") if shutil.which(c)), None)
    if not chrome:
        return False
    with tempfile.TemporaryDirectory() as d:
        page = os.path.join(d, "m.html")
        with open(page, "w") as f:
            f.write('<!doctype html><style>html,body{margin:0;background:transparent}svg{display:block}</style>' + svg_text)
        subprocess.run([chrome, "--headless=new", "--no-sandbox", "--disable-gpu", "--hide-scrollbars",
                        "--default-background-color=00000000", "--user-data-dir=" + os.path.join(d, "p"),
                        "--window-size=%d,%d" % (int(W * SCALE), int(H * SCALE)),
                        "--screenshot=" + png, "file://" + page],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return True


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    keep_svg = len(sys.argv) > 1
    out = sys.argv[1] if keep_svg else os.path.join(here, "..", "iso/airootfs/usr/share/discovery/mice")
    os.makedirs(out, exist_ok=True)
    for name, four in (("mx3", False), ("mx4", True)):
        text = svg(four)
        if keep_svg:
            with open(os.path.join(out, name + ".svg"), "w") as f:
                f.write(text)
        if not render(text, os.path.join(out, name + ".png")):
            sys.exit("Chrome or Chromium is needed to make the PNG files.")
        print("made", os.path.join(out, name + ".png"))


if __name__ == "__main__":
    main()

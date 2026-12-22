#!/usr/bin/env python3
"""Makes Sunrise, the art behind Ground Control's Home, from
tools/art/sunrise.html: assets/space/sunrise.png and the small blurred copy
the frosted glass over it is worked out from (art.rs). Also the installer's
two: the same view at night (night.png) and with the edge lit (path.png).

    python3 tools/make-sunrise.py [CHROMIUM]

Needs: Pillow, and Chromium (or Chrome) to draw it.
"""
import base64
import io
import pathlib
import re
import subprocess
import sys

from PIL import Image, ImageFilter

root = pathlib.Path(__file__).resolve().parent.parent
out = root / "assets/space"
browser = sys.argv[1] if len(sys.argv) > 1 else "chromium"

# The browser hands the picture back as text in the page, exact to the pixel
# (a screenshot would go through the screen's colours).
page = (root / "tools/art/sunrise.html").read_text()
page += "<script>document.body.textContent = c.toDataURL('image/png');</script>"
tmp = root / "target/sunrise.html"
tmp.parent.mkdir(exist_ok=True)
tmp.write_text(page)
flags = ["--headless", "--no-sandbox", "--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--virtual-time-budget=60000"]


def draw(scene, size):
    dom = subprocess.run([browser, *flags, "--dump-dom", f"{tmp.as_uri()}#{scene}"], check=True, capture_output=True, text=True).stdout
    data = re.search(r"data:image/png;base64,([A-Za-z0-9+/=]+)", dom)
    if not data:
        sys.exit("The browser did not draw the picture.")
    art = Image.open(io.BytesIO(base64.b64decode(data[1]))).convert("RGB")
    assert art.size == size, art.size
    art.save(out / f"{scene}.png", optimize=True)
    return art


out.mkdir(exist_ok=True)
art = draw("sunrise", (2048, 1706))
# Blurred by 20 of the art's own units (it is 1440 of them wide), one point
# for each 8 by 8.
small = art.resize((180, 150), Image.BOX).filter(ImageFilter.GaussianBlur(20 / 8))
small.save(out / "sunrise-blur.png", optimize=True)
draw("night", (1440, 1200))
draw("path", (1440, 1200))
tmp.unlink()

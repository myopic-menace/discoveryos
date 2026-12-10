#!/usr/bin/env python3
"""Builds the Discovery icon theme from the final icon set.

    python3 tools/make-icon-theme.py PATH/TO/DiscoveryOS-Final-Icon-Set/Icons

Writes iso/airootfs/usr/share/icons/Discovery (16, 32, 48, 64, 128 and 256 px;
48, 64 and 128 are made from the 256 px pictures), copies Discovery's own app
icons into hicolor so they look right with the COSMIC icons too, and writes the
alias links into iso/links.txt. Needs Python's Pillow and numpy.

App pictures in tools/icon-extras/coded (the "Calculator language" icons drawn
as code, 5.12; sources in coded/svg, draw.py) are used exactly as drawn: no
grade and no resizing, only the shared shadow. Since 5.14 the folders, trash,
file types and devices are there too (icon thread, handoff-r14) and are used
the same way in every context. Pictures in
tools/icon-extras/redrawn (ChatGPT redraws, graded livelier) and
tools/icon-extras/pictures (the closed folders and file types drawn
by tools/icon-extras/draw.js) are used as they are and win over the set. App
pictures that are mostly blue get the "Drift" grade chosen in 5.11: soft
pastel glass whose hue drifts from mint at the top left to lavender and rose at
the bottom right, very strong colour eased, shadows lifted a little. KEEP (his
favourites) stay as drawn; LIFT only gets its shadows lifted.
"""
import shutil, sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageFilter

HERE = Path(__file__).resolve().parent.parent
THEME = HERE / "iso/airootfs/usr/share/icons/Discovery"
HICOLOR = HERE / "iso/airootfs/usr/share/icons/hicolor"
LINKS = HERE / "iso/links.txt"
SIZES = [16, 32, 48, 64, 128, 256]
CONTEXTS = ["apps", "places", "devices", "mimetypes"]
MARK = "# --- Discovery icon theme aliases (written by tools/make-icon-theme.py) ---"
# Discovery's own apps that hicolor already has a drawing for (the installer).
HICOLOR_HAS = {"org.discoveryos.Installer"}
EXTRAS = HERE / "tools/icon-extras/pictures"
# ChatGPT's round 5 redraws (December 6): they replace the set's pictures
# and get a livelier grade, since they came out a little washed out.
REDRAWN = HERE / "tools/icon-extras/redrawn"
CODED = HERE / "tools/icon-extras/coded"
# The Nebula set (5.18, drawn as "Opal"): the colourful sibling. Only its app pictures differ, so
# its theme folder inherits Discovery and holds just these (plus the printer,
# which is also a devices picture). Display names live in discovery-core's
# icons::SETS, not here.
OPAL = HERE / "tools/icon-extras/nebula"
OPAL_THEME = HERE / "iso/airootfs/usr/share/icons/Discovery-Nebula"
REDRAWN_GRADE = dict(lift=0.0, keep=0.0, sat=1.45, gain=0.96)
sys.path.insert(0, str(HERE / "tools/icon-extras"))
from even import even  # noqa: E402
EVEN = True
LIFT = {"cosmic-app-drawer"}
KEEP = {"calculator", "cosmic-text-editor", "tweaks-for-cosmic", "printer", "cosmic-files", "system-monitor"}
# Per-picture Drift settings where the defaults don't suit.
# Tuned in 5.11: more colour where they looked dull, less light where too bright.
_VIVID = dict(keep=0.0, sat=1.18)
DRIFT_SETTINGS = {
    "inkscape": dict(lift=0.3, keep=0.15),
    "steam": dict(lift=0.1, keep=0.15, sat=1.12, soften=0.3, knee=0.82),
    "cosmic-settings": dict(lift=0.0, spread=60, gain=0.94),
    "blender": _VIVID, "cameractris": _VIVID, "gimp": dict(lift=0.15, keep=0.0, sat=1.22), "kdenlive": _VIVID,
    "messages": _VIVID, "lutris": _VIVID,
    "lock-screen": dict(lift=0.35, keep=0.0, sat=1.15),
    "logs": dict(lift=0.55, keep=0.3, sat=1.1),
    "weather": dict(sun=True),
}

_M1 = np.array([[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]])
_M2 = np.array([[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]])


def _oklab(rgb):
    lin = np.where(rgb <= 0.04045, rgb / 12.92, ((rgb + 0.055) / 1.055) ** 2.4)
    return np.cbrt(lin @ _M1.T) @ _M2.T


def _rgb(lab):
    lin = ((lab @ np.linalg.inv(_M2).T) ** 3) @ np.linalg.inv(_M1).T
    return np.clip(np.where(lin <= 0.0031308, 12.92 * lin, 1.055 * np.clip(lin, 0, None) ** (1 / 2.4) - 0.055), 0, 1)


def lift_amount(im: Image.Image) -> float:
    """How much to brighten a picture: none for light ones, most for the darkest."""
    a = np.asarray(im.convert("RGBA")).astype(float) / 255
    solid = a[..., 3] > 0.8
    if not solid.any():
        return 0.0
    light = _oklab(a[..., :3])[..., 0][solid].mean()
    return float(np.clip((0.80 - light) * 5, 0, 0.8))


def brighten(im: Image.Image, amount: float) -> Image.Image:
    if amount <= 0:
        return im
    a = np.asarray(im.convert("RGBA")).astype(float) / 255
    lab = _oklab(a[..., :3])
    L = lab[..., 0]
    lab[..., 0] = np.clip(L + amount * 0.9 * (1 - L) ** 2, 0, 1)
    lab[..., 1:] *= 1.08
    out = np.concatenate([_rgb(lab), a[..., 3:]], -1)
    return Image.fromarray((out * 255).round().astype(np.uint8), "RGBA")


def read_map():
    rows = []
    for line in (HERE / "tools/icon-map.txt").read_text().splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            pic, ctx, *names = line.split()
            assert ctx in CONTEXTS and names, line
            rows.append((pic, ctx, names))
    return rows


def drift(im: Image.Image, lift=0.2, keep=0.5, spread=80, soften=0.0, knee=0.78, sat=1.0, gain=1.0, sun=False) -> Image.Image:
    a = np.asarray(im.convert("RGBA")).astype(float) / 255
    lab = _oklab(a[..., :3])
    L, A, B = lab[..., 0], lab[..., 1], lab[..., 2]
    C, h = np.hypot(A, B), np.arctan2(B, A)
    H, W = L.shape
    yy, xx = np.mgrid[0:H, 0:W]
    d = (xx / W + yy / H) / 2 - 0.5
    L2 = (L + lift * (1 - L) ** 2) * gain
    if soften:
        L2 = np.where(L2 > knee, knee + (L2 - knee) * (1 - soften), L2)
    C2 = (np.where(C > 0.11, 0.11 + (C - 0.11) * 0.35, C) * keep + C * (1 - keep) * 0.9) * sat
    h2 = h + np.radians(spread) * d * 2
    if sun:
        # Weather: the sun behind the cloud (upper left, cooler than the cloud) turns warm yellow.
        hd = np.degrees(h) % 360
        w = ((yy < 0.62 * H) & (xx < 0.8 * W) & (hd > 170)) * np.clip((256 - hd) / 10, 0, 1)
        ya, yb = (0.12 + C * 0.5) * np.cos(np.radians(92)), (0.12 + C * 0.5) * np.sin(np.radians(92))
        da, db = C2 * np.cos(h2), C2 * np.sin(h2)
        A2, B2 = da * (1 - w) + ya * w, db * (1 - w) + yb * w
        C2, h2 = np.hypot(A2, B2), np.arctan2(B2, A2)
        L2 = L2 * (1 - w) + np.clip(L2, 0.8, 0.95) * w
    out = np.stack([np.clip(L2, 0, 1), C2 * np.cos(h2), C2 * np.sin(h2)], -1)
    return Image.fromarray((np.concatenate([_rgb(out), a[..., 3:]], -1) * 255).round().astype(np.uint8), "RGBA")


def mostly_blue(im: Image.Image) -> bool:
    a = np.asarray(im.convert("RGBA")).astype(float) / 255
    lab = _oklab(a[..., :3])[a[..., 3] > 0.8]
    C = np.hypot(lab[:, 1], lab[:, 2])
    h = np.degrees(np.arctan2(lab[:, 2], lab[:, 1])) % 360
    coloured = C > 0.04
    return coloured.any() and ((h > 220) & (h < 320) & coloured).sum() / coloured.sum() >= 0.6


_amounts = {}
_grade = {}


def picture(src: Path, pic: str, size: int, ctx: str = "") -> Image.Image:
    """One picture at one size. App pictures are graded at 256 px, then evened
    out (tools/icon-extras/even.py, direction B): the same optical
    size, calmer colour, and one shared soft shadow from 48 px up."""
    coded = CODED / f"{pic}.png"
    # Coded pictures win in every context (5.14: folders, file types and devices
    # are drawn in the same language; Print Settings asks for Icon=printer, the
    # devices picture, so it gets the coded printer too).
    if coded.exists():
        im = Image.open(coded).convert("RGBA").resize((256, 256), Image.LANCZOS)
        return shadow_only(im, size, shadow=size >= 48)
    if ctx == "apps" and EVEN:
        return even(graded(src, pic, 256, ctx), pic, size, shadow=size >= 48)
    return graded(src, pic, size, ctx)


def shadow_only(im: Image.Image, size: int, shadow=True) -> Image.Image:
    """The coded icons already sit on their sizing grid: add only even.py's
    shared shadow (same offset, blur and strength), then scale."""
    cv = Image.new("RGBA", (256, 256))
    if shadow:
        a = im.getchannel("A").point(lambda v: v * .42)
        sh = Image.new("RGBA", im.size, (8, 12, 30, 0))
        sh.putalpha(a)
        layer = Image.new("RGBA", (256, 256))
        layer.alpha_composite(sh, (0, 7))
        cv.alpha_composite(layer.filter(ImageFilter.GaussianBlur(7)))
    cv.alpha_composite(im)
    return cv if size == 256 else cv.resize((size, size), Image.LANCZOS)


def graded(src: Path, pic: str, size: int, ctx: str = "") -> Image.Image:
    redrawn = REDRAWN / f"{pic}.png"
    if redrawn.exists():
        return drift(Image.open(redrawn).convert("RGBA").resize((size, size), Image.LANCZOS), **REDRAWN_GRADE)
    extra = EXTRAS / f"{pic}.png"
    if extra.exists():
        return Image.open(extra).convert("RGBA").resize((size, size), Image.LANCZOS)
    if pic not in _amounts:
        # Judged on the big picture, so every size gets the same lift.
        big = Image.open(src / f"{pic}.png")
        _amounts[pic] = lift_amount(big) if pic in LIFT else 0.0
        _grade[pic] = pic not in KEEP and pic not in LIFT and mostly_blue(big)
    exact = src / str(size) / f"{pic}.png" if size != 256 else src / f"{pic}.png"
    if exact.exists():
        im = Image.open(exact).convert("RGBA")
    else:
        im = Image.open(src / f"{pic}.png").convert("RGBA").resize((size, size), Image.LANCZOS)
    if ctx == "apps" and _grade[pic]:
        return drift(im, **DRIFT_SETTINGS.get(pic, {}))
    return brighten(im, _amounts[pic])


def main():
    src = Path(sys.argv[1])
    rows = read_map()
    # Start the icons afresh, but keep the cursors (data/cursors, added by tools/add-cursors.sh).
    for old in THEME.glob("[0-9]*x[0-9]*"):
        shutil.rmtree(old)
    dirs = [f"{s}x{s}/{c}" for s in SIZES for c in CONTEXTS]
    links = []
    for pic, ctx, names in rows:
        for s in SIZES:
            out = THEME / f"{s}x{s}" / ctx / f"{names[0]}.png"
            out.parent.mkdir(parents=True, exist_ok=True)
            picture(src, pic, s, ctx).save(out, optimize=True)
            for alias in names[1:]:
                links.append(f"usr/share/icons/Discovery/{s}x{s}/{ctx}/{alias}.png -> {names[0]}.png")
        # Discovery's own apps, and the Android store launchers Discovery points at these names
        # (5.59), get hicolor copies too, so they keep a picture under the plain COSMIC icons.
        if names[0].startswith(("org.discoveryos.", "waydroid.")) and names[0] not in HICOLOR_HAS:
            for s in (48, 64, 128, 256):
                out = HICOLOR / f"{s}x{s}/apps/{names[0]}.png"
                out.parent.mkdir(parents=True, exist_ok=True)
                picture(src, pic, s, ctx).save(out, optimize=True)
    index = ["[Icon Theme]", "Name=Starlight", "Comment=The DiscoveryOS icons (COSMIC's for everything else) and the Dart cursors",
             "Inherits=Cosmic,Pop,Adwaita,hicolor", "Example=user-home", "", f"Directories={','.join(dirs)}", ""]
    for d in dirs:
        size, ctx = d.split("/")
        n = int(size.split("x")[0])
        index += [f"[{d}]", f"Size={n}", f"Context={ctx.capitalize()}", "Type=Fixed", ""]
    (THEME / "index.theme").write_text("\n".join(index))
    # Replace only this script's block of links (other blocks start with "# --- " too).
    kept, skipping = [], False
    for line in LINKS.read_text().splitlines():
        if line == MARK:
            skipping = True
            continue
        if skipping and line.startswith("# --- "):
            skipping = False
        if not skipping:
            kept.append(line)
    LINKS.write_text("\n".join(kept).rstrip("\n") + "\n" + MARK + "\n" + "\n".join(links) + "\n")
    # Nebula: same layout, only the pictures Opal has; everything else from Discovery.
    if OPAL_THEME.exists():
        shutil.rmtree(OPAL_THEME)
    opal_dirs, opal_n = set(), 0
    for pic, ctx, names in rows:
        src_pic = OPAL / f"{pic}.png"
        if not src_pic.exists():
            continue
        opal_n += 1
        im = Image.open(src_pic).convert("RGBA").resize((256, 256), Image.LANCZOS)
        for s in SIZES:
            out = OPAL_THEME / f"{s}x{s}" / ctx / f"{names[0]}.png"
            out.parent.mkdir(parents=True, exist_ok=True)
            shadow_only(im, s, shadow=s >= 48).save(out, optimize=True)
            opal_dirs.add(f"{s}x{s}/{ctx}")
            for alias in names[1:]:
                links.append(f"usr/share/icons/Discovery-Nebula/{s}x{s}/{ctx}/{alias}.png -> {names[0]}.png")
    od = sorted(opal_dirs, key=lambda d: (int(d.split("x")[0]), d))
    index = ["[Icon Theme]", "Name=Nebula", "Comment=The colourful sibling of the Starlight icons (DiscoveryOS)",
             "Inherits=Discovery,Cosmic,Pop,Adwaita,hicolor", "Example=user-home", "", f"Directories={','.join(od)}", ""]
    for d in od:
        size, ctx = d.split("/")
        index += [f"[{d}]", f"Size={int(size.split('x')[0])}", f"Context={ctx.capitalize()}", "Type=Fixed", ""]
    (OPAL_THEME / "index.theme").write_text("\n".join(index))
    # Links are written once, after Opal's are added.
    kept, skipping = [], False
    for line in LINKS.read_text().splitlines():
        if line == MARK:
            skipping = True
            continue
        if skipping and line.startswith("# --- "):
            skipping = False
        if not skipping:
            kept.append(line)
    LINKS.write_text("\n".join(kept).rstrip("\n") + "\n" + MARK + "\n" + "\n".join(links) + "\n")
    print(f"{len(rows)} pictures, {len(links)} alias links, sizes {SIZES}; Nebula: {opal_n} pictures")


if __name__ == "__main__":
    main()

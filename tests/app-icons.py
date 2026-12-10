#!/usr/bin/env python3
# Every app the installer can set up has a picture in both icon sets (5.59): run by tests/defaults.sh.
import json, os, sys
# The Flatpak IDs come from data/catalog.json; launchers that name their icon differently are added by hand.
cat = json.load(open("data/catalog.json"))
ids = set()
def walk(o):
    if isinstance(o, dict):
        f = o.get("flatpak")
        if f: ids.update([f] if isinstance(f, str) else f)
        for v in o.values(): walk(v)
    elif isinstance(o, list):
        for v in o: walk(v)
walk(cat)
# Store apps whose launchers name their icon differently, and the desktop programs from Arch packages.
ids |= {"com.collaboraoffice.Office.startcenter", "net.retrodeck.retrodeck.configurator", "com.prusa3d.PrusaSlicer.GCodeViewer",
        "com.calibre_ebook.calibre.ebook-viewer", "com.calibre_ebook.calibre.ebook-edit",
        "steam", "solaar", "waydroid", "simple-scan", "zed", "helix", "nvim", "gvim", "emacs", "virt-manager", "ardour8",
        "io.github.ilya_zlobintsev.LACT", "firefox",
        "waydroid.org.fdroid.fdroid", "waydroid.com.aurora.store", "waydroid.dev.imranr.obtainium", "waydroid.com.android.vending"}
names, nebula = {}, set()
for line in open("tools/icon-map.txt"):
    p = line.split("#", 1)[0].split()
    if len(p) >= 3:
        for n in p[2:]: names[n] = p[0]
missing = [i for i in sorted(ids) if i not in names]
no_neb = sorted({names[i] for i in ids if i in names and not os.path.exists(f"tools/icon-extras/nebula/{names[i]}.png")})
if missing or no_neb:
    print("  no Discovery icon:", *missing, "| no Nebula picture:", *no_neb); sys.exit(1)

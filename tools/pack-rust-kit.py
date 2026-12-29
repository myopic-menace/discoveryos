#!/usr/bin/env python3
"""The part of tools/make-rust-kit.sh that needs a program.

    pack-rust-kit.py METADATA VENDOR OUT VERSION RUST

Crates that are only for other systems (Windows, macOS, phones) are never
compiled here, but cargo wants to see every name in the lock file: their
contents go and only the name stays, which halves the kit. Then it writes
kit.json (which crates an app may add) and LICENSES.md.
"""
import json
import shutil
import sys
from pathlib import Path

meta, vendor, out, version, rust = sys.argv[1:]
meta, vendor, out = json.loads(Path(meta).read_text()), Path(vendor), Path(out)

packages = {p["id"]: p for p in meta["packages"]}
# METADATA is for Linux only, so what it resolves is what can be compiled.
used = {n["id"] for n in meta["resolve"]["nodes"]}
names = {f"{packages[i]['name']}-{packages[i]['version']}" for i in used}

emptied = 0
for d in sorted(vendor.iterdir()):
    if d.name in names:
        continue
    toml = (d / "Cargo.toml").read_text()
    sums = json.loads((d / ".cargo-checksum.json").read_text())
    shutil.rmtree(d)
    (d / "src").mkdir(parents=True)
    # No build program and no named targets: those files are gone.
    keep, skip = [], False
    for line in toml.splitlines():
        s = line.strip()
        if s.startswith("["):
            skip = s in ("[lib]", "[[bin]]", "[[example]]", "[[test]]", "[[bench]]") or s.startswith(("[lib.", "[package.metadata", "[lints"))
        if not skip and not s.startswith(("build =", "links =", "readme =", "autolib =", "autobins =")):
            keep.append(line)
    (d / "Cargo.toml").write_text("\n".join(keep) + "\n")
    (d / "src/lib.rs").write_text("")
    (d / ".cargo-checksum.json").write_text(json.dumps({"files": {}, "package": sums.get("package")}))
    emptied += 1

# What an app may ask for: the crates the starter and `crates` name.
own = [p for p in meta["packages"] if p["source"] is None]
offered = {}
for p in own:
    node = next(n for n in meta["resolve"]["nodes"] if n["id"] == p["id"])
    for dep in node["deps"]:
        q = packages[dep["pkg"]]
        want = next(d for d in p["dependencies"] if d["name"] == q["name"])
        had = offered.get(q["name"], {"features": []})
        offered[q["name"]] = {
            "name": q["name"],
            "version": q["version"],
            "about": " ".join((q["description"] or "").split())[:160],
            "features": sorted(set(had["features"]) | set(want["features"])),
            "default_features": want["uses_default_features"] or had.get("default_features", False),
        }
offered.pop("libcosmic", None)
(out / "kit.json").write_text(json.dumps({"version": int(version), "rust": rust, "crates": sorted(offered.values(), key=lambda c: c["name"])}, indent=1) + "\n")

# Crates that come from a maker's repository, not crates.io, leave the
# repository's licence behind: it goes along in `licenses`. These name none.
KNOWN = {
    "cosmic-config": "MPL-2.0", "cosmic-config-derive": "MPL-2.0", "cosmic-launch": "MPL-2.0", "cosmic-theme": "MPL-2.0", "libcosmic": "MPL-2.0",
    "cosmic-settings-config": "GPL-3.0-only", "dnd": "MIT", "mime": "MIT", "iced_accessibility": "MIT",
}
(out / "licenses").mkdir(exist_ok=True)


def licence_of(p):
    """The nearest licence text at or above the crate's folder, in its repository."""
    for d in Path(p["manifest_path"]).parents:
        for f in sorted(d.glob("LICEN[SC]E*")):
            if f.is_file():
                return f
        if (d / ".git").exists() or d.name == "checkouts":
            return None


rows, bare = [], []
for i in sorted(used, key=lambda i: (packages[i]["name"], packages[i]["version"])):
    p = packages[i]
    if p["source"] is None:
        continue
    lic = p["license"] or (f"see {p['license_file']}" if p["license_file"] else KNOWN.get(p["name"]))
    if p["source"].startswith("git+"):
        f = licence_of(p)
        if f:
            shutil.copyfile(f, out / "licenses" / f"{p['name']}-{p['version']}.txt")
        elif not list((vendor / f"{p['name']}-{p['version']}").glob("LICEN[SC]E*")):
            print(f"no licence text: {p['name']} {p['version']} ({lic}) {p['repository']}")
    if not lic:
        bare.append(p["name"])
    rows.append(f"| {p['name']} {p['version']} | {lic} | {p['repository'] or ''} |")
(out / "LICENSES.md").write_text(
    "# What is in this kit, and on what terms\n\n"
    "Each crate below is its maker's own work, unchanged, with its source and its own licence\n"
    "texts in `vendor/NAME-VERSION` or `licenses`. The starter app is DiscoveryOS's, free to use for anything\n"
    "(0BSD). An app made with COSMIC's window toolkit contains crates under the GPL (version 3)\n"
    "and the MPL (version 2): using it yourself asks nothing of you; to give it to others, give\n"
    "its source along under the GPL.\n\n"
    "| Crate | Licence | From |\n| --- | --- | --- |\n" + "\n".join(rows) + "\n")
print(f"{len(names)} crates whole, {emptied} for other systems emptied, {len(offered)} offered to apps")
if bare:
    sys.exit("No licence is named for " + ", ".join(bare) + ": look it up and add it to KNOWN.")

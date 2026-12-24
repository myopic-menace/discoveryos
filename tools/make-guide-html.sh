#!/usr/bin/env bash
# Turns the owner's guide (Markdown) into data/guide.html, the offline page the
# Ground Control opens. Run after changing the guide:
#     bash tools/make-guide-html.sh path/to/Discovery-OS-Guide.md path/to/guide-public-rules.json
# The rules file turns the owner's personal guide into the public one; it is
# kept with the guide, not in this repository.
# Needs pandoc.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
src="${1:?give the Markdown file of the guide}"
rules="${2:?give the public-guide rules file (kept next to the guide)}"
css="$(mktemp)"
trap 'rm -f "$css"' EXIT
cat > "$css" <<'CSS'
<style>
:root{color-scheme:dark;--bg:#0f1626;--fg:#f0f4fa;--muted:#a9b5ca;--accent:#a8e4f2;--card:#172136;--line:#43546b}
/* The whole window is dark, also beside the text column (pandoc's own style paints html light). */
html{background:var(--bg)!important;color:var(--fg)}
body{background:var(--bg);color:var(--fg);font:16px/1.6 Inter,system-ui,sans-serif;max-width:860px;margin:0 auto;padding:24px 16px 80px}
h1,h2,h3{font-family:"Space Grotesk",Inter,sans-serif;line-height:1.25}
h1{font-size:2em}h2{margin-top:2em;border-bottom:1px solid var(--line);padding-bottom:.2em}
a{color:var(--accent)}code{background:var(--card);padding:.1em .35em;border-radius:5px;font-size:.92em}
pre{background:var(--card);padding:12px 14px;border-radius:10px;overflow-x:auto}pre code{background:none;padding:0}
table{border-collapse:collapse;width:100%;margin:1em 0;display:block;overflow-x:auto}th,td{border:1px solid var(--line);padding:6px 10px;text-align:left;vertical-align:top}th{background:var(--card)}
blockquote{border-left:3px solid var(--accent);margin:1em 0;padding:.2em 1em;color:var(--muted)}
hr{border:0;border-top:1px solid var(--line)}
</style>
CSS
# The page ships in the ISO and on GitHub, so it is made from the public copy
# of the guide (no household names, computers or drives).
public="$(mktemp)"
trap 'rm -f "$css" "$public"' EXIT
python3 -I "$here/tools/make-public-guide.py" "$src" "$rules" "$public"
pandoc "$public" -f gfm -t html5 -s --metadata pagetitle="DiscoveryOS Guide" -H "$css" -o "$here/data/guide.html"
# The roadmap is not on the computer, so links to it become plain words.
perl -0pi -e 's{<a\s+href="\.\./Build/Roadmap\.md">(.*?)</a>}{$1}gs' "$here/data/guide.html"
# What each build changed goes to the end, not before the first thing to learn.
python3 -I "$here/tools/tidy-guide.py" "$here/data/guide.html"
echo "Wrote data/guide.html"

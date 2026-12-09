#!/bin/bash
# render.sh SVGDIR OUTDIR SIZE : rasterise every SVG to a transparent PNG with headless Chrome
set -e; in="$1"; out="$2"; sz="${3:-512}"; mkdir -p "$out"
for f in "$in"/*.svg; do n=$(basename "$f" .svg)
  printf '<!DOCTYPE html><html><body style="margin:0;background:transparent"><img src="file://%s" style="width:%spx;height:%spx;display:block"></body></html>' "$(realpath "$f")" "$sz" "$sz" > /tmp/_r.html
  timeout 60 google-chrome --headless=new --no-sandbox --disable-gpu --hide-scrollbars --allow-file-access-from-files --default-background-color=00000000 --window-size=$sz,$sz --screenshot="$out/$n.png" /tmp/_r.html >/dev/null 2>&1
done; ls "$out" | wc -l

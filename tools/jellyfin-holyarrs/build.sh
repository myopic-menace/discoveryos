#!/usr/bin/env bash
# Builds the Jellyfin plugin, and the program Moonfin's requests go through, into built/. Needs Docker (or Podman) only.
set -euo pipefail
cd "$(dirname "$0")"
box=$(command -v podman || command -v docker)
# shellcheck disable=SC2086,SC2016  # several words on purpose; the $ are for in there
"$box" run --rm --network host ${BUILD_ARGS:-} -e DOTNET_CLI_TELEMETRY_OPTOUT=1 -v "$PWD/plugin:/from:ro" -v "$PWD/built:/built" mcr.microsoft.com/dotnet/sdk:10.0 bash -euc '
  cp -r /from /tmp/p && cd /tmp/p
  for t in net10.0 net9.0; do dotnet build -c Release -f "$t" -o "/tmp/$t" -v quiet --nologo; done
  install -m644 /tmp/net10.0/Jellyfin.Plugin.HolyArrsTab.dll /built/jellyfin-12.dll
  install -m644 /tmp/net9.0/Jellyfin.Plugin.HolyArrsTab.dll /built/jellyfin-10.11.dll'
# github.com/DMNerd/moonfin-holyarrs (MIT), at a commit that was read through first.
BRIDGE=a30d60577372d82b3e9f60dbe913099591a0ae13
src=$(mktemp -d); trap 'rm -rf "$src"' EXIT
git clone -q https://github.com/DMNerd/moonfin-holyarrs "$src"
git -C "$src" checkout -q "$BRIDGE"
"$box" run --rm --network none -v "$src:/src:ro" -v "$PWD/built:/built" -w /src docker.io/library/golang:1.27.5 bash -euc '
  export CGO_ENABLED=0 GOTOOLCHAIN=local
  go test ./...
  go build -buildvcs=false -trimpath -ldflags="-s -w" -o /built/moonfin-holyarrs .'
install -m644 "$src/LICENSE" built/moonfin-holyarrs.LICENSE
# setup.sh checks what it downloads against these.
sum() { sha256sum "built/$1" | cut -d' ' -f1; }
sed -i "s/^TAB_SUM_12=.*/TAB_SUM_12=$(sum jellyfin-12.dll)/; s/^TAB_SUM_1011=.*/TAB_SUM_1011=$(sum jellyfin-10.11.dll)/; s/^BRIDGE_SUM=.*/BRIDGE_SUM=$(sum moonfin-holyarrs)/" setup.sh

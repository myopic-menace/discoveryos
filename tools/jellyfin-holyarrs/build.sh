#!/usr/bin/env bash
# Builds the Jellyfin plugin into built/. Needs Docker (or Podman) only.
set -euo pipefail
cd "$(dirname "$0")"
box=$(command -v podman || command -v docker)
# shellcheck disable=SC2086  # several words on purpose
"$box" run --rm --network host ${BUILD_ARGS:-} -e DOTNET_CLI_TELEMETRY_OPTOUT=1 -v "$PWD/plugin:/from:ro" -v "$PWD/built:/built" mcr.microsoft.com/dotnet/sdk:10.0 bash -euc '
  cp -r /from /tmp/p && cd /tmp/p
  for t in net10.0 net9.0; do dotnet build -c Release -f "$t" -o "/tmp/$t" -v quiet --nologo; done
  install -m644 /tmp/net10.0/Jellyfin.Plugin.HolyArrsTab.dll /built/jellyfin-12.dll
  install -m644 /tmp/net9.0/Jellyfin.Plugin.HolyArrsTab.dll /built/jellyfin-10.11.dll'
# setup.sh checks what it downloads against these.
sum() { sha256sum "built/$1" | cut -d' ' -f1; }
sed -i "s/^TAB_SUM_12=.*/TAB_SUM_12=$(sum jellyfin-12.dll)/; s/^TAB_SUM_1011=.*/TAB_SUM_1011=$(sum jellyfin-10.11.dll)/" setup.sh

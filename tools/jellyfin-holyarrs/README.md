# HolyArrs as a tab in Jellyfin

One command, run as yourself, on a computer with the Jellyfin server and the qBittorrent store app:

    curl -fsSL https://raw.githubusercontent.com/myopic-menace/discoveryos/main/tools/jellyfin-holyarrs/setup.sh | bash

Add `-s -- --remove` after `bash` to take it away again. What it sets up is listed at the top of `setup.sh`.

- `plugin/` is the Jellyfin plugin: it adds the tab, and passes `/holyarrs` on to HolyArrs, which itself only answers this computer. `build.sh` builds it into `built/` and writes the new sums into `setup.sh`.
- HolyArrs is a pinned version. It updates itself from its own Status page after that. To pin a newer one for new installs, change `VERSION` and `HOLYARRS_SUM` (from the release's `SHA256SUMS`).
- No indexer is chosen: that is up to whoever uses it.

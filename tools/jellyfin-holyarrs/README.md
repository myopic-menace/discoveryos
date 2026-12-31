# HolyArrs as a tab in Jellyfin

One command, run as yourself, on a computer with the Jellyfin server (the system's or the store's, `org.jellyfin.JellyfinServer`) and the qBittorrent store app:

    curl -fsSL https://raw.githubusercontent.com/myopic-menace/discoveryos/main/tools/jellyfin-holyarrs/setup.sh | bash

Add `-s -- --remove` after `bash` to take it away again. What it sets up is listed at the top of `setup.sh`.

- `plugin/` is the Jellyfin plugin: it adds the tab, and passes `/holyarrs` on to HolyArrs, which itself only answers this computer. `build.sh` builds it into `built/` and writes the new sums into `setup.sh`.
- HolyArrs is a pinned version. It updates itself from its own Status page after that. To pin a newer one for new installs, change `VERSION` and `HOLYARRS_SUM` (from the release's `SHA256SUMS`).
- Requests from the Moonfin apps go Moonfin, Moonbase (Moonfin's own Jellyfin plugin, put in if it isn't there), `built/moonfin-holyarrs`, HolyArrs. That last program is [DMNerd/moonfin-holyarrs](https://github.com/DMNerd/moonfin-holyarrs) (MIT, its license is beside it), built by `build.sh` from one fixed commit. It answers as Seerr would, so Seerr isn't needed. It listens on 127.0.0.1:15055 only and keeps nothing.
- Moonbase sends phone notifications, if somebody turns them on in a Moonfin phone app, through Moonfin's own server. Its page in Jellyfin's Dashboard switches that off.
- `check.sh` says why downloads don't reach qBittorrent. It only looks, and prints no passwords, keys, links or names.
- No indexer is chosen: that is up to whoever uses it.

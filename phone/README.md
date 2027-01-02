# DiscoveryOS for the Pixel 9a

Everything DiscoveryOS adds to [Omamobile](https://github.com/omamobile/omamobile)
(MIT), which runs Linux on the phone. Not installed on a real phone yet.

| Here | What |
| --- | --- |
| `pins` | The exact Omamobile, kernel and SimpleX used |
| `patches/` | Our changes to Omamobile, Omarchy and the Phone app |
| `apps/` | Ground Control and Local AI |
| `ai/` | The link to the desktop's Local AI |
| `bin/` | What Ground Control's buttons run |
| `theme/`, `desktop/`, `systemd/`, `package/` | The look, and how it is installed |
| `build.sh` | Builds the files. It never talks to a phone |

The "Phone" workflow builds the boot images and the system and keeps them for
30 days. Nothing from Google is in them.

- **Local AI** is the desktop's. The phone has no model and nothing new is
  opened to the internet.
- **Our packages have `epoch=1`**, so an update from Omamobile never puts its
  own look back. Update them here by raising `pins` and building again.
- **Phone settings** (`device/tegu/device.conf` in `patches/omamobile.patch`)
  say where each value comes from. Never borrow another phone's.
- To change a patch: `phone/build.sh tree DIR`, edit, `git diff`.

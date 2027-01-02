#!/usr/bin/env bash
# shellcheck disable=SC2034
# archiso profile for DiscoveryOS. build.sh fills in the version and date.

iso_name="discovery-os"
iso_label="DISCOVERY_INSTALL"
iso_publisher="DiscoveryOS"
iso_application="DiscoveryOS live and install medium"
iso_version="$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y.%m.%d)"
install_dir="discovery"
buildmodes=('iso')
bootmodes=('uefi.systemd-boot')
arch="x86_64"
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
# xz with the x86 filter (5.92): about 200 MB smaller than zstd, so the ISO
# fits GitHub's 2 GiB limit as one file. Only the USB stick reads it.
airootfs_image_tool_options=('-comp' 'xz' '-Xbcj' 'x86' '-Xdict-size' '100%' '-b' '1M')
file_permissions=(
  ["/usr/bin/discovery"]="0:0:755"
  ["/usr/bin/discovery-installer"]="0:0:755"
  ["/usr/bin/ground-control"]="0:0:755"
  ["/usr/bin/local-ai"]="0:0:755"
  ["/usr/lib/discovery/bin/"]="0:0:755"
  ["/usr/lib/NetworkManager/dispatcher.d/50-discovery-setup"]="0:0:755"
  ["/usr/lib/discovery/initrd/"]="0:0:755"
  ["/usr/lib/systemd/system-sleep/discovery-power"]="0:0:755"
  ["/usr/lib/systemd/system-sleep/discovery-mice-wake"]="0:0:755"
  ["/usr/lib/systemd/system-sleep/discovery-lid"]="0:0:755"
  ["/usr/lib/pop-launcher/plugins/discovery-ask/discovery-ask"]="0:0:755"
  ["/usr/share/discovery/target/etc/initcpio/post/discovery-publish"]="0:0:755"
  ["/etc/sudoers.d"]="0:0:750"
  ["/etc/sudoers.d/10-wheel"]="0:0:440"
  ["/etc/sudoers.d/20-discovery-password-dots"]="0:0:440"
)

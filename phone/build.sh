#!/bin/bash
# Builds DiscoveryOS for the Pixel 9a with Omamobile's own tools. It makes
# files only: nothing here talks to a phone.
#
#   phone/build.sh tree DIR      Omamobile at the pinned commit, with our changes
#   phone/build.sh kernel DIR    the kernel and the boot images (x86-64, Docker)
#   phone/build.sh packages DIR  our packages (arm64, Docker)
#   phone/build.sh system DIR    the packages and the system (arm64, Docker)
#
# kernel leaves DIR/kernel-out.tar; system needs it unpacked in DIR/kernel.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
source "$here/pins"
what=${1:?tree, kernel, packages or system} dir=$(realpath -m -- "${2:?a directory}")
tree=$dir/omamobile
export DEVICE=tegu KERNEL_BASE=$dir KERNEL_DIR=$dir/linux KERNEL_OUT=$dir/kernel WORK=$dir/work
export JOBS=${JOBS:-$(nproc)}

clone() { # URL REF DIR
  [[ -d $3/.git ]] && return
  git init -q "$3"
  git -C "$3" fetch -q --depth 1 "$1" "$2"
  git -C "$3" checkout -q --detach FETCH_HEAD
}

fetch() { # URL SHA256 FILE
  [[ -f $3 ]] || curl -fsSL --retry 4 -o "$3" "$1"
  echo "$2  $3" | sha256sum -c --quiet
}

make_tree() {
  [[ -f $tree/.discoveryos ]] && return
  clone https://github.com/omamobile/omamobile "$OMAMOBILE_COMMIT" "$tree"
  git -C "$tree" apply "$here/patches/device.patch" "$here/patches/omamobile.patch"
  cp "$here/patches/omarchy.patch" "$tree/packages/omamobile-omarchy/patches/0900-discoveryos-look.patch"
  cp "$here/patches/omaphone.patch" "$tree/packages/omaphone/discoveryos.patch"
  local p=$tree/packages/discoveryos-phone
  mkdir -p "$p/files/theme" "$p/files/icons" "$p/files/fonts" "$p/files/simplex"
  cp "$here"/package/{PKGBUILD,install,version} "$p/"
  cp -r "$here"/{ai,apps,bin,desktop,systemd} "$p/files/"
  cp -r "$here/theme/duskfall" "$p/files/theme/"
  cp -r "$here/../iso/airootfs/usr/share/icons/Discovery" "$p/files/icons/"
  cp "$here"/../assets/fonts/{Jost-*.ttf,OFL-Jost.txt} "$p/files/fonts/"
  fetch "$SIMPLEX_URL" "$SIMPLEX_SHA256" "$dir/simplex.zip"
  python3 -I - "$dir/simplex.zip" "$p/files/simplex" <<'PY'
import pathlib, sys, zipfile
to = pathlib.Path(sys.argv[2])
with zipfile.ZipFile(sys.argv[1]) as z:
    for i in z.infolist():
        name = pathlib.PurePosixPath(i.filename).name
        if ".so" in name and not i.is_dir():
            (to / name).write_bytes(z.read(i))
PY
  printf 'SimpleX Chat library, AGPL-3.0.\nSource: https://github.com/simplex-chat/simplex-chat\nThis copy: %s\n' "$SIMPLEX_URL" > "$p/files/simplex/README"
  # The tools stamp what they build with this commit.
  git -C "$tree" add -A
  git -C "$tree" -c user.name=DiscoveryOS -c user.email=noreply@github.com commit -qm "DiscoveryOS for the Pixel 9a"
  touch "$tree/.discoveryos"
}

kernel() {
  make_tree
  mkdir -p "$WORK"
  clone https://github.com/omamobile/linux-omamobile "refs/tags/$KERNEL_TAG" "$KERNEL_DIR"
  cd "$tree"
  tools/fetch-toolchain
  docker build -q -t omamobile-build:24.04 --build-arg UID="$(id -u)" --build-arg GID="$(id -g)" docker
  bin/omamobile kernel --release
  bin/omamobile modules
  bin/omamobile initramfs --release
  bin/omamobile images
  local rel; rel=$(cat "$KERNEL_OUT/include/config/kernel.release")
  # The next step needs only these.
  tar -C "$KERNEL_OUT" -cf "$dir/kernel-out.tar" images initramfs.cpio.lz4 toolchain.txt \
    "modules-$rel.tar.zst" include/config/kernel.release
}

packages() {
  make_tree
  cd "$tree"
  [[ -d keys/tegu ]] || tools/local-key-init tegu
  tools/fetch-published --channel development out/tegu/published
  # The published ones alone first: they are listed only once the run ends,
  # and ours need them (their aquamarine is the one that installs).
  [[ -f out/tegu/repo/aarch64/omamobile.db ]] ||
    tools/build-packages --local tegu --import out/tegu/published
  tools/build-packages --local tegu --nocheck \
    packages/{omamobile-shell,omamobile-omarchy,omamobile-device-tegu,omaphone,discoveryos-phone}
}

system() {
  packages
  tools/build-rootfs --local tegu --version "$(date +%Y.%m.%d)"
}

case $what in
  tree) make_tree ;;
  kernel) kernel ;;
  packages) packages ;;
  system) system ;;
  *) echo "phone/build.sh: tree, kernel, packages or system" >&2; exit 2 ;;
esac

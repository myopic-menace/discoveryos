#!/usr/bin/env bash
# Build the DiscoveryOS ISO.
#
#   bash build.sh            build with packages from three days ago
#   bash build.sh 2026-12-01 build with packages from one particular day
#
# It uses podman or docker to run an Arch Linux container, so nothing is
# installed or changed on your computer. The finished file appears in the
# "out" folder.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="$HERE/out"
IMAGE="${DISCOVERY_BUILD_IMAGE:-docker.io/archlinux/archlinux:latest}"
ARCHIVE="https://archive.archlinux.org/repos"

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
fail() { printf '\n\033[1;31mBuild stopped:\033[0m %s\n' "$*" >&2; exit 1; }

# ------------------------------------------------------------------ inside the build environment

pick_date() {
    local want="${1:-}" d
    if [ -n "$want" ]; then
        d="$(date -u -d "$want" +%Y/%m/%d 2>/dev/null)" || fail "'$want' is not a date. Use the form 2026-12-01."
        curl -fsIL --max-time 30 -o /dev/null "$ARCHIVE/$d/core/os/x86_64/core.db" \
            || fail "the package archive has nothing for $want (or it cannot be reached)."
        echo "$d"
        return
    fi
    for back in 3 4 5 6 7 8; do
        d="$(date -u -d "-$back days" +%Y/%m/%d)"
        if curl -fsIL --max-time 30 -o /dev/null "$ARCHIVE/$d/core/os/x86_64/core.db"; then
            echo "$d"
            return
        fi
    done
    fail "the package archive (archive.archlinux.org) cannot be reached. Check the internet connection."
}

# Put the Zen browser on the ISO itself, so there is a browser in the USB
# session and straight after installing, with no download. Zen comes from
# Flathub (it is not an Arch package). If Flathub cannot be reached, Firefox
# from the Arch repositories is added instead so there is always a browser.
#
# It travels as one image file. Files placed loose in the ISO's file tree
# lose their "this is a program" mark during the build, which leaves every
# app-store app unable to start.
bundle_browser() {
    local root="$1" list="$2" dir="$3/flatpak" image="$1/usr/share/discovery/flatpak.sfs"
    rm -rf "$dir" "$image"
    pacman -S --noconfirm --needed flatpak >/dev/null 2>&1 || true
    mkdir -p "$dir"
    if command -v flatpak >/dev/null \
        && FLATPAK_SYSTEM_DIR="$dir" flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && FLATPAK_SYSTEM_DIR="$dir" flatpak install --system --noninteractive --assumeyes flathub app.zen_browser.zen \
        && [ -d "$dir/app/app.zen_browser.zen" ] \
        && bundle_calculator "$dir" \
        && app_icons "$dir" "$root" \
        && mksquashfs "$dir" "$image" -comp zstd -noappend -quiet -no-progress; then
        echo "  Zen is on the ISO ($(du -sh "$image" | cut -f1))."
        rm -rf "$dir"
    else
        printf '\n\033[1;33mNote:\033[0m Zen could not be fetched from Flathub, so Firefox goes on the ISO instead.\n'
        echo "  Zen still downloads by itself on the installed computer the first time it is online."
        rm -rf "$dir" "$image"
        if grep -q '^# optional' "$list"; then
            sed -i '0,/^# optional/s//firefox\n# optional/' "$list"
        else
            printf '\nfirefox\n' >> "$list"
        fi
        grep -qx firefox "$list" || fail "Zen could not be fetched and Firefox could not be added either, so the ISO would have no browser."
    fi
}

# COSMIC's calculator comes as a Flatpak too. It goes on the ISO next to Zen
# when that costs little; otherwise it downloads by itself the first time the
# installed computer is online. Never fails the build.
bundle_calculator() {
    local dir="$1" before after
    before="$(du -sm "$dir" | cut -f1)"
    if FLATPAK_SYSTEM_DIR="$dir" flatpak install --system --noninteractive --assumeyes flathub dev.edfloreshz.Calculator >/dev/null 2>&1; then
        after="$(du -sm "$dir" | cut -f1)"
        if [ $((after - before)) -gt 500 ]; then
            FLATPAK_SYSTEM_DIR="$dir" flatpak uninstall --system --noninteractive --assumeyes dev.edfloreshz.Calculator >/dev/null 2>&1 || true
            FLATPAK_SYSTEM_DIR="$dir" flatpak uninstall --system --noninteractive --assumeyes --unused >/dev/null 2>&1 || true
            echo "  The calculator would add $((after - before)) MB, so it downloads on first start instead."
        else
            echo "  The calculator is on the ISO (+$((after - before)) MB before compression)."
        fi
    else
        echo "  The calculator could not be fetched; it downloads on first start instead."
    fi
    return 0
}

# Copy the real icons of the apps the installer offers, so its app picker
# shows them. They come with the app store's own listing. Never fails the
# build: an app without an icon shows its initials.
app_icons() {
    local dir="$1" out="$2/usr/share/discovery/app-icons" id icon n=0
    FLATPAK_SYSTEM_DIR="$dir" flatpak update --system --appstream --noninteractive >/dev/null 2>&1 || true
    mkdir -p "$out"
    while IFS= read -r id; do
        # -print -quit: the first match, without a pipe that could be cut short.
        icon="$(find "$dir/appstream" -path "*128x128/$id.png" -print -quit 2>/dev/null)"
        [ -n "$icon" ] || icon="$(find "$dir/appstream" -path "*64x64/$id.png" -print -quit 2>/dev/null)"
        if [ -n "$icon" ]; then
            cp "$icon" "$out/$id.png"
            n=$((n + 1))
        fi
    done < <(grep -o '"flatpak": *"[^"]*"' "$2/usr/share/discovery/catalog.json" | sed 's/.*"\([^"]*\)"$/\1/' | sort -u)
    echo "  $n app icons for the installer."
    return 0
}

# Sign the ISO so that family can check it really came from you. The key is
# made on the first build and kept outside the project folder.
sign_iso() {
    local iso="$1" keys="${DISCOVERY_KEYS_DIR:-}" key pub
    if [ -z "$keys" ] || [ ! -d "$keys" ]; then
        echo "  No key folder given; the ISO is not signed."
        return 0
    fi
    key="$keys/discovery-os.key"; pub="$keys/discovery-os.pub"
    pacman -S --noconfirm --needed minisign >/dev/null 2>&1 || true
    pacman -S --noconfirm --needed rsign2 >/dev/null 2>&1 || true
    rm -f "$iso.minisig"
    if [ ! -f "$key" ]; then
        # No password on the key: it is protected by where it is kept.
        { command -v rsign >/dev/null && rsign generate -W -p "$pub" -s "$key" </dev/null >/dev/null 2>&1; } \
            || { rm -f "$key" "$pub"; command -v minisign >/dev/null && minisign -G -W -p "$pub" -s "$key" </dev/null >/dev/null 2>&1; } \
            || { rm -f "$key" "$pub"; echo "  A signing key could not be made; the ISO is not signed."; return 0; }
        chmod 600 "$key"
        echo "  Made a new signing key in your key folder. Keep discovery-os.key private and backed up."
    fi
    { command -v rsign >/dev/null && rsign sign -s "$key" -x "$iso.minisig" "$iso" </dev/null >/dev/null 2>&1 && [ -s "$iso.minisig" ]; } \
        || { command -v minisign >/dev/null && minisign -S -s "$key" -x "$iso.minisig" -m "$iso" </dev/null >/dev/null 2>&1 && [ -s "$iso.minisig" ]; } \
        || { rm -f "$iso.minisig"; echo "  Signing did not work; the ISO is not signed."; return 0; }
    if [ -f "$pub" ]; then
        cp "$pub" "$(dirname "$iso")/discovery-os.pub"
        [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$pub" "$(dirname "$iso")/discovery-os.pub"
    else
        echo "  discovery-os.pub is missing from your key folder (the key itself is there); restore it from your backup so others can check the ISO."
    fi
    [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$key" "$iso.minisig"
    echo "  Signed: $(basename "$iso").minisig (check it with discovery-os.pub)."
}

inside() {
    [ "$(id -u)" = 0 ] || fail "the build step needs root."
    local src="$1" out="$2" want_date="${3:-}"
    local work="${DISCOVERY_WORK:-/var/tmp/discovery-build}"
    local date
    date="$(pick_date "$want_date")"
    say "Building DiscoveryOS $(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$src/data/release.json" | head -n1) from packages dated ${date//\//-}"

    say "1/6  Preparing build tools"
    # Use the same dated packages for the build tools, so the programs built
    # here match the libraries that go on the ISO.
    # shellcheck disable=SC2016  # $repo and $arch are for pacman, not the shell
    printf 'Server = %s/%s/$repo/os/$arch\n' "$ARCHIVE" "$date" > /etc/pacman.d/mirrorlist
    pacman-key --init >/dev/null 2>&1 || true
    pacman-key --populate >/dev/null 2>&1 || true
    pacman -Sy --noconfirm --needed archlinux-keyring
    pacman -Syuu --noconfirm
    pacman -S --noconfirm --needed archiso rust gcc

    say "2/6  Compiling the installer and the system tools"
    rm -rf "$work/src" "$work/profile" "$work/archiso"
    mkdir -p "$work/src" "$work/target" "$out"
    cp -a "$src/Cargo.toml" "$src/Cargo.lock" "$src/crates" "$src/vendor" "$src/data" "$src/assets" "$src/keys" "$work/src/"
    # Each step is chained with && so a failed compile can never be hidden by
    # a later step that succeeds (set -e does not apply to the left of ||).
    (
        cd "$work/src" \
            && export CARGO_TARGET_DIR="$work/target" \
            && cargo build --release --locked \
            && cargo test --release --locked --workspace --quiet
    ) || fail "the DiscoveryOS programs did not compile or failed their own checks."

    say "3/6  Assembling the system"
    cp -a "$src/iso" "$work/profile"
    local root="$work/profile/airootfs"
    install -Dm755 "$work/target/release/discovery" "$root/usr/bin/discovery"
    install -Dm755 "$work/target/release/discovery-installer" "$root/usr/bin/discovery-installer"
    install -Dm644 "$src/data/catalog.json" "$root/usr/share/discovery/catalog.json"
    # The public half of the release key: 'discovery upgrade' checks builds from GitHub with it.
    if [ -f "$src/keys/discovery-os.pub" ]; then
        install -Dm644 "$src/keys/discovery-os.pub" "$root/usr/share/discovery/discovery-os.pub"
    fi
    # The version and what is new in it, stamped with the day of this build.
    # Only the first "version" line is this build's; the rest is the change log.
    sed "0,/\"version\": \"\([^\"]*\)\",/s//\"version\": \"\1\", \"built\": \"$(date +%Y.%m.%d)\",/" "$src/data/release.json" > "$root/usr/share/discovery/release.json"
    # The owner's guide, readable offline from Ground Control.
    install -Dm644 "$src/data/guide.html" "$root/usr/share/doc/discovery/guide.html"
    # Symbolic links are kept as a list (iso/links.txt) and made here.
    local link target
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in ""|"#"*) continue ;; esac
        case "$line" in *" -> "*) ;; *) fail "iso/links.txt: this line has no ' -> ': $line" ;; esac
        link="${line%% -> *}"; target="${line##* -> }"
        mkdir -p "$(dirname "$root/$link")"
        ln -sfn "$target" "$root/$link"
    done < "$work/profile/links.txt"
    rm -f "$work/profile/links.txt"
    # mkarchiso copies these files into the new root before any package is in
    # it, and pacman reads that root's hook folders: a hook there that runs
    # before the change has no programs to run yet, and stops the build (5.20,
    # 5.21). Hooks for installed systems go in usr/share/discovery/target/etc.
    local hook
    for hook in "$root"/usr/share/libalpm/hooks/*.hook "$root"/etc/pacman.d/hooks/*.hook; do
        [ -f "$hook" ] || continue
        if grep -Eq '^[[:space:]]*When[[:space:]]*=[[:space:]]*PreTransaction' "$hook"; then
            fail "${hook#"$root"/} in iso/airootfs runs before package changes, which stops the ISO build; move it to iso/airootfs/usr/share/discovery/target/etc/pacman.d/hooks."
        fi
    done
    mkdir -p "$root/etc/discovery"
    echo "$date" > "$root/etc/discovery/pin"
    printf 'built=%s\npackages=%s\n' "$(date -u +%Y-%m-%dT%H:%MZ)" "${date//\//-}" > "$root/usr/share/discovery/build-info"
    grep -q '@DATE@' "$work/profile/pacman.conf" || fail "iso/pacman.conf has no @DATE@ to fill in, so the packages would not be dated."
    sed -i "s|@DATE@|$date|g" "$work/profile/pacman.conf"

    # Check every package name before the long part starts.
    local db="$work/db" list="$work/profile/packages.x86_64" missing="" optional=0 kept=""
    rm -rf "$db"; mkdir -p "$db"
    pacman --config "$work/profile/pacman.conf" --dbpath "$db" -Sy >/dev/null
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in
            "# optional"*) optional=1; kept+="$line"$'\n'; continue ;;
            ""|"#"*) kept+="$line"$'\n'; continue ;;
        esac
        # </dev/null: a question from pacman must never swallow the next names in the list.
        if pacman --config "$work/profile/pacman.conf" --dbpath "$db" --noconfirm -Sp "$line" </dev/null >/dev/null 2>&1 \
            || pacman --config "$work/profile/pacman.conf" --dbpath "$db" -Sg "$line" </dev/null >/dev/null 2>&1; then
            kept+="$line"$'\n'
        elif [ "$optional" = 1 ]; then
            echo "  leaving out '$line': not in the repositories on ${date//\//-}"
        else
            missing+=" $line"
        fi
    done < "$list"
    [ -z "$missing" ] || fail "these required packages were not found:$missing"
    printf '%s' "$kept" > "$list"

    say "4/6  Adding the Zen browser"
    bundle_browser "$root" "$list" "$work"

    say "5/6  Downloading packages and building the ISO (the long part)"
    export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(date +%s)}"
    # Older ISOs may sit in the out folder: only one written by this run counts.
    local stamp="$work/build-started"
    : > "$stamp"
    # A slow or busy package archive can stop a download; packages already
    # fetched stay in pacman's cache, so a second or third try goes quicker.
    local try
    for try in 1 2 3; do
        if mkarchiso -v -w "$work/archiso" -o "$out" "$work/profile"; then break; fi
        [ "$try" != 3 ] || fail "mkarchiso did not finish three times. The messages above say why."
        echo "  mkarchiso stopped (often the package archive being slow); trying again in a minute ($try of 3)."
        rm -rf "$work/archiso"
        sleep 60
    done

    say "6/6  Finishing"
    local iso="" f
    for f in "$out"/discovery-os-*.iso; do
        if [ ! -f "$f" ] || [ ! "$f" -nt "$stamp" ]; then continue; fi
        if [ -z "$iso" ] || [ "$f" -nt "$iso" ]; then iso="$f"; fi
    done
    [ -n "$iso" ] || fail "mkarchiso finished but no new ISO appeared in the out folder."
    # The computer outside the container reads which file this run made.
    basename "$iso" > "$out/.last-iso"
    (cd "$out" && sha256sum "$(basename "$iso")" > "$(basename "$iso").sha256")
    sign_iso "$iso"
    [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$iso" "$iso.sha256" "$out"
    [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$out/.last-iso"
    rm -rf "$work/archiso" "$work/profile" "$work/src" "$db" "$stamp"
    say "Done: $(basename "$iso")  ($(du -h "$iso" | cut -f1))"
}

if [ "${1:-}" = "--inside" ]; then
    shift
    inside "$@"
    exit 0
fi

# ------------------------------------------------------------------ on your computer

WANT_DATE="${1:-}"
case "$WANT_DATE" in
    -h|--help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
esac

# As yourself: run as root, the out folder would belong to root and a second
# signing key would be made in root's home.
if [ "$(id -u)" = 0 ]; then
    fail "run this as yourself, without sudo. It asks for your password when it needs it."
fi
mkdir -p "$OUT"
rm -f "$OUT/.last-iso"
# The ISO signing key lives here, outside the project folder.
# DISCOVERY_NO_SIGN=1 (the GitHub build) leaves the ISO unsigned and never
# makes a key: releases are signed afterwards on the owner's own computer
# (tools/sign-release.sh), so the key never leaves it.
KEYS=""
KEY_ARGS=()
if [ "${DISCOVERY_NO_SIGN:-}" != 1 ]; then
    KEYS="${DISCOVERY_KEYS:-${XDG_CONFIG_HOME:-$HOME/.config}/discovery-os}"
    mkdir -p "$KEYS" && chmod 700 "$KEYS"
    KEY_ARGS=(-v "$KEYS":/keys -e DISCOVERY_KEYS_DIR=/keys)
fi
free_kb="$(df -Pk "$OUT" | awk 'NR==2 {print $4}')"
[ "$free_kb" -gt 20000000 ] || fail "about 20 GB of free space is needed; this drive has $((free_kb / 1000000)) GB."

# Everything the installed system is set up from must be here. (Builds 4 and
# 4.1 lost these to a too-broad .gitignore rule.)
for f in mkinitcpio.d/linux.preset mkinitcpio.conf.d/discovery.conf initcpio/post/discovery-publish \
    pacman.d/hooks/10-discovery-guard.hook pacman.d/hooks/90-discovery-after.hook plymouth/plymouthd.conf; do
    [ -f "$HERE/iso/airootfs/usr/share/discovery/target/etc/$f" ] \
        || fail "the source is incomplete: iso/airootfs/usr/share/discovery/target/etc/$f is missing."
done

# The build points the package manager at one day's packages and upgrades
# to them, which on the computer itself could downgrade its own packages.
# So it always runs in a container, unless DISCOVERY_BUILD_NATIVE=1 is set
# (only for a throwaway Arch machine or VM).
if [ "${DISCOVERY_BUILD_NATIVE:-}" = 1 ]; then
    { [ -f /etc/arch-release ] || grep -qs '^ID_LIKE=.*arch' /etc/os-release; } \
        || fail "DISCOVERY_BUILD_NATIVE=1 only works on an Arch-based system."
    say "Building directly on this Arch-based system (asks for your password)"
    sudo DISCOVERY_OWNER="$(id -u):$(id -g)" DISCOVERY_KEYS_DIR="$KEYS" DISCOVERY_WORK="${DISCOVERY_WORK:-/var/tmp/discovery-build}" \
        bash "$HERE/build.sh" --inside "$HERE" "$OUT" "$WANT_DATE"
else
    if command -v podman >/dev/null; then
        TOOL=podman
    elif command -v docker >/dev/null; then
        TOOL=docker
    else
        fail "podman (or docker) is needed to build. On DiscoveryOS or Arch: sudo pacman -S podman"
    fi
    say "Building in an Arch Linux container with $TOOL (asks for your password)"
    # Root and --privileged are needed because building a system image means
    # creating device files and mounting filesystems inside the container.
    sudo "$TOOL" run --rm --privileged --security-opt label=disable \
        -v "$HERE":/src:ro \
        -v "$OUT":/out \
        "${KEY_ARGS[@]}" \
        -v discovery-build-work:/var/tmp/discovery-build \
        -v discovery-build-pkgcache:/var/cache/pacman/pkg \
        -v discovery-build-cargo:/root/.cargo \
        -e DISCOVERY_OWNER="$(id -u):$(id -g)" \
        "$IMAGE" bash /src/build.sh --inside /src /out "$WANT_DATE"
fi

# The ISO this run made (never an older one that happens to be in the folder).
ISO=""
[ -s "$OUT/.last-iso" ] && ISO="$OUT/$(cat "$OUT/.last-iso")"
rm -f "$OUT/.last-iso"
if [ -z "$ISO" ] || [ ! -f "$ISO" ]; then fail "no ISO was produced."; fi
cat <<EOF

Your ISO: $ISO

Try it in GNOME Boxes first:
  1. New virtual machine, choose this file.
  2. Before starting it, open the machine's settings and turn on UEFI
     (DiscoveryOS does not start in legacy BIOS mode). Give it 4 GB of
     memory and a 40 GB disk.
  3. Start it. The desktop opens, with the installer on top.

EOF
if [ -s "$ISO.minisig" ]; then
    cat <<EOF
Sharing it: send the .iso together with its .minisig file. Anyone with your
discovery-os.pub (also in the out folder) can check the ISO is yours:
  minisign -Vm $(basename "$ISO") -p discovery-os.pub
EOF
else
    printf '\n\033[1;33mNot signed:\033[0m this ISO has no .minisig file (the messages above say why).\nIt works the same, but nobody can check that it came from you.\n'
fi

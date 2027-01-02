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

# A regular Arch mirror, asked first for package files the dated archive
# also has (the archive itself is slow). Empty: everything from the archive.
FAST_MIRROR="${DISCOVERY_FAST_MIRROR-https://geo.mirror.pkgbuild.com}"
STEPS=6

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
fail() {
    # Inside the build the progress display on your computer shows the reason.
    if [ -n "${IN_BUILD:-}" ]; then printf '@@discovery stop %s\n' "$*" >&2; exit 1; fi
    printf '\n\033[1;31mBuild stopped:\033[0m %s\n' "$*" >&2; exit 1
}
# Lines for the progress display: which step is running, and short notes
# worth keeping on screen. Everything else is detail that goes to the log.
step() { printf '@@discovery step %s %s\n' "$1" "$2"; }
note() { printf '@@discovery note %s\n' "$*"; }
warn() { printf '@@discovery warn %s\n' "$*"; }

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

# The package archive stands still for a moment now and then, and one such
# moment ended a whole release (5.185): pacman is asked up to five times.
packages() {
    local try
    for try in 1 2 3 4 5; do
        if pacman "$@"; then return 0; fi
        [ "$try" = 5 ] || { echo "  The packages did not all come; trying again in ${PAUSE:-30} seconds ($try of 5)."; sleep "${PAUSE:-30}"; }
    done
    return 1
}

# Zen and the calculator are not on the ISO (5.92): with their Flatpak
# runtime they were 813 MB, the reason the ISO did not fit GitHub's 2 GiB
# limit as one file. They download by themselves the first time the
# installed computer is online (catalog.json "always"). Firefox from the
# Arch repositories (iso/packages.x86_64) is the browser on the USB stick
# and until Zen arrives; set-up removes it once Zen is installed
# (setup::usb_firefox_goes). Only the installer's app icons come from the
# app store here: its listing, not any app.
installer_app_icons() {
    local root="$1" dir="$2/flatpak"
    rm -rf "$dir"
    pacman -S --noconfirm --needed flatpak >/dev/null 2>&1 || true
    mkdir -p "$dir"
    if command -v flatpak >/dev/null \
        && FLATPAK_SYSTEM_DIR="$dir" flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo; then
        app_icons "$dir" "$root"
    else
        warn "The app store could not be reached, so the installer's app picker shows initials instead of icons."
    fi
    rm -rf "$dir"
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
    note "$n app icons for the installer."
    return 0
}

# Sign the ISO so that family can check it really came from you. The key is
# made on the first build and kept outside the project folder.
sign_iso() {
    local iso="$1" keys="${DISCOVERY_KEYS_DIR:-}" key pub
    if [ -z "$keys" ] || [ ! -d "$keys" ]; then
        note "No key folder given; the ISO is not signed."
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
            || { rm -f "$key" "$pub"; warn "A signing key could not be made; the ISO is not signed."; return 0; }
        chmod 600 "$key"
        note "Made a new signing key in your key folder. Keep discovery-os.key private and backed up."
    fi
    { command -v rsign >/dev/null && rsign sign -s "$key" -x "$iso.minisig" "$iso" </dev/null >/dev/null 2>&1 && [ -s "$iso.minisig" ]; } \
        || { command -v minisign >/dev/null && minisign -S -s "$key" -x "$iso.minisig" -m "$iso" </dev/null >/dev/null 2>&1 && [ -s "$iso.minisig" ]; } \
        || { rm -f "$iso.minisig"; warn "Signing did not work; the ISO is not signed."; return 0; }
    if [ -f "$pub" ]; then
        cp "$pub" "$(dirname "$iso")/discovery-os.pub"
        [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$pub" "$(dirname "$iso")/discovery-os.pub"
    else
        warn "discovery-os.pub is missing from your key folder (the key itself is there); restore it from your backup so others can check the ISO."
    fi
    [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$key" "$iso.minisig"
    note "Signed: $(basename "$iso").minisig (check it with discovery-os.pub)."
}

inside() {
    [ "$(id -u)" = 0 ] || fail "the build step needs root."
    local src="$1" out="$2" want_date="${3:-}"
    local work="${DISCOVERY_WORK:-/var/tmp/discovery-build}"
    local date
    date="$(pick_date "$want_date")"
    printf '@@discovery title Building DiscoveryOS %s from packages dated %s\n' \
        "$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$src/data/release.json" | head -n1)" "${date//\//-}"

    step 1 "Preparing build tools"
    # Use the same dated packages for the build tools, so the programs built
    # here match the libraries that go on the ISO. The dated archive's
    # database decides every version; a regular mirror is only asked first for
    # the very same files (pacman never takes databases from a CacheServer, and
    # the archive's signatures check each file).
    # shellcheck disable=SC2016  # $repo and $arch are for pacman, not the shell
    {
        [ -z "$FAST_MIRROR" ] || printf 'CacheServer = %s/$repo/os/$arch\n' "$FAST_MIRROR"
        printf 'Server = %s/%s/$repo/os/$arch\n' "$ARCHIVE" "$date"
    } > /etc/pacman.d/mirrorlist
    if grep -Eq '^#?ParallelDownloads' /etc/pacman.conf; then
        sed -i 's/^#\?ParallelDownloads.*/ParallelDownloads = 8/' /etc/pacman.conf
    else
        sed -i 's/^\[options\]$/[options]\nParallelDownloads = 8/' /etc/pacman.conf
    fi
    pacman-key --init >/dev/null 2>&1 || true
    pacman-key --populate >/dev/null 2>&1 || true
    packages -Sy --noconfirm --needed archlinux-keyring
    packages -Syuu --noconfirm
    packages -S --noconfirm --needed archiso rust gcc pkgconf libxkbcommon

    step 2 "Compiling the installer and the system tools"
    rm -rf "$work/src" "$work/profile" "$work/archiso"
    mkdir -p "$work/src" "$work/target" "$out"
    cp -a "$src/Cargo.toml" "$src/Cargo.lock" "$src/crates" "$src/vendor" "$src/data" "$src/assets" "$src/keys" "$work/src/"
    # The checks below really copy files, as the system does, so they need rsync.
    packages -S --noconfirm --needed rsync
    # Each step is chained with && so a failed compile can never be hidden by
    # a later step that succeeds (set -e does not apply to the left of ||).
    (
        cd "$work/src" \
            && export CARGO_TARGET_DIR="$work/target" \
            && cargo build --release --locked \
            && cargo test --release --locked --workspace --quiet
    ) || fail "the DiscoveryOS programs did not compile or failed their own checks."

    step 3 "Assembling the system"
    cp -a "$src/iso" "$work/profile"
    local root="$work/profile/airootfs"
    install -Dm755 "$work/target/release/discovery" "$root/usr/bin/discovery"
    install -Dm755 "$work/target/release/discovery-installer" "$root/usr/bin/discovery-installer"
    install -Dm755 "$work/target/release/ground-control" "$root/usr/bin/ground-control"
    install -Dm755 "$work/target/release/local-ai" "$root/usr/bin/local-ai"
    install -Dm644 "$src/data/catalog.json" "$root/usr/share/discovery/catalog.json"
    # The public half of the release key: 'discovery upgrade' checks builds from GitHub with it.
    if [ -f "$src/keys/discovery-os.pub" ]; then
        install -Dm644 "$src/keys/discovery-os.pub" "$root/usr/share/discovery/discovery-os.pub"
    fi
    # The version and what is new in it, stamped with the day of this build.
    # Only the first "version" line is this build's; the rest is the change log.
    # One moment for this day and for the day in the ISO's name (step 5,
    # iso/profiledef.sh), so the two agree when a build runs past midnight.
    local epoch="${SOURCE_DATE_EPOCH:-$(date +%s)}"
    sed "0,/\"version\": \"\([^\"]*\)\",/s//\"version\": \"\1\", \"built\": \"$(date --date="@$epoch" +%Y.%m.%d)\",/" "$src/data/release.json" > "$root/usr/share/discovery/release.json"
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
    # Marks the Firefox that comes from the USB stick, which set-up removes
    # once Zen is installed (5.92). A Firefox installed later stays.
    echo "Firefox came with the USB stick; it goes once Zen is installed." > "$root/etc/discovery/usb-firefox"
    printf 'built=%s\npackages=%s\n' "$(date -u +%Y-%m-%dT%H:%MZ)" "${date//\//-}" > "$root/usr/share/discovery/build-info"
    grep -q '@DATE@' "$work/profile/pacman.conf" || fail "iso/pacman.conf has no @DATE@ to fill in, so the packages would not be dated."
    sed -i "s|@DATE@|$date|g" "$work/profile/pacman.conf"
    if [ -n "$FAST_MIRROR" ]; then
        # shellcheck disable=SC2016  # $repo and $arch are for pacman
        sed -i "s|^# @FAST@.*|CacheServer = $FAST_MIRROR/\$repo/os/\$arch|" "$work/profile/pacman.conf"
    fi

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
            note "Leaving out '$line': not in the repositories on ${date//\//-}."
        else
            missing+=" $line"
        fi
    done < "$list"
    [ -z "$missing" ] || fail "these required packages were not found:$missing"
    printf '%s' "$kept" > "$list"

    step 4 "Adding the installer's app icons"
    installer_app_icons "$root" "$work"

    step 5 "Downloading packages and building the ISO"
    export SOURCE_DATE_EPOCH="$epoch"
    # Older ISOs may sit in the out folder: only one written by this run counts.
    # They are told apart by what the folder held before, not by the clock: an
    # older ISO dated in the future (a clock that was once wrong) would pass
    # for this run's, and be the one that gets summed and signed.
    local before
    before="$(stat -c '%n %Y %s' "$out"/discovery-os-*.iso 2>/dev/null || true)"
    # A slow or busy package archive can stop a download; packages already
    # fetched stay in pacman's cache, so a second or third try goes quicker.
    local try
    for try in 1 2 3; do
        if mkarchiso -v -w "$work/archiso" -o "$out" "$work/profile"; then break; fi
        [ "$try" != 3 ] || fail "mkarchiso did not finish three times. The last lines of the log above say why."
        echo "  mkarchiso stopped (often the package archive being slow); trying again in a minute ($try of 3)."
        rm -rf "$work/archiso"
        sleep 60
    done

    step 6 "Finishing"
    local iso="" f
    for f in "$out"/discovery-os-*.iso; do
        [ -f "$f" ] || continue
        # Already there and untouched (same name, time and size): not this run's.
        if grep -qxF -- "$(stat -c '%n %Y %s' "$f")" <<<"$before"; then continue; fi
        if [ -z "$iso" ] || [ "$f" -nt "$iso" ]; then iso="$f"; fi
    done
    [ -n "$iso" ] || fail "mkarchiso finished but no new ISO appeared in the out folder."
    # Arch moves programs between packages: the installer lost ntfsresize that
    # way, and could no longer make room next to Windows (5.144).
    local tool gone="" made="$work/archiso/x86_64/airootfs/usr/bin"
    if [ -d "$made" ]; then
        for tool in arch-chroot blkid bootctl btrfs cryptsetup efibootmgr findmnt fsck.fat losetup lsblk mkfs.btrfs mkfs.fat mkinitcpio \
            ntfsfix ntfsresize partprobe partx rsync sbctl sfdisk sgdisk systemd-cryptenroll udevadm unsquashfs wipefs; do
            [ -e "$made/$tool" ] || gone+=" $tool"
        done
        [ -z "$gone" ] || { rm -f "$iso"; fail "the ISO is missing programs the installer needs:$gone. Find the packages they are in now (iso/packages.x86_64)."; }
    fi
    # The computer outside the container reads which file this run made.
    basename "$iso" > "$out/.last-iso"
    # GitHub takes release files up to 2 GiB, and the ISO goes up as one file
    # (5.92). Warn well before that, so whatever grows it can be weighed.
    local size limit=2147483648
    size="$(stat -c %s "$iso")"
    if [ "$size" -ge "$limit" ]; then
        warn "The ISO is $((size / 1000000)) MB, over GitHub's 2 GiB limit for one file: a release would stop. Move something big to a first-start download."
    elif [ "$size" -ge $((limit - 150000000)) ]; then
        warn "The ISO is $((size / 1000000)) MB, close to GitHub's 2 GiB limit for one file ($((limit / 1000000)) MB)."
    fi
    (cd "$out" && sha256sum "$(basename "$iso")" > "$(basename "$iso").sha256")
    sign_iso "$iso"
    [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$iso" "$iso.sha256" "$out"
    [ -z "${DISCOVERY_OWNER:-}" ] || chown "$DISCOVERY_OWNER" "$out/.last-iso"
    rm -rf "$work/archiso" "$work/profile" "$work/src" "$db"
    printf '@@discovery done %s %s\n' "$(basename "$iso")" "$(du -h "$iso" | cut -f1)"
}

if [ "${1:-}" = "--inside" ]; then
    shift
    IN_BUILD=1
    inside "$@"
    exit 0
fi

# ------------------------------------------------------------------ progress display

# How long each step usually takes, in seconds (0 = starting the container).
# A first guess; after each build the real times are remembered and used.
STEP_GUESS=(30 180 720 90 20 1900 60)
TIMES_FILE="${XDG_STATE_HOME:-$HOME/.local/state}/discovery/iso-build-times"

dur() {   # 75 -> 1m 15s
    local s=$1
    if [ "$s" -lt 60 ]; then printf '%ds' "$s"
    elif [ "$s" -lt 3600 ]; then printf '%dm %02ds' $((s / 60)) $((s % 60))
    else printf '%dh %02dm' $((s / 3600)) $((s % 3600 / 60)); fi
}
left() {  # a calm estimate: whole minutes, never seconds
    local s=$1 m
    if [ "$s" -lt 60 ]; then printf 'under a minute left'; return; fi
    m=$(((s + 59) / 60))
    if [ "$m" -lt 60 ]; then printf 'about %d min left' "$m"
    else printf 'about %dh %02dm left' $((m / 60)) $((m % 60)); fi
}

# Reads the build's output (already copied to the log) and shows it calmly:
# finished steps stay on screen, and a footer at the bottom keeps the current
# step, the latest line of detail, a bar, the time so far and an estimate.
# Without a terminal (the GitHub build, or output sent to a file) every line
# is passed through, with timed step headings. Exits 1 if the build failed.
show_progress() {
    set +e   # a display problem must never stop the build
    local log="$1" fancy=0
    if [ -t 1 ] && [ "${TERM:-dumb}" != dumb ] && [ "${DISCOVERY_BUILD_DETAIL:-}" != 1 ]; then fancy=1; fi
    local -a expect=("${STEP_GUESS[@]}") took=() tail=() notes=()
    local n t l
    if [ -r "$TIMES_FILE" ]; then
        while read -r n t; do
            [[ "$n" =~ ^[0-6]$ && "$t" =~ ^[0-9]+$ ]] && [ "$t" -gt 0 ] && expect[n]=$t
        done < "$TIMES_FILE"
    fi
    local start=$EPOCHSECONDS step=0 step_start=$EPOCHSECONDS name="Starting the build container"
    local detail="" raw="" ti=0 stop="" rc="" done_iso="" buf="" line drawn=0 last_draw=0 spin=0 cols=80
    local G=$'\e[32m' R=$'\e[1;31m' Y=$'\e[1;33m' B=$'\e[1m' D=$'\e[2m' X=$'\e[0m'
    [ "$fancy" = 1 ] || { G=""; R=""; Y=""; B=""; D=""; X=""; }
    local frames='⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏' full='█' empty='░' ok='✓' no='✗' dot='·'
    case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
        *UTF-8*|*utf8*|*UTF8*|*utf-8*) ;;
        *) frames='|/-\|/-\|/' full='#' empty='.' ok='+' no='x' dot='-' ;;
    esac
    size() { cols=$(stty size </dev/tty 2>/dev/null | cut -d' ' -f2); [[ "$cols" =~ ^[0-9]+$ ]] && [ "$cols" -ge 20 ] || cols=80; }
    clear_footer() { if [ "$drawn" = 1 ]; then printf '\r\e[K\e[1A\e[K\e[1A\e[K'; drawn=0; fi; }
    remaining() {
        local in=$((EPOCHSECONDS - step_start)) i r=0
        [ "$in" -lt "${expect[step]}" ] && r=$((expect[step] - in))
        for ((i = step + 1; i <= STEPS; i++)); do r=$((r + expect[i])); done
        echo "$r"
    }
    draw() {
        local now=$EPOCHSECONDS all in rem pct width fill bar label info d n
        [ -z "$raw" ] || tidy
        all=$((now - start)); in=$((now - step_start)); rem=$(remaining)
        pct=$((all * 100 / (all + rem + 1))); [ "$pct" -gt 99 ] && pct=99
        width=$((cols / 3)); [ "$width" -gt 30 ] && width=30; [ "$width" -lt 10 ] && width=10
        fill=$((pct * width / 100))
        printf -v bar '%*s' "$fill" ''; bar=${bar// /$full}
        printf -v d '%*s' $((width - fill)) ''; bar="$bar${d// /$empty}"
        if [ "$step" = 0 ]; then label="$name"; else label="$step/$STEPS  $name"; fi
        info="$(dur "$all") so far $dot $(left "$rem")"
        [ "$in" -gt $((expect[step] * 3 / 2 + 60)) ] && info="$info (this step is slower than usual)"
        spin=$(((spin + 1) % 10))
        d="${detail:-starting}"; d="${d:0:$((cols - 6))}"
        label="${label:0:$((cols - 16))}"
        clear_footer
        printf '  %s%s %s%s  %s%s\n' "$B" "${frames:spin:1}" "$label" "$X" "$D$(dur "$in")" "$X"
        printf '    %s%s%s\n' "$D" "$d" "$X"
        n=$((cols - width - 10)); [ "$n" -gt 0 ] || n=1
        printf '  %s %3d%%  %s' "$bar" "$pct" "${info:0:$n}"
        drawn=1; last_draw=$now
    }
    above() { if [ "$fancy" = 1 ]; then clear_footer; fi; printf '%s\n' "$*"; }
    flush_notes() { local x; for x in "${notes[@]}"; do above "$x"; done; notes=(); }
    finish_step() {
        [ "$step" -gt 0 ] || return 0
        local s=$((EPOCHSECONDS - step_start))
        took[step]=$s
        if [ "$fancy" = 1 ]; then above "  ${G}${ok}${X} $step/$STEPS  $name  $D$(dur "$s")$X"
        else printf '    (step %s took %s)\n' "$step" "$(dur "$s")"; fi
        flush_notes
    }
    remember() {  # the next build's estimate leans on this one's real times
        local i old new out=""
        for ((i = 0; i <= STEPS; i++)); do
            old=${expect[i]}; new=${took[i]:-}
            if [ -n "$new" ]; then out+="$i $(((old + 2 * new) / 3))"$'\n'; else out+="$i $old"$'\n'; fi
        done
        if mkdir -p "$(dirname "$TIMES_FILE")" 2>/dev/null; then printf '%s' "$out" > "$TIMES_FILE" 2>/dev/null || true; fi
    }
    handle() {
        local l="$1"
        [[ "$l" == @@discovery* ]] && case "$l" in
            "@@discovery step "*)
                if [ "$step" = 0 ]; then took[0]=$((EPOCHSECONDS - step_start)); fi
                finish_step
                l="${l#@@discovery step }"; step="${l%% *}"; name="${l#* }"; step_start=$EPOCHSECONDS; detail=""
                if [ "$fancy" = 0 ]; then printf '\n==> %s/%s  %s   [%s so far]\n' "$step" "$STEPS" "$name" "$(dur $((EPOCHSECONDS - start)))"; fi
                return ;;
            "@@discovery title "*) above ""; above "  $B${l#@@discovery title }$X"; above "  ${D}Full log: $log$X"; above ""; return ;;
            # Notes wait for their step's tick, so they sit under it.
            "@@discovery note "*) notes+=("      $D${l#@@discovery note }$X"); return ;;
            "@@discovery warn "*) notes+=("      ${Y}Note:$X ${l#@@discovery warn }"); return ;;
            "@@discovery stop "*) stop="${l#@@discovery stop }"; return ;;
            "@@discovery done "*) done_iso="${l#@@discovery done }"; return ;;
            "@@discovery exit "*) rc="${l#@@discovery exit }"; return ;;
        esac
        if [ "$fancy" = 0 ]; then printf '%s\n' "$l"; return; fi
        # Kept cheap: mkarchiso writes many thousands of lines. The latest
        # one is tidied up only when the footer is drawn.
        [[ "$l" == *[![:space:]]* ]] || return 0
        tail[ti]="$l"; ti=$(((ti + 1) % 25)); raw="$l"
    }
    tidy() {  # the latest line, as the footer's detail
        local l="${raw##*$'\r'}"
        raw=""
        [[ "$l" == *$'\e'* ]] && l="$(printf '%s' "$l" | sed 's/\x1b\[[0-9;?]*[A-Za-z]//g')"
        [[ "$l" == *[![:space:]]* ]] || return 0
        if [[ "$l" =~ ^\(\ *([0-9]+)/([0-9]+)\)\ (installing|upgrading|reinstalling)\ ([^ .]+) ]]; then
            detail="installing packages: ${BASH_REMATCH[1]} of ${BASH_REMATCH[2]} (${BASH_REMATCH[4]})"
        elif [[ "$l" =~ ^\[mkarchiso\]\ INFO:\ (.*) ]]; then
            detail="${BASH_REMATCH[1]}"
        else
            detail="${l#"${l%%[![:space:]]*}"}"
        fi
    }
    if [ "$fancy" = 1 ]; then
        size
        trap size WINCH
        trap 'printf "\e[?25h"' EXIT
        trap 'clear_footer; printf "\e[?25h\n  Build cancelled after %s.\n" "$(dur $((EPOCHSECONDS - start)))"; exit 130' INT TERM
        printf '\e[?25l'
        draw
    fi
    while :; do
        if IFS= read -r -t 1 line; then
            handle "$buf$line"; buf=""
        else
            n=$?
            [ "$n" -gt 128 ] || { [ -n "$buf$line" ] && handle "$buf$line"; break; }   # end of output
            buf+="$line"                                                              # a second went by
        fi
        if [ "$fancy" = 1 ] && { [ "$EPOCHSECONDS" != "$last_draw" ] || [ "$drawn" = 0 ]; }; then draw; fi
    done
    [ "$fancy" = 1 ] && clear_footer && printf '\e[?25h'
    if [ -n "$done_iso" ] && [ "${rc:-1}" = 0 ]; then
        finish_step; remember
        return 0
    fi
    # Stopped: say where, why, and show the end of the log.
    remember
    if [ "$fancy" = 1 ]; then
        printf '  %s%s%s %s/%s  %s  %sstopped after %s%s\n' "$R" "$no" "$X" "$step" "$STEPS" "$name" "$D" "$(dur $((EPOCHSECONDS - step_start)))" "$X"
        flush_notes
        if [ "${#tail[@]}" -gt 0 ]; then
            printf '\n  %sLast lines of the log:%s\n' "$B" "$X"
            for ((n = 0; n < 25; n++)); do
                l="${tail[(ti + n) % 25]:-}"
                [ -z "$l" ] || printf '    %s\n' "${l:0:$((cols - 5))}"
            done
        fi
    fi
    [ -n "$stop" ] || stop="a command in step $step/$STEPS failed (exit code ${rc:-unknown}); the log says which."
    printf '\n%sBuild stopped%s at step %s/%s (%s) after %s: %s\n' "$R" "$X" "$step" "$STEPS" "$name" "$(dur $((EPOCHSECONDS - start)))" "$stop"
    printf 'Full log: %s\n' "$log"
    return 1
}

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
[ -n "${EPOCHSECONDS:-}" ] || fail "bash 5 or newer is needed to build."
# The whole build's output goes to a log; the screen shows calm progress.
# Reports live in ~/Downloads/discovery-reports, easy to find and send.
LOG_DIR="${DISCOVERY_REPORTS:-$HOME/Downloads/discovery-reports}"
mkdir -p "$LOG_DIR" 2>/dev/null || LOG_DIR="$OUT"
LOG="$LOG_DIR/iso-build-$(date +%Y-%m-%d-%H%M).log"
: > "$LOG" 2>/dev/null || { LOG="$OUT/build.log"; : > "$LOG"; }

if [ "${DISCOVERY_BUILD_NATIVE:-}" = 1 ]; then
    { [ -f /etc/arch-release ] || grep -qs '^ID_LIKE=.*arch' /etc/os-release; } \
        || fail "DISCOVERY_BUILD_NATIVE=1 only works on an Arch-based system."
    say "Building directly on this Arch-based system (asks for your password)"
    run_build() {
        sudo DISCOVERY_OWNER="$(id -u):$(id -g)" DISCOVERY_KEYS_DIR="$KEYS" DISCOVERY_WORK="${DISCOVERY_WORK:-/var/tmp/discovery-build}" \
            DISCOVERY_FAST_MIRROR="$FAST_MIRROR" bash "$HERE/build.sh" --inside "$HERE" "$OUT" "$WANT_DATE"
    }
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
    run_build() {
        sudo "$TOOL" run --rm --privileged --security-opt label=disable \
            -v "$HERE":/src:ro \
            -v "$OUT":/out \
            "${KEY_ARGS[@]}" \
            -v discovery-build-work:/var/tmp/discovery-build \
            -v discovery-build-pkgcache:/var/cache/pacman/pkg \
            -v discovery-build-cargo:/root/.cargo \
            -e DISCOVERY_OWNER="$(id -u):$(id -g)" \
            -e DISCOVERY_FAST_MIRROR="$FAST_MIRROR" \
            "$IMAGE" bash /src/build.sh --inside /src /out "$WANT_DATE"
    }
fi
# The password now, before the progress display takes over the bottom lines.
sudo -v
BUILD_START=$EPOCHSECONDS
{ run_build </dev/null && rc=0 || rc=$?; echo "@@discovery exit $rc"; } 2>&1 | tee -a "$LOG" | show_progress "$LOG"

# The ISO this run made (never an older one that happens to be in the folder).
ISO=""
[ -s "$OUT/.last-iso" ] && ISO="$OUT/$(cat "$OUT/.last-iso")"
rm -f "$OUT/.last-iso"
if [ -z "$ISO" ] || [ ! -f "$ISO" ]; then fail "no ISO was produced."; fi
cat <<EOF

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
printf '\n\033[1;32mDone\033[0m in %s. Your ISO (%s):\n  \033[1m%s\033[0m\nFull log: %s\n' \
    "$(dur $((EPOCHSECONDS - BUILD_START)))" "$(du -h "$ISO" | cut -f1)" "$ISO" "$LOG"

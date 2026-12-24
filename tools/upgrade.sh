#!/usr/bin/env bash
# Brings an installed DiscoveryOS up to a newer build without reinstalling.
# It travels inside the upgrade file made by tools/make-upgrade.sh. Run it
# with 'discovery upgrade' (build 4 and later), or straight from the
# unpacked folder:  bash upgrade.sh
#
# How it works: Discovery's own update ('discovery update --add') prepares
# the new build in a separate copy of the system. The system you are running
# now is not changed and stays in the startup menu to go back to. Your
# files, apps, browser and settings are not touched.
#
# Options:
#     --dry-run   show what would happen, change nothing
#     --yes       do not ask before starting (and do not offer the restart)
#     --restart   restart by itself when the new build is ready
#     --admin     already run as the administrator, from a folder only the
#                 administrator can open (Ground Control's "Upgrade now")
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
DRY=0
ASK=1
RESTART=0
ADMIN=0
for a in "$@"; do
    case "$a" in
        --dry-run) DRY=1 ;;
        --yes) ASK=0 ;;
        --restart) RESTART=1 ;;
        --admin) ADMIN=1; ASK=0 ;;
        --keep) ;;  # for 'discovery upgrade': keep the downloaded file
        -h|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Unknown option: $a (try --help)"; exit 2 ;;
    esac
done

# Places DiscoveryOS uses (the same as in its own code). Tests move them.
TOP="${DISCOVERY_TOP:-/run/discovery/top}"
STATE="${DISCOVERY_STATE:-/var/lib/discovery}"
OS_RELEASE="${DISCOVERY_OS_RELEASE:-/etc/os-release}"
CMDLINE="${DISCOVERY_CMDLINE:-/proc/cmdline}"
RELEASE="${DISCOVERY_RELEASE:-/usr/share/discovery/release.json}"
UNITS_NOW="$(dirname "$RELEASE")/enable-units.txt"
# Discovery's own files stay out of sight in the home folder (build 5.7).
KEEP="${XDG_STATE_HOME:-$HOME/.local/state}/discovery"
if [ "$ADMIN" = 1 ]; then
    [ "$(id -u)" = 0 ] || { echo "--admin is for the administrator"; exit 2; }
    KEEP="${DISCOVERY_LOGDIR:-/var/log/discovery}"
    # What is unpacked below stays beside the upgrade, not in /tmp.
    TMPDIR="$HERE"
    # Every step is the administrator's already: sudo would only ask again.
    sudo() { while [ "${1:-}" = -n ] || [ "${1:-}" = -v ]; do shift; done; [ $# = 0 ] || "$@"; }
fi
LOG="$KEEP/upgrade.log"

# Tidy what earlier builds and upgrades left in the home folder: Discovery's
# own files move to $KEEP (nothing is deleted), and other folders
# that do not need to be seen are listed in ~/.hidden, which the Files app
# honours (Ctrl+H still shows them).
tidy_home() {
    mkdir -p "$KEEP" || return 0
    [ "$ADMIN" = 0 ] || return 0
    local old new
    for pair in "discovery-upgrade.log:upgrade-old.log" "discovery-state.txt:state.txt" "discovery-upgrade-backup:upgrade-backup"; do
        old="$HOME/${pair%%:*}"; new="$KEEP/${pair#*:}"
        if [ -e "$old" ] && [ ! -e "$new" ]; then mv -n "$old" "$new" 2>/dev/null || true; fi
    done
    local name list="$HOME/.hidden"
    for name in paru-bin Projects discovery-upgrade-backup discovery-state.txt discovery-upgrade.log; do
        [ -e "$HOME/$name" ] || continue
        grep -qxF "$name" "$list" 2>/dev/null || printf '%s\n' "$name" >>"$list"
    done
}

# The desktop's colours for the marks; NO_COLOR, DISCOVERY_PLAIN or a
# terminal without colours gets the same words plain. (A heading stays one
# run of letters, so it can be found in the log.)
if [ -n "${NO_COLOR:-}" ] || [ -n "${DISCOVERY_PLAIN:-}" ] || [ "${TERM:-}" = dumb ]; then COLOURS=0; else COLOURS=1; fi
bold() { if [ "$COLOURS" = 0 ]; then printf '\n  ✦ %s\n' "$*"; else printf '\n  \033[38;2;244;114;182m✦\033[0m \033[1;38;2;125;211;252m%s\033[0m\n' "$*"; fi; }
ok()   { if [ "$COLOURS" = 0 ]; then printf '  ✓ %s\n' "$*"; else printf '  \033[38;2;134;239;172m✓\033[0m %s\n' "$*"; fi; }
note() { if [ "$COLOURS" = 0 ]; then printf '  ! %s\n' "$*"; else printf '  \033[38;2;253;224;150m!\033[0m %s\n' "$*"; fi; }
stop() { printf '\n\033[1;31mStopped:\033[0m %s\n' "$*" >&2; exit 1; }
asroot() { if [ "$DRY" = 1 ]; then printf '  would run as admin: %s\n' "$*"; else sudo "$@"; fi; }

# The first "version" in a release file is that build's number.
build_of() { sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$1" 2>/dev/null | head -n1; }

# On the way out, however this ends: the helper below stops, the unpacked
# copy goes, and the last lines are on the screen before anything that
# follows this script. (They pass through the copy to the log, which ran a
# moment behind: "Done" could land below the next line or prompt; 5.57.)
TEE_PID="" KEEP_SUDO="" WORK=""
finish() {
    [ -z "$KEEP_SUDO" ] || kill "$KEEP_SUDO" 2>/dev/null || true
    [ -z "$WORK" ] || rm -rf "$WORK"
    if [ -n "$TEE_PID" ]; then
        exec >&- 2>&-
        # Up to five seconds, not for ever: a helper program that is still
        # running could hold the other end open.
        for _ in $(seq 1 50); do kill -0 "$TEE_PID" 2>/dev/null || break; sleep 0.1; done
    fi
}
trap finish EXIT

if [ "$DRY" = 0 ]; then
    tidy_home
    # The log of every upgrade so far; past 2 MB it starts afresh (5.56) and
    # the one before stays as upgrade-old.log.
    if [ "$(stat -c %s "$LOG" 2>/dev/null || echo 0)" -gt 2000000 ]; then
        mv -f "$LOG" "$KEEP/upgrade-old.log" 2>/dev/null || true
    fi
    exec > >(tee -a "$LOG") 2>&1
    TEE_PID=$!
    echo "=== $(date) ==="
fi

# ------------------------------------------------------------------ checks
bold "Checking this computer"
[ "$ADMIN" = 1 ] || [ "$(id -u)" != 0 ] || stop "run this as yourself, without sudo. It asks for your password when it needs it."
grep -qs '^ID=discovery' "$OS_RELEASE" || stop "this is not DiscoveryOS."
command -v discovery >/dev/null || stop "the 'discovery' tool was not found."
grep -q -- '--add FILE' <(discovery help 2>/dev/null) || stop "this DiscoveryOS is too old for this upgrade ('discovery update --add' is missing). Reinstall from the new ISO instead."
for f in overlay.tar SHA256SUMS; do [ -f "$HERE/$f" ] || stop "$f is missing from $HERE. Download the upgrade again."; done
(cd "$HERE" && sha256sum --quiet -c SHA256SUMS) || stop "the upgrade is damaged (its checksums do not match). Download it again."

WORK="$(mktemp -d "${TMPDIR:-/tmp}/discovery-upgrade-run.XXXXXX")"
tar -xf "$HERE/overlay.tar" -C "$WORK" usr/share/discovery/release.json usr/share/discovery/enable-units.txt
tar -xf "$HERE/overlay.tar" -C "$WORK" usr/share/discovery/upgrade-packages.txt usr/bin/discovery 2>/dev/null || true
BUILD="$(build_of "$WORK/usr/share/discovery/release.json")"
[ -n "$BUILD" ] || stop "the upgrade does not say which build it is."
ok "the upgrade is complete: build $BUILD"

booted="$(sed -n 's/.*subvol=@sys\/\([0-9.]*\).*/\1/p' "$CMDLINE")"
[ -n "$booted" ] || stop "could not tell which system version is running."
have="$(build_of "$RELEASE")"
ok "running build ${have:-unknown} (system version $booted)"
if [ "$have" = "$BUILD" ]; then
    echo
    echo "This computer is already on build $BUILD. Nothing to do."
    exit 0
fi

[ "$DRY" = 1 ] || sudo -v || stop "administrator rights are needed."
# sudo remembers the password for five minutes. Preparing the new version
# can take longer (a week of package updates comes along), and the steps
# after it then asked for the password a second time, or, with nobody there
# to answer, gave up: the upgrade ended with "did not leave a new version
# waiting" although one was, without its new services switched on. So the
# sign-in is kept fresh for as long as this runs (5.57).
if [ "$DRY" = 0 ] && [ "$ADMIN" = 0 ]; then
    ( trap 'kill "$!" 2>/dev/null; exit 0' TERM
      while kill -0 "$$" 2>/dev/null; do sleep "${DISCOVERY_TEST_SUDO_EVERY:-50}" & wait "$!"; sudo -n -v 2>/dev/null || true; done ) >/dev/null 2>&1 &
    KEEP_SUDO=$!
fi
state_json() { if [ "$DRY" = 1 ]; then cat "$STATE/state.json" 2>/dev/null || true; else sudo cat "$STATE/state.json" 2>/dev/null || true; fi; }
staged_id() { state_json | sed -n 's/.*"staged": *"\([0-9.]*\)".*/\1/p'; }
# How the version with this name came to be: "update" (an update or an
# earlier upgrade), "reset" or "undo" (something you chose).
origin_of() { state_json | tr -d '\n' | tr '{}' '\n' | sed -n "s/.*\"id\": *\"$1\".*\"origin\": *\"\([a-z]*\)\".*/\1/p" | head -n1; }
# Version numbers compared as numbers: 5.9 is older than 5.10.
at_least() { [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" = "$1" ]; }
# The build carried by a version waiting for a restart, if it can be read.
build_waiting() {
    local f="$TOP/@sys/$1/usr/share/discovery/release.json"
    if [ "$DRY" = 1 ]; then build_of "$f"; else sudo cat "$f" 2>/dev/null | sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' | head -n1; fi
}
# Ground Control from before 5.56 does not notice that an upgrade was
# prepared in the terminal: it goes on saying "You're up to date", with its
# "Check for updates" and "Upgrade now" buttons, and pressing either threw
# the prepared build away (the old program replaced it with a plain update;
# a second upgrade started over). People pressed them, restarted, and were
# still on the old build. So an old Ground Control that is open is opened
# afresh on its Updates page, where it reads the record and shows "An update
# is ready" with only Restart now, Later and Don't use it.
refresh_ground_control() {
    [ "$DRY" = 0 ] && [ "$ADMIN" = 0 ] || return 0
    [ -z "${DISCOVERY_TEST_NO_GC:-}" ] || return 0
    if [ -n "$have" ] && at_least "$have" 5.56; then return 0; fi
    local pids
    pids="$(pgrep -u "$(id -u)" -f 'discovery-installer --welcome' 2>/dev/null || true)"
    [ -n "$pids" ] || return 0
    # shellcheck disable=SC2086  # one word per process
    kill $pids 2>/dev/null || true
    command -v discovery-installer >/dev/null || return 0
    (setsid -f discovery-installer --welcome --page updates >/dev/null 2>&1 </dev/null &) 2>/dev/null || true
}
# The last step: the new build only starts after a restart, and the minutes
# before it are when a prepared build got lost (see above). So the restart is
# offered right here, where the person is looking.
offer_restart() {
    [ "$DRY" = 0 ] || return 0
    local reply=""
    if [ "$RESTART" = 0 ]; then
        { [ "$ASK" = 1 ] && [ -t 0 ]; } || return 0
        printf '\n  Restart now to start build %s? Save your work first. [Y/n] ' "$1"
        read -r reply || return 0
    fi
    case "$reply" in
        [nN]*) echo "  Build $1 starts at your next restart. It is ready: nothing more to do in Updates." ;;
        *)
            echo "  Restarting…"
            systemctl reboot || note "the computer could not restart just now. Restart from the power button in the panel."
            ;;
    esac
}
waiting="$(staged_id)"
if [ -n "$waiting" ]; then
    ready="$(build_waiting "$waiting" || true)"
    if [ -n "$ready" ] && at_least "$ready" "$BUILD"; then
        # Preparing it again would only throw the finished work away and
        # take the same minutes once more (before 5.66 it did just that).
        bold "Build $ready is already prepared"
        echo "  It is waiting for a restart. Nothing more needs doing here."
        refresh_ground_control
        offer_restart "$ready"
        exit 0
    fi
fi
if [ -z "$waiting" ]; then
    ok "no other update is waiting"
elif [ "$(origin_of "$waiting")" = update ]; then
    # An update, or an earlier upgrade, prepared but not restarted into yet.
    # Packages cannot be installed while one waits, so it holds nothing this
    # upgrade does not bring: the upgrade is built from the running system
    # and takes its place (5.56; before, this stopped and asked for a
    # restart first, so two builds in a row meant two restarts).
    ok "an update was waiting for a restart; this upgrade takes its place"
else
    stop "a change ($waiting) is already waiting for a restart. Restart first, or drop it with: sudo discovery update --cancel"
fi

# The new build's own discovery program does the work, so its fixes to how
# upgrades are put together already apply to this one.
NEW_DISCOVERY=discovery
if [ -z "${DISCOVERY_TEST_USE_INSTALLED:-}" ] && [ -x "$WORK/usr/bin/discovery" ] && grep -q -- '--add FILE' <("$WORK/usr/bin/discovery" help 2>/dev/null); then
    NEW_DISCOVERY="$WORK/usr/bin/discovery"
fi

# Arch's packages come from its dated archive, one server that has slow
# days and days it does not answer at all. One 15-second try used to decide
# "not online" and stop, also with a working connection (the upgrade itself
# had just come from GitHub). Now it is asked a few times, and if it stays
# silent the build is added without it: the packages stay as they are and
# the next weekly update brings them (5.66).
archive_answers() {
    [ -z "${DISCOVERY_TEST_ARCHIVE_DOWN:-}" ] || return 1
    [ -n "${DISCOVERY_TEST_OFFLINE_OK:-}" ] || curl -fsSI --max-time 25 https://archive.archlinux.org/ >/dev/null 2>&1
}
# Answering is not enough: on a slow day its package list (9 MB) took six
# minutes to arrive, every time, with the bar standing still. So a piece of
# the list is fetched for a few seconds first. Too slow means the same as
# silent: the build goes on without it.
archive_is_slow() {
    [ -z "${DISCOVERY_TEST_ARCHIVE_SLOW:-}" ] || return 0
    [ -z "${DISCOVERY_TEST_OFFLINE_OK:-}" ] || return 1
    local got rc=0 day
    # A day that is certainly there (today's folder appears during the day).
    day="$(date -u -d '3 days ago' +%Y/%m/%d)"
    got="$(curl -fsSL --max-time 8 -r 0-999999 -o /dev/null -w '%{size_download}' "https://archive.archlinux.org/repos/$day/extra/os/x86_64/extra.db" 2>/dev/null)" || rc=$?
    # Slow means: time ran out (28) with under 1 MB arrived, at which rate
    # the whole list takes over a minute. Any other trouble is not judged here.
    [ "$rc" = 28 ] && [ "${got:-0}" -lt 1000000 ] 2>/dev/null
}
can_skip_archive() { grep -q -- '--files-only' <("$NEW_DISCOVERY" help 2>/dev/null); }
# From 5.71 the package lists come from GitHub, where a daily job copies them
# (the package-lists branch). When a recent day is there, the archive's mood
# does not matter for the lists, so it is not tested at all.
lists_ready() {
    [ -z "${DISCOVERY_TEST_LISTS:-}" ] || return 0
    [ -z "${DISCOVERY_TEST_OFFLINE_OK:-}${DISCOVERY_TEST_ARCHIVE_DOWN:-}${DISCOVERY_TEST_ARCHIVE_SLOW:-}" ] || return 1
    can_skip_archive || return 1
    ! grep -qsx 'off' /etc/discovery/package-lists || return 1
    local newest
    newest="$(curl -fsSL --connect-timeout 10 --max-time 15 https://raw.githubusercontent.com/myopic-menace/discoveryos/package-lists/days.txt 2>/dev/null | tail -n1)" || return 1
    # A day from the last nine: what an update would pick.
    [[ "$newest" =~ ^[0-9]{4}/[0-9]{2}/[0-9]{2}$ ]] && [[ ! "$newest" < "$(date -u -d '9 days ago' +%Y/%m/%d)" ]]
}
FILES_ONLY=""
if lists_ready; then
    ok "online (the upgrade also brings in any waiting Arch package updates)"
elif archive_answers && can_skip_archive && archive_is_slow; then
    FILES_ONLY=--files-only
    note "Arch's package server (archive.archlinux.org) is very slow right now. That is their server, not your connection."
    note "Build $BUILD is added now without waiting for it. Arch's own package updates follow with the next weekly update."
elif archive_answers; then
    ok "online (the upgrade also brings in any waiting Arch package updates)"
else
    echo "  Arch's package server is not answering. Trying again for a minute…"
    for _ in 1 2 3; do
        sleep "${DISCOVERY_TEST_ARCHIVE_WAIT:-20}"
        if archive_answers; then FILES_ONLY=no; break; fi
    done
    if [ "$FILES_ONLY" = no ]; then
        FILES_ONLY=""
        ok "online (the upgrade also brings in any waiting Arch package updates)"
    elif can_skip_archive; then
        FILES_ONLY=--files-only
        note "Arch's package server (archive.archlinux.org) is still not answering. That is their server, not your connection."
        note "Build $BUILD is added now without it. Arch's own package updates follow with the next weekly update."
    else
        stop "Arch's package server (archive.archlinux.org) is not answering, and the upgrade needs it. If your internet works otherwise, it is their server: run this again in a little while."
    fi
fi

# ------------------------------------------------------------------ what will happen
bold "Build $BUILD"
# What's new: the first list of changes in the release file.
awk '/"changes": *\[/{on=1; next} on && /\]/{exit} on' "$WORK/usr/share/discovery/release.json" \
    | sed 's/^ *"\(.*\)",\{0,1\} *$/  - \1/; s/\\"/"/g'
cat <<EOF

  Build $BUILD is prepared as a new system version, next to the one you run now,
  which stays in the startup menu to go back to. Your files, apps, browser,
  panel, theme and settings are not touched. Restart afterwards to start it.
EOF
if [ "$DRY" = 0 ] && [ "$ASK" = 1 ]; then
    printf '\nContinue? [Y/n] '
    read -r reply
    case "$reply" in [nN]*) echo "Nothing was changed."; exit 10 ;; esac
fi

# ------------------------------------------------------------------ the new version
bold "1/2  Preparing build $BUILD (a few minutes)"
# Builds since 5.6 draw a progress screen on the terminal themselves; their
# detailed output then goes only to the log, so the screen stays tidy.
if [ "$DRY" = 0 ] && [ "$ADMIN" = 0 ] && [ "$NEW_DISCOVERY" != discovery ] && ( : >/dev/tty ) 2>/dev/null && [ -z "${DISCOVERY_PLAIN:-}" ] && grep -q "progress screen" <("$NEW_DISCOVERY" help 2>/dev/null); then
    FANCY=1
else
    FANCY=0
fi
prepare() { # [--files-only]
    if [ "$FANCY" = 1 ]; then
        # shellcheck disable=SC2024  # the log is yours, so it is written as you
        sudo "$NEW_DISCOVERY" update --add "$HERE/overlay.tar" "$@" >>"$LOG"
    elif [ "$ADMIN" = 1 ]; then
        # Ground Control reads these lines and draws the progress itself.
        "$NEW_DISCOVERY" update --add "$HERE/overlay.tar" --progress-lines "$@"
    else
        asroot "$NEW_DISCOVERY" update --add "$HERE/overlay.tar" "$@"
    fi
}
# shellcheck disable=SC2086  # one word or none
if ! prepare $FILES_ONLY; then
    # Arch's packages could not be brought in (its server stopped answering
    # half-way, a file that is nowhere to be had today). The build itself
    # does not need them, so it is added without, and they follow with the
    # weekly update (5.71). Anything else that went wrong fails again here.
    if [ "$DRY" = 0 ] && [ -z "$FILES_ONLY" ] && can_skip_archive; then
        note "Arch's package updates could not be brought in just now. Build $BUILD is added without them; they follow with the next weekly update."
        prepare --files-only || { [ "$ADMIN" = 0 ] || exit 1; stop "the new build could not be prepared. The messages above and $LOG say why; nothing was changed."; }
    else
        [ "$ADMIN" = 0 ] || exit 1 # why was said just now, and Ground Control shows it
        stop "the new build could not be prepared. The messages above and $LOG say why; nothing was changed."
    fi
fi
if [ "$DRY" = 1 ]; then
    new="20261204.999999"
else
    new="$(staged_id)"
    if [ -z "$new" ] || [ "$new" = "$waiting" ]; then
        stop "the update did not leave a new version waiting. The messages above say why; nothing was changed."
    fi
fi
ok "new version $new prepared"

bold "2/2  Finishing"
[ "$ADMIN" = 0 ] || printf '@step Finishing\n'
root="$TOP/@sys/$new"
if [ "$DRY" = 0 ] && ! sudo test -d "$root"; then
    sudo discovery >/dev/null 2>&1 || true   # mounts the drive's top level
fi
if [ "$DRY" = 1 ] || sudo test -d "$root"; then
    # Packages that are new since earlier builds (the list travels in the upgrade).
    # First, so the services they bring can be switched on below.
    pkgs="$(grep -v '^#' "$WORK/usr/share/discovery/upgrade-packages.txt" 2>/dev/null | tr '\n' ' ' | xargs || true)"
    if [ -n "$pkgs" ] && [ -x "$WORK/usr/bin/discovery" ]; then
        # shellcheck disable=SC2086  # one word per package
        if [ "$DRY" = 0 ] && grep -q "progress screen" <("$WORK/usr/bin/discovery" help 2>/dev/null); then
            # shellcheck disable=SC2024,SC2086  # the log is yours; one word per package
            if sudo "$WORK/usr/bin/discovery" stage-packages $pkgs >>"$LOG"; then ok "added: $pkgs"; else note "could not add $pkgs. After restarting: sudo pacman -S $pkgs"; fi
        elif asroot "$WORK/usr/bin/discovery" stage-packages $pkgs; then ok "added: $pkgs"; else note "could not add $pkgs. After restarting: sudo pacman -S $pkgs"; fi
    fi
    # One this build already had and that is off was switched off on purpose
    # (weekly updates, the gaming scheduler, a service of the person's own
    # choosing): it stays off (5.147). One the running system doesn't have was
    # never there to be switched off.
    switched_off() {
        grep -qxF -- "$1" "$UNITS_NOW" 2>/dev/null || return 1
        systemctl cat "$1" >/dev/null 2>&1 || return 1
        case "$(asroot systemctl --root="$root" is-enabled "$1" 2>/dev/null)" in disabled|masked) return 0 ;; esac
        return 1
    }
    n=0
    while IFS= read -r unit; do
        case "$unit" in ""|"#"*) continue ;; esac
        if [ "$DRY" = 0 ] && switched_off "$unit"; then ok "$unit stays off, as you left it"; continue; fi
        if asroot systemctl --root="$root" enable "$unit" >/dev/null 2>&1; then n=$((n + 1)); else note "could not switch on $unit"; fi
    done < "$WORK/usr/share/discovery/enable-units.txt"
    ok "$n services checked"
    if [ "$DRY" = 0 ] && ! sudo test -x "$root/usr/bin/pkexec"; then
        note "pkexec is missing, so Ground Control's switches open a terminal window instead. To add it after restarting: sudo pacman -S polkit"
    fi
else
    note "the new version could not be reached to switch on its new services. Ground Control still runs the health check when it opens."
fi

# The new build is in: a few fireworks on the terminal, gone again in a
# second and a half (only with the progress screen, and never in the log).
if [ "$FANCY" = 1 ]; then
    sleep 0.15 # what was printed so far reaches the screen first
    "$NEW_DISCOVERY" celebrate </dev/null >/dev/tty 2>/dev/null || true
fi
bold "Done"
cat <<EOF
  Restart to start build $BUILD.

  After restarting:
    discovery about           shows build $BUILD and what's new
    Ground Control            is in your apps

  If anything is wrong:
    sudo discovery back       goes back to the build you had before
    The computer also goes back by itself if build $BUILD fails to start three times.
    Until you restart, 'sudo discovery update --cancel' drops it completely.

  Until you restart, installing packages with pacman is blocked.
  A log of this run is in $LOG
EOF
refresh_ground_control
offer_restart "$BUILD"

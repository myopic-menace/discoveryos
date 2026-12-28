#!/usr/bin/env bash
# Rehearses an upgrade file (tools/make-upgrade.sh) on a pretend DiscoveryOS:
# stand-ins for discovery, sudo and systemctl, and folders in /tmp for the
# drive. Checks that upgrade.sh and 'discovery upgrade' find, check, unpack
# and apply it, and refuse a damaged one. Run as yourself (not root):
#     bash tests/upgrade.sh out/discovery-upgrade-buildN.tar.gz target/release/discovery
# shellcheck disable=SC2016,SC2034  # checks are strings evaluated later
set -euo pipefail
UPGRADE="$(realpath "${1:?the upgrade file}")"
DISCOVERY_BIN="$(realpath "${2:?the discovery program}")"
[ "$(id -u)" != 0 ] || { echo "run this as a normal user"; exit 2; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/top/@sys/20261201.100000" "$T/state" "$T/home/Downloads"
pass=0; fail=0
check() { if eval "$2"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $1"; fi; }

# A computer on build 3.2.
printf 'ID=discovery\nNAME="DiscoveryOS"\n' > "$T/os-release"
echo "initrd=x root=/dev/mapper/discovery rootflags=subvol=@sys/20261201.100000 rw" > "$T/cmdline"
echo '{"version": "3", "built": "2026.12.03", "changes": ["a"]}' > "$T/release.json"
echo '{"versions": []}' > "$T/state/state.json"
# What build 3.2 switched on; two of them were switched off since.
printf 'discovery-doctor.timer\ndiscovery-auto-update.timer\nscx_loader.service\n' > "$T/enable-units.txt"

cat > "$T/bin/sudo" <<'EOF'
#!/bin/bash
[ "$1" = -v ] && exit 0
# Keeping the sign-in fresh (upgrade.sh asks every so often while it runs).
if [ "$1" = -n ] && [ "$2" = -v ]; then echo kept >> "$TESTDIR/sudo-kept.log"; exit 0; fi
exec "$@"
EOF
cat > "$T/bin/systemctl" <<'EOF'
#!/bin/bash
echo "$*" >> "$TESTDIR/systemctl.log"
case "$*" in
    *"is-enabled discovery-auto-update.timer") echo disabled; exit 1 ;;
    *"is-enabled scx_loader.service") echo masked; exit 1 ;;
    *is-enabled*) echo enabled ;;
esac
EOF
cat > "$T/bin/discovery" <<'EOF'
#!/bin/bash
# Stand-in: 'update --add FILE' unpacks into a new version and marks it waiting.
case "$1 $2" in
    "help "*) echo "  discovery update --add FILE    Also unpack a newer set of DiscoveryOS files"
              echo "  discovery update --add FILE --files-only   The same, leaving the packages as they are" ;;
    "update --add")
        echo "$*" >> "$TESTDIR/add.log"
        # Arch's packages cannot be fetched: only an upgrade without them works.
        if [ -n "${FAIL_PACKAGES:-}" ] && [ "${4:-}" != --files-only ]; then echo "error: failed retrieving file"; exit 1; fi
        [ -z "${SLOW_ADD:-}" ] || sleep "$SLOW_ADD"
        new=20261204.120000
        mkdir -p "$DISCOVERY_TOP/@sys/$new"
        cp -a "$DISCOVERY_TOP/@sys/20261201.100000/." "$DISCOVERY_TOP/@sys/$new/"
        tar --no-same-owner -xf "$3" -C "$DISCOVERY_TOP/@sys/$new"
        echo "{\"versions\": [], \"staged\": \"$new\"}" > "$DISCOVERY_STATE/state.json" ;;
esac
EOF
chmod +x "$T/bin/"*
LIST="$(cd "$(dirname "$0")/.." && pwd)/tools/upgrade-etc.txt"
export TESTDIR="$T" HOME="$T/home" PATH="$T/bin:$PATH" DISCOVERY_TOP="$T/top" DISCOVERY_STATE="$T/state" \
    DISCOVERY_OS_RELEASE="$T/os-release" DISCOVERY_CMDLINE="$T/cmdline" DISCOVERY_RELEASE="$T/release.json" \
    DISCOVERY_TEST_OFFLINE_OK=1 DISCOVERY_TEST_USE_INSTALLED=1 DISCOVERY_TEST_NO_GC=1 DISCOVERY_RELEASES_URL=http://127.0.0.1:9/no-github

echo "1. The upgrade file"
mkdir "$T/x"
tar -xzf "$UPGRADE" -C "$T/x"
dir="$(find "$T/x" -name upgrade.sh -printf '%h\n' | head -1)"
B="$(tar -xOf "$dir/overlay.tar" usr/share/discovery/release.json | sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' | head -n1)"
check "it holds upgrade.sh, overlay.tar and checksums" '[ -f "$dir/overlay.tar" ] && [ -f "$dir/SHA256SUMS" ]'
check "the checksums match" '(cd "$dir" && sha256sum --quiet -c SHA256SUMS)'
tar -tvf "$dir/overlay.tar" > "$T/long"; tar -tf "$dir/overlay.tar" > "$T/names"
check "the programs are inside" 'grep -qx usr/bin/discovery "$T/names" && grep -qx usr/bin/discovery-installer "$T/names" && grep -qx usr/bin/ground-control "$T/names" && grep -qx usr/bin/local-ai "$T/names"'
check "no folders, only files (folders keep their owners)" '! grep -q "^d" "$T/long"'
check "no /etc file outside the list" '[ -z "$(grep ^etc/ "$T/names" | grep -vxFf <(grep -v "^#" "$LIST"))" ]'

echo "2. A dry run changes nothing"
bash "$dir/upgrade.sh" --dry-run > "$T/dry.log" 2>&1 || { cat "$T/dry.log"; false; }
check "it names the build" 'grep -q "Build $B" "$T/dry.log"'
check "nothing was prepared" '[ ! -d "$T/top/@sys/20261204.120000" ]'

echo "3. The real thing, through 'discovery upgrade'"
cp "$UPGRADE" "$T/home/Downloads/"
# A file made here carries no DiscoveryOS signature (release builds sign it
# on GitHub; tests/online-upgrade.sh rehearses that): refused, unless the
# person says it is their own with --unsigned and types install (5.84).
export DISCOVERY_RELEASE_FILES_URL="http://127.0.0.1:9/none" DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none"
if "$DISCOVERY_BIN" upgrade --offline --yes > "$T/refused.log" 2>&1; then r=0; else r=1; fi
check "an unsigned file is refused" '[ "$r" = 1 ] && grep -q "not signed by DiscoveryOS" "$T/refused.log" && [ ! -d "$T/top/@sys/20261204.120000" ]'
echo install | "$DISCOVERY_BIN" upgrade --offline --unsigned --yes > "$T/run.log" 2>&1 || { cat "$T/run.log"; false; }
N="$T/top/@sys/20261204.120000"
check "a new version was prepared" '[ -x "$N/usr/bin/discovery" ]'
check "it carries the new build with the build day" 'grep -q "\"version\": \"$B\", \"built\":" "$N/usr/share/discovery/release.json"'
check "the guide is on it" '[ -s "$N/usr/share/doc/discovery/guide.html" ]'
check "new packages were offered to it" 'grep -q "fastfetch" "$T/run.log"'
check "new services were switched on in it" 'grep -q -- "--root=$N enable discovery-doctor.timer" "$T/systemctl.log"'
check "a service the person switched off stays off" '! grep -q "enable discovery-auto-update.timer\|enable scx_loader.service" "$T/systemctl.log" && grep -q "enable discovery-library-update.timer" "$T/systemctl.log"'
check "the running version was not touched" '[ ! -e "$T/top/@sys/20261201.100000/usr/bin/discovery" ]'
check "the download was removed afterwards" '[ -z "$(ls "$T/home/Downloads")" ]'
check "the unpacked copy was cleaned up" '[ -z "$(ls -d /tmp/discovery-upgrade.* 2>/dev/null | xargs -r -n1 sh -c "[ -O \"\$0\" ] && echo \$0")" ]'

echo "4. Already on that build"
echo "{\"version\": \"$B\"}" > "$T/release.json"
echo '{"versions": []}' > "$T/state/state.json"
bash "$dir/upgrade.sh" --yes > "$T/again.log" 2>&1
check "says nothing to do" 'grep -q "already on build $B" "$T/again.log"'

echo "5. A damaged download is refused"
echo '{"version": "3"}' > "$T/release.json"
cp "$UPGRADE" "$T/home/Downloads/broken.tar.gz"
mkdir "$T/y"; tar -xzf "$UPGRADE" -C "$T/y"
d2="$(find "$T/y" -name upgrade.sh -printf '%h\n' | head -1)"
printf 'x' >> "$d2/overlay.tar"
tar -czf "$T/home/Downloads/discovery-upgrade-build9.tar.gz" -C "$T/y" "$(basename "$d2")"
if "$DISCOVERY_BIN" upgrade "$T/home/Downloads/discovery-upgrade-build9.tar.gz" > "$T/bad.log" 2>&1; then r=0; else r=1; fi
check "it stops" '[ "$r" = 1 ] && grep -q "damaged" "$T/bad.log"'
check "and keeps the file to look at" '[ -f "$T/home/Downloads/discovery-upgrade-build9.tar.gz" ]'

echo "6. The one-line command for computers on build 3 (no 'discovery upgrade' yet)"
rm -rf "$T/top/@sys/20261204.120000" "$T/home/Downloads/"*
echo '{"versions": []}' > "$T/state/state.json"
cp "$UPGRADE" "$T/home/Downloads/$(basename "$UPGRADE" .tar.gz) (1).tar.gz"
b="$(basename "$UPGRADE" .tar.gz)"; b="${b#discovery-upgrade-}"
one="f=\$(ls -t ~/Downloads/discovery-upgrade-$b*.tar.gz | head -n1) && d=\$(mktemp -d) && tar -xzf \"\$f\" -C \"\$d\" && bash \"\$d\"/discovery-upgrade-$b/upgrade.sh --yes && rm -rf \"\$d\" \"\$f\""
bash -c "$one" > "$T/one.log" 2>&1 || { cat "$T/one.log"; false; }
check "it prepared the new version" '[ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ]'
check "and removed the download, even with a space in its name" '[ -z "$(ls "$T/home/Downloads")" ]'

echo "7. An update already waiting for a restart"
rm -rf "$T/top/@sys/20261204.120000" "$T/home/Downloads/"*
echo '{"version": "3"}' > "$T/release.json"
# As the real program writes it: one field a line.
state_with() { printf '{\n  "versions": [\n    {\n      "id": "20261201.100000",\n      "created": 1,\n      "pin": "2026/12/01",\n      "parent": null,\n      "origin": "install"\n    },\n    {\n      "id": "20261203.090000",\n      "created": 2,\n      "pin": "2026/12/01",\n      "parent": "20261201.100000",\n      "origin": "%s"\n    }\n  ],\n  "staged": "20261203.090000"\n}\n' "$1" > "$T/state/state.json"; }
state_with reset
if bash "$dir/upgrade.sh" --yes > "$T/reset.log" 2>&1; then r=0; else r=1; fi
check "a waiting change the person chose stops the upgrade" '[ "$r" = 1 ] && grep -q "Restart first" "$T/reset.log" && [ ! -d "$T/top/@sys/20261204.120000" ]'
state_with update
bash "$dir/upgrade.sh" --yes > "$T/over.log" 2>&1 || { cat "$T/over.log"; false; }
check "a waiting update is replaced by the upgrade" 'grep -q "takes its place" "$T/over.log" && [ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ]'
# Preparing that takes longer than sudo remembers the password: the sign-in is kept fresh, and the helper stops with the script.
state_with update; rm -rf "$T/top/@sys/20261204.120000"
SLOW_ADD=1.5 DISCOVERY_TEST_SUDO_EVERY=0.3 bash "$dir/upgrade.sh" --yes > "$T/slow.log" 2>&1 || { cat "$T/slow.log"; false; }
n1="$(wc -l < "$T/sudo-kept.log" 2>/dev/null || echo 0)"; sleep 1; n2="$(wc -l < "$T/sudo-kept.log" 2>/dev/null || echo 0)"
check "the administrator sign-in is kept fresh while a long upgrade runs, and not after it" '[ "$n1" -ge 2 ] && [ "$n1" = "$n2" ]'
check "the last line of the upgrade is the last thing on the screen" '[ "$(tail -n1 "$T/slow.log")" = "  A log of this run is in $HOME/.local/state/discovery/upgrade.log" ]'

echo "8. The same build already prepared, the restart, and Arch's server not answering"
# The upgrade just prepared is waiting. Running the upgrade again must not start over (5.66).
: > "$T/add.log"; : > "$T/systemctl.log"
bash "$dir/upgrade.sh" --yes > "$T/twice.log" 2>&1 || { cat "$T/twice.log"; false; }
check "a second run says the build is already prepared and prepares nothing" 'grep -q "Build $B is already prepared" "$T/twice.log" && [ ! -s "$T/add.log" ] && [ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ]'
check "and does not restart unasked" '! grep -qx reboot "$T/systemctl.log"'
bash "$dir/upgrade.sh" --yes --restart > "$T/twice2.log" 2>&1 || { cat "$T/twice2.log"; false; }
check "with --restart it restarts into the prepared build" 'grep -qx reboot "$T/systemctl.log" && [ ! -s "$T/add.log" ]'
state_with update; rm -rf "$T/top/@sys/20261204.120000"; : > "$T/systemctl.log"
bash "$dir/upgrade.sh" --yes --restart > "$T/restart.log" 2>&1 || { cat "$T/restart.log"; false; }
check "--restart restarts once the new build is prepared" '[ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ] && [ "$(tail -n1 "$T/systemctl.log")" = reboot ]'
state_with update; rm -rf "$T/top/@sys/20261204.120000"; : > "$T/add.log"
DISCOVERY_TEST_ARCHIVE_DOWN=1 DISCOVERY_TEST_ARCHIVE_WAIT=0 bash "$dir/upgrade.sh" --yes > "$T/down.log" 2>&1 || { cat "$T/down.log"; false; }
check "with Arch's server silent the build is added without it, and says whose server it is" 'grep -q -- "--files-only" "$T/add.log" && grep -q "not your connection" "$T/down.log" && [ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ]'
state_with update; rm -rf "$T/top/@sys/20261204.120000"; : > "$T/add.log"
DISCOVERY_TEST_ARCHIVE_SLOW=1 bash "$dir/upgrade.sh" --yes > "$T/slowarch.log" 2>&1 || { cat "$T/slowarch.log"; false; }
check "with Arch's server slow the build does not wait for it" 'grep -q -- "--files-only" "$T/add.log" && grep -q "very slow right now" "$T/slowarch.log" && [ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ]'
check "and with it answering the packages come along" '! grep -q -- "--files-only" <(head -n0 "$T/add.log"; : > "$T/add.log"; state_with update; rm -rf "$T/top/@sys/20261204.120000"; bash "$dir/upgrade.sh" --yes >/dev/null 2>&1; cat "$T/add.log") && [ -s "$T/add.log" ]'
state_with update; rm -rf "$T/top/@sys/20261204.120000"; : > "$T/add.log"
FAIL_PACKAGES=1 DISCOVERY_TEST_LISTS=1 bash "$dir/upgrade.sh" --yes > "$T/nopk.log" 2>&1 || { cat "$T/nopk.log"; false; }
check "when Arch's packages cannot be fetched the build is added without them" '[ "$(wc -l < "$T/add.log")" = 2 ] && tail -n1 "$T/add.log" | grep -q -- "--files-only" && grep -q "added without them" "$T/nopk.log" && [ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ]'
state_with update; rm -rf "$T/top/@sys/20261204.120000"; : > "$T/add.log"
DISCOVERY_TEST_LISTS=1 DISCOVERY_TEST_ARCHIVE_DOWN=1 bash "$dir/upgrade.sh" --yes > "$T/lists.log" 2>&1 || { cat "$T/lists.log"; false; }
check "with the package lists on GitHub the archive is not waited for" '! grep -q -- "--files-only" "$T/add.log" && ! grep -q "not answering" "$T/lists.log"'

echo "9. From Ground Control: as the administrator, with lines it can read"
if unshare -Ur true 2>/dev/null; then
    state_with update; rm -rf "$T/top/@sys/20261204.120000"; : > "$T/add.log"; mkdir -p "$T/log"
    mv "$T/bin/sudo" "$T/sudo-away"; printf '#!/bin/bash\necho "sudo $*" >> "$TESTDIR/sudo-used.log"; exit 1\n' > "$T/bin/sudo"; chmod +x "$T/bin/sudo"
    before="$(find "$HOME" | sort)"
    DISCOVERY_LOGDIR="$T/log" unshare -Ur bash "$dir/upgrade.sh" --admin > "$T/admin.log" 2>&1 || { cat "$T/admin.log"; false; }
    check "the new version is prepared, with progress lines" '[ -x "$T/top/@sys/20261204.120000/usr/bin/discovery" ] && grep -q -- "--progress-lines" "$T/add.log" && grep -q "^@step Finishing" "$T/admin.log"'
    check "sudo is not asked for anything" '[ ! -e "$T/sudo-used.log" ]'
    check "its log is the administrator's, and nothing is written in the home folder" 'grep -q "Build $B" "$T/log/upgrade.log" && [ "$before" = "$(find "$HOME" | sort)" ]'
    check "nothing it unpacked stays behind" '[ -z "$(find "$dir" -name "discovery-upgrade-run.*")" ]'
    if bash "$dir/upgrade.sh" --admin > "$T/notadmin.log" 2>&1; then r=0; else r=1; fi
    check "without being the administrator it does nothing" '[ "$r" = 1 ] && grep -q "for the administrator" "$T/notadmin.log"'
    mv "$T/sudo-away" "$T/bin/sudo"
else
    echo "  skipped: this computer does not allow user namespaces"
fi

# A program that could not replace it leaves the old one waiting: that is not "prepared".
state_with update
sed -i 's/^        new=20261204.120000$/        exit 0/' "$T/bin/discovery"
if bash "$dir/upgrade.sh" --yes > "$T/stuck.log" 2>&1; then r=0; else r=1; fi
check "the old waiting update is never taken for the new build" '[ "$r" = 1 ] && grep -q "did not leave a new version waiting" "$T/stuck.log"'

echo
if [ "$fail" = 0 ]; then echo "All $pass checks passed."; else echo "$fail of $((pass + fail)) checks failed."; exit 1; fi

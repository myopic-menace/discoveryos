#!/usr/bin/env bash
# Rehearses 'discovery upgrade' from GitHub Releases against a pretend GitHub
# on this computer: a signed release is downloaded, checked and handed to
# upgrade.sh; an unsigned, wrongly signed or damaged one is refused and
# nothing runs. Needs a test build of discovery (cargo build, not --release:
# only test builds take a stand-in key) and python3 with cryptography.
#     bash tests/online-upgrade.sh target/debug/discovery
# shellcheck disable=SC2016,SC2034  # checks are strings evaluated later
set -euo pipefail
# As accounts have it on DiscoveryOS: a pretend administrator leaves alone what a group could write to.
umask 022
# shellcheck source=tests/whole-grep.sh
. "$(dirname "$0")/whole-grep.sh"
BIN="$(realpath "${1:?a test build of discovery}")"
[ "$(id -u)" != 0 ] || { echo "run this as a normal user"; exit 2; }
python3 -c 'import cryptography' 2>/dev/null || { echo "python3 cryptography is missing; skipped"; exit 0; }

T="$(mktemp -d)"
srv=""
trap '[ -z "$srv" ] || kill "$srv" 2>/dev/null; rm -rf "$T"' EXIT
pass=0; fail=0
check() { if eval "$2"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $1"; fi; }

# A build far ahead of this one, so it always counts as newer.
V=99.0
name="discovery-upgrade-build$V.tar.gz"
mkdir -p "$T/www" "$T/home/Downloads" "$T/bin"
# The stand-in upgrade only records that it ran (the real one is rehearsed in tests/upgrade.sh).
mkdir -p "$T/u/discovery-upgrade-build$V"
printf '#!/bin/bash\necho "UPGRADE RAN $* in $(dirname "$0")" >> "%s/ran.log"\n' "$T" > "$T/u/discovery-upgrade-build$V/upgrade.sh"
(cd "$T/u/discovery-upgrade-build$V" && sha256sum upgrade.sh > SHA256SUMS)
tar -czf "$T/www/$name" -C "$T/u" "discovery-upgrade-build$V"
(cd "$T/www" && sha256sum "$name" > SHA256SUMS)
# The same upgrade with the list inside it signed, as release builds make it from 5.84.
cp -r "$T/u" "$T/inner"

# A throwaway key, and minisign-format signatures made with it.
python3 -I - "$T" "$V" <<'PY'
import base64, hashlib, os, sys
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization
t, v = sys.argv[1], sys.argv[2]
def key():
    sk = Ed25519PrivateKey.generate()
    pk = sk.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    return sk, pk, os.urandom(8)
def sign(k, data, comment):
    sk, _, kid = k
    s = sk.sign(hashlib.blake2b(data, digest_size=64).digest())
    g = sk.sign(s + comment.encode())
    return "untrusted comment: test\n%s\ntrusted comment: %s\n%s\n" % (base64.b64encode(b"ED" + kid + s).decode(), comment, base64.b64encode(g).decode())
good, other = key(), key()
open(f"{t}/test.pub", "w").write("untrusted comment: test key\n%s\n" % base64.b64encode(b"Ed" + good[2] + good[1]).decode())
sums = open(f"{t}/www/SHA256SUMS", "rb").read()
open(f"{t}/sig-good", "w").write(sign(good, sums, f"DiscoveryOS {v}"))
open(f"{t}/sig-other-key", "w").write(sign(other, sums, f"DiscoveryOS {v}"))
open(f"{t}/sig-other-build", "w").write(sign(good, sums, "DiscoveryOS 1.0"))
inner = f"{t}/inner/discovery-upgrade-build{v}/SHA256SUMS"
data = open(inner, "rb").read()
open(f"{t}/inner-good", "w").write(sign(good, data, f"DiscoveryOS {v} upgrade"))
open(f"{t}/inner-old", "w").write(sign(good, data, "DiscoveryOS 1.0 upgrade"))
open(f"{t}/inner-other-key", "w").write(sign(other, data, f"DiscoveryOS {v} upgrade"))
open(f"{t}/inner-release-comment", "w").write(sign(good, data, f"DiscoveryOS {v}"))
PY
inner() { # $1: which inner signature; $2: where the file goes
    cp "$T/$1" "$T/inner/discovery-upgrade-build$V/SHA256SUMS.minisig"
    tar -czf "$2" -C "$T/inner" "discovery-upgrade-build$V"
}
mkdir -p "$T/www/rel/v$V"

port=$((20000 + RANDOM % 20000))
(cd "$T/www" && exec python3 -m http.server "$port" --bind 127.0.0.1) >/dev/null 2>&1 &
srv=$!
for _ in $(seq 50); do curl -fs "http://127.0.0.1:$port/SHA256SUMS" >/dev/null && break; sleep 0.1; done
api() { # $1: with signature (1/0)
    local sig=""
    [ "$1" = 1 ] && sig=",{\"name\":\"SHA256SUMS.minisig\",\"browser_download_url\":\"http://127.0.0.1:$port/SHA256SUMS.minisig\",\"size\":300}"
    printf '{"tag_name":"v%s","html_url":"x","assets":[{"name":"SHA256SUMS","browser_download_url":"http://127.0.0.1:%s/SHA256SUMS","size":100},{"name":"%s","browser_download_url":"http://127.0.0.1:%s/%s","size":%s}%s]}' \
        "$V" "$port" "$name" "$port" "$name" "$(stat -c %s "$T/www/$name")" "$sig" > "$T/www/latest"
}
export HOME="$T/home" DISCOVERY_RELEASES_URL="http://127.0.0.1:$port/latest" DISCOVERY_TEST_PUBKEY="$T/test.pub" DISCOVERY_RELEASE_FILES_URL="http://127.0.0.1:9/none"
run() { : > "$T/ran.log"; if "$BIN" upgrade "$@" > "$T/out.log" 2>&1; then r=0; else r=1; fi; }

echo "1. A signed release is downloaded, checked and installed"
api 1; cp "$T/sig-good" "$T/www/SHA256SUMS.minisig"
run --check
check "--check names it" 'grep -q "DiscoveryOS $V is on GitHub" "$T/out.log" || grep -q "newest DiscoveryOS" "$T/out.log"'
run --online --yes
check "it passed the checks" 'grep -q "Signature and checksum are good" "$T/out.log"'
check "upgrade.sh ran with the options" 'grep -q "UPGRADE RAN --yes" "$T/ran.log"'
check "the download was cleaned up" '[ -z "$(find /tmp -maxdepth 1 -user "$(id -u)" -name "discovery-download.*" 2>/dev/null)" ]'

echo "2. Refused: signed with another key"
cp "$T/sig-other-key" "$T/www/SHA256SUMS.minisig"
run --online --yes
check "it stops with a plain message" '[ "$r" = 1 ] && grep -q "not signed with the DiscoveryOS key" "$T/out.log"'
check "nothing ran" '[ ! -s "$T/ran.log" ]'

echo "3. Refused: a signature for another build"
cp "$T/sig-other-build" "$T/www/SHA256SUMS.minisig"
run --online --yes
check "it stops" '[ "$r" = 1 ] && grep -q "another build" "$T/out.log" && [ ! -s "$T/ran.log" ]'

echo "4. Refused: no signature"
api 0
run --online --yes
check "it stops" '[ "$r" = 1 ] && grep -q "not signed" "$T/out.log" && [ ! -s "$T/ran.log" ]'

echo "5. Refused: the file does not match the signed list"
api 1; cp "$T/sig-good" "$T/www/SHA256SUMS.minisig"
cp "$T/www/$name" "$T/good.tar.gz"; printf 'x' >> "$T/www/$name"
run --online --yes
check "it stops" '[ "$r" = 1 ] && grep -q "does not match the signed list" "$T/out.log" && [ ! -s "$T/ran.log" ]'
cp "$T/good.tar.gz" "$T/www/$name"

echo "5b. GitHub's service for programs has had enough questions: its website is asked instead"
cat > "$T/limited.py" <<'PY'
import http.server, os, sys
www, v = sys.argv[1:3]
class H(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/api":
            self.send_error(403, "rate limit exceeded")
        elif self.path == "/releases/latest":
            self.send_response(302)
            self.send_header("Location", f"/releases/tag/v{v}")
            self.end_headers()
        elif self.path == "/releases/none":
            self.send_response(302)
            self.send_header("Location", "/releases")
            self.end_headers()
        else:
            super().do_GET()
    def translate_path(self, path):
        return os.path.join(www, path.removeprefix(f"/releases/download/v{v}/"))
    def log_message(self, *a):
        pass
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
print(s.server_port, flush=True)
s.serve_forever()
PY
python3 "$T/limited.py" "$T/www" "$V" > "$T/limited.port" & limited=$!
for _ in $(seq 50); do [ -s "$T/limited.port" ] && break; sleep 0.1; done
lport="$(cat "$T/limited.port")"
DISCOVERY_RELEASES_URL="http://127.0.0.1:$lport/api" DISCOVERY_RELEASES_PAGE="http://127.0.0.1:$lport/releases/latest" run --online --yes
check "the same signed build is installed" '[ "$r" = 0 ] && grep -q "Signature and checksum are good" "$T/out.log" && grep -q "UPGRADE RAN --yes" "$T/ran.log"'
check "and its size is known" 'grep -Eq "GitHub \(about [0-9]+ MB\)" "$T/out.log"'
DISCOVERY_RELEASES_URL="http://127.0.0.1:$lport/api" DISCOVERY_RELEASES_PAGE="http://127.0.0.1:$lport/releases/none" run --online --yes
check "without either, it doesn't blame the internet connection" '[ "$r" = 1 ] && grep -q "not answering" "$T/out.log" && [ ! -s "$T/ran.log" ]'
kill "$limited"

echo "6. GitHub cannot be reached: the file in Downloads is used, checked by the signed list next to it"
cp "$T/www/$name" "$T/www/SHA256SUMS" "$T/home/Downloads/"
cp "$T/sig-good" "$T/home/Downloads/SHA256SUMS.minisig"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --yes
check "it says so and uses the file" 'grep -q "Using the upgrade file in your Downloads" "$T/out.log" && grep -q "Signed by DiscoveryOS" "$T/out.log" && grep -q "UPGRADE RAN --yes" "$T/ran.log"'
check "and removes it and the lists afterwards" '[ -z "$(ls "$T/home/Downloads")" ]'
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --online
check "--online alone stops with a plain message" '[ "$r" = 1 ] && grep -q "could not be reached" "$T/out.log"'

echo "6b. Refused: a file in Downloads with no signature anywhere"
cp "$T/www/$name" "$T/home/Downloads/"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --yes
check "it stops with a plain message" '[ "$r" = 1 ] && grep -q "not signed by DiscoveryOS" "$T/out.log"'
check "nothing ran and the file is kept" '[ ! -s "$T/ran.log" ] && [ -f "$T/home/Downloads/$name" ]'
: > "$T/ran.log"
if "$BIN" upgrade "$T/home/Downloads/$name" --yes > "$T/out.log" 2>&1; then r=0; else r=1; fi
check "named by hand (as Ground Control does) it is refused too" '[ "$r" = 1 ] && [ ! -s "$T/ran.log" ]'
cp "$T/sig-other-key" "$T/home/Downloads/SHA256SUMS.minisig"; cp "$T/www/SHA256SUMS" "$T/home/Downloads/"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --yes
check "a list next to it signed with another key is refused" '[ "$r" = 1 ] && grep -q "not signed with the DiscoveryOS key" "$T/out.log" && [ ! -s "$T/ran.log" ]'
rm -f "$T/home/Downloads/SHA256SUMS"*

echo "6c. --unsigned: only after typing install"
: > "$T/ran.log"; echo no | "$BIN" upgrade --offline --unsigned --yes > "$T/out.log" 2>&1 || true
check "any other answer stops, nothing changed" 'grep -q "Type install" "$T/out.log" && [ ! -s "$T/ran.log" ] && [ -f "$T/home/Downloads/$name" ]'
: > "$T/ran.log"; echo install | "$BIN" upgrade --offline --unsigned --yes > "$T/out.log" 2>&1 || true
check "install goes ahead" 'grep -q "UPGRADE RAN --yes" "$T/ran.log" && ! grep -q "unsigned" "$T/ran.log"'

echo "6d. The signed list is fetched from the release on GitHub"
cp "$T/www/$name" "$T/home/Downloads/"
cp "$T/www/SHA256SUMS" "$T/www/rel/v$V/"; cp "$T/sig-good" "$T/www/rel/v$V/SHA256SUMS.minisig"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" DISCOVERY_RELEASE_FILES_URL="http://127.0.0.1:$port/rel" run --yes
check "it is checked and installed" 'grep -q "Signed by DiscoveryOS" "$T/out.log" && grep -q "UPGRADE RAN --yes" "$T/ran.log"'
cp "$T/www/$name" "$T/home/Downloads/"; printf 'x' >> "$T/home/Downloads/$name"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" DISCOVERY_RELEASE_FILES_URL="http://127.0.0.1:$port/rel" run --yes
check "a changed file is refused" '[ "$r" = 1 ] && [ ! -s "$T/ran.log" ]'
rm -f "$T/home/Downloads/"*

echo "6e. Signed inside: checked offline with nothing else"
inner inner-good "$T/home/Downloads/$name"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --yes
check "it is checked and installed" 'grep -q "Signed by DiscoveryOS (build $V)" "$T/out.log" && grep -q "UPGRADE RAN --yes" "$T/ran.log"'
inner inner-good "$T/home/Downloads/renamed (1).tar.gz"
: > "$T/ran.log"
if "$BIN" upgrade "$T/home/Downloads/renamed (1).tar.gz" --yes > "$T/out.log" 2>&1; then r=0; else r=1; fi
check "even under another name" '[ "$r" = 0 ] && grep -q "UPGRADE RAN --yes" "$T/ran.log"'
for bad in inner-other-key inner-release-comment; do
    inner "$bad" "$T/home/Downloads/$name"
    DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --yes
    check "refused: $bad" '[ "$r" = 1 ] && [ ! -s "$T/ran.log" ]'
done
# A file slipped in beside the signed ones.
cp "$T/inner-good" "$T/inner/discovery-upgrade-build$V/SHA256SUMS.minisig"
echo extra > "$T/inner/discovery-upgrade-build$V/extra.sh"
tar -czf "$T/home/Downloads/$name" -C "$T/inner" "discovery-upgrade-build$V"
rm "$T/inner/discovery-upgrade-build$V/extra.sh"
DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" run --yes
check "refused: a file the signed list does not name" '[ "$r" = 1 ] && grep -q "extra.sh is not in its signed list" "$T/out.log" && [ ! -s "$T/ran.log" ]'
rm -f "$T/home/Downloads/"*

echo "6f. A Downloads file without a signature never stands in for GitHub's signed build"
rm -f "$T/home/Downloads/"*
mkdir -p "$T/fake/discovery-upgrade-build$V"
printf '#!/bin/bash\necho "FAKE RAN" >> "%s/ran.log"\n' "$T" > "$T/fake/discovery-upgrade-build$V/upgrade.sh"
(cd "$T/fake/discovery-upgrade-build$V" && sha256sum upgrade.sh > SHA256SUMS)
tar -czf "$T/home/Downloads/$name" -C "$T/fake" "discovery-upgrade-build$V"
api 1; cp "$T/sig-good" "$T/www/SHA256SUMS.minisig"
run --yes
check "the file is passed over and GitHub's build is installed" 'grep -q "Passed over" "$T/out.log" && grep -q "UPGRADE RAN --yes" "$T/ran.log" && ! grep -q "FAKE RAN" "$T/ran.log"'
rm -f "$T/home/Downloads/"*

echo "7. A download that drops half-way carries on"
# A pretend server that hangs up in the middle of the upgrade file each time
# it is asked from the start, and can carry on from the middle when asked to.
port2=$((port + 1))
python3 -I - "$T/www/$name" "$port2" "$T/asked.log" >/dev/null 2>&1 <<'PY' &
import http.server, sys
data, port, log = open(sys.argv[1], "rb").read(), int(sys.argv[2]), sys.argv[3]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        rng = self.headers.get("Range")
        open(log, "a").write((rng or "from the start") + "\n")
        start = int(rng.split("=")[1].split("-")[0]) if rng else 0
        part = data[start:]
        self.send_response(206 if rng else 200)
        if rng:
            self.send_header("Content-Range", "bytes %d-%d/%d" % (start, len(data) - 1, len(data)))
        self.send_header("Content-Length", str(len(part)))
        self.end_headers()
        # From the start: half of it, then the line goes dead.
        self.wfile.write(part if rng else part[: len(part) // 2])
    def log_message(self, *a):
        pass
http.server.HTTPServer(("127.0.0.1", port), H).serve_forever()
PY
srv2=$!
trap '[ -z "$srv" ] || kill "$srv" 2>/dev/null; kill "$srv2" 2>/dev/null; rm -rf "$T"' EXIT
for _ in $(seq 50); do curl -s -o /dev/null -r 0-0 "http://127.0.0.1:$port2/x" && break; sleep 0.1; done
: > "$T/asked.log"
api 1; cp "$T/sig-good" "$T/www/SHA256SUMS.minisig"
sed -i "s#http://127.0.0.1:$port/$name#http://127.0.0.1:$port2/$name#" "$T/www/latest"
rm -f "$T/home/Downloads/"*
run --online --yes
check "the upgrade still goes in" 'grep -q "Signature and checksum are good" "$T/out.log" && grep -q "UPGRADE RAN --yes" "$T/ran.log"'
check "by asking for the rest, not for all of it again" '[ "$(grep -c "from the start" "$T/asked.log")" = 1 ] && grep -q "^bytes=[1-9]" "$T/asked.log"'

echo "8. Inside Ground Control: everything after the password happens where only the administrator can reach"
# A pretend administrator, where this computer allows one (a user namespace).
if unshare -Ur true 2>/dev/null; then
    mkdir -p "$T/state" "$T/run" "$T/log"
    admin() { # as Ground Control does: input stays open for as long as it runs
        : > "$T/ran.log"
        if (echo "$BASHPID" > "$T/sleep.pid"; exec sleep 60) | (DISCOVERY_STATE="$T/state" DISCOVERY_RUN="$T/run" DISCOVERY_LOGDIR="$T/log" unshare -Ur "$BIN" --window upgrade "$@" 2>&1 | cat > "$T/out.log"; echo "${PIPESTATUS[0]}" > "$T/code"; kill "$(cat "$T/sleep.pid")"); then :; fi 2>/dev/null
        r="$(cat "$T/code")"
    }
    api 1; cp "$T/sig-good" "$T/www/SHA256SUMS.minisig"
    admin
    check "GitHub's build is fetched, checked and run as the administrator" '[ "$r" = 0 ] && grep -q "UPGRADE RAN --admin" "$T/ran.log" && grep -q "^@part 0 40" "$T/out.log" && grep -q "^@part 40 96" "$T/out.log"'
    check "from the administrator's folder, not from /tmp" 'grep -q " in $T/state/upgrade\." "$T/ran.log"'
    check "which is gone afterwards" '[ -z "$(find "$T/state" -name "upgrade.*")" ]'
    inner inner-good "$T/home/Downloads/$name"
    DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" admin "$T/home/Downloads/$name"
    check "a signed file from Downloads is copied there first, and leaves Downloads after" '[ "$r" = 0 ] && grep -q "UPGRADE RAN --admin" "$T/ran.log" && [ -z "$(ls "$T/home/Downloads")" ]'
    tar -czf "$T/home/Downloads/$name" -C "$T/fake" "discovery-upgrade-build$V"
    admin "$T/home/Downloads/$name"
    check "an unsigned one is passed over for GitHub's build" '[ "$r" = 0 ] && grep -q "passed over" "$T/out.log" && grep -q "UPGRADE RAN --admin" "$T/ran.log" && ! grep -q "FAKE RAN" "$T/ran.log"'
    inner inner-old "$T/home/Downloads/$name"
    DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" admin "$T/home/Downloads/$name"
    check "a signed build that is not newer is not run, whatever the file is called" '[ "$r" = 1 ] && [ ! -s "$T/ran.log" ] && grep -q "passed over" "$T/out.log"'
    # The signed build in a folder of the account's own, and a file holding only a link
    # to it: another program could swap upgrade.sh there once it was checked.
    cp "$T/inner-good" "$T/inner/discovery-upgrade-build$V/SHA256SUMS.minisig"
    mkdir -p "$T/linked"; ln -sfn "$T/inner/discovery-upgrade-build$V" "$T/linked/discovery-upgrade-build$V"
    tar -czf "$T/home/Downloads/$name" -C "$T/linked" "discovery-upgrade-build$V"
    DISCOVERY_RELEASES_URL="http://127.0.0.1:9/none" admin "$T/home/Downloads/$name"
    check "a file that leads out of the administrator's folder is never run" '[ "$r" = 1 ] && [ ! -s "$T/ran.log" ]'
    api 0; rm -f "$T/home/Downloads/"*
    admin
    check "an unsigned build on GitHub is refused" '[ "$r" = 1 ] && [ ! -s "$T/ran.log" ] && [ -z "$(find "$T/state" -name "upgrade.*")" ]'
else
    echo "  skipped: this computer does not allow user namespaces"
fi

echo
if [ "$fail" = 0 ]; then echo "All $pass checks passed."; else echo "$fail of $((pass + fail)) checks failed."; exit 1; fi

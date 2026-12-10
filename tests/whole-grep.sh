# shellcheck shell=bash
# Sourced by the tests. `grep -q` stops reading at its first match; the
# program before the pipe is then cut short, and under `set -o pipefail` that
# counts as a failure whenever the timing falls that way (seen on a busy
# machine). Here `grep -q` reads everything it is given before it answers.
grep() {
    case "${1:-}" in
        -q) shift; command grep "$@" >/dev/null ;;
        -q?*) local rest="-${1#-q}"; shift; command grep "$rest" "$@" >/dev/null ;;
        -Eq) shift; command grep -E "$@" >/dev/null ;;
        *) command grep "$@" ;;
    esac
}

#!/usr/bin/env bash
# The compiled libraries the checks share, kept between runs by
# .github/workflows (actions/cache). Our own programs are never kept: they are
# compiled fresh each time.
#
#     build-parts.sh key KIND    the name to keep them under (> $GITHUB_OUTPUT)
#     build-parts.sh ready       after restoring, before compiling
#     build-parts.sh trim        before keeping them: takes out what is ours
#
# The names hold everything that makes old parts wrong: the compiler, the
# build settings and the libraries in vendor/. Only the last part, Cargo.lock,
# may differ: cargo then compiles the libraries that changed.
set -euo pipefail
cd "$(dirname "$0")/../.."
case "${1:-}" in
    key)
        made="$({ rustc -vV; cat /etc/os-release; git ls-tree HEAD Cargo.toml vendor; } | sha256sum | cut -c1-16)"
        {
            echo "near=parts-1-$2-$made-"
            echo "key=parts-1-$2-$made-$(sha256sum Cargo.lock | cut -c1-16)"
        } | tee -a "${GITHUB_OUTPUT:-/dev/null}"
        ;;
    ready)
        # cargo goes by file times, and a fresh checkout makes everything new.
        # The name above already says that vendor/ is the same.
        find vendor -exec touch -h -d '2020-01-01 00:00:00' {} +
        ;;
    trim)
        mine="$(cargo metadata --no-deps --offline --format-version 1 | python3 -c 'import json, sys; print(" ".join(p["name"] for p in json.load(sys.stdin)["packages"]))')"
        for profile in target/*/; do
            [ -d "${profile}build" ] || { rm -rf "$profile"; continue; }
            find "$profile" -mindepth 1 -maxdepth 1 ! -name build -exec rm -rf {} +
            for p in $mine; do rm -rf "${profile}build/$p"; done
        done
        # The tests run as root and leave files of root's.
        if [ -n "${CI:-}" ]; then sudo chown -R "$(id -u):$(id -g)" target ~/.cargo; fi
        du -sh target ~/.cargo/registry/cache ~/.cargo/registry/index ~/.cargo/git 2>/dev/null || true
        ;;
    *) sed -n '2,14p' "$0"; exit 1 ;;
esac

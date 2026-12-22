#!/usr/bin/env bash
# Builds the Android shell Local AI puts pages into (see README.md).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(realpath -m "${1:-$here/../../crates/discovery-core/assets/android-shell.apk}")"
sdk="${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
tools="$(printf '%s\n' "$sdk"/build-tools/* | grep -v rc | sort -V | tail -1)"
jar="$sdk/platforms/android-35/android.jar"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$(dirname "$out")"
"$tools/aapt2" compile --dir "$here/res" -o "$work/res.zip"
"$tools/aapt2" link -I "$jar" --manifest "$here/AndroidManifest.xml" --java "$work/gen" --no-version-vectors -0 png -o "$work/shell.apk" "$work/res.zip"
find "$here/src" "$work/gen" -name '*.java' -print0 | xargs -0 javac -Xlint:all,-deprecation,-options,-this-escape,-serial -source 11 -target 11 -classpath "$jar" -d "$work/classes"
find "$work/classes" -name '*.class' -print0 | xargs -0 "$tools/d8" --release --min-api 26 --lib "$jar" --output "$work"
# Everything stored as it is: localai_apk.rs reads it without unpacking.
mkdir "$work/all"
(cd "$work/all" && unzip -q ../shell.apk && cp ../classes.dex . && zip -q -0 -X -r ../stored.apk AndroidManifest.xml classes.dex resources.arsc res)
cp "$work/stored.apk" "$out"
ls -l "$out"

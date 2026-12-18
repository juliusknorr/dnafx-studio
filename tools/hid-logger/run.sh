#!/bin/sh
# Runs a re-signed copy of the official editor with the HID logger injected.
# Usage: tools/hid-logger/run.sh "/path/to/DNAfx GiT.app" [log file]
# The original app is not modified.
set -eu

app=${1:?path to the official DNAfx GiT.app}
log=${2:-$PWD/dnafx-hid.log}
here=$(cd "$(dirname "$0")" && pwd)
work=${TMPDIR:-/tmp}/dnafx-hid-logger
copy="$work/$(basename "$app")"

mkdir -p "$work"
clang -arch arm64 -arch x86_64 -dynamiclib -framework IOKit -framework CoreFoundation \
    -o "$work/hid-logger.dylib" "$here/hid-logger.c"

# Hardened runtime ignores DYLD_INSERT_LIBRARIES: ad-hoc sign the copy without it.
rm -rf "$copy"
cp -R "$app" "$copy"
codesign --force --deep --sign - "$copy"
# The copy keeps the quarantine flag of the download, Gatekeeper would block it.
xattr -dr com.apple.quarantine "$copy"

echo "logging to $log"
exe=$(/usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" "$copy/Contents/Info.plist")
DNAFX_LOG="$log" DYLD_INSERT_LIBRARIES="$work/hid-logger.dylib" "$copy/Contents/MacOS/$exe"

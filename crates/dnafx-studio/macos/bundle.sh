#!/bin/sh
# Builds "dnafx studio.app" in target/release with the icon, then ad-hoc signs it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
app="$root/target/release/dnafx studio.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/crates/dnafx-studio/Cargo.toml" | head -1)

cargo build --release -p dnafx-studio --manifest-path "$root/Cargo.toml"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
iconset="$work/AppIcon.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
  rsvg-convert -w $size -h $size "$here/icon.svg" -o "$iconset/icon_${size}x${size}.png"
  rsvg-convert -w $((size * 2)) -h $((size * 2)) "$here/icon.svg" -o "$iconset/icon_${size}x${size}@2x.png"
done

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"
cp "$root/target/release/dnafx-studio" "$app/Contents/MacOS/dnafx-studio"
sed "s/@VERSION@/$version/" "$here/Info.plist" > "$app/Contents/Info.plist"
codesign --force --sign - "$app"
echo "$app"

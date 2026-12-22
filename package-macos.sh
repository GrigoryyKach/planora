#!/bin/bash
set -eu
cd "$(dirname "$0")"
if [ "$(uname -s)-$(uname -m)" != "Darwin-arm64" ]; then
  echo "package-macos.sh needs macOS on Apple Silicon (arm64)" >&2
  exit 1
fi
version=$(grep -m1 -E '^version\s*=' Cargo.toml | sed -E 's/.*"(.+)".*/\1/')
cargo build --release --locked
project="$PWD"
cd "${CARGO_TARGET_DIR:-target}/release"
app="Planora.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" Planora.iconset
cp Planora "$app/Contents/MacOS/"
for n in 16 32 128 256 512; do
  sips -z "$n" "$n" "$project/assets/icon.png" --out "Planora.iconset/icon_${n}x${n}.png" >/dev/null
  if [ "$n" -lt 512 ]; then sips -z "$((2*n))" "$((2*n))" "$project/assets/icon.png" --out "Planora.iconset/icon_${n}x${n}@2x.png" >/dev/null; fi
done
iconutil -c icns Planora.iconset -o "$app/Contents/Resources/Planora.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Planora</string>
<key>CFBundleIdentifier</key><string>local.planora</string>
<key>CFBundleName</key><string>Planora</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleIconFile</key><string>Planora.icns</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict "$app"
COPYFILE_DISABLE=1 tar -czf Planora-macos-arm64.tar.gz "$app"

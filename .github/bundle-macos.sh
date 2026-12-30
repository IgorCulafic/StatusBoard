#!/usr/bin/env bash
# Wrap the built program as StatusBoard.app, so it opens without a terminal.
# Usage: bundle-macos.sh <output.zip>
set -euo pipefail

app=target/StatusBoard.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/statusboard "$app/Contents/MacOS/statusboard"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>StatusBoard</string>
  <key>CFBundleIdentifier</key><string>io.github.statusboard</string>
  <key>CFBundleExecutable</key><string>statusboard</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
# An ad-hoc signature: not a paid developer one, so macOS still asks the first time.
codesign --force --sign - "$app"
ditto -c -k --keepParent "$app" "$1"

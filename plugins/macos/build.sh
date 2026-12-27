#!/bin/bash
# Run at repository root on a Mac with Xcode tools and both Rust targets.
set -euo pipefail
out="$(mktemp -d)"
bundle="$out/Commons Uploader.coplugin/Contents"
app="$out/Commons Uploader.app"
mkdir -p "$bundle/MacOS" dist
cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
lipo -create target/{aarch64,x86_64}-apple-darwin/release/commons-uploader -output "$bundle/MacOS/commons-uploader"
cp plugins/macos/Info.plist "$bundle/"
plutil -lint "$bundle/Info.plist"
clang -arch arm64 -arch x86_64 -fobjc-arc -fblocks -Wall -Werror -bundle \
	-framework Foundation -Wl,-undefined,dynamic_lookup plugins/macos/CommonsUploader.m \
	-o "$bundle/MacOS/CommonsUploader"
osacompile -o "$app" plugins/macos/Launcher.applescript
cp "$bundle/MacOS/commons-uploader" "$app/Contents/Resources/"
for executable in "$bundle/MacOS/commons-uploader" "$app/Contents/Resources/commons-uploader" \
	"$out/Commons Uploader.coplugin" "$app"; do
	codesign --force --sign - "$executable"
	codesign --verify --strict "$executable"
done
cp README.md screenshot.jpg LICENSE "$out/"
ditto -c -k --sequesterRsrc "$out" dist/Commons-Uploader-macOS.zip

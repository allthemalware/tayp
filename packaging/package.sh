#!/usr/bin/env bash
# Makes dist/tayp-<version>-<platform>.zip from the release build: the plugin, how to install it,
# and the licences. The unpacked folder stays in dist/stage for the validator.
#
#   packaging/package.sh linux-x86_64 | macos-universal | windows-x86_64
set -euo pipefail
cd "$(dirname "$0")/.."
platform=$1
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
name=tayp-$version-$platform
stage=dist/stage/$name
rm -rf dist
mkdir -p "$stage"

# a .clap is the shared library under another name; on macOS it is a bundle
case "$platform" in
  linux-*) cp target/release/libtayp.so "$stage/tayp.clap" ;;
  windows-*) cp target/release/tayp.dll "$stage/tayp.clap" ;;
  macos-universal)
    contents=$stage/tayp.clap/Contents
    mkdir -p "$contents/MacOS"
    lipo -create -output "$contents/MacOS/tayp" \
      target/aarch64-apple-darwin/release/libtayp.dylib target/x86_64-apple-darwin/release/libtayp.dylib
    printf 'BNDL????' > "$contents/PkgInfo"
    cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>tayp</string>
  <key>CFBundleIdentifier</key><string>link.allthemalware.tayp</string>
  <key>CFBundleName</key><string>Tayp</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleSignature</key><string>????</string>
  <key>CFBundleShortVersionString</key><string>${version%%-*}</string>
  <key>CFBundleVersion</key><string>${version%%-*}</string>
  <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET:-11.0}</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
    # ad hoc only: no developer identity, so the bundle is not notarised
    codesign --force --sign - "$stage/tayp.clap"
    ;;
  *) echo "unknown platform $platform" >&2; exit 2 ;;
esac

cp packaging/INSTALL.txt THIRD-PARTY-LICENSES.txt "$stage/"
cp LICENSE "$stage/LICENSE.txt"
cp MUSIC-PERMISSION.md "$stage/MUSIC-PERMISSION.txt"
cp assets/LICENSE-DejaVu "$stage/LICENSE-DejaVu.txt"

cd dist/stage
case "$platform" in
  linux-*) python3 -m zipfile -c "../$name.zip" "$name" ;;
  windows-*) 7z a -bso0 "../$name.zip" "$name" ;;
  macos-*) ditto -c -k --norsrc --keepParent "$name" "../$name.zip" ;;
esac
ls -lR "$name"
ls -l ..

#!/usr/bin/env bash
# Packages the GPUI build as a macOS app (and, by default, a drag-to-install
# disk image). It follows the upstream release steps in
# tools/installer/build-macos.sh: the same artwork, icon sizes, ad-hoc signing
# order and ULMO image, but only for this machine's architecture and without
# the egui program's Safari extension.
#
#   gpui/tools/package_app.sh [--no-dmg]
set -euo pipefail

gpui_root="$(cd "$(dirname "$0")/.." && pwd)"
repo_root="$(cd "$gpui_root/.." && pwd)"
bin_dir="$gpui_root/target/release"
dist="$gpui_root/target/dist"
version="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$gpui_root/Cargo.toml" | head -1)"
short_version="$(printf '%s' "$version" | sed 's/-.*//')"
arch="$(uname -m)"
case "$arch" in
  arm64) arch_name=arm64 ;;
  x86_64) arch_name=x86_64 ;;
  *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac

# The browser helper is the original's own (`misterdownloadmanager-nmhost`),
# compiled straight from its source into this workspace: one helper, one
# extension, both interfaces. This build's release output is all the packager
# needs.
programs=(
  misterdownloadmanager-gpui
  misterdownloadmanager-cli
  misterdownloadmanager-mcp
  misterdownloadmanager-nmhost
)
for p in "${programs[@]}"; do
  [ -x "$bin_dir/$p" ] || {
    echo "missing $bin_dir/$p (run: cargo build --release --manifest-path gpui/Cargo.toml --workspace)" >&2
    exit 1
  }
done

app="$dist/Mister Download Manager.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for p in "${programs[@]}"; do
  cp "$bin_dir/$p" "$app/Contents/MacOS/$p"
  strip -S -x "$app/Contents/MacOS/$p"
done
# The helper starts what a browser hands it: it looks for `app-path` beside
# itself, else falls back to `misterdownloadmanager` in the same folder. Give
# our program that name too (a hard link, so the bundle isn't twice the size):
# no file is written into the signed bundle at run time, wherever it is moved.
ln "$app/Contents/MacOS/misterdownloadmanager-gpui" \
   "$app/Contents/MacOS/misterdownloadmanager"
cp "$repo_root/LICENSE" "$repo_root/ATTRIBUTION.md" "$app/Contents/Resources/"

iconset="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" "$repo_root/art/Mister Download Manager.png" \
    --out "$iconset/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z "$d" "$d" "$repo_root/art/Mister Download Manager.png" \
    --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

# The original's own bundle id and name: one program to the system, whichever
# interface is installed. Only one of the two copies can own it at a time, which
# is what the shared instance lock expects.
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Mister Download Manager</string>
  <key>CFBundleDisplayName</key><string>Mister Download Manager</string>
  <key>CFBundleIdentifier</key><string>io.github.anefzaoui.misterdownloadmanager</string>
  <key>CFBundleVersion</key><string>$short_version</string>
  <key>CFBundleShortVersionString</key><string>$short_version</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>misterdownloadmanager-gpui</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>io.github.anefzaoui.misterdownloadmanager.magnet</string>
      <key>CFBundleURLSchemes</key><array><string>magnet</string></array>
    </dict>
  </array>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>BitTorrent metainfo</string>
      <key>CFBundleTypeExtensions</key><array><string>torrent</string></array>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
    </dict>
  </array>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- macOS asks once before the program reaches the local network (Local Network privacy, macOS 15
       and later; upstream #2735, #2869): this reason is what the question shows instead of macOS's
       generic text. What reaches it: downloads from addresses on the network, Torrent settings'
       "Find peers on the local network" (on by default, so a first torrent asks), and Send to
       device and the remote control, which look for other MDMs over Bonjour (crates/remote). -->
  <key>NSLocalNetworkUsageDescription</key><string>Mister Download Manager uses the local network to download from computers and devices on it (such as a NAS), to find torrent peers nearby, and to reach your phones and computers for Send to device and the remote control. Downloads from the internet work without it.</string>
  <key>NSBonjourServices</key><array><string>_mdm._tcp</string></array>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist" >/dev/null

# Sign the helpers first, then the app (not --deep: it would re-sign the
# helpers without their own identity). Ad-hoc signing needs no Apple account;
# a locally built app opens without Gatekeeper's download quarantine.
for p in "${programs[@]}" misterdownloadmanager; do
  codesign --force --sign - "$app/Contents/MacOS/$p"
done
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"

echo "$app ($version, $arch_name)"

if [ "${1:-}" != "--no-dmg" ]; then
  stage="$(mktemp -d)"
  cp -R "$app" "$stage/"
  ln -s /Applications "$stage/Applications"
  dmg="$dist/MisterDownloadManager-$version-macos-$arch_name.dmg"
  rm -f "$dmg"
  hdiutil create -volname "Mister Download Manager" -srcfolder "$stage" -ov \
    -format ULMO "$dmg" >/dev/null
  shasum -a 256 "$dmg" | sed "s|  .*|  $dmg|"
fi

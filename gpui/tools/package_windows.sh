#!/usr/bin/env bash
# Packages the cross-compiled Windows build from macOS into
# gpui/target/dist/:
#
#   MisterDownloadManager-<version>-windows-<arch>/      portable folder
#   MisterDownloadManager-<version>-windows-<arch>.zip   portable ZIP
#   MisterDownloadManager-<version>-windows-<arch>-setup.exe  NSIS installer
#     (when makensis is installed: brew install makensis)
#
# Build first with gpui/tools/build_windows.sh.
set -euo pipefail

gpui_root="$(cd "$(dirname "$0")/.." && pwd)"
repo_root="$(cd "$gpui_root/.." && pwd)"
target="${MDM_WINDOWS_TARGET:-x86_64-pc-windows-msvc}"
bin_dir="$gpui_root/target/$target/release"
dist="$gpui_root/target/dist"
version="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$gpui_root/Cargo.toml" | head -1)"
case "$target" in
  x86_64-*) arch_name=x64 ;;
  aarch64-*) arch_name=arm64 ;;
  *) echo "unsupported target: $target" >&2; exit 1 ;;
esac

# Homebrew's LLVM tools (llvm-strip) are keg-only.
for prefix in /opt/homebrew /usr/local; do
  for dir in "$prefix/opt/llvm/bin" "$prefix/bin"; do
    if [ -d "$dir" ]; then
      PATH="$dir:$PATH"
    fi
  done
done
export PATH

programs=(
  misterdownloadmanager
  misterdownloadmanager-cli
  misterdownloadmanager-mcp
  misterdownloadmanager-nmhost
)
for program in "${programs[@]}"; do
  if [ ! -f "$bin_dir/$program.exe" ]; then
    echo "missing $bin_dir/$program.exe (run: gpui/tools/build_windows.sh)" >&2
    exit 1
  fi
done

stage="$dist/MisterDownloadManager-$version-windows-$arch_name"
rm -rf "$stage"
mkdir -p "$stage"
for program in "${programs[@]}"; do
  # -X: no extended attributes (the stage may sit on a volume without them,
  # where macOS would turn them into AppleDouble `._*` files).
  cp -X "$bin_dir/$program.exe" "$stage/$program.exe"
  if command -v llvm-strip >/dev/null 2>&1; then
    # Debug line tables are kept in the build; the shipped copies drop them.
    llvm-strip --strip-debug "$stage/$program.exe" 2>/dev/null || true
  fi
done
cp -X "$repo_root/LICENSE" "$repo_root/ATTRIBUTION.md" "$stage/"
cp -X "$repo_root/crates/app/assets/icons/app/mdm.ico" "$stage/misterdownloadmanager.ico"
find "$stage" -name "._*" -delete

zip="$dist/MisterDownloadManager-$version-windows-$arch_name.zip"
rm -f "$zip"
# Info-ZIP with -X stores no macOS extra attributes, so the archive holds no
# AppleDouble `._*` entries Windows Explorer would show beside each file.
(cd "$dist" && zip -r -q -X "$(basename "$zip")" "$(basename "$stage")")
echo "portable: $stage"
shasum -a 256 "$zip" | awk '{print "zip:      " $1 "  " $2}'

if command -v makensis >/dev/null 2>&1; then
  installer="$dist/MisterDownloadManager-$version-windows-$arch_name-setup.exe"
  rm -f "$installer"
  makensis -V2 \
    "-DVERSION=$version" \
    "-DSTAGE=$stage" \
    "-DOUTFILE=$installer" \
    "-DAPPICON=$stage/misterdownloadmanager.ico" \
    "$gpui_root/tools/windows/installer.nsi"
  echo "installer: $installer"
  shasum -a 256 "$installer" | awk '{print "sha256:   " $1 "  " $2}'
else
  echo "makensis not found; skipped the installer (brew install makensis)" >&2
fi
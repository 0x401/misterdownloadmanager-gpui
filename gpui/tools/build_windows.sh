#!/usr/bin/env bash
# Cross-compiles the GPUI build for Windows from macOS (or Linux).
#
# The target is x86_64-pc-windows-msvc, built with cargo-xwin: it downloads
# the MSVC CRT and Windows SDK headers/libs into ~/Library/Caches/cargo-xwin
# and drives Homebrew's clang-cl, lld-link, llvm-lib, llvm-rc, ninja and nasm
# for the C/C++ dependencies (BoringSSL through btls-sys, AWS-LC) and the
# resource scripts (gpui's manifest). bindgen (btls-sys) needs libclang.
#
# One-time setup:
#   brew install llvm lld nasm ninja
#   cargo install cargo-xwin --locked
#   rustup target add x86_64-pc-windows-msvc
#
# Usage:
#   gpui/tools/build_windows.sh [--debug] [extra cargo args...]
set -euo pipefail

gpui_root="$(cd "$(dirname "$0")/.." && pwd)"
profile_flag="--release"
profile_dir="release"
cargo_args=()
for arg in "$@"; do
  case "$arg" in
    --debug)
      profile_flag=""
      profile_dir="debug"
      ;;
    *) cargo_args+=("$arg") ;;
  esac
done

# Homebrew's LLVM, lld and ninja are keg-only: put them on PATH for cargo-xwin.
for prefix in /opt/homebrew /usr/local; do
  for dir in "$prefix/opt/llvm/bin" "$prefix/opt/lld/bin" "$prefix/bin"; do
    if [ -d "$dir" ]; then
      PATH="$dir:$PATH"
    fi
  done
done
export PATH

# bindgen (btls-sys's BoringSSL bindings) looks for libclang here.
if [ -z "${LIBCLANG_PATH:-}" ]; then
  libclang="$(llvm-config --libdir 2>/dev/null || true)"
  if [ -n "$libclang" ]; then
    export LIBCLANG_PATH="$libclang"
  fi
fi

missing=()
for tool in cargo-xwin clang-cl lld-link llvm-lib llvm-rc ninja nasm; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    missing+=("$tool")
  fi
done
if [ "${#missing[@]}" -gt 0 ]; then
  echo "missing cross-compilation tools: ${missing[*]}" >&2
  echo "install them: brew install llvm lld nasm ninja && cargo install cargo-xwin --locked" >&2
  exit 1
fi

target="${MDM_WINDOWS_TARGET:-x86_64-pc-windows-msvc}"
rustup target add "$target" >/dev/null 2>&1 || true

# gpui_renderer_d3d11 compiles its HLSL with fxc.exe on Windows only; the
# cross-build embeds the precompiled DXBC shaders shipped beside this script
# (tools/windows/shaders/README.md).
if [ -z "${GPUI_SHADERS_DIR:-}" ]; then
  export GPUI_SHADERS_DIR="$gpui_root/tools/windows/shaders"
fi

cd "$gpui_root"
echo "building the GPUI workspace for $target ($profile_dir)"
# shellcheck disable=SC2086 # profile_flag is empty for --debug
if [ "${#cargo_args[@]}" -gt 0 ]; then
  cargo xwin build --target "$target" --workspace --locked $profile_flag "${cargo_args[@]}"
else
  cargo xwin build --target "$target" --workspace --locked $profile_flag
fi

bin_dir="$gpui_root/target/$target/$profile_dir"
echo
echo "built in $bin_dir:"
for program in misterdownloadmanager misterdownloadmanager-cli misterdownloadmanager-mcp misterdownloadmanager-nmhost; do
  exe="$bin_dir/$program.exe"
  if [ -f "$exe" ]; then
    ls -lh "$exe" | awk '{print "  " $9 " (" $5 ")"}'
  fi
done
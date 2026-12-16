#!/bin/sh
# Copies the native library Cargo built into native/<os>-<arch>/, where Maven
# packs it into the jar (NativeLoader looks there at run time).
#
#   sh copy-native.sh [debug|release] [target-triple]
#
# Without a target triple: the host's build in target/<profile>/.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
profile=${1:-debug}
target=${2:-}

if [ -n "$target" ]; then
  triple=${target%%.2.*}  # x86_64-unknown-linux-gnu.2.17 (zigbuild) → x86_64-unknown-linux-gnu
  dir="${CARGO_TARGET_DIR:-$root/target}/$triple/$profile"
else
  triple=$(rustc -vV | sed -n 's/^host: //p')
  dir="${CARGO_TARGET_DIR:-$root/target}/$profile"
fi

case "$triple" in
  x86_64-*) arch=x86_64 ;;
  aarch64-*) arch=aarch64 ;;
  *) echo "unsupported architecture: $triple" >&2; exit 1 ;;
esac
case "$triple" in
  *-linux-*) os=linux; file=libbloomcast_java.so ;;
  *-apple-*) os=macos; file=libbloomcast_java.dylib ;;
  *-windows-*) os=windows; file=bloomcast_java.dll ;;
  *) echo "unsupported system: $triple" >&2; exit 1 ;;
esac

mkdir -p "$here/native/$os-$arch"
cp "$dir/$file" "$here/native/$os-$arch/$file"
echo "native/$os-$arch/$file"

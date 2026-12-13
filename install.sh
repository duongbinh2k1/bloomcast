#!/bin/sh
# Install the bloomcast CLI and server from a GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/duongbinh2k1/bloomcast/main/install.sh | sh
#
# Environment:
#   BLOOMCAST_VERSION   release tag to install (default: the latest release)
#   BLOOMCAST_INSTALL   directory to install into (default: ~/.local/bin)
#
# The archive is checked against the release's SHA256SUMS before anything
# is installed. To also check the signature of SHA256SUMS, see the comment
# at the top of .github/workflows/release.yml. On Windows, download the
# .zip from the release page instead.
set -eu

repo="duongbinh2k1/bloomcast"
dest="${BLOOMCAST_INSTALL:-$HOME/.local/bin}"

fail() { echo "install.sh: $*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || fail "needs $1"; }

need curl
need tar
need uname

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=darwin ;;
  *) fail "no release for $(uname -s); build from source (see README)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=amd64 ;;
  arm64 | aarch64) arch=arm64 ;;
  *) fail "no release for $(uname -m); build from source (see README)" ;;
esac

version="${BLOOMCAST_VERSION:-}"
if [ -z "$version" ]; then
  # The latest release redirects to /releases/tag/<tag>.
  url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest") ||
    fail "could not reach GitHub"
  version="${url##*/}"
  case "$version" in
    v*) ;;
    *) fail "no release published yet; build from source (see README)" ;;
  esac
fi

name="bloomcast_${version}_${os}_${arch}"
# BLOOMCAST_DOWNLOAD_BASE points at a mirror (or a local server in tests).
base="${BLOOMCAST_DOWNLOAD_BASE:-https://github.com/$repo/releases/download}/$version"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "Downloading $name.tar.gz ($version)"
curl -fsSL -o "$tmp/$name.tar.gz" "$base/$name.tar.gz" || fail "download failed: $base/$name.tar.gz"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS" || fail "download failed: $base/SHA256SUMS"

want=$(awk -v f="$name.tar.gz" '$2 == f {print $1}' "$tmp/SHA256SUMS")
[ -n "$want" ] || fail "SHA256SUMS has no entry for $name.tar.gz"
if command -v sha256sum >/dev/null 2>&1; then
  got=$(sha256sum "$tmp/$name.tar.gz" | awk '{print $1}')
else
  need shasum
  got=$(shasum -a 256 "$tmp/$name.tar.gz" | awk '{print $1}')
fi
[ "$got" = "$want" ] || fail "checksum mismatch for $name.tar.gz"

tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
mkdir -p "$dest"
for bin in bloomcast bloomcast-server; do
  [ -f "$tmp/$name/$bin" ] || continue
  install -m 0755 "$tmp/$name/$bin" "$dest/$bin" 2>/dev/null ||
    { cp "$tmp/$name/$bin" "$dest/$bin" && chmod 0755 "$dest/$bin"; }
  echo "Installed $dest/$bin"
done

case ":$PATH:" in
  *":$dest:"*) ;;
  *) echo "Add $dest to your PATH, for example: export PATH=\"$dest:\$PATH\"" ;;
esac
echo "Next: bloomcast lint your-template.docx"

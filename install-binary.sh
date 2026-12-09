#!/usr/bin/env bash
# Installs Search from a published release: no clone, no toolchain, no build.
#
#   curl -fsSL https://raw.githubusercontent.com/Fs1lyric/search-for-linux/master/install-binary.sh | bash
#
# Takes a tag as its first argument (or $SEARCH_TAG) to pin a version;
# otherwise the newest release.
set -euo pipefail

repo="${SEARCH_REPO:-Fs1lyric/search-for-linux}"
tag="${1:-${SEARCH_TAG:-}}"
arch="$(uname -m)"
[ "$arch" = "x86_64" ] || { echo "No build for $arch yet — build from source instead." >&2; exit 1; }

for need in curl tar; do
  command -v "$need" >/dev/null || { echo "$need is needed and isn't here." >&2; exit 1; }
done

api="https://api.github.com/repos/$repo/releases"
if [ -n "$tag" ]; then api="$api/tags/$tag"; else api="$api/latest"; fi
url="$(curl -fsSL "$api" \
  | grep -o '"browser_download_url": *"[^"]*'"$arch"'\.tar\.gz"' \
  | head -1 | sed 's/.*"https/https/')"
[ -n "$url" ] || { echo "No ${arch} tarball in that release." >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
echo "Fetching $url"
curl -fsSL "$url" -o "$work/search.tar.gz"
mkdir -p "$work/x"
tar -xzf "$work/search.tar.gz" -C "$work/x"
dir="$(find "$work/x" -maxdepth 2 -name install.sh -printf '%h\n' | head -1)"
[ -n "$dir" ] || { echo "That tarball has no install.sh." >&2; exit 1; }
bash "$dir/install.sh"

#!/usr/bin/env bash
set -euo pipefail

prefix="${ARA_PREFIX:-/usr/local/bin}"
mirror="${ARA_MIRROR:-https://ghfast.top/https://github.com/srf-27/Ara/releases/latest/download}"
asset="${ARA_ASSET:-ara-x86_64-unknown-linux-musl.tar.gz}"
role=ara
if [ "${1:-}" = "--server" ]; then
  role=ara-server
  shift
fi
src="${1:-}"

if [ -d "$src" ]; then
  dir="$src"
else
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  if [ -f "$src" ]; then
    archive="$src"
  else
    archive="$tmp/$asset"
    curl -fL --retry 2 -o "$archive" "$mirror/$asset"
  fi
  tar -xzf "$archive" -C "$tmp"
  dir="$tmp/ara"
fi

[ -f "$dir/$role" ] || { echo "$role binary missing in $dir" >&2; exit 1; }
mkdir -p "$prefix"
install -m 755 "$dir/$role" "$prefix/$role"
"$prefix/$role" --help >/dev/null
echo "installed $prefix/$role"

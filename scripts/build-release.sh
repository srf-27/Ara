#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
target_dir="${CARGO_TARGET_DIR:-target}"

if [ "${1:-}" = "--musl" ]; then
  cargo build --release --locked -p ara -p ara-server --target x86_64-unknown-linux-musl
  plat="x86_64-unknown-linux-musl"
  bin_dir="$target_dir/x86_64-unknown-linux-musl/release"
  files=("ara" "ara-server")
else
  plat="$(rustc -vV | sed -n 's/^host: //p')"
  bin_dir="$target_dir/release"
  case "$plat" in
    *-pc-windows-msvc)
      cargo build --release --locked --workspace
      files=("ara.exe" "ara-gui.exe" "ara-server.exe")
      ;;
    *-linux-*)
      cargo build --release --locked -p ara -p ara-server
      files=("ara" "ara-server")
      ;;
    *) echo "unsupported release target: $plat" >&2; exit 1 ;;
  esac
fi

out="$root/target/dist/ara"
rm -rf "$out"
mkdir -p "$out"
for f in "${files[@]}"; do cp "$bin_dir/$f" "$out/"; done
cp ara.toml.example "$out/"
cp docs/packaging.md "$out/README.md"
if [[ "$plat" == *-pc-windows-msvc ]]; then cp ara/vendor/wintun.dll "$out/"; fi
tar -czf "$root/target/dist/ara-$plat.tar.gz" -C "$root/target/dist" ara
echo "$root/target/dist/ara-$plat.tar.gz"

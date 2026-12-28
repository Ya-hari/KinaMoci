#!/usr/bin/env bash
# nfpm(MIT。.deb と .rpm を作る道具)を取得して、照合する。配布物には入らない。
# 使い方: scripts/linux/get-nfpm.sh <置き場所>     <置き場所>/nfpm ができる
set -euo pipefail
dir=${1:?使い方: get-nfpm.sh <置き場所>}
# 版を替えるときは、ハッシュも一緒に直す
version=2.49.2
sha256=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15

mkdir -p "$dir"
archive="$dir/nfpm.tar.gz"
curl -fsSL --retry 5 --retry-all-errors -o "$archive" \
    "https://github.com/goreleaser/nfpm/releases/download/v$version/nfpm_${version}_Linux_x86_64.tar.gz"
echo "$sha256  $archive" | sha256sum --check --strict - >&2
tar -xzf "$archive" -C "$dir" nfpm
rm "$archive"

#!/usr/bin/env bash
# モデルのリリース(voice-v1 など)に載せるファイルを集め、大きさとハッシュを確かめる。
# 使い方: bash scripts/release/fetch-model.sh crates/kinamoci-update/models/voice-v1.json <出力先>
# 一覧の source は、https:// の URL か、このリポジトリの中のパス。jq が要る。説明は docs/dev/release.md。
set -euo pipefail
list=$1
out=$2
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$out"
jq -r '.files[] | [.name, .size, .sha256, .source] | @tsv' "$list" | tr -d '\r' |
    while IFS=$'\t' read -r name size sha256 source; do
        [[ $name =~ ^[A-Za-z0-9_-][A-Za-z0-9._-]*$ ]] || { echo "使えない名前: $name" >&2; exit 1; }
        case $source in
            https://*) curl -fsSL --retry 3 --proto '=https' -o "$out/$name" "$source" ;;
            *://* | /* | *..*) echo "使えない取得元: $source" >&2; exit 1 ;;
            *) cp "$root/$source" "$out/$name" ;;
        esac
        [ "$(wc -c < "$out/$name" | tr -d ' ')" = "$size" ] || { echo "大きさが違う: $name" >&2; exit 1; }
        echo "$sha256 *$out/$name" | sha256sum -c -
    done

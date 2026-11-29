#!/usr/bin/env bash
# Mozc の辞書(src/data/dictionary_oss)を取得する。
#
# 使い方: scripts/fetch/mozc.sh [出力先]
#   出力先の既定は work/sources/mozc
#
# 取得するバージョンは sources.toml の [sources.mozc] の revision、
# 取得するファイルとその sha256 は scripts/fetch/mozc.sha256 にある。
# すでに取得済みで sha256 が合うファイルは、取得し直さない。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/mozc}"
sums="$root/scripts/fetch/mozc.sha256"

# sources.toml の [sources.mozc] から revision を取り出す
revision="$(awk '
  /^\[/ { in_mozc = ($0 == "[sources.mozc]") }
  in_mozc && /^revision *=/ { split($0, parts, "\""); print parts[2]; exit }
' "$root/sources.toml")"
if [ -z "$revision" ]; then
  echo "sources.toml に [sources.mozc] の revision がありません" >&2
  exit 1
fi

# macOS には sha256sum がないので shasum を使う
if command -v sha256sum >/dev/null 2>&1; then
  # パスに「\」が入っていると sha256sum は行の先頭に「\」を付けるので、取り除く
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

echo "Mozc $revision を $out に取得します"
mkdir -p "$out"
failed=0
while read -r expected path; do
  [ -z "$path" ] && continue
  file="$out/$path"
  if [ -f "$file" ] && [ "$(sha256 "$file")" = "$expected" ]; then
    echo "  取得済み  $path"
    continue
  fi
  mkdir -p "$(dirname "$file")"
  curl -fsSL --retry 3 -o "$file.part" \
    "https://raw.githubusercontent.com/google/mozc/$revision/$path"
  actual="$(sha256 "$file.part")"
  if [ "$actual" != "$expected" ]; then
    echo "  sha256 が違います  $path ($actual)" >&2
    rm -f "$file.part"
    failed=1
    continue
  fi
  mv "$file.part" "$file"
  echo "  取得      $path"
done < "$sums"

if [ "$failed" -ne 0 ]; then
  echo "取得に失敗したファイルがあります" >&2
  exit 1
fi
echo "完了"

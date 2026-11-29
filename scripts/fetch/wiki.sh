#!/usr/bin/env bash
# Wikipedia(日本語版)の CirrusSearch のダンプ(content、約 12GB)を取得する。
# 大きいので、Linux の VM で取得する想定。途中で止まっても、もう一度実行すると続きから取得する。
#
# 使い方: scripts/fetch/wiki.sh [出力先]
#   出力先の既定は work/sources/wiki
#
# 取得する版は sources.toml の [sources.wikipedia-ja] の revision(ダンプの日付)、
# ファイルとその sha256 は scripts/fetch/wiki.sha256 にある。
# Wikipedia の文章は CC BY-SA 4.0。ここから作るもの(コーパス・n-gram・評価セット)も CC BY-SA として扱い、
# リポジトリには入れない。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/wiki}"
sums="$root/scripts/fetch/wiki.sha256"

revision="$(awk '
  /^\[/ { in_section = ($0 == "[sources.wikipedia-ja]") }
  in_section && /^revision *=/ { split($0, parts, "\""); print parts[2]; exit }
' "$root/sources.toml")"
if [ -z "$revision" ]; then
  echo "sources.toml に [sources.wikipedia-ja] の revision がありません" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

echo "Wikipedia(日本語版)$revision の CirrusSearch のダンプを $out に取得します"
mkdir -p "$out"
failed=0
while read -r expected path; do
  [ -z "$path" ] && continue
  file="$out/$path"
  if [ -f "$file" ] && [ "$(sha256 "$file")" = "$expected" ]; then
    echo "  取得済み  $path"
    continue
  fi
  # -C - で、途中まで取得した .part の続きから取得する
  curl -fsS -C - --retry 5 -o "$file.part" \
    "https://dumps.wikimedia.org/other/cirrussearch/$revision/$path"
  actual="$(sha256 "$file.part")"
  if [ "$actual" != "$expected" ]; then
    echo "  sha256 が違います  $path ($actual)。$file.part を消してから、もう一度実行してください" >&2
    failed=1
    continue
  fi
  mv "$file.part" "$file"
  echo "  取得      $path"
done < "$sums"

if [ "$failed" -ne 0 ]; then
  exit 1
fi
echo "完了"

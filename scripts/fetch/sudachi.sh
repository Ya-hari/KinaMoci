#!/usr/bin/env bash
# SudachiDict の元データ(small_lex・core_lex)と、同義語辞書(synonyms.txt)と、同梱が必要な文書を取得する。
#
# 使い方: scripts/fetch/sudachi.sh [出力先]
#   出力先の既定は work/sources/sudachi
#
# 取得するバージョンは sources.toml の [sources.sudachi] の revision(元データの日付)と
# notices_revision(LEGAL・LICENSE-2.0.txt・synonyms.txt を取る SudachiDict のコミット)、
# 取得するファイルとその sha256 は scripts/fetch/sudachi.sha256 にある。
# すでに取得済みで sha256 が合うファイルは、取得し直さない。
# zip は展開して small_lex.csv・core_lex.csv にする(unzip がなければ python3 を使う)。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/sudachi}"
sums="$root/scripts/fetch/sudachi.sha256"

# sources.toml の [sources.sudachi] から、キーの値を取り出す
value() {
  awk -v key="$1" '
    /^\[/ { in_section = ($0 == "[sources.sudachi]") }
    in_section && $0 ~ "^" key " *=" { split($0, parts, "\""); print parts[2]; exit }
  ' "$root/sources.toml"
}
revision="$(value revision)"
notices_revision="$(value notices_revision)"
if [ -z "$revision" ] || [ -z "$notices_revision" ]; then
  echo "sources.toml の [sources.sudachi] に revision か notices_revision がありません" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

url_of() {
  case "$1" in
    synonyms.txt) echo "https://raw.githubusercontent.com/WorksApplications/SudachiDict/$notices_revision/src/main/text/$1" ;;
    *.zip) echo "https://sudachi.s3.ap-northeast-1.amazonaws.com/sudachidict-raw/$revision/$1" ;;
    *) echo "https://raw.githubusercontent.com/WorksApplications/SudachiDict/$notices_revision/$1" ;;
  esac
}

echo "SudachiDict $revision を $out に取得します"
mkdir -p "$out"
failed=0
while read -r expected path; do
  [ -z "$path" ] && continue
  file="$out/$path"
  if [ -f "$file" ] && [ "$(sha256 "$file")" = "$expected" ]; then
    echo "  取得済み  $path"
    continue
  fi
  curl -fsSL --retry 3 -o "$file.part" "$(url_of "$path")"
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

# zip を展開する(展開した CSV が zip より古いか、ないときだけ)
for zip in "$out"/*.zip; do
  csv="${zip%.zip}.csv"
  if [ -f "$csv" ] && [ "$csv" -nt "$zip" ]; then
    continue
  fi
  echo "  展開      $(basename "$zip")"
  if command -v unzip >/dev/null 2>&1; then
    unzip -o -q "$zip" -d "$out"
  else
    python3 -m zipfile -e "$zip" "$out"
  fi
  touch "$csv"
done
echo "完了"

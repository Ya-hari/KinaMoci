#!/usr/bin/env bash
# 法令用語日英標準対訳辞書(法務省、日本法令外国語訳データベースシステム)の CSV を取得する。
#
# 使い方: scripts/fetch/law-terms.sh [出力先]
#   出力先の既定は work/sources/law-terms
#
# 使うのは見出しの語とよみだけ(scripts/packs/fields.py)。版は sources.toml の revision、sha256 は law-terms.sha256。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/law-terms}"
version=19.0
site="https://www.japaneselawtranslation.go.jp/ja"
page="$site/dicts/download"

mkdir -p "$out"
file="$out/law-terms.csv"
expected="$(awk '{print $1}' "$root/scripts/fetch/law-terms.sha256")"
if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi
if [ -f "$file" ] && [ "$(sha256 "$file")" = "$expected" ]; then
  echo "  取得済み  law-terms.csv"
  exit 0
fi

# サイトの入口から順に開く(ダウンロードのページだけを開くと、案内のページに飛ばされる)。
# フォームは、開いたときの Cookie と、ページの中の値を一緒に送る
jar="$(mktemp)"
trap 'rm -f "$jar" "$file.part"' EXIT
get() { curl -fsSL --retry 3 --max-time 60 -A "Mozilla/5.0" -b "$jar" -c "$jar" "$@"; }
get -o /dev/null "$site"
token="$(get -e "$site" "$page" | sed -n 's/.*_csrfToken"[^>]*value="\([^"]*\)".*/\1/p' | head -n 1)"
[ -n "$token" ] || { echo "ダウンロードのページの形が変わっています: $page" >&2; exit 1; }
get -e "$page" --data-urlencode "_csrfToken=$token" -d "version=$version" -d ftype=4 -o "$file.part" "$page"
actual="$(sha256 "$file.part")"
if [ "$actual" != "$expected" ]; then
  echo "sha256 が違います($actual)" >&2
  exit 1
fi
mv "$file.part" "$file"
echo "  取得      law-terms.csv"

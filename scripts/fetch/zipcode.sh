#!/usr/bin/env bash
# 日本郵便の郵便番号データ(UTF-8 版の全国一括。utf_ken_all.zip)を取得する。
#
# 使い方: scripts/fetch/zipcode.sh [出力先]
#   出力先の既定は work/sources/zipcode
#
# できるもの:
#   utf_ken_all.csv  郵便番号データ(zip から取り出したもの)
#   NOTICE.txt       ライセンスの文(readme から取り出した文と、入手先・取得した日)。辞書パックの META に同梱する
#
# このデータは毎月更新され、古い版は配られない。そのため、sha256(scripts/fetch/zipcode.sha256)は、
# sources.toml の revision(取得した日)に取得した版のもの。版が変わっていたら、エラーにして止める。
# 新しい版を使うときは ZIPCODE_UPDATE=1 を付けて動かし、sha256 と sources.toml の revision を直すこと。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/zipcode}"
sums="$root/scripts/fetch/zipcode.sha256"
base="https://www.post.japanpost.jp/service/search/zipcode/download"

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

mkdir -p "$out"
zip="$out/utf_ken_all.zip"
expected="$(awk '{print $1}' "$sums")"
if [ -f "$zip" ] && [ "$(sha256 "$zip")" = "$expected" ]; then
  echo "  取得済み  utf_ken_all.zip"
else
  curl -fsSL --retry 3 -A "Mozilla/5.0" -o "$zip.part" "$base/utf/zip/utf_ken_all.zip"
  actual="$(sha256 "$zip.part")"
  if [ "$actual" != "$expected" ] && [ "${ZIPCODE_UPDATE:-0}" != 1 ]; then
    echo "sha256 が違います($actual)。データが更新されています。新しい版を使うなら、ZIPCODE_UPDATE=1 を付けて動かし、" >&2
    echo "scripts/fetch/zipcode.sha256 と sources.toml の revision を直してください" >&2
    rm -f "$zip.part"
    exit 1
  fi
  mv "$zip.part" "$zip"
  [ "$actual" = "$expected" ] || echo "$actual  utf_ken_all.zip" > "$sums"
  echo "  取得      utf_ken_all.zip"
fi

# zip から取り出す(unzip がなければ python3)
if command -v unzip >/dev/null 2>&1; then
  unzip -o -q "$zip" utf_ken_all.csv -d "$out"
else
  python3 -m zipfile -e "$zip" "$out"
fi

# ライセンスの文を、readme から取り出す
readme="$(curl -fsSL --retry 3 -A "Mozilla/5.0" "$base/readme.html")"
statement="$(printf '%s' "$readme" | grep -o '郵便番号データに限っては[^<]*' | head -n 1 || true)"
if [ -z "$statement" ]; then
  echo "readme に、郵便番号データのライセンスの文が見つかりません。ライセンスの条件が変わっていないか、確かめてください" >&2
  exit 1
fi
{
  echo "日本郵便株式会社 郵便番号データ(UTF-8 版 全国一括)"
  echo "入手先: $base/utf-zip.html"
  echo "ライセンスの説明: $base/readme.html (「使用・再配布・移植・改良について」)"
  echo
  echo "$statement"
} > "$out/NOTICE.txt"
echo "完了"

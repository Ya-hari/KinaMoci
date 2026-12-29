#!/usr/bin/env bash
# Wiktionary のダンプ(pages-articles)を、決まった版で取得する。
#
# 使い方: scripts/fetch/wiktionary.sh ja|en [出力先]
#   出力先の既定は work/sources/wiktionary。大きさは、日本語版が約 97 MB、英語版が約 1.7 GB
#
# 版は sources.toml の wiktionary-ja・wiktionary-en の revision(ダンプの日付)。sha256 は scripts/fetch/wiktionary.sha256。
# 古いダンプは、数か月で配布元から消える。新しい版にするときは、revision を直し、WIKTIONARY_UPDATE=1 を付けて動かす。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
edition="${1:-}"
case "$edition" in ja | en) ;; *) echo "使い方: $0 ja|en [出力先]" >&2; exit 2 ;; esac
out="${2:-$root/work/sources/wiktionary}"
sums="$root/scripts/fetch/wiktionary.sha256"
revision="$(sed -n "/^\[sources.wiktionary-$edition\]/,/^license/s/^revision = \"\([0-9]\{8\}\)\".*/\1/p" "$root/sources.toml")"
[ -n "$revision" ] || { echo "sources.toml の [sources.wiktionary-$edition] に revision(8 桁の日付)がありません" >&2; exit 1; }
name="${edition}wiktionary-$revision-pages-articles.xml.bz2"

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

mkdir -p "$out"
expected="$(awk -v n="$name" '$2 == n {print $1}' "$sums" 2>/dev/null || true)"
if [ -n "$expected" ] && [ -f "$out/$name" ] && [ "$(sha256 "$out/$name")" = "$expected" ]; then
  echo "  取得済み  $name"
  exit 0
fi
curl -fL --retry 3 -C - -o "$out/$name.part" "https://dumps.wikimedia.org/${edition}wiktionary/$revision/$name"
actual="$(sha256 "$out/$name.part")"
if [ "$actual" != "$expected" ]; then
  if [ "${WIKTIONARY_UPDATE:-0}" != 1 ]; then
    rm -f "$out/$name.part"
    echo "sha256 が違います($actual): $name" >&2
    exit 1
  fi
  { grep -v " ${edition}wiktionary-" "$sums" 2>/dev/null || true; echo "$actual  $name"; } | sort -k2 > "$sums.part"
  mv "$sums.part" "$sums"
fi
mv "$out/$name.part" "$out/$name"
echo "  取得      $name"

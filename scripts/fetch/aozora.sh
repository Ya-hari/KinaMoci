#!/usr/bin/env bash
# 青空文庫の本文(テキスト版だけを集めた GitHub の写し)と、作品の一覧(CSV)を取得する。
# 本文は全部で 900MB ほど。Linux の VM で取得する想定。
#
# 使い方: scripts/fetch/aozora.sh [出力先]
#   出力先の既定は work/sources/aozora
#
# できるもの:
#   text/                                    本文(aozorahack/aozorabunko_text。Shift_JIS)
#   list_person_all_extended_utf8.csv        作品の一覧(青空文庫が配っているもの)
#
# - 本文の版は、sources.toml の [sources.aozora] の revision(コミットの SHA)で固定する。git が、中身と SHA が合うことを確かめる
# - 作品の一覧は、公式サイトに最新のものしかない。scripts/fetch/aozora.sha256 と比べ、違えばエラーにする。
#   新しい一覧を使うときは、AOZORA_UPDATE=1 を付けて動かして、sha256 を直す(表が変わるので、測り直すこと)
# - どちらも、リポジトリには入れない
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/aozora}"
sums="$root/scripts/fetch/aozora.sha256"
name="list_person_all_extended_utf8"
revision="$(sed -n '/^\[sources.aozora\]/,/^\[/{s/^revision = "\([0-9a-f]\{40\}\)".*/\1/p;}' "$root/sources.toml" | head -n 1)"
if [ -z "$revision" ]; then
  echo "sources.toml の [sources.aozora] に revision(40 桁のコミット)がありません" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

mkdir -p "$out"
curl -fsSL --retry 3 -o "$out/$name.zip" "https://www.aozora.gr.jp/index_pages/$name.zip"
actual="$(sha256 "$out/$name.zip")"
if [ "$actual" != "$(awk '{print $1}' "$sums")" ]; then
  if [ "${AOZORA_UPDATE:-0}" = 1 ]; then
    echo "$actual  $name.zip" > "$sums"
    echo "  sha256 を更新しました($actual)"
  else
    echo "作品の一覧の sha256 が違います($actual)。公式サイトの一覧が、新しくなっています。" >&2
    echo "新しい一覧を使うなら、AOZORA_UPDATE=1 を付けて動かしてください" >&2
    exit 1
  fi
fi
unzip -oq "$out/$name.zip" -d "$out"

# 本文。決まったコミットだけを取る(履歴は取らない)
text="$out/text"
[ -d "$text/.git" ] || git init -q "$text"
if [ "$(git -C "$text" rev-parse -q --verify HEAD || true)" != "$revision" ]; then
  git -C "$text" fetch -q --depth 1 https://github.com/aozorahack/aozorabunko_text.git "$revision"
  git -C "$text" checkout -q --detach "$revision"
fi
echo "完了($(git -C "$text" rev-parse HEAD))"

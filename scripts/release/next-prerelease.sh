#!/usr/bin/env bash
# 次の先行版の名前(0.6.0-alpha.1 など)を決めて、標準出力に書く。
# 使い方: next-prerelease.sh <alpha|rc> <次の正式な版(0.6.0)> < 今あるタグの一覧(1 行に 1 つ)
#
# - 末尾の数は、同じ種類のいちばん大きい数 + 1(数を数えるのではないので、途中を消しても重ならない)
# - もう出した正式な版や、それより古い版の先行版は作らない(更新の確かめで、古い版として扱われる)
# - rc を出したあとの alpha も作らない(alpha < rc なので、rc を入れた人に知らせられない)。前に使っていた beta のあとも同じ
set -euo pipefail
channel=${1:?使い方: next-prerelease.sh <alpha|rc> <版> < タグの一覧}
base=${2:?使い方: next-prerelease.sh <alpha|rc> <版> < タグの一覧}
tags=$(tr -d '\r')

die() { echo "::error::$1" >&2; exit 1; }
[[ "$channel" =~ ^(alpha|rc)$ ]] || die "通道は alpha か rc です: $channel"
[[ "$base" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || die "版は 0.6.0 の形で指定してください: $base"

# 正式な版のうち、いちばん新しいもの
latest=$(sed -nE 's/^v([0-9]+\.[0-9]+\.[0-9]+)$/\1/p' <<<"$tags" | sort -V | tail -n 1)
if [ -n "$latest" ] && [ "$(printf '%s\n%s\n' "$latest" "$base" | sort -V | tail -n 1)" = "$latest" ]; then
    die "$base は、もう出した正式な版($latest)より新しくありません"
fi

escaped=${base//./\\.}
last() { sed -nE "s/^v$escaped-$1\.([0-9]+)\$/\1/p" <<<"$tags" | sort -n | tail -n 1; }
if [ "$channel" = alpha ]; then
    for later in rc beta; do
        [ -z "$(last "$later")" ] || die "$base の $later をもう出しているので、alpha は出せません($later より古い版として扱われます)"
    done
fi
n=$(last "$channel")
echo "$base-$channel.$((10#${n:-0} + 1))"

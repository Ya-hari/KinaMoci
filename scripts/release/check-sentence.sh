#!/usr/bin/env bash
# PR の本文(標準入力)の、リリースの説明文に載る欄を確かめる。
# 使い方: check-sentence.sh '<PR の題>' < 本文
#
# - 「リリースに載せる一文」: 題が feat:・fix:・perf: の PR だけを見る。欄がないか空なら、失敗(1)
# - 「気をつけてほしいこと」: どの題の PR も見る(build-notes.sh が、どの題からも集めるため)。欄がないか空でもよい
# - どちらの欄も、載せないときは「なし」とだけ書く。「なし(…)」のように続けて書くと、
#   その文が説明文に載ってしまうので、失敗
# - 「気をつけてほしいこと」に、「マージすると」「次の版は」「この PR」のような、開発の話があれば、失敗。
#   使う人向けの説明文に載ってしまうため。「マージする人への注意」の欄(載らない)に書く
# 説明は docs/release-notes/README.md。
set -euo pipefail
title=${1?使い方: check-sentence.sh <題> < 本文}
here=$(cd "$(dirname "$0")" && pwd)

# 「なし」だけの行を印に替えておく(pr-section.sh は「なし」を空として扱い、空の欄と区別できないため)
mark='__KINAMOCI_NASHI__'
body=$(tr -d '\r' | sed -E "s/^[[:space:]]*(なし|なし。)[[:space:]]*$/$mark/")
fail=0

# 欄が「なし」で始まるのに、「なし」だけではない
check_nashi() { # 欄の名前 欄の中身
    if [ "$2" != "$mark" ] && grep -qE "^[[:space:]]*([-*] )?(特に)?(なし|$mark)" <<<"$2"; then
        echo "::error::「$1」に、「なし」のほかの文字があります。このままだと、説明文に載ります。載せないときは「なし」とだけ書いてください"
        fail=1
    fi
}

type=$(sed -nE 's/^([a-z]+)(\([^)]*\))?!?:.*/\1/p' <<<"$title")
case "$type" in
    feat | fix | perf)
        sentence=$("$here/pr-section.sh" 'リリースに載せる一文' <<<"$body")
        if [ -z "$sentence" ]; then
            echo "::error::「## リリースに載せる一文」の欄がないか、空です。使う人に向けて 1 行書いてください。載せないときは「なし」とだけ書きます(docs/release-notes/README.md)"
            fail=1
        fi
        check_nashi 'リリースに載せる一文' "$sentence"
        ;;
esac

caution=$("$here/pr-section.sh" '気をつけてほしいこと' <<<"$body")
check_nashi '気をつけてほしいこと' "$caution"

# 開発の話: マージ、次の版は、PR(「この PR」「PR #12」など。英単語の一部は除く)、feat: などの題の印
if found=$(grep -E '(マージ(する|した|して|の|前|後)|次の版は|(^|[^A-Za-z])PR([^A-Za-z]|$)|`(feat|fix|perf|docs|ci|chore|test|refactor)!?:)' <<<"$caution"); then
    echo "::error::「気をつけてほしいこと」に、開発の話があります。使う人向けの説明文に載るので、「マージする人への注意」の欄に移してください: $(head -n 1 <<<"$found")"
    fail=1
fi

exit "$fail"

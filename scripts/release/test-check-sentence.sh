#!/usr/bin/env bash
# check-sentence.sh のテスト。使い方: bash scripts/release/test-check-sentence.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
fail=0

body() { # 「リリースに載せる一文」の中身(と、「気をつけてほしいこと」の中身。省くと「なし」)から、PR の本文を作る
    printf '## 変えたこと\n\nいろいろ\n\n## リリースに載せる一文(使う人向け。載せないなら「なし」)\n\n<!-- 書き方 -->\n%s\n\n## 気をつけてほしいこと(この版で、使う人に知らせたい注意があるときだけ)\n\n%s\n\n## 確かめる\n\n- [ ] 外した\n' "$1" "${2-なし}"
}
check() { # 期待(ok/ng) 題 本文
    local want=$1 title=$2 text=$3 got
    if printf '%s' "$text" | bash "$here/check-sentence.sh" "$title" >/dev/null 2>&1; then got=ok; else got=ng; fi
    if [ "$got" != "$want" ]; then
        echo "NG: [$title] は $want のはずが $got"
        printf '%s\n---\n' "$text"
        fail=1
    fi
}

check ok 'fix: 直す' "$(body 'カタカナひらがなキーで日本語になるようにしました。')"
check ok 'feat(tsf): 足す' "$(body '- 新しい画面を足しました。')"
check ok 'fix: 直す' "$(body 'なし')"
check ok 'fix: 直す' "$(body 'なし。')"
check ok 'perf!: 速く' "$(body '  なし  ')"
check ng 'fix: 直す' "$(body '')"
check ng 'fix: 直す' "$(body '<!-- まだ -->')"
check ng 'feat: 足す' "$(body 'なし(使う人に見える変化は、あとの PR で書く)')"
check ng 'fix: 直す' '## 変えたこと

欄のない本文'
check ng 'fix: 直す' "$(body 'なし' | tr -d '\n' | sed 's/^/x/')"
# 「なし」のあとの行に続けて書いても、載ってしまう
check ng 'fix: 直す' "$(body $'なし\n\n(あとの PR で書く)')"
check ng 'fix: 直す' "$(body '特になし')"
# 「気をつけてほしいこと」を書けるのは、feat:・fix:・perf: だけ。どの題でも、空か「なし」ならよい
check ok 'fix: 直す' "$(body '直しました。' '開いているアプリは、開き直してください。')"
check ok 'fix: 直す' "$(body '直しました。' '')"
check ok 'docs: 文書' "$(body 'なし' 'なし。')"
check ng 'docs: 文書' "$(body 'なし' 'なし(この PR が、その注意を足すもの)')"
check ng 'docs: 文書' "$(body 'なし' '- なし')"
check ng 'chore: 片付け' "$(body 'なし' '特になし')"
check ng 'ci: 検査' "$(body 'なし' $'なし\n\n(あとで書く)')"
check ng 'fix: 直す' "$(body '直しました。' 'なし(あとで書く)')"
check ok 'feat(core)!: 足す' "$(body '足しました。' '- 前から使っている人も、オンになります。')"
check ok 'perf: 速く' "$(body '速くしました。' 'メモリが約 12 MB 増えます。')"
for t in 'docs: 文書' 'ci: 検査' 'chore: 片付け' 'chore(deps): 更新' 'test: 足す' 'refactor: 直す' '印のない題'; do
    check ng "$t" "$(body 'なし' '開いているアプリは、開き直してください。')"
done
check ng 'docs: 計画' "$(body 'なし' '- 計画の 9 章に、決めてほしいことが 5 つある')"
check ok 'ci: 検査' "$(body 'なし' '')"
check ok '印のない題' "$(body 'なし' 'なし')"
# 「気をつけてほしいこと」に、開発の話を書かない(使う人向けの説明文に載る)
check ng 'feat: 足す' "$(body '足しました。' '- `feat:` なので、マージすると次の版は 1.1.0 になる見込みです')"
check ng 'feat: 足す' "$(body '足しました。' $'- オフに戻しても、覚えた分は残ります\n- マージすると、版が上がります')"
check ng 'chore: 足す' "$(body 'なし' '次の版は 1.1.0 です。')"
check ng 'chore: 足す' "$(body 'なし' 'この PR には、設定のスイッチは入っていない。')"
check ng 'chore: 足す' "$(body 'なし' 'このPRだけでは、変化はありません。')"
check ng 'fix: 直す' "$(body '直しました。' 'マージの前に、鍵を入れてください。' | sed 's/$/\r/')"
check ok 'fix: 直す' "$(body '直しました。' 'PRIVACY.md を読んでください。次の版が出ると、通知でお知らせします。')"
# 「マージする人への注意」の欄と、ほかの欄には、書いてよい
check ok 'feat: 足す' "$(body '足しました。' 'なし')
## マージする人への注意(リリースの説明文には載りません)

- この PR をマージすると、次の版は 1.2.0 になる"
check ok 'feat: 足す' "$(body '足しました。' '<!-- マージすると…は、ここに書かない -->')"
# CRLF の本文
check ok 'fix: 直す' "$(body 'なし' | sed 's/$/\r/')"
check ok 'fix: 直す' "$(body '直しました。' | sed 's/$/\r/')"
# feat:・fix:・perf: でない題は、欄がなくても通す
check ok 'chore: 片付け' '本文だけ'
check ok 'docs: 文書' ''
check ok 'chore(deps): 依存の更新' ''
check ok 'chore(main): release 0.5.2' ''

if [ "$fail" -eq 0 ]; then echo "check-sentence.sh: OK"; fi
exit "$fail"

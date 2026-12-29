#!/usr/bin/env bash
# リリースの説明文の下書きを、標準出力に書く。GitHub には何も書き込まない。
#
# 使い方: scripts/release/build-notes.sh <版(0.4.1 など)> [前のタグ]
#   前のタグを省くと、最新の正式なリリースのタグ。
#
# 元(説明は docs/release-notes/README.md):
#   - 紹介文 … 環境変数 NOTES_INTRO(リリース PR への、持ち主の <!-- kinamoci-notes:intro --> のコメント。
#       release-notes.yml が渡す)。空なら入れない
#   - 新しいもの・直したもの … 前のタグからこの版までにマージされた PR の、「リリースに載せる一文」の欄
#       題が feat: なら「新しいもの」、fix:・perf: なら「直したもの」。欄が空か「なし」なら載せない
#       (feat:・fix: で欄が空のときは、警告を出す)
#   - 気をつけてください … docs/release-notes/cautions.md と、feat:・fix:・perf: の PR の「気をつけてほしいこと」の欄
#   - この版に関わった人 … scripts/release/contributors.sh
#   - 入れ方・変更の一覧 … docs/release-notes/install.md({{version}} を版に替える)
# 警告は、標準エラーに「::warning::」で出す(GitHub Actions の警告になる)。
set -euo pipefail

version=${1:?使い方: build-notes.sh <版> [前のタグ]}
previous=${2:-}
here=$(cd "$(dirname "$0")" && pwd)
notes_dir="$here/../../docs/release-notes"
tag="v$version"

if [ -z "$previous" ]; then
    previous=$(gh release list --exclude-pre-releases --exclude-drafts --limit 1 --json tagName --jq '.[0].tagName')
fi

# 前のタグから、main の先頭(またはこのタグ)までにマージされた PR の番号
args=(-f "tag_name=$tag")
[ -n "$previous" ] && args+=(-f "previous_tag_name=$previous")
gh api "repos/{owner}/{repo}/git/ref/tags/$tag" >/dev/null 2>&1 || args+=(-f target_commitish=main)
generated=$(gh api repos/{owner}/{repo}/releases/generate-notes "${args[@]}" --jq .body | tr -d '\r')
numbers=$(sed -nE 's#^\* .* by @[^ ]+ in https://github\.com/[^ ]+/pull/([0-9]+)$#\1#p' <<<"$generated" | sort -n)

# 欄の中身(標準入力)を、箇条書きにする。はじめから箇条書きなら、そのまま。
# そうでなければ、1 行目に「- 」を付け、2 行目以降を字下げする
as_items() {
    awk 'NR == 1 { list = ($0 ~ /^- /); if (list) print; else print "- " $0; next }
        { if (list || $0 ~ /^[ \t]*$/) print; else print "  " $0 }'
}

new=''
fixed=''
extra=''
for n in $numbers; do
    # 題・作者がボットか・本文を、別々に取る(jq は使わない。gh の --jq を使う)
    title=$(gh pr view "$n" --json title --jq .title)
    # リリース PR・ボットの PR は載せない
    if [ "$(gh pr view "$n" --json author --jq .author.is_bot)" = true ]; then continue; fi
    if grep -qE '^chore\(main\): release' <<<"$title"; then continue; fi
    type=$(sed -nE 's/^([a-z]+)(\([^)]*\))?!?:.*/\1/p' <<<"$title")
    body=$(gh pr view "$n" --json body --jq '.body // ""')

    sentence=$("$here/pr-section.sh" 'リリースに載せる一文' <<<"$body" || true)
    caution=$("$here/pr-section.sh" '気をつけてほしいこと' <<<"$body" || true)

    case "$type" in
        feat | fix | perf)
            if [ -z "$sentence" ]; then
                echo "::warning::#$n($title)に、「リリースに載せる一文」がありません。説明文に載りません" >&2
            else
                item=$(as_items <<<"$sentence")
                if [ "$type" = feat ]; then new+="$item"$'\n'; else fixed+="$item"$'\n'; fi
            fi
            ;;
        *)
            if [ -n "$sentence" ]; then
                echo "::notice::#$n($title)は $type: なので、「リリースに載せる一文」は使いません" >&2
            fi
            # 検査(check-sentence.sh)をすり抜けても、開発の話を使う人向けの説明文に載せない
            if [ -n "$caution" ]; then
                echo "::warning::#$n($title)は feat:・fix:・perf: ではないので、「気をつけてほしいこと」を載せません" >&2
                caution=''
            fi
            ;;
    esac
    if [ -n "$caution" ]; then
        item=$(as_items <<<"$caution")
        extra+="$item"$'\n'
    fi
done

echo "# KinaMoci $version"
echo
intro=$(printf '%s' "${NOTES_INTRO:-}" | tr -d '\r' | sed -e '/./,$!d' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}')
if [ -n "$intro" ]; then
    printf '%s\n\n' "$intro"
fi
if [ -n "$new" ]; then
    echo '## 新しいもの'
    echo
    printf '%s\n' "${new%$'\n'}"
    echo
fi
if [ -n "$fixed" ]; then
    echo '## 直したもの'
    echo
    printf '%s\n' "${fixed%$'\n'}"
    echo
fi
if [ -z "$new" ] && [ -z "$fixed" ]; then
    echo "::warning::「新しいもの」「直したもの」に載せる文が、1 つもありません" >&2
fi
echo '## 気をつけてください'
echo
if [ -n "$extra" ]; then
    printf '%s\n' "${extra%$'\n'}"
fi
tr -d '\r' < "$notes_dir/cautions.md" | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
echo
"$here/contributors.sh" "$tag" "$previous" || echo "::warning::関わった人を調べられませんでした" >&2
echo
sed "s/{{version}}/$version/g" "$notes_dir/install.md" | tr -d '\r'

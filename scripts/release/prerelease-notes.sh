#!/usr/bin/env bash
# 先行版(Alpha・RC)の説明文を、標準出力に書く。GitHub には何も書き込まない。
# 使い方: prerelease-notes.sh <版(0.6.0-alpha.1 など)>     リポジトリのルートで、タグを含めて取得した状態で実行する
#
# - rc: 正式な版と同じ作り方(build-notes.sh。前の正式な版からの、PR の「リリースに載せる一文」)
# - alpha: 前のタグ(先行版も含む)からのコミットの題の一覧
# 先頭に、rc は「正式版の候補です」、alpha は「先行版です」の注意を入れる。説明は docs/dev/release.md。
set -euo pipefail
version=${1:?使い方: prerelease-notes.sh <版>}
here=$(cd "$(dirname "$0")" && pwd)
notes_dir="$here/../../docs/release-notes"

notice() { # 太字の文 続きの文
    echo "> **$1** $2ふだん使うときは、[最新の正式な版](https://github.com/Ya-hari/KinaMoci-ime/releases/latest)を選んでください。正式な版に戻すときは、その \`setup.exe\` を上書きで入れます。"
}

case "$version" in
    *-rc.*)
        notes=$("$here/build-notes.sh" "$version")
        head -n 1 <<<"$notes"
        echo
        notice 'これは正式版の候補(RC)です。' '機能はそろっていて、正式な版にする前の、最後の確かめをしています。重い不具合が見つかれば、直した候補をもう一度出します。'
        tail -n +2 <<<"$notes"
        ;;
    *-alpha.*)
        previous=$(git describe --tags --abbrev=0 --match 'v[0-9]*')
        echo "# KinaMoci $version"
        echo
        notice 'これは先行版(Alpha)です。' '開発の途中の版で、まだ十分に確かめていません。'
        echo
        echo "## $previous からの変更"
        echo
        # 開発者向けの題のまま。「@名前」は、その人に知らせが行かないように替える
        changes=$(git log --format='- %s' "$previous..HEAD" | sed -e '/^- chore(main): release /d' -e 's/@/(at)/g')
        echo "${changes:-変更はありません。}"
        echo
        echo '## 気をつけてください'
        echo
        tr -d '\r' < "$notes_dir/cautions.md"
        echo
        sed "s/{{version}}/$version/g" "$notes_dir/install.md" | tr -d '\r'
        ;;
    *)
        echo "::error::先行版の名前ではありません: $version" >&2
        exit 1
        ;;
esac

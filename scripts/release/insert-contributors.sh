#!/usr/bin/env bash
# リリースの説明文に、「この版に関わった人」の節を差し込んで、標準出力に書く(GitHub には何も書き込まない)。
#
# 使い方: scripts/release/insert-contributors.sh <説明文のファイル> <節のファイル>
#   - 説明文に、すでにその節があれば、何も変えずに出す(何度回しても同じ)
#   - コード署名の方針のリンク(区切り線の下)があれば、その区切り線の前に入れる
#   - なければ、末尾に足す
#   - 節のファイルが空なら(ボットだけの版など)、何も変えずに出す
# Release のワークフローが使う。手で説明文を書き直すときも、同じ出力で足せる(docs/dev/release.md)。
set -euo pipefail

notes=${1:?使い方: insert-contributors.sh <説明文のファイル> <節のファイル>}
section=${2:?使い方: insert-contributors.sh <説明文のファイル> <節のファイル>}

if [ ! -s "$section" ] || grep -qF '## この版に関わった人' "$notes"; then
    cat "$notes"
    exit 0
fi

awk -v sectionfile="$section" '
    { line[NR] = $0 }
    END {
        # 「Code signing policy」の行の、1 つ前にある「---」の行を探す(間の空行は飛ばす)
        at = 0
        for (i = NR; i >= 1; i--) {
            if (index(line[i], "Code signing policy") > 0) {
                j = i - 1
                while (j >= 1 && line[j] ~ /^[ \t]*$/) j--
                if (j >= 1 && line[j] == "---") at = j
                break
            }
        }
        if (at == 0) {
            # 区切りがなければ、末尾の空行を除いて、そのあとに足す
            last = NR
            while (last >= 1 && line[last] ~ /^[ \t]*$/) last--
            for (i = 1; i <= last; i++) print line[i]
            print ""
            while ((getline s < sectionfile) > 0) print s
        } else {
            for (i = 1; i < at; i++) {
                # 区切りの前の空行は、節のあとに 1 つだけ入れるので、ここでは飛ばさない
                print line[i]
            }
            while ((getline s < sectionfile) > 0) print s
            print ""
            for (i = at; i <= NR; i++) print line[i]
        }
    }
' "$notes"

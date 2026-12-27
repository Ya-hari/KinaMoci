#!/usr/bin/env bash
# 材料ごとに prepare.py を回して、学習のデータ(jsonl.gz)を作る(VM で動かす)。
#
# 使い方: experiments/zenz-scratch/make_data.sh <出力のフォルダ> [Wikipedia(日本語だけ)の件数]
#
# 環境変数:
#   KINAMOCI  Wikipedia のコーパス・評価セット・my.tsv があるリポジトリ(既定: ~/src/KinaMoci)
#   CORPUS    sources.py と build_sources.sh の出力の親(既定: ~/zs/corpus)
#
# できるもの: <出力>/<材料>/train-NN.jsonl.gz・val.jsonl.gz・meta.json・README.md。
# 除いた my.tsv の数は <出力>/log/<材料>/prepare-private.json(Kaggle に上げない)。
# メモリ: prepare.py は候補を全部メモリに載せる。数字の入った文を含めると、wiki-ja の --rate 0.2(候補 550 万件ほど)でも
# VM(10GiB)で足りなかった。本番の大きなデータの前に、候補の持ち方を直す
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo_here="$(cd "$here/../.." && pwd)"
out="${1:?出力のフォルダを指定してください}"
wiki_ja="${2:-3500000}"
repo="${KINAMOCI:-$HOME/src/KinaMoci}"
corpus="${CORPUS:-$HOME/zs/corpus}"
wiki="$repo/work/corpus/wiki"

# 除く評価セット: Wikipedia の評価セット(取り置きの記事は prepare.py が記事ごと除く)と、data/eval の全部
excl=()
for f in "$wiki"/eval/*.tsv "$repo_here"/data/eval/*.tsv "$repo_here"/data/eval/*/*.tsv; do
  excl+=(--exclude "$f")
done
private=(--exclude-private "$repo/work/eval-private/my.tsv")
[ -f "$repo/work/eval-private/my.tsv" ] || { echo "my.tsv がありません" >&2; exit 1; }

WIKI="Wikipedia 日本語版(https://ja.wikipedia.org/)の記事の文。CC BY-SA 4.0"
run() {
  name="$1"; shift
  echo "== $name"
  python3 -I "$here/prepare.py" "${excl[@]}" "${private[@]}" \
    --source-name "$name" --out "$out/$name" --log-dir "$out/log/$name" "$@"
}

run wiki-ja --corpus "$wiki" --train "$wiki_ja" --val 20000 --rate 0.14 --license "$WIKI"
run wiki-en --corpus "$wiki" --ascii only --train "$((wiki_ja / 8))" --val 5000 --rate 0.1 --license "$WIKI。英字の入った文"
run aozora --corpus "$corpus/aozora" --train 0 --val 5000 --rate 1 --val-articles 0.01 \
  --license "青空文庫(https://www.aozora.gr.jp/)の、著作権の切れた作品(新字新仮名)。パブリックドメイン。差別的な語を含む文を除いた"
run aozora-talk --corpus "$corpus/aozora-talk" --train 0 --val 2000 --rate 1 --val-articles 0.01 \
  --license "青空文庫(https://www.aozora.gr.jp/)の、著作権の切れた作品(新字新仮名)の「」の中。パブリックドメイン。差別的な語を含む文を除いた"
run tatoeba --corpus "$corpus/tatoeba" --train 0 --val 2000 --rate 1 --val-articles 0.01 \
  --reviewed-readings "$repo/work/corpus/tatoeba/ja-readings.tsv" \
  --license "Tatoeba(https://tatoeba.org/)の日本語の文。CC BY 2.0 FR。文の ID と作者は KinaMoci の work/corpus/tatoeba/ja-readings.tsv"
run rpc --corpus "$corpus/rpc" --train 0 --val 3000 --rate 1 --val-articles 0.02 \
  --license "RealPersonaChat(https://github.com/nu-dialogue/real-persona-chat、名古屋大学)の発話の文だけ。CC BY-SA 4.0。話者を特定しない、なりすましに使わないこと"
echo "完了"

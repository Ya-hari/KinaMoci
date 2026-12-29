#!/usr/bin/env bash
# Wikipedia の CirrusSearch のダンプから、KinaMoci の語の単位に区切り直したコーパスと、評価セットを作る。
# 重い処理なので、Linux の VM で動かす想定(8 コア・メモリ 10GiB で動くようにしてある)。
#
# 使い方: scripts/corpus/wiki.sh <ダンプ(*-cirrussearch-content.json.gz)> [作業ディレクトリ]
#   作業ディレクトリの既定は work/corpus/wiki
#
# 環境変数:
#   SUDACHI      sudachi.rs の実行ファイル(既定: ~/src/sudachi.rs/target/release/sudachi)
#   SUDACHI_DIC  Sudachi の辞書(既定: ~/src/sudachi.rs/system.dic)
#   SHARDS       並べて動かす数(既定: 8)
#   SKIP_EXTRACT 1 にすると、文の取り出しを飛ばす(sentences/ がすでにあり、読みの決まりだけを変えて作り直すとき)
#
# 先に cargo build --release と、build/base-mozc.kmdic・build/mozc.kmcon・build/sudachi.kmdic を作っておくこと。
# できるもの(どれも Wikipedia 由来なので CC BY-SA。リポジトリには入れない):
#   sentences/sentences-NN.tsv  取り出した文
#   aligned/aligned-NN.tsv.gz   区切り直した文
#   aligned/oov-NN.tsv          辞書になかった語と出現回数
#   eval/wiki-dev.tsv           取り置いた記事の半分から作った評価セット(調整用)
#   eval/wiki-test.tsv          残りの半分から作った評価セット(結果を測る用)
#   eval/wiki-open-dev.tsv      辞書にない語を含む文から作った評価セット(調整用。docs/dev/corpus.md)
#   eval/wiki-open-test.tsv     同じく、結果を測る用
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
dump="${1:?ダンプのパスを指定してください}"
out="${2:-$root/work/corpus/wiki}"
sudachi="${SUDACHI:-$HOME/src/sudachi.rs/target/release/sudachi}"
dic="${SUDACHI_DIC:-$HOME/src/sudachi.rs/system.dic}"
shards="${SHARDS:-8}"
bin="$root/target/release/kinamoci-corpus"

for f in "$bin" "$sudachi" "$dic" "$root/build/base-mozc.kmdic" "$root/build/sudachi.kmdic" "$root/build/mozc.kmcon"; do
  if [ ! -e "$f" ]; then
    echo "$f がありません" >&2
    exit 1
  fi
done

mkdir -p "$out/sentences" "$out/aligned" "$out/eval"
cd "$root"

if [ "${SKIP_EXTRACT:-0}" = 1 ] && [ -f "$out/sentences/sentences-00.tsv" ]; then
  echo "== 文の取り出しを飛ばす(SKIP_EXTRACT=1)"
else
  echo "== 文を取り出す"
  "$bin" extract "$dump" --out-dir "$out/sentences" --shards "$shards" | tee "$out/extract.log"
fi

# 前の区切り直しの結果を消してから作る(ディスクがいっぱいにならないように)
rm -f "$out"/aligned/aligned-*.tsv.gz "$out"/aligned/oov-*.tsv "$out"/aligned/realign-*.log

echo "== Sudachi で解析して、区切り直す($shards 個を並べて)"
pids=()
for i in $(seq 0 $((shards - 1))); do
  n="$(printf %02d "$i")"
  (
    set -o pipefail
    cut -f3 "$out/sentences/sentences-$n.tsv" \
      | "$sudachi" -a -m C --split-sentences no -l "$dic" \
      | "$bin" realign --sentences "$out/sentences/sentences-$n.tsv" \
          -o "$out/aligned/aligned-$n.tsv.gz" --oov "$out/aligned/oov-$n.tsv"
  ) > "$out/aligned/realign-$n.log" 2>&1 &
  pids+=("$!")
done
failed=0
for pid in "${pids[@]}"; do
  wait "$pid" || failed=1
done
if [ "$failed" -ne 0 ]; then
  echo "区切り直しに失敗したものがあります($out/aligned/realign-*.log を見てください)" >&2
  exit 1
fi
tail -n 9 "$out"/aligned/realign-*.log

echo "== 評価セットを作る"
"$bin" make-eval "$out"/aligned/aligned-*.tsv.gz --out-dir "$out/eval"
echo "== 辞書に偏らない評価セットを作る"
"$bin" make-eval-open "$out"/aligned/aligned-*.tsv.gz --out-dir "$out/eval"
echo "完了"

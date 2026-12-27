#!/usr/bin/env bash
# sources.py が作った文のファイルを、Sudachi と kinamoci-corpus realign で区切り直す(VM で動かす)。
# Wikipedia と同じ手順(scripts/corpus/wiki.sh)で、同じ形の aligned/aligned-NN.tsv.gz を作る。
#
# 使い方: experiments/zenz-scratch/build_sources.sh <sources.py の出力のフォルダ>...
#
# 環境変数(Wikipedia のコーパスを作ったときと同じものを使う):
#   KINAMOCI     kinamoci-corpus と build/ の辞書があるリポジトリ(既定: ~/src/KinaMoci)
#   SUDACHI      sudachi.rs の実行ファイル(既定: ~/src/sudachi.rs/target/release/sudachi)
#   SUDACHI_DIC  Sudachi の辞書(既定: ~/src/sudachi.rs/system.dic)
set -euo pipefail

repo="${KINAMOCI:-$HOME/src/KinaMoci}"
sudachi="${SUDACHI:-$HOME/src/sudachi.rs/target/release/sudachi}"
dic="${SUDACHI_DIC:-$HOME/src/sudachi.rs/system.dic}"
bin="$repo/target/release/kinamoci-corpus"
for f in "$bin" "$sudachi" "$dic" "$repo/build/base-mozc.kmdic" "$repo/build/sudachi.kmdic" "$repo/build/mozc.kmcon"; do
  [ -e "$f" ] || { echo "$f がありません" >&2; exit 1; }
done

for out in "$@"; do
  echo "== $out"
  mkdir -p "$out/aligned"
  rm -f "$out"/aligned/aligned-*.tsv.gz "$out"/aligned/realign-*.log
  pids=()
  for s in "$out"/sentences/sentences-*.tsv; do
    n="$(basename "$s" .tsv)"; n="${n#sentences-}"
    (
      set -o pipefail
      cut -f3 "$s" \
        | "$sudachi" -a -m C --split-sentences no -l "$dic" \
        | "$bin" realign --sentences "$s" -o "$out/aligned/aligned-$n.tsv.gz" \
            --dict "$repo/build/base-mozc.kmdic" --dict "$repo/build/sudachi.kmdic" --connection "$repo/build/mozc.kmcon"
    ) > "$out/aligned/realign-$n.log" 2>&1 &
    pids+=("$!")
  done
  failed=0
  for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
  if [ "$failed" -ne 0 ]; then
    echo "区切り直しに失敗したものがあります($out/aligned/realign-*.log)" >&2
    exit 1
  fi
  grep -h "書いた文\|^文 " "$out"/aligned/realign-*.log | awk '{print}' | head -4
done

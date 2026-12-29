#!/usr/bin/env bash
# コーパス全体の「辞書になかった語」を、辞書の中身と照らして、種類と字種ごとに数える(語彙の穴の測定)。
# 辞書パックを作る前後で、同じコマンドを動かして、穴がどれだけ埋まったかを比べる(手順は docs/dev/packs.md)。
#
# 使い方: scripts/corpus/oov-report.sh [名前] [辞書 ...]
#   名前の既定は before。結果は work/oov-report-<名前>.txt と work/oov-report-<名前>.json に書く(件数だけ。語は txt にだけ入る)
#   辞書を渡さなければ、build/base-mozc.kmdic と build/sudachi.kmdic を使う。パックを足したあとは、パックも渡す
#
# 先に scripts/corpus/wiki.sh で、work/corpus/wiki/aligned/ に oov-NN.tsv と realign-NN.log を作っておくこと。
# 結果には Wikipedia の語が入るので(CC BY-SA)、リポジトリにも PR にも貼らない。PR には数字だけを書く。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
name="${1:-before}"
shift || true
aligned="${ALIGNED:-$root/work/corpus/wiki/aligned}"
bin="$root/target/release/kinamoci-eval"

dicts=()
if [ "$#" -gt 0 ]; then
  for d in "$@"; do dicts+=(--dict "$d"); done
else
  dicts=(--dict "$root/build/base-mozc.kmdic" --dict "$root/build/sudachi.kmdic")
fi

for f in "$bin" "$root/build/mozc.kmcon"; do
  if [ ! -e "$f" ]; then
    echo "$f がありません(cargo build --release -p kinamoci-eval と、辞書の取り込みが先です)" >&2
    exit 1
  fi
done
shopt -s nullglob
oov=("$aligned"/oov-*.tsv)
if [ "${#oov[@]}" -eq 0 ]; then
  echo "$aligned に oov-NN.tsv がありません" >&2
  exit 1
fi

# realign のログの「語 N(辞書になかった語 M)」を、すべての分割で合計する
total=$(grep -h '^語 ' "$aligned"/realign-*.log | sed 's/^語 *\([0-9]*\)(.*/\1/' | awk '{s+=$1} END{printf "%d", s}')
all_oov=$(grep -h '^語 ' "$aligned"/realign-*.log | sed 's/.*辞書になかった語 *\([0-9]*\)).*/\1/' | awk '{s+=$1} END{printf "%d", s}')
echo "コーパス全体の語: $total、辞書になかった語(英数字だけの語を含む): $all_oov"

mkdir -p "$root/work"
"$bin" --oov "${oov[@]}" --oov-total-tokens "$total" --oov-examples 8 \
  "${dicts[@]}" --connection "$root/build/mozc.kmcon" \
  --oov-save "$root/work/oov-report-$name.json" | tee "$root/work/oov-report-$name.txt"

#!/usr/bin/env bash
# 一から学習したモデル(train.py の export/step-NNNNNNN)を、kinamoci-zenz で使える gguf(Q5_K_M)に直す。VM で動かす。
#
# 使い方: experiments/zenz-scratch/to_gguf.sh <モデルのフォルダ> <名前>
#   → $ZS_WORK/gguf/<名前>-Q5_K_M.gguf
#
# 変換は A の experiments/zenz-train/to_gguf.py をそのまま使う(層の数や幅が違っても動く)。
# A と違い、公式の gguf と同じ値かは確かめない(形が違うため)。量子化は Q5_K_M で、出力の重みは
# 公式の zenz と同じ Q6_K にする(幅が 256 の倍数のとき)。トークナイザーの前処理の名前は `gpt-2`(kinamoci-zenz も読むときに、この名前に上書きする)。
#
# 環境変数:
#   ZT_WORK  A の道具の場所(venv、llama.cpp。既定: ~/src/KinaMoci/work/zenz-train)
#   ZS_WORK  出力の場所(既定: ~/zs)
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
zt="${ZT_WORK:-$HOME/src/KinaMoci/work/zenz-train}"
work="${ZS_WORK:-$HOME/zs}"
model="${1:?モデルのフォルダを指定してください}"
name="${2:?名前を指定してください}"
py="$zt/venv/bin/python"
quantize="$zt/llama.cpp/build/bin/llama-quantize"
for f in "$py" "$quantize" "$model/model.safetensors" "$model/vocab.json"; do
  [ -e "$f" ] || { echo "$f がありません" >&2; exit 1; }
done

mkdir -p "$work/gguf"
f32="$work/gguf/$name-f32.gguf"
q="$work/gguf/$name-Q5_K_M.gguf"
ZT_PRE=gpt-2 "$py" "$here/../zenz-train/to_gguf.py" "$zt/llama.cpp" "$model" "$f32" > "$work/gguf/$name-convert.log" 2>&1
# K の量子化は、行の長さが 256 の倍数のときだけ使える。幅 384(S1)などは、llama-quantize が
# かわりの型(q5_1・q8_0 など)を選ぶので、出力の重みの型を決めない
opts=()
width="$("$py" -c 'import json,sys; print(json.load(open(sys.argv[1]))["n_embd"])' "$model/config.json")"
if [ $((width % 256)) -eq 0 ]; then
  opts=(--output-tensor-type q6_k)
fi
rm -f "$q"
"$quantize" "${opts[@]}" "$f32" "$q" Q5_K_M > "$work/gguf/$name-quantize.log" 2>&1
rm -f "$f32"
echo "$q"

# zenz-scratch

zenz と同じ形(GPT-2・文字単位)のかな漢字変換のモデルを、重みゼロから学習する実験(B)の道具です。計画は [docs/zenz-scratch-plan.md](../../docs/zenz-scratch-plan.md)。製品にはつながっていません。

- 学習は Kaggle(T4 ×2)で、持ち主が動かします。データ作りと評価は VM です
- **my.tsv と評価セットは、学習のデータに入れません。Kaggle にも上げません。** my.tsv と重なって除いた数は、上げるフォルダの外(`<出力>/log/<材料>/prepare-private.json`)に書きます
- 重みとデータは、リポジトリに入れません(VM の `~/zs` の下に置きます)
- zenz の重み・語彙のファイルは使いません。比べる相手として測るだけです

## 材料

| 材料 | 道具 | 元 | ライセンス |
|---|---|---|---|
| `wiki-ja` | prepare.py | Wikipedia の、読みに英字のない文(`work/corpus/wiki`) | CC BY-SA 4.0 |
| `wiki-en` | prepare.py `--ascii only` | Wikipedia の、英字の入った文。読みの英字は打つとおりの小文字 | CC BY-SA 4.0 |
| `aozora` | sources.py `aozora` | 青空文庫の著作権の切れた作品(新字新仮名)。差別的な語を含む文は除く | パブリックドメイン |
| `aozora-talk` | sources.py `aozora --talk` | 同じ作品の「」の中だけ(仕上げで使う) | パブリックドメイン |
| `tatoeba` | sources.py `tatoeba` | Tatoeba の日本語の文。評価の 1 万文は除く。人が見直した読みを優先する | CC BY 2.0 FR |
| `rpc` | sources.py `rpc` | RealPersonaChat の**発話の文だけ**。マスクの印(`<話者ID>`・`＊＊`)を含む発話は除く | CC BY-SA 4.0 |

RealPersonaChat は、配布元の注意に従い、**話者を特定しようとしない、話者になりすますことに使わない**でください。ペルソナ・性格特性などの話者のデータは、取得もしていません(`git sparse-checkout` で dialogues だけを取る)。

## 1. 材料を集めて区切り直す(VM)

```sh
cd ~/src/KinaMoci-zs   # main の worktree
bash scripts/fetch/aozora.sh ~/zs/sources/aozora
git clone --filter=blob:none --no-checkout https://github.com/nu-dialogue/real-persona-chat.git ~/zs/sources/rpc
(cd ~/zs/sources/rpc && git sparse-checkout set --no-cone /real_persona_chat/dialogues/ /LICENSE /README.md && git checkout 28d0b6b3865b29cabc26c230a2db37cdf315e937)

S=experiments/zenz-scratch
python3 -I $S/sources.py tatoeba ~/src/KinaMoci/work/corpus/tatoeba/ja-readings.tsv ~/zs/corpus/tatoeba
python3 -I $S/sources.py rpc ~/zs/sources/rpc ~/zs/corpus/rpc
python3 -I $S/sources.py aozora ~/zs/sources/aozora ~/zs/corpus/aozora
python3 -I $S/sources.py aozora ~/zs/sources/aozora ~/zs/corpus/aozora-talk --talk
bash $S/build_sources.sh ~/zs/corpus/tatoeba ~/zs/corpus/rpc ~/zs/corpus/aozora-talk ~/zs/corpus/aozora
```

- 区切り直しは、Wikipedia と同じ Sudachi・`kinamoci-corpus realign`・辞書(`~/src/KinaMoci` のもの)を使います。全部で 15 分ほど
- Tatoeba の `ja-readings.tsv` は `scripts/corpus/tatoeba.py` が作ったもの

## 2. データを作る(VM)

```sh
bash $S/make_data.sh ~/zs/data 5000000                       # 材料ごとの jsonl.gz
venv=~/src/KinaMoci/work/zenz-train/venv/bin/python
$venv $S/vocab.py ~/zs/data ~/zs/vocab                         # 語彙(6000)
$venv $S/tokenize_data.py ~/zs/data ~/zs/vocab ~/zs/kaggle/data  # Kaggle に上げるフォルダ
```

- prepare.py は A のものを写して、英字入りの文を選ぶ `--ascii only`、候補を全部使う `--train 0`、人が見直した読み(`--reviewed-readings`)を足したものです
- **読みの直し**: Sudachi の読みのうち、打つときと違うことが多いもの(「私」を「わたくし」、「明日」を「あす」、「日本」を「にっぽん」など)は、打つときの読みに直します(`READING_FIXES`)。Tatoeba の人が見直した読みと比べて、多かったものだけです
- 評価セット(Wikipedia の評価セットと `data/eval` の全部)と my.tsv の表記を含む文は除きます(A と同じやり方)
- 断片 3 割、文脈を空にするのが半分、は A と同じです

## 3. 速さとトークン化を VM で確かめる(Kaggle の前)

```sh
for s in S1 S0 S2; do
  $venv $S/init_model.py ~/zs/vocab ~/zs/init/$s $s
  bash $S/to_gguf.sh ~/zs/init/$s init-$s
done
B=~/src/KinaMoci/work/zenz-train/llama.cpp/build/bin
$B/llama-bench -m ~/zs/gguf/init-S0-Q5_K_M.gguf -t 2 -p 16 -n 64     # 大きさごとの 1 トークンの速さ
```

## 4. Kaggle で回す

```sh
python3 $S/make_notebook.py ~/zs/kaggle/zenz-scratch-smoke.ipynb
```

1. **データセット**: `~/zs/kaggle/data` の中身を、新しいデータセットとして上げる(Private、ライセンスは CC BY-SA 4.0)
2. **ノートブック**: `zenz-scratch-smoke.ipynb` を取り込む。Accelerator は **GPU T4 ×2**。Internet は要らない。Add Input で 1 のデータセットを足す
3. Save Version → **Save & Run All**。S1・S2 を 5 分ずつ、S0 を 25 分、S0 の続きを 5 分回す(全部で 45 分ほど)
4. 出力(`/kaggle/working/S1`・`S2`・`S0`)を取ってくる。`log.jsonl` に、速さ・材料ごとの検証用の loss・完全一致が出る

## わかったこと

- Sudachi は「私」を「わたくし」と読む。Tatoeba の人が見直した読みと比べると、9.8 万文のうち 1.95 万文で読みが違い、そのうち 8,009 は「私」だった

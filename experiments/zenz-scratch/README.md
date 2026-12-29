# zenz-scratch

zenz と同じ形(GPT-2・文字単位)のかな漢字変換のモデルを、重みゼロから学習する実験(B)の道具です。計画は [docs/plans/zenz-scratch-plan.md](../../docs/plans/zenz-scratch-plan.md)。製品にはつながっていません。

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
bash $S/make_data.sh ~/zs/data 3500000                       # 材料ごとの jsonl.gz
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

## わかったこと(2026-12-27、VM)

- Sudachi は「私」を「わたくし」と読む。Tatoeba の人が見直した読みと比べると、9.8 万文のうち 1.95 万文で読みが違い、そのうち 8,009 は「私」だった。直したあとは、「私」を含む文の読みは、ほとんど「わたし」になった
- 製品の zenz は、英字の入った読みは頼まないが、数字の入った読みは頼む。A のデータは数字の入った文も外していた。B では数字だけの文を wiki-ja などに入れる
- 最初のデータ(大きさの比べまで使う量)

| 材料 | 件数 | トークン | 1 件の平均 |
|---|---:|---:|---:|
| wiki-ja | 348.8 万 | 3.01 億 | 86 |
| wiki-en | 43.2 万 | 0.46 億 | 108 |
| aozora | 393.3 万 | 2.92 億 | 74 |
| aozora-talk | 77.9 万 | 0.49 億 | 63 |
| tatoeba | 23.4 万 | 0.09 億 | 37 |
| rpc | 36.4 万 | 0.22 億 | 61 |

- 語彙: 6,000(文字 5,473)。学習のデータの文字の 99.994% が 1 トークンになる。データにある 11,368 種類の文字のうち 5,902 種類は、語彙になく、バイトに分かれる(どれもまれな文字)
- **llama.cpp のトークン化は、transformers と 1 万文で同じ**(`check_tokens.py`)。gguf の前処理の名前は `gpt-2` にした(`llama-tokenize` は名前の上書きを受け付けないため)
- prepare.py は候補を全部メモリに載せるので、数字の入った文を含めると、wiki-ja の `--rate 0.2` で VM(10 GiB)のメモリが足りなかった(処理の一部が落ちて、止まったまま進まなくなった)。本番の大きなデータの前に、候補の持ち方を直す
- 幅 384(S1)は、K の量子化(行の長さが 256 の倍数)が使えず、llama-quantize が出力と埋め込みに q8_0・q5_1 を選んだ
- 大きさごとの速さ(乱数のモデル、Q5_K_M、VM・2 スレッド、llama-bench の 64 トークンの生成)

| 案 | パラメータ | gguf | 1 トークン | S0 を 1 |
|---|---:|---:|---:|---:|
| S1(4 × 384) | 9.6M | 10.8 MB | 0.70 ms | 0.52 |
| S0(6 × 512) | 22.2M | 19.5 MB | 1.34 ms | 1 |
| S2(8 × 512) | 28.6M | 24.4 MB | 2.13 ms | 1.59 |

  S0 は zenz-v3.2-xsmall と同じ形。S2 は見込み(1.3 倍)より重い。N100 での答えまでの p90 は、xsmall の 147〜162 ms から割り戻すと、S2 で 230〜260 ms ほどになり、300 ms に近い(**未測定**)

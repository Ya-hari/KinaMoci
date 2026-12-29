# zenz-train

zenz-v3.2-xsmall を、Wikipedia の文で追加学習する実験です。学習は Kaggle の GPU(T4 ×2)で、データ作りと評価は VM で行います。計画と結果は [docs/plans/zenz-finetune-plan.md](../../docs/plans/zenz-finetune-plan.md) にあります。**製品にはつながりません**(workspace にも CI にも入れていません)。

- **my.tsv は Kaggle に上げません。** prepare.py は、my.tsv と重なる文を VM の上で除きます。除いた数は、上げるフォルダの外(`work/zenz-train/prepare-private.json`)に書きます
- **モデルの重み・データ・チェックポイントは、リポジトリに入れません**(`work/zenz-train/`)。データは Wikipedia から作ったものなので CC BY-SA 4.0 です。学習したモデルも、元のモデルと同じく **CC BY-SA 4.0** です
- トークンや秘密のものは使いません。元のモデルは公開されているので、取るのにトークンは要りません

| ファイル | 中身 | 動かす所 |
|---|---|---|
| [prepare.py](prepare.py) | コーパスから、学習のデータを作る | VM(標準のライブラリだけで動く) |
| [train.py](train.py) | 学習の本体(torchrun。12 時間で切れても、続きから回せる) | Kaggle |
| [make_notebook.py](make_notebook.py) | train.py を写して、Kaggle に取り込むノートブックを作る | どこでも |
| [ckpt_to_hf.py](ckpt_to_hf.py) | チェックポイント(state.pt)を transformers の形に直す(書き出しの間のものを測るとき) | VM |
| [to_gguf.py](to_gguf.py)・[to_gguf.sh](to_gguf.sh) | 学習したモデルを、zenz-form で使える gguf(Q5_K_M)に直す | VM |

## 入力の形

zenz v3 の形です(azooKey の [Docs/zenzai.md](https://github.com/azooKey/AzooKeyKanaKanjiConverter/blob/main/Docs/zenzai.md) と `ZenzPromptBuilder.swift` で確かめた)。

```text
\uEE02<左の文脈>\uEE00<読み(カタカナ)>\uEE01<表記></s>
```

- 文脈が空なら `\uEE02` は付けません(azooKey と同じ)。文脈は末尾の 40 文字です
- 始まりの印(BOS)は付けません。gguf の `add_bos_token` が False なので、zenz-form の推論もそうなっています
- 損失は、表記と `</s>` の部分だけで数えます

## 1. データを作る(VM)

```sh
E=work/corpus/wiki/eval
python3 -I experiments/zenz-train/prepare.py --corpus work/corpus/wiki \
  --exclude $E/wiki-dev.tsv --exclude $E/wiki-test.tsv --exclude $E/wiki-open-dev.tsv --exclude $E/wiki-open-test.tsv \
  --exclude-private work/eval-private/my.tsv \
  --out work/zenz-train/kaggle/data --log-dir work/zenz-train
```

- 文は通し番号で `sentences-NN.tsv` に順に振り分けてあります(`kinamoci-corpus extract`)。prepare.py は、まずファイルごとに別のプロセスで、区切り直した行(`aligned-NN.tsv.gz`)と突き合わせて候補を集めます。次に、行の範囲ごとに 8 つを元の順に読んで、前の文から左の文脈を作ります。VM(8 コア)で約 5 分かかります
- 乱数の値は、文の通し番号と種(`--seed`)だけで決まります。並べ方を変えても、選ばれる文は同じです(1 本で順に読む作りと、出力がまったく同じになることを確かめました)
- `train` の記事だけを使います。検証用(val)は、train の記事の 1% から取ります(学習の文と同じ記事は入りません)
- 評価セットの表記を含む文は除きます。8 文字以上の表記は部分一致で、短い表記は完全一致で探します。文脈の中も見ます
- 読みに英数字が入る文は、最初の回では使いません

## 2. ノートブックを作る

```sh
python3 experiments/zenz-train/make_notebook.py work/zenz-train/kaggle/zenz-train.ipynb
# 案 1(学習率を小さく、短く、蒸留つき)
python3 experiments/zenz-train/make_notebook.py work/zenz-train/kaggle/zenz-train-a1.ipynb --preset a1
```

train.py の設定のうち、案 1 で足したもの:

- `distill_alpha`・`distill_temp`: 蒸留。元のモデルを固定した「先生」にして、出力の位置で、loss = (1 − α)·CE + α·KL(先生 ‖ 生徒)。元のモデルから離れすぎないようにする。0 なら使わない
- `train_limit`: 先頭からその件数だけ使う(0 なら全部)
- `export_every_steps`: その step ごとにも書き出す(短い回で、途中のモデルを測るため)
- `eval_at_start`: 学習の前に、検証用の loss と完全一致を測る

## 3. Kaggle で回す

1. **データセット**: `work/zenz-train/kaggle/data/` の中身(`train-*.jsonl.gz`・`val.jsonl.gz`・`meta.json`・`README.md`)を、新しいデータセットとして上げる。公開の範囲は **Private**、ライセンスは CC BY-SA 4.0
2. **ノートブック**: `zenz-train.ipynb` を取り込む(File → Import Notebook)。右の欄で、Accelerator を **GPU T4 ×2**、Internet を**オン**にする。Add Input で、1 のデータセットを足す
3. 最初の 1 回(仕組みの確かめ): 設定のセルは `SMOKE = True`・`TIME_LIMIT_HOURS = 0.5` のまま、Save Version → **Save & Run All**。20 万件で 30 分回し、10 分ごとに保存する
4. 続きからの確かめ: 3 の出力(Output)を Add Input で足し、`TIME_LIMIT_HOURS = 0.15` にして、もう一度 Save & Run All。記録に「続きから始める」と出て、step が続けば成功
5. 本番: `SMOKE = False`・`TIME_LIMIT_HOURS = 11.0`・`SAVE_EVERY_MIN = 30`・`EXPORT_EVERY_MIN = 120`・`EVAL_EVERY = 1000`。12 時間で切れる前に、11 時間で保存して終わる。続けるときは、前の回の出力を入力に足して回す(一番進んだチェックポイントから続く)

出力(`/kaggle/working`)に残るもの:

- `log.jsonl`: 記録(loss、1 秒あたりのトークンの数、検証用の loss と完全一致の割合)
- `ckpt/step-NNNNNNN/state.pt`: 続きから回すためのもの。直近の 2 つ
- `export/step-NNNNNNN/`: transformers の形のモデル。`export/LATEST` が一番新しいもの。VM に持っていくのはこれ

## 4. 評価(VM)

VM の準備(1 回だけ。どれも `work/zenz-train/` の中に入れる):

```sh
cd work/zenz-train
python3 -m venv --without-pip venv && curl -sSLO https://bootstrap.pypa.io/get-pip.py && venv/bin/python get-pip.py
venv/bin/pip install --index-url https://download.pytorch.org/whl/cpu torch
venv/bin/pip install "transformers<5" safetensors numpy cmake sentencepiece protobuf
git clone --depth 1 --branch v1.2.0 https://github.com/ggml-org/llama.cpp   # 試したのは 7b923e60
venv/bin/pip install ./llama.cpp/gguf-py
PATH=$PWD/venv/bin:$PATH cmake -S llama.cpp -B llama.cpp/build -DCMAKE_BUILD_TYPE=Release -DGGML_OPENMP=OFF -DLLAMA_CURL=OFF
PATH=$PWD/venv/bin:$PATH cmake --build llama.cpp/build -j 8 --target llama-quantize
```

学習したモデルを gguf に直す。公平に比べるため、**元のモデルも同じ道具で直して**測ります:

```sh
experiments/zenz-train/to_gguf.sh work/zenz-train/base base                    # 元のモデル(Hugging Face の revision a5985b59)
experiments/zenz-train/to_gguf.sh work/zenz-train/runs/<回>/export/step-NNNNNNN <名前>
```

測る(zenz-form。[experiments/zenz-form/README.md](../zenz-form/README.md))。VM でビルドするときは、clang 用のヘッダーが入っていないので、gcc のヘッダーを bindgen に渡します(cmake は venv のもの):

```sh
cd experiments/zenz-form
PATH=$HOME/src/KinaMoci/work/zenz-train/venv/bin:$PATH LIBCLANG_PATH=/usr/lib/llvm-21/lib \
  BINDGEN_EXTRA_CLANG_ARGS="-I/usr/lib/gcc/x86_64-linux-gnu/15/include" \
  cargo build --release --bin form-bench --bin kinamoci-zenz   # VM で約 1 分 40 秒
cd ../..
```

```sh
B=experiments/zenz-form/target/release/form-bench
C="--dict build/base-mozc.kmdic --dict build/sudachi.kmdic --connection build/mozc.kmcon --lm work/lm-size/lm/L4.kmlm"   # VM の場所。PC では work/lm/L4.kmlm
M=work/zenz-train/gguf/<名前>-Q5_K_M.gguf
$B work/eval-private/my.tsv $C --zenz $M --form child --quality                      # my.tsv の 1 位
$B work/corpus/wiki/eval/wiki-test.tsv $C --zenz $M --form child --quality --every 2  # Wikipedia の test 1000 問
```

出すのは集計の数字だけです。

## わかったこと(作るときに)

- **dropout**: 元のモデルを、dropout 0.1(config の値)の学習モードにすると、同じ文の loss が 0.15 から 4.17 に上がります。dropout なしで学習されたようです。追加学習でも dropout は 0 にします(`train.py` の `dropout`)
- **gguf への変換**: 今の llama.cpp の変換は、zenz のトークナイザーの前処理を知らずに止まります。公式の gguf に書かれている `gpt2-small-japanese-char` を渡して変換します。公式の gguf にある `output.weight`(入力の埋め込みの写し)も書き、量子化の種類もテンソルごとに公式に合わせます。元のモデルをこの道具で直すと、設定とテンソルの形と量子化の種類は公式と同じになり、量子化したテンソルの値は 55 / 77 が完全に同じ、残りも違う値は 0.2% 以下(相対の差 2×10⁻⁵)でした
- **トークナイザー**: 速いトークナイザー(transformers)と元の GPT2Tokenizer の ID は、4000 件で違いが 0 でした。llama.cpp の切り方と同じかは、元のモデルの gguf を測って、公式の値と同じになるかで確かめます

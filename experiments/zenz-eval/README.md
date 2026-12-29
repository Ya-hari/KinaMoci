# zenz-eval

[Zenz](https://huggingface.co/Miwa-Keita/zenz-v3-small-gguf)(ニューラルのかな漢字変換モデル)で、変換候補を扱う方法を比べる実験です。`kinamoci-core` は変えていません。結果は [docs/plans/zenz.md](../../docs/plans/zenz.md)。

- **モデルの重みは、リポジトリに入れません**(`work/models/`。CC BY-SA 4.0)
- llama.cpp を、[`llama-cpp-2`](https://crates.io/crates/llama-cpp-2) 0.1.161 経由で使います。ビルドに **cmake と libclang** が要るので、このクレートは workspace の外に置いてあります(CI はビルドしません)

## ビルドと実行

```sh
cargo build --release --manifest-path experiments/zenz-eval/Cargo.toml
Z=experiments/zenz-eval/target/release/zenz-eval
C="--dict build/base-mozc.kmdic --dict build/sudachi.kmdic --connection build/mozc.kmcon"
M=work/models/zenz-v3-small-gguf/ggml-model-Q5_K_M.gguf

# 読みの部分の使い回しが、使い回さない計算と同じ点になることの確認(公開のテストセットで)
$Z selftest data/eval/sample.tsv $C --zenz $M

# 正解率: 候補ごとの点を数字だけで書き出して、方式ごとに集計する。組み合わせの重みは dev で決める
$Z score work/corpus/wiki/eval/wiki-dev.tsv  $C --lm work/lm/wiki.kmlm --zenz $M --threads 8 --every 4 --out work/zenz/dev.json
$Z score work/corpus/wiki/eval/wiki-test.tsv $C --lm work/lm/wiki.kmlm --zenz $M --threads 8 --out work/zenz/test.json
$Z report --dev work/zenz/dev.json work/zenz/test.json

# 時間(方式ごとに 1 プロセス。--method は plain・lm・zenz・combo・greedy)
$Z timing work/eval-private/my.tsv $C --zenz $M --method zenz --k 5 --threads 1 --runs 3
```

## 出力に、文字を入れない

`score` の JSON も、`report`・`timing` の表示も、**読み・候補・正解の文字を含みません**(自分のテストセットを測っても、中身が残らないように)。問題は、ファイル名と行の番号と長さで示します。

## プロンプトの形式

AzooKeyKanaKanjiConverter(Zenzai)の `ZenzPromptBuilder.swift`・`ZenzContext.swift`(コミット 6da8174)に合わせています。

```text
<読み(カタカナ)><出力></s>
```

- 空白は全角の空白にし、改行は取り除く
- トークン化は `add_special = true`・`parse_special = false`(このモデルは BOS を付けない)
- 左文脈は使わない(評価セットに文脈がないため)
- **終わりのトークンは `</s>`(番号 3)を、文字列から引く。** GGUF の `eos_token_id` は 2(`<s>`)で、元の `config.json` の誤り。これを使うと、生成が終わらず、採点の末尾も違うトークンになる

**前処理の名前の上書き:** モデルの `tokenizer.ggml.pre = gpt2-small-japanese-char` は、upstream の llama.cpp にありません(読み込みに失敗します)。azooKey 版の llama.cpp では、この名前は GPT-2 と同じ分割の正規表現を使うので、読み込み時に `gpt-2` に上書きします。元の Python のトークナイザ(transformers 4.46.3 の `GPT2TokenizerFast`)と、公開の文 32 件(658 トークン)で、トークン番号がすべて一致することを確かめました。

## zenz-v2.5-xsmall

GGUF が配布されていないので、llama.cpp b4846 の `convert_hf_to_gguf.py` で f16 に変換し(知らない前処理の場合の例外を、`gpt-2` にする 1 行の変更をしたコピーを使う)、Q5_K_M に量子化しました。変換したファイルは `work/models/` に置きます。

## 比べる方式

| 方式 | 中身 |
|---|---|
| N-best だけ | エンジンの候補 |
| N-best + 3-gram | 既存の並べ替え(候補 50、重み 1) |
| Zenz で並べ替え | N-best の上位 k 件を、log P(表記 + `</s>` \| 読み)の高い順に |
| 組み合わせ | 上位 k 件を、「変換のコスト + w1 × (−log10 P_3gram) × 1000 + w2 × (−log10 P_zenz) × 1000」の小さい順に。w1・w2 は dev で決める |
| Zenz の生成 → 確かめ | 読みから貪欲法で生成し、**辞書の語と、読みそのままのひらがなだけで組み立てられる**ときだけ先頭にする。通らなければ N-best(または 3-gram)の順 |

Zenzai 本来の方式(先頭の候補を検証し、外れたら条件を付けてラティスを探し直す)は、ここでは作っていません。

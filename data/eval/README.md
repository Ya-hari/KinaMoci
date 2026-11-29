# 評価用テストセットの形式(v2)

`kinamoci-eval` が読むテストセットの形式です。1行が1問です。

## ファイル

- 文字コードは UTF-8(BOM なし)。改行は LF(CRLF でも読めます)
- 拡張子は `.tsv`。`data/eval/` に置いたものはリポジトリに入ります
- **人に見せたくない文章は `work/eval-private/` に置いてください。**`work/` は `.gitignore` で除外してあるので、コミットされません
- `#` で始まる行はコメント、空行は無視します

## 列(タブ区切り)

| # | 列名 | 必須 | 内容 |
|---|---|---|---|
| 1 | `reading` | ○ | 読み。ローマ字を変換した後のひらがな |
| 2 | `expected` | ○ | 正解の表記。正解が複数あるときは `\|` で区切る |
| 3 | `tags` | | 分類タグ。複数あるときは `,` で区切る |
| 4 | `left_context` | | この文の直前に確定していた文字列(将来の zenz による並べ替えの評価用) |
| 5 | `unwanted` | | 候補に出てほしくない文字列。複数あるときは `\|` で区切る。上位 N 件の候補のうち、これを**含む**ものを数える |
| 6 | `note` | | メモ(評価には使いません) |

- 後ろの列を省くときは、タブも書かなくて構いません。途中の列だけ空にしたいときは、タブを続けて書きます(`a\tb\t\t前の文`)
- `unwanted` は、1位が正しくても候補に混ざってしまう、おかしな候補を書く列です(例: 「せいかつしゅうかんびょう」の「′′」)。部分一致で数えるので、短すぎる文字列は避けてください

### 列名の行と v1

`# reading	expected	...` のように、`#` のあとに列名をタブ区切りで書いた行があると、その行で列の並びが決まります(`reading` と `expected` は必須)。列名の行がなければ、上の表の並び(v2)とみなします。

v1(5列目が `note`)のファイルは、先頭に `# reading	expected	tags	left_context	note` の行があれば、そのまま読めます。
- 列の前後の空白は**取り除きません**。空白も文字として比べるので、余計な空白を入れないでください
- `reading` に入れられるのは、ひらがな・長音記号「ー」・句読点と記号(、。!? など)・半角英数字です。英数字は変換されず、そのまま `expected` にも現れる前提です
- `expected` の表記ゆれ(「子供」と「子ども」など)は、どちらも正解にしたいときだけ `|` で並べてください

## タグの例

決まりはありません。集計はタグごとに出ます。

`daily`(日常)、`chat`(チャット)、`work`(仕事)、`name`(人名)、`place`(地名)、`it`(IT用語)、`medical`(医療)、`long`(長文)、`homonym`(同音異義語)、`idiom`(慣用句)、`mixed-script`(ひらがなとカタカナの混ざり)、`symbol`(記号)

## 例

```tsv
# reading	expected	tags	left_context	unwanted	note
きょうはいいてんきですね	今日はいい天気ですね	daily
こどもとあそぶ	子供と遊ぶ|子どもと遊ぶ	daily
ぎっとはぶにぷっしゅする	GitHubにプッシュする|ギットハブにプッシュする	it	コミットできたので
せいかつしゅうかんびょう	生活習慣病	symbol		′′	辞書に「′′」が読み「びょう」で入っている
```

サンプルは [sample.tsv](sample.tsv) にあります。

[sudachi-sample.tsv](sudachi-sample.tsv) は、SudachiDict にあって Mozc の辞書にない名詞から無作為に選んだ 100 語です(タグ `sudachi`)。SudachiDict の取り込みの効果を測るためのもので、語は SudachiDict(Apache-2.0)から取っています。

Wikipedia の文から作る評価セット(2000 文、タグ `wiki`)は CC BY-SA なので、リポジトリには入れず `work/corpus/wiki/eval/wiki.tsv` に作ります(作り方は [docs/corpus.md](../docs/corpus.md))。結果の数字だけを PR などに書きます。

## 指標

- **1位の正解率:** 1位の候補が `expected` のどれかと完全に一致した割合
- **N位以内の正解率:** 上位 N 件のどこかに正解がある割合(N は `-n` で決める。既定は 10)
- **文字単位の正解率:** 1位の候補について、1 − 編集距離 ÷ 正解の文字数(正解が複数あるときは一番近いもの)。0 未満は 0 にします
- **平均順位:** 正解が N 位以内に入った問題だけで計算
- **不要な候補:** `unwanted` を書いた問題で、上位 N 件の候補のうち `unwanted` の文字列を含むものの数の合計(少ないほどよい)。`unwanted` を書いた問題がなければ「-」

全体のほか、タグごとにも出します。`left_context` は、いまの評価では使いません。

## 評価のしかた

```sh
cargo run --release -p kinamoci-eval                                         # data/eval の .tsv を評価
cargo run --release -p kinamoci-eval -- data/eval work/eval-private --failures  # 自分のテストセットも。1位が違った問題も出す
cargo run --release -p kinamoci-eval -- --compare data/eval/baseline/mozc.json   # 基準と比べる
cargo run --release -p kinamoci-eval -- --save work/eval-result.json             # 結果を JSON に書く
```

- ディレクトリを渡すと、その直下の `.tsv` を名前の順に読みます
- `--no-penalties` で、不自然な候補を出にくくするペナルティ(記号・ひらがなとカタカナの混ざり・文の終わりの接頭詞)を使わずに測れます。`--symbol-penalty 3000` のように、1つずつ値を変えることもできます
- `--compare` では、全体の指標の差と、順位がよくなった問題・悪くなった問題を出します。問題は「読みと正解」の組で見分けます
- **`--save` の JSON には、問題の文章がそのまま入ります。** 自分のテストセットの結果は `work/` の下に書いてください

## 基準値

[baseline/mozc.json](baseline/mozc.json) は、Mozc の辞書だけ(`import-mozc` で作ったもの)で `data/eval` を、いまの変換の方法(既定のペナルティを含む)で評価した結果です。[baseline/mozc-sudachi.json](baseline/mozc-sudachi.json) は、それに SudachiDict の辞書パック(`--dict build/base-mozc.kmdic --dict build/sudachi.kmdic`)を足した結果です。辞書や変換の方法を変えたら、`--compare` でこの基準と比べます。基準を更新するときは、PR の説明に前後の数字を書いてください。

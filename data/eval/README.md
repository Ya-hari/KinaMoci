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
| 4 | `left_context` | | この文の直前に確定していた文字列。読み込むだけで、まだ変換にも Zenz にも渡さない(`--zenz` は、これがある問題の数を出す) |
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

[english-sample.tsv](english-sample.tsv) は、日本語の中に英単語を混ぜた作り話の文です(タグ `english`)。読みの半角の英小文字は、そのまま打ったことにします。日本語と英語の自動の見分けを `kinamoci-eval --english-check` で測るためのものです(英単語の辞書 `english.kmdic` を `--dict` で足して比べる)。

[english-unknown-sample.tsv](english-unknown-sample.tsv) は、辞書にない英単語(`neofetch` `kubectl` など)と、かなとして読める部分で始まる英単語(`netflix` `shift` など)を、日本語の中に混ぜた作り話の文です(タグ `english`)。1 語の途中で、かなと英字に分かれないかを `--english-check` で測ります(「英単語が崩れた」の数)。`--english-check` は、かなをヘボン式(`shi` `chi` `tsu` `fu` `ji`)で打ちます。`--kunrei` を足すと、訓令式(`si` `ti` `tya` `sya`)で打ちます。`tya` の `t` のように、英単語の終わりと重なる所が変わるので、両方で測ります。

[english-collide-sample.tsv](english-collide-sample.tsv) は、英単語のすぐあとに日本語を打つとローマ字がつながる文(`discordで` の `dd`、`lintは` の `tha`)と、全部かなとして読めるサービス名(`youtube`)の作り話の文です(`--english-check` で測る)。

[english/](english/) には、英語まじりの文(`mixed.tsv`、397 文)と、日本語だけの文(`japanese.tsv`、323 文)があります。どちらも自作の文です。ディレクトリを渡したときは直下しか読まないので、`data/eval` の評価には入りません。`data/eval/english` を渡して測ります。タグは次のとおりです。

| タグ | 意味 |
|---|---|
| `chat` `it` `game` `daily` | 場面 |
| `n-end` | 「ん」で終わる語のすぐあとに英単語(`かくにんplease`) |
| `joint` | 英単語の終わりと、次のかなのローマ字がつながる(`lintは` の `tha`、`discordで` の `dd`) |
| `unknown` | 辞書にないと思われる技術用語・サービス名・ゲームの名前 |
| `proper` | 正解に大文字がある(GitHub、YouTube)。小文字で打って、大文字で出ることを正解にする |
| `readable` | 綴り全部が、ローマ字としてかなに読める英単語がある(`cache` は `かちぇ`)。**0.5 の決定で、日本語のままにしている綴り**なので、`proper` のサービス名のほかは、外れるのが今の仕様 |
| `multi` `head` `tail` | 英単語が 2 つ以上ある・文の頭にある・文の終わりにある |
| `homonym` `loanword` `youon` `long` | 日本語だけの文: 同音の語・カタカナ語・拗音・長い文 |
| `like-english` | 日本語だけの文: ローマ字が英単語と同じ綴りになる語がある(`だめ` は `dame`、`まけ` は `make`) |

`english/capitals.tsv`(493 問)は、大文字の略語や名前のすぐあとに日本語を打つ問題です(`IMEの` `Googleを`)。大文字のある問題は、`--english-check` に `--uppercase` を足したときだけ測ります。タグは `acronym`(略語)、`name`(名前)、`alone`(英字だけの語)です。

`english/spoken.tsv`(120 問)は、話し言葉の小さい字(`naggele` は「なっげぇ」)、「っ」と濁音(`beddo`)、母音の打ち忘れ(`shitiinda` は「していいんだ」)です。ほかと違い、`reading` には**打つキーそのもの**を書きます。小さい字は `l` と `x` の両方の打ち方を入れています。`--english-check` で測ります。タグは `small-l` `small-x` `voiced` `missing-vowel` と、打ち忘れに見える正しい日本語の `looks-missing` です。

[domain/](domain/) には、分野の辞書パックを測る問題(IT・医療・法律と、薬と病名の打ち間違い)があります。決まりは [domain/README.md](domain/README.md) にあります。

[tatoeba/](tatoeba/) には、[Tatoeba](https://tatoeba.org/) の文があります。**ライセンスは CC BY 2.0 FR** で、コードとは別です([THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md))。各行の `note` は「文の ID 作者」です。`english/` と同じで、`data/eval` を渡しても読みません。

- `english.tsv`(5000 文): 英語だけの文。`reading` は打つ文そのまま(空白と大文字を含む)なので、`--english-only` でだけ使います。ふつうの評価では、意味のある数字になりません
- `japanese.tsv`(10000 文): 日本語だけの文。読みは、Tatoeba のふりがなのうち、**人が見直した印のあるもの**だけから作りました。それでも、**読みの誤りは混ざっています**(もとは機械が付けた読みで、見直しの漏れがある。「私」が「わたし」か「わたくし」かのような、どちらでもよいものもある)。正解の書き方も、書いた人の 1 通りだけです。割合そのものより、変更の前後の差を見てください
- **偏り:** 書いた人が偏っています。英語は 5000 文のうち 1842 文が 1 人(CK)のもので、Tom か Mary の出る文が 1281 文。日本語は、6746 文が 2 人のもので、トムなどの出る文が 1111 文。教科書のような文が多く、チャットの文とは違います
- 作り直すとき: `python3 scripts/corpus/tatoeba.py`。もとのファイルは毎週置き換わるので、`scripts/corpus/tatoeba.sha256` と合わなくなったら、同じセットは作り直せません(リポジトリの TSV を正とする)
- タグ: `words-5-8`(英語の語の数)、`chars-11-20`(日本語の字の数)、`apostrophe` `digit` `katakana`

[sudachi-sample.tsv](sudachi-sample.tsv) は、SudachiDict にあって Mozc の辞書にない名詞から無作為に選んだ 100 語です(タグ `sudachi`)。SudachiDict の取り込みの効果を測るためのもので、語は SudachiDict(Apache-2.0)から取っています。

Wikipedia の文から作る評価セット(2000 文、タグ `wiki`)は CC BY-SA なので、リポジトリには入れず `work/corpus/wiki/eval/wiki.tsv` に作ります(作り方は [docs/dev/corpus.md](../../docs/dev/corpus.md))。結果の数字だけを PR などに書きます。

## 指標

- **1位の正解率:** 1位の候補が `expected` のどれかと完全に一致した割合
- **N位以内の正解率:** 上位 N 件のどこかに正解がある割合(N は `-n` で決める。既定は 10)
- **文字単位の正解率:** 1位の候補について、1 − 編集距離 ÷ 正解の文字数(正解が複数あるときは一番近いもの)。0 未満は 0 にします
- **平均順位:** 正解が N 位以内に入った問題だけで計算
- **不要な候補:** `unwanted` を書いた問題で、上位 N 件の候補のうち `unwanted` の文字列を含むものの数の合計(少ないほどよい)。`unwanted` を書いた問題がなければ「-」

全体のほか、タグごとにも出します。`left_context` は、まだ変換に渡しません。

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

### 英語まじり・Zenz・外れの種類

```sh
# 打って、Enter で確定した文字列を比べる。偽の英語の数も出る。`--single-n` は「ん」を n 1 つで打つ(kakuninplease)
kinamoci-eval data/eval/english <辞書> --lm lm.kmlm --lm-weight 0.5 --english-check --single-n --miss-kinds
# 英語だけの文が、英語のまま出るか
kinamoci-eval data/eval/tatoeba/english.tsv <辞書> --lm lm.kmlm --lm-weight 0.5 --english-only
# Zenz の補正の前と後(Space で変換したあと)。kinamoci-zenz は crates/kinamoci-zenz でビルドする。モデルの隣に .meta.json が要る
kinamoci-eval work/eval-private/my.tsv <辞書> --lm lm.kmlm --lm-weight 0.5 --zenz kinamoci-zenz --zenz-model zenz.gguf --miss-kinds
```

- `--english-only` は、英語だけの文を、空白(入力中は「変換」のキー)や大文字も含めて打ち、英語のまま出るかを、文ごと・語ごとに数えます。空白は確定した文字列に残らないので、数えません。`--english-only-lowercase` を足すと、全部小文字にして打ちます
- 文の多いセットは、`--eval-threads 8` で速くなります(`--english-check` の 1 打鍵の時間は、並べると当てにならない)
- `--zenz` に `--live-matrix every`(1 打鍵ごとに手が止まる)か `each`(止まる所を 1 か所ずつ、全部試す。遅いので少ない問題で)を足すと、ライブ変換と Zenz のオン・オフの 4 通りで、確定した文字列を比べます
- `<辞書>` は、製品と同じ `--dict base-mozc.kmdic --dict sudachi.kmdic --dict zipcode.kmdic --dict english.kmdic --connection mozc.kmcon`
- `--miss-kinds` は、1 位が外れた文を、いちばん近い正解との文字の違いから、種類ごとに数えます。意味は見ない目安です。数だけを出すので、自分のテストセットでも使えます
- **`--failures` は、文がそのまま出ます。** 自分のテストセットには付けないでください
- `--zenz` は、答えを 300 ms まで待ちます(製品と同じ。`--zenz-limit-ms` で変えられる)。間に合う数は、測る PC の速さで変わります。大文字など、打ち方の決まらない文字のある問題は飛ばします
- 今の基準の数字は [docs/dev/accuracy-baseline.md](../../docs/dev/accuracy-baseline.md) にあります

## 基準値

[baseline/mozc.json](baseline/mozc.json) は、Mozc の辞書だけ(`import-mozc` で作ったもの)で `data/eval` を、いまの変換の方法(既定のペナルティを含む)で評価した結果です。[baseline/mozc-sudachi.json](baseline/mozc-sudachi.json) は、それに SudachiDict の辞書パック(`--dict build/base-mozc.kmdic --dict build/sudachi.kmdic`)を足した結果です。辞書や変換の方法を変えたら、`--compare` でこの基準と比べます。基準を更新するときは、PR の説明に前後の数字を書いてください。

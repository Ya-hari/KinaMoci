# コーパスの土台

語のつながりの統計(n-gram)と、連接コストの数え直しに使うコーパスの作り方です。いまは Wikipedia 日本語版を使います。

**Wikipedia の文章は CC BY-SA 4.0 です。ここから作るもの(コーパス・評価セット・あとで作る n-gram)も CC BY-SA として扱い、リポジトリには入れません。** n-gram などは、base とは別の辞書パックにしてライセンスを分けます。

## 流れ

重い処理なので、Linux の VM(8 コア・メモリ 10GiB)で動かす想定です。どの段階も流し読みで、ファイル全体をメモリに読み込みません。

```text
CirrusSearch のダンプ(json.gz、約 12GB)
  └ kinamoci-corpus extract … 記事の本文を文に区切る。記事の ID が 100 で割り切れる記事(1%)は評価用に取り置く
      └ sentences-NN.tsv(8 つに分ける)
          └ sudachi -a -m C --split-sentences no … 語に区切って読みを付ける(8 つを並べて)
              └ kinamoci-corpus realign … KinaMoci の語の単位に区切り直す(強制アラインメント)
                  ├ aligned-NN.tsv.gz … 区切り直した文
                  └ oov-NN.tsv … 辞書になかった語と出現回数
                      └ kinamoci-corpus make-eval … 取り置いた記事の文から、評価セット(2000 文)を作る
```

```sh
scripts/fetch/wiki.sh                       # ダンプを work/sources/wiki に取得
scripts/corpus/wiki.sh work/sources/wiki/jawiki-20251229-cirrussearch-content.json.gz
# → work/corpus/wiki/ に sentences/・aligned/・eval/wiki.tsv ができる
```

Sudachi は [sudachi.rs](https://github.com/WorksApplications/sudachi.rs)(v0.7.0)の CLI と、SudachiDict の core の辞書(v1 の形式)を使います。場所は環境変数 `SUDACHI`・`SUDACHI_DIC` で変えられます。

## 文の取り出し(extract)

- 記事は標準の名前空間(0)だけを使う
- 「。」「！」「？」(と直後の閉じかっこ)と、両側が日本語の文字の空白(段落の区切り)で文を区切る
- 6〜150 文字で、ひらがなを含み、表やテンプレートの残り(`{ } | = [ ]`)を含まない文だけを使う

## 読みの決め方(Sudachi の出力から)

- 英数字・ASCII の記号だけの語(「GitHub」「2025」「３．１４」): 表記をそのまま読みにする(全角は半角に)。IME では数字や英字はそのまま打つため
- そのほかの記号(「、」「（」など): 表記を読みにする
- 空白の語: 取り除く(区切り直した文の表記にも空白は残らない)
- それ以外: Sudachi の読み(カタカナ)をひらがなにしたもの
- 読みがない語や、読みに使えない文字がある語を含む文は使わない

## 強制アラインメント(realign)

Sudachi の語の区切りは、KinaMoci の辞書(Mozc)の語の区切りと違います。たとえば Mozc には「いい天気」が1語で入っています。そこで、文の読みから KinaMoci のラティスを作り、**表記をつなげると文の表記に一致する並び方**の中から、コストが一番小さいものを選びます(`kinamoci-core::align`)。

- Sudachi の語の境目では、読みの位置と表記の位置が必ず対応します。そこで、並び方の語の境目が Sudachi の語の境目の読みの位置にあれば、表記の位置も境目に合っていなければならない、とします
- KinaMoci の1語が、Sudachi の語をいくつかまたいでも、途中で切れても構いません
- 辞書にない語のために、Sudachi の語ごとに「その語をそのまま1語にした節点」を置きます(コスト 20000)。どんな文でも必ず並び方が見つかります。この語は「辞書の語でない」印を付けて残し、`oov-NN.tsv` に数えます
- 表記が文に含まれない辞書の語は、ラティスに置きません(速くするため)

こうすると、コーパスの語が KinaMoci のラティスの語と同じ単位になり、品詞の ID も Mozc のものになります。n-gram の統計や連接コストを、そのまま変換に結びつけられます。

## 区切り直した文の形式(aligned-NN.tsv.gz)

gzip で圧縮した、1文1行のテキストです。

```text
記事の ID<TAB>train か held<TAB>読み<TAB>表記<TAB>語1 語2 …
```

各語は `読みの文字の数,表記の文字の数,左ID,右ID,辞書の語なら1・そうでなければ0` です。語の読みと表記は、文の読みと表記を文字の数で先頭から切り分けると取り出せます。

```text
11	train	つまさきにそめて	爪先に染めて	4,2,1851,1851,1 4,4,372,348,1
```

## 評価セット(make-eval)

取り置いた記事(`held`)の文のうち、表記が 8〜60 文字で、すべての語が辞書の語で、読みに英数字を含まない文から、決まった乱数の種で 2000 文を選びます。形式は [data/eval/README.md](../data/eval/README.md) の v2 で、タグは `wiki` です。

- 正解は Wikipedia の表記そのもので、読みは Sudachi が付けたものです。読みの誤りや、表記ゆれ(「色々」と「いろいろ」)で正解にならない場合もあるので、絶対の値ではなく、変更の前後の比較に使います
- すべての語が辞書の語の文だけを選ぶので、辞書を増やしたときの効果は、この評価セットでは小さく出ます(SudachiDict の効果は `data/eval/sudachi-sample.tsv` で測ります)

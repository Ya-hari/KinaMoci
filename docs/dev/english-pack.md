# 英単語の辞書パック(english.kmdic)

日本語と英語の自動の見分け([english-detect-plan.md](../plans/english-detect-plan.md))に使う、英単語の辞書パック。元データは EJDict-hand(英和辞書。**CC0**)の見出しだけ(意味の文は使わない)。

## 何が入るか

- 見出しは、**英単語を、いまのローマ字の表で打ったときの読み**(かなにならない英字が全角で残る形。`github` → `ぎてゅｂ` のような形)。表記は、英単語そのもの(半角)
- 読みは、入力と同じ `Session` に 1 字ずつ打って作る(入力の作り方とずれない)。**末尾の `n` は `ん` にする**(確定のとき、保留中の `n` は `ん` になるので、確定のときの読みに合わせる。`abdomen` → `あｂどめん`)
- 取り込む見出し: 小文字の英字だけの語(3 字以上)。カンマで区切った異表記は、別の見出し。大文字を含む語・句・略語・アポストロフィや数字を含む語は入れない
- **全部かなとして読めてしまう綴り(`name` → `なめ`、末尾の `n` を `ん` にすると読める `abandon` → `あばんどん` も)は入れない。** 日本語のままにして、候補に出すだけ(計画の B 段)
- **活用した形**を、規則で足す: 名詞は複数形(`s`・`es`・`ies`)、動詞は `s`・`ed`・`ing`(`stopped` `running` のように子音を重ねる、`e` を落とす、`y` を `i` にする)。品詞は、意味の文の印(`《名》` `《C》` `《U》` は名詞、`《他》` `《自》` `《動》` は動詞)で見分ける。不規則な過去形が見出しにある動詞(`ran` が「runの過去」)には、`ed` を足さない。見出しにある形は、重ねて入れない。足した形のコストは、見出しより 500 高い
- **自作の技術用語の一覧** `data/english/terms.txt`(`github` `rust` `git` `python` と、よく使うサービス名 `Netflix` `Discord` など。作者が書いた。MIT OR Apache-2.0、出典の ID は `kinamoci-terms`)。形は `語`、`語<TAB>印`(印は `n`・`v`・`nv`。活用形を作る)、`語<TAB>印<TAB>表記`(表記は大文字を含む書き方。小文字にすると語と同じ)。EJDict-hand にある語は、重ねて入れない。表記のある語は、同じ綴りの小文字の語があっても足し、コストを 500 下げる(小文字で打っても、表記が 1 位)
- 全部かなとして読める綴りの語は入らないが、一覧の印 `k` を付けた語(`YouTube` `Notion` `Amazon` `OpenAI` `Gemini` `LinkedIn` `Hulu` `Nintendo`)は、**綴りを全角の英字にした見出し**(`ｙｏｕｔｕｂｅ`)で入れる(コスト 1500)。変換器は、打ったキーの並びで引く。かなにすると普通の日本語になる語(`safari` → サファリ)には付けない。1 字や 2 字の語(`X`)は入らない
- 品詞は Mozc の「名詞,一般」。動詞の語(活用形でないもの。意味の文の印か、一覧の印 `v`)と、規則で足した `ing` の形は「名詞,サ変接続」(`pushした` `askingした` の `した` につながりやすい)。コストは長い語ほど低い(`max(3500, 9000 - 500 × 長さ)`。仮の値で、英語まじりの評価セットで決め直す)

数(EJDict-hand、2026-12-14 に取得した版 `bea8345`。末尾の `n` を `ん` にし、活用形と自作の一覧を足したあと):

| | 数 |
|---|---|
| 読んだ行 | 45,408 |
| 取り込める形の見出し | 35,029 |
| かなとして読めるので入れない(見出し・活用形・一覧の全部で) | 4,486 |
| 読みに使えない文字がある | 140 |
| **パックの語** | **68,247**(約 3.6 MB) |
| うち、規則で足した活用形 | 37,624 |
| うち、自作の技術用語の一覧から | 145 |

活用形と自作の一覧を足す前は 30,520 語(約 1.7 MB)。

## 作り方

```sh
scripts/fetch/ejdict.sh                      # work/sources/ejdict に取得(版は sources.toml の revision。sha256 を確かめる)
kinamoci-dictool import-ejdict               # work/packs/ejdict.tsv(読み・左ID・右ID・コスト・表記・出典)。data/english/terms.txt も読む
kinamoci-dictool build-pack work/packs/ejdict.tsv --source ejdict --source kinamoci-terms --name english \
  --description "EJDict-hand(CC0)の見出しの英単語と活用形、自作の技術用語" -o build/english.kmdic
kinamoci-dictool licenses build/english.kmdic   # CC0-1.0 と NOTICE.txt が出る
```

## 英語版 Wikipedia の語(english-wiki.kmdic)

EJDict-hand にない名前や新しい語(`chicago` `kathleen` `grafana` `online` など)は、**別のパック** `english-wiki.kmdic` に入れる。もとの一覧は `data/english/wikipedia-words.tsv`。どちらも **CC BY-SA 4.0** なので、EJDict-hand(CC0)のパックや、Tatoeba(CC BY)の表とは、ファイルを分ける。

- 既定でオン。オン・オフは、設定 `conversion.english_detect` で、`english.kmdic` と一緒に決まる
- 英単語の辞書と同じように使う(切る所を決める・英字のまま出す・打ち間違いとして直さない)。ただし **`Converter::english_prefix`(英単語を打っている途中か)には使わない。** 使うと、日本語の打ち間違いを「英単語の途中」とみなして、直さなくなる(試しの 500 問で 35.1% → 31.5%)
- 小文字で打った語は、小文字のまま出す(`chicago`)。`github` と打って `GitHub` を候補に出すのは、下の「英語のつづりと書き方の表」
- `build-pack` に `--extra-cost 1500` を渡し、英単語の辞書の語より出にくくする

入れる語は、英語版 Wikipedia の本文(2026-12-01 のダンプの約 1 割、692,823 記事)の **100 記事以上** に出て、英単語の辞書にない語。次のものは除く:

- 3 字以下の語、英単語の辞書と読みが同じ語
- 日本語のローマ字の途中に見える 6 字以下の語(`demon` は「でも」+ `n`)
- **知っている語を打つ途中や、うしろの日本語とのつながりで、切る所がずれる語**: `cath`(`cat` + 「は」の `h`)、`kubernete`(`kubernetes` + 「は」が「社」になる)、`singha`(`sing` + 「は」)、`claudette`(`claude` + 「って」)、`liam`(`parliament` の途中)。ただし、出た記事の数がずっと多い名前は残す

全部かなとして読める語(`online` は「おんぃね」)は、打ったキーがはっきり英語で、日本語の読みとしてほとんど使われないものだけを、印 `k` で入れる。

```sh
kinamoci-dictool import-ejdict --words data/english/wikipedia-words.tsv -o work/packs/english-wiki.tsv
kinamoci-dictool build-pack work/packs/english-wiki.tsv --source wikipedia-en --name english-wiki \
  --description "英語版 Wikipedia でよく使われる語(名前など)" --extra-cost 1500 -o build/english-wiki.kmdic
```

一覧を作り直すのは `scripts/corpus/enwiki.py`(ダンプが要るので、CI では作らない)。**作り直したら、`enwiki.py questions` で作る問題(`terms.txt` の語とよく使う 2000 語に、助詞や「する」など 20 通りを続けたもの)を、`kinamoci-eval --english-check --failures` で足す前とあとに測り、新しく外れる問題がないことを確かめる。**

## 英語版 Wiktionary の語(english-wiktionary.kmdic)

ここまでの 2 つにない、ふつうの英単語と変化形(`codec` `touchpad` `subroutine` `rescheduling` など)10,357 語。もとの一覧は `data/english/wiktionary-words.tsv`。**CC BY-SA 4.0** で、ほかのパックとはファイルを分ける。使い方と、オン・オフは `english-wiki.kmdic` と同じ。

- 英語版 Wiktionary に小文字の見出しがある語だけ。どの意味も古い・まれ・方言・俗語などのもの、別のつづり、略語は入れない
- 英語版 Wikipedia(約 1 割)の **10 記事以上** に出た語。本文で大文字から始めるほうが多い語(人の名前など)は入れない
- 3 字以下の語、全部かなとして読める語、日本語のローマ字の途中に見える語、知っている語を打つ途中で切る所がずれる語は、上と同じ決まりで外す

10 記事以上と 20 記事以上(5,811 語)を比べた(2026-12-29)。日本語だけの文では、どちらも 1 つも変わらなかったので、多いほうにした。

| セット | 足す前 | 20 以上 | 10 以上 | 10 以上で新しく外れた |
|---|---:|---:|---:|---:|
| 英語まじりの文(397 問) | 70.8% | 71.3% | 71.5% | 0 |
| IT の語(1,160 問) | 89.7% | 90.0% | 90.0% | 0 |
| 知っている語 + 助詞など(18,531 問) | 92.7% | 92.7% | 92.7% | 0(直った 3) |
| 足す語から選んだ 900 語 + 助詞など | 35.1% | 65.9% | 87.6% | 1 |
| 日本語だけの文(323 問) | 91.3% | 91.3% | 91.3% | 0 |

```sh
python3 -I scripts/packs/wiktionary.py en <ダンプ>     # work/packs/wiktionary-english.tsv(docs/dev/lexicon.md)
python3 -I scripts/corpus/enwiki.py words --only work/packs/wiktionary-english.tsv --min-articles 10 \
  --lexicon lex.tsv --out data/english/wiktionary-words.tsv
```

## 英語まじりの文で崩れた語(terms.txt)

英語まじりの文を打って崩れた語(2026-12-29、198 語)のうち、辞書にない語を `terms.txt` に足した。

- 読めない綴り(`containerd` など)は 111 語。`stderr` は「hostで」を、`paris` は「パリ植物園」を崩すので外した。`gg` と `ok` は短すぎるので入れない
- **全部かなとして読める綴りは 70 語のうち 39 語だけ**(印 `k`)。1 語ずつ、その綴りがローマ字の一部になる日本語(「試みろ」と `miro` など)を、ヘボン式と訓令式で打って比べた
- 日本語が英語に化けたので外した語: `kanban`(看板)、`game`(トムが目を)、`asana`(朝なら)、`image`(今激アツ)、`guide`(もち食いで)、`miro` `memo` `node` `mode` `bun` `ninja` `obama` など
- カタカナ語をそのまま打った形なので外した語: `camera` `cafe` `picasso` `madonna`

| セット | 足す前 | 足したあと |
|---|---:|---:|
| 英語まじりの文(397 問) | 73.8% | 80.4% |
| IT の語(1,160 問) | 90.0% | 91.7% |
| 日本語だけの文(323 問) | 91.3% | 91.3%(変わった文 0) |
| Tatoeba の日本語の文(10,000 問) | 68.2% | 68.2%(変わった文 0) |

残っている弱い所: `moviesは` をヘボン式で打つと「movie社」になる(`sales` `pages` `codes` も)。「すっぱげ」「ぱげっと」は `page` が混じる。

## 辞書の符号

辞書の読みの符号は、**全角の英字(`Ａ`〜`Ｚ`・`ａ`〜`ｚ`)を、半角の英字と同じ符号にする**(`kinamoci-dict` の `kana.rs`)。入力中の読みは、かなにならない英字を全角で持つため。符号を読みに戻すと、半角になる。作った辞書の読み方は変わらない(使える文字が増えただけ)。

## このパックを読み込むのは

サーバーは、データのディレクトリに `english.kmdic` があれば読み込む(なくても動く)。辞書パックの名前が `english` の辞書を、英単語の辞書として見分ける(`Converter::english_dictionary`)。

- 設定 `conversion.english_detect`(既定はオン)がオフなら、変換に使わない(辞書がないときと同じ)
- 英単語の語は、打ち間違いの吸収で「怪しい語」にしない。打ち間違いを直した語として、英単語は作らない(英語の打ち間違いは、0.5 では直さない)
- 動きと測った数は [ime.md](ime.md) の「日本語と英語の自動の見分け」

## 英語のつづりと書き方の表(wikipedia-spellings.tsv)

Space で変換したときの候補に、次の 2 つを出すための表。`data/english/wikipedia-spellings.tsv`。**CC BY-SA 4.0** なので、下の `loanwords.tsv` のようにプログラムに埋め込まず、データのファイルとして配る(サーバーがデータのフォルダから読む。なければ、出ないだけ)。

- **カタカナ語の英語のつづり**(`グラファナ` → `Grafana`): 1 位がカタカナの語のとき、`loanwords.tsv` のつづりのあとに足す。合わせて 3 個まで
- **ふつうの書き方**(`github` → `GitHub`): 1 位が小文字の英単語のとき、**1 位は打ったまま、2 番目に**出す。`githubを` のように日本語が続くとき。英単語だけを打って Space を押したときは、候補を出さずに確定するので([english-context.md](english-context.md))、出ない

どちらも、選んでも学習しない(次から 1 位に出ない)。ただし、前から候補にあったもの(`HTML` のような大文字の形)は、2 番目に動かすだけで、今までどおり学習する。

| 元のデータ | 使うもの |
|---|---|
| 日本語版 Wikipedia の題・転送と、英語版の題 | カタカナだけの題と、音の近い英語の題の組。日本語版の本文に 3 回以上出た語だけ |
| 英語版 Wikipedia の本文(約 1 割) | 文の途中での書き方。7 割以上が同じ書き方のもの。`GitHub` のように途中に大文字がある語は 20 記事以上、頭だけ大文字の語は 50 記事以上 |
| 英語版の題 | 本文に少ない語の書き方(`GitLab`) |
| 自作の一覧 `data/english/spellings.txt`(MIT OR Apache-2.0) | 上で分からない語(`TypeScript`)。いちばん先に使う |

作り直すのは `scripts/corpus/wiki_spellings.py`(ダンプが要るので、CI では作らない)。

## カタカナ語の英語のつづりの表

Space で変換したときの候補に、英語のつづり(`コントリビューター` → `contributor`)を出すための表。辞書パックではなく、`data/candidates/loanwords.tsv` としてリポジトリに置き、プログラムに埋め込む。

| 元のデータ | ライセンス | 使うもの |
|---|---|---|
| 自作の一覧 `data/english/loanwords.txt` | MIT OR Apache-2.0 | ほかの 2 つにない語。つづりは、いちばん先に出す |
| Sudachi の同義語辞書 `synonyms.txt` | Apache-2.0 | 同じ語彙素の、カタカナと英字の表記の組 |
| EJDict-hand | CC0 | 意味の欄が、見出しと音の近いカタカナ語のもの |

略語(`AP` など)は入れない。英語が `-er`・`-or`・`-y` などで終わる語は、語尾の「ー」がある形とない形の両方を入れる。

```sh
scripts/fetch/sudachi.sh                     # synonyms.txt も取得する
scripts/fetch/ejdict.sh
kinamoci-dictool import-loanwords            # data/candidates/loanwords.tsv を作り直す
```

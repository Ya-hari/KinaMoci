# 英単語の辞書パック(english.kmdic)

日本語と英語の自動の見分け([english-detect-plan.md](english-detect-plan.md))に使う、英単語の辞書パック。元データは EJDict-hand(英和辞書。**CC0**)の見出しだけ(意味の文は使わない)。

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

## 辞書の符号

辞書の読みの符号は、**全角の英字(`Ａ`〜`Ｚ`・`ａ`〜`ｚ`)を、半角の英字と同じ符号にする**(`kinamoci-dict` の `kana.rs`)。入力中の読みは、かなにならない英字を全角で持つため。符号を読みに戻すと、半角になる。作った辞書の読み方は変わらない(使える文字が増えただけ)。

## このパックを読み込むのは

サーバーは、データのディレクトリに `english.kmdic` があれば読み込む(なくても動く)。辞書パックの名前が `english` の辞書を、英単語の辞書として見分ける(`Converter::english_dictionary`)。

- 設定 `conversion.english_detect`(既定はオン)がオフなら、変換に使わない(辞書がないときと同じ)
- 英単語の語は、打ち間違いの吸収で「怪しい語」にしない。打ち間違いを直した語として、英単語は作らない(英語の打ち間違いは、0.5 では直さない)
- 動きと測った数は [ime.md](ime.md) の「日本語と英語の自動の見分け」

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

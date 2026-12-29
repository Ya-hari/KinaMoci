# 第三者のライセンス

KinaMoci のリポジトリと実行ファイルに含まれる、第三者の著作物と、その表示です。**バイナリを配るときは、このファイルも一緒に配ります。**

ここに書かないもの:

- 辞書パックの元データ: [sources.toml](sources.toml) と、各ファイルの中の表示(`kinamoci-dictool licenses` で一覧を出せます)
- 依存している Rust の crate: 許可するライセンスは [deny.toml](deny.toml)

## 言語モデル(`lm.kmlm`)

**このファイルは、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: 配布するパッケージの `data\lm.kmlm`(リポジトリには入っていません)
- 中身: Wikipedia 日本語版の文章から数えた、単語の 3-gram の統計。文章を語に区切り直して、出現の回数から確率を求め、少ないものを間引いています(元の文章は含みません)
- 出典: Wikipedia 日本語版の執筆者(<https://ja.wikipedia.org/>)。2025-12-29 の CirrusSearch のダンプ(content)
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>
- 無保証です。条件は、上のライセンスのとおりです

## 英語版 Wikipedia の語(`english-wiki.kmdic`)

**このファイルと、もとの一覧は、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/english/wikipedia-words.tsv](data/english/wikipedia-words.tsv) と、そこから作った、配布するパッケージの `data\english-wiki.kmdic`
- 中身: 英語版 Wikipedia の記事でよく使われる英単語や名前の一覧。記事の文章は含みません
- 出典: Wikipedia 英語版の執筆者(<https://en.wikipedia.org/>)。2026-12-01 のダンプの一部(約 69 万記事)
- 変更: 100 記事以上に出た語から、今の英単語の辞書にある語、日本語のローマ字と見分けにくい語、知っている語を打つ途中で切る所がずれる語を除き、読みと品詞とコストを付けています
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>。改変して配るときは、同じライセンスで配る必要があります
- 無保証です。Wikipedia や執筆者の関与や許可を示すものではありません

## 英語版 Wiktionary の語(`english-wiktionary.kmdic`)

**このファイルと、もとの一覧は、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/english/wiktionary-words.tsv](data/english/wiktionary-words.tsv) と、そこから作った、配布するパッケージの `data\english-wiktionary.kmdic`
- 中身: 英語版 Wiktionary の見出しにある、ふつうの英単語と、その変化形(複数形・過去形など)の一覧。意味の文と例文は含みません
- 出典: Wiktionary 英語版の執筆者(<https://en.wiktionary.org/>)。2026-12-01 のダンプ。よく使う語かどうかは、Wikipedia 英語版(<https://en.wikipedia.org/>)に出た記事の数で決めました
- 変更: 古い語・まれな語・方言・俗語と、今の英単語の辞書にある語、名前、日本語のローマ字と見分けにくい語を除き、読みと品詞とコストを付けています
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>。改変して配るときは、同じライセンスで配る必要があります
- 無保証です。Wiktionary や執筆者の関与や許可を示すものではありません

## 英語のつづりと書き方の表(`wikipedia-spellings.tsv`)

**このファイルは、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/english/wikipedia-spellings.tsv](data/english/wikipedia-spellings.tsv) と、配布するパッケージの `data\wikipedia-spellings.tsv`(同じもの。実行ファイルには組み込みません)
- 中身: カタカナ語の読みと英語のつづりの組、小文字の英単語とふつうの書き方(`github` と `GitHub`)の組。記事の文章は含みません
- 出典: Wikipedia 日本語版の執筆者(<https://ja.wikipedia.org/>)と、Wikipedia 英語版の執筆者(<https://en.wikipedia.org/>)。どちらも 2026-12-01 のダンプ(記事の題、言語間のリンク、英語版の本文の一部)
- 変更: 日本語版の題と英語版の題のうち、音の近いものだけを残し、読みで引ける形にしています。書き方は、英語版の本文で多いものです。KinaMoci の作者が書いた一覧([data/english/spellings.txt](data/english/spellings.txt)。コードと同じライセンス)も足しています
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>。改変して配るときは、同じライセンスで配る必要があります
- 無保証です。Wikipedia や執筆者の関与や許可を示すものではありません

## 固有名詞パック(`names.kmdic`)

**このファイルは、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: 配布するパッケージの `data\names.kmdic`(リポジトリには入っていません)
- 中身: Wikipedia 日本語版の記事の題とよみ、文章に出た回数から作った、人名・地名・組織・作品などの読みと表記。記事の文章は含みません
- 出典: Wikipedia 日本語版の執筆者(<https://ja.wikipedia.org/>)。2025-12-29 の CirrusSearch のダンプ(content)
- 変更: 10 回以上出た語から、今の辞書にある語、今の変換で 1 位に出る語、よみが題と合わない語、性に関する語を除き、品詞とコストを付けています
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>。改変して配るときは、同じライセンスで配る必要があります
- 一部の語の表記とよみは、SudachiDict(Apache-2.0、BSD-3-Clause)のものです。文書は、ファイルの META に入っています
- 無保証です。Wikipedia や執筆者の関与や許可を示すものではありません

## JMdict(ふつうの言葉のパック `jmdict.kmdic`)

**このファイルと、もとの一覧は、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/packs/jmdict.tsv](data/packs/jmdict.tsv) と、そこから作った、配布するパッケージの `data\jmdict.kmdic`
- 中身: JMdict の見出しから選んだ、日本語の言葉の表記・よみ・品詞。英語の意味は含みません
- 出典: This package uses the [JMdict/EDICT](https://www.edrdg.org/wiki/index.php/JMdict-EDICT_Dictionary_Project) dictionary files. These files are the property of the [Electronic Dictionary Research and Development Group](https://www.edrdg.org/), and are used in conformance with the Group's [licence](https://www.edrdg.org/edrdg/licence.html). 2026-12-28 の版
- 変更: 今の辞書にある語、古い語、まれな語、専門の語、性や差別に関わる語、Wikipedia の文に出た回数の少ない語を除き、活用した形とコストを付けています
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>。改変して配るときは、同じライセンスで配る必要があります
- 無保証です。EDRDG の関与や許可を示すものではありません

## 法令用語日英標準対訳辞書と JMdict(法律のパック `law.kmdic`)

**このファイルと、もとの一覧は、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/packs/law.tsv](data/packs/law.tsv) と、そこから作った、配布するパッケージの `data\law.kmdic`
- 中身: 次の 2 つの元データの見出しから選んだ、法律や裁判の言葉の表記とよみ。訳語・用例・英語の意味は含みません。どの語がどちらから来たかは、`law.tsv` の 6 列目にあります
  - 「法令用語日英標準対訳辞書 19.0 版」(法務省、日本法令外国語訳データベースシステム)。<https://www.japaneselawtranslation.go.jp/ja/dicts/download>、2026 年 12 月 29 日に取得。[公共データ利用規約(第1.0版)](https://www.digital.go.jp/resources/open_data/public_data_license_v1.0)(PDL1.0)
  - JMdict(EDRDG)。出典と条件は、上の「JMdict」と同じ(CC BY-SA 4.0)
- 変更: KinaMoci が加工しています。今の辞書にある語、今の変換で 1 位に出る語、文に近い言い回しを除き、品詞とコストを付けています
- ライセンス: パックの全体を Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)で配ります。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>
- 無保証です。法務省や EDRDG が作ったものではなく、関与や許可を示すものでもありません

## JMdict(IT のパック `it.kmdic`)

- 対象: [data/packs/it.tsv](data/packs/it.tsv) と、そこから作った、配布するパッケージの `data\it.kmdic`
- 中身: JMdict の IT の印の語から選んだ、表記とよみ。英語の意味は含みません
- 出典と条件は、上の「JMdict」と同じ(EDRDG。CC BY-SA 4.0。**KinaMoci のコードとは別のライセンス**)。KinaMoci が加工しています
- 無保証です。EDRDG の関与や許可を示すものではありません

## 医療のパック(`medical.kmdic`)

**このファイルと、もとの一覧は、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/packs/medical.tsv](data/packs/medical.tsv) と、そこから作った、配布するパッケージの `data\medical.kmdic`
- 中身: 薬・病気・体の部位・検査の名前の、表記とよみ。どの語がどこから来たかは、`medical.tsv` の 6 列目にあります
- 元データ:
  - JMdict(EDRDG)。出典と条件は、上の「JMdict」と同じ(CC BY-SA 4.0)
  - Wikidata(<https://www.wikidata.org/>)の日本語の名前。[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/deed.ja)。2026-12-29 に取得
  - 「処方箋に記載する一般名処方の標準的な記載(一般名処方マスタ)」(厚生労働省、2026-12-04 版と 2026-11-13 版。<https://www.mhlw.go.jp/>)を加工して作成。[公共データ利用規約(第1.0版)](https://www.digital.go.jp/resources/open_data/public_data_license_v1.0)
  - 万病辞書 2021-06 版(奈良先端科学技術大学院大学 ソーシャル・コンピューティング研究室。<https://sociocom.naist.jp/manbyou-dic/>)の信頼度 A・B の語。[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/deed.ja)
- よみは、今の辞書、JMdict、Wiktionary、Wikipedia の題、万病辞書を突き合わせて確かめています
- 変更: KinaMoci が加工しています。今の辞書にある語、今の変換で 1 位に出る語などを除き、品詞とコストを付けています
- ライセンス: パックの全体を Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)で配ります。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>
- 診療や調剤の判断に使うものではありません。無保証です。元データの作者や厚生労働省の関与や許可を示すものではありません

## 青空文庫(文学パック)

- 対象: [data/packs/literature.tsv](data/packs/literature.tsv) と、配布するパッケージの `data\literature.kmdic`
- 中身: 青空文庫の、著作権の切れた作品のルビから取り出した、読みと表記の組。作品の文章は含みません。KinaMoci が選び、差別的な語などを除いています
- 出典: 青空文庫(<https://www.aozora.gr.jp/>)。入力・校正は、青空文庫のボランティアの皆さん。本文は <https://github.com/aozorahack/aozorabunko_text>(0984f7dc18a2270bdfd2ff99bf14fd1b3ebb4f65)から取得しました
- 条件: [青空文庫収録ファイルの取り扱い規準](https://www.aozora.gr.jp/guide/kijyunn.html)(著作権の切れた作品は、自由に複製・再配布・翻案できる)
- 作品を選ぶのに、青空文庫の「作家別作品一覧」(CSV、[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/deed.ja))を使いました。一覧の中身は含みません
- 青空文庫の関与や許可を示すものではありません

## オタクパック(KinaMoci の自作)

第三者の著作物ではありませんが、コードとライセンスが違うので、ここに書きます。

- 対象: [data/packs/otaku.tsv](data/packs/otaku.tsv) と、配布するパッケージの `data\otaku.kmdic`
- 中身: KinaMoci の持ち主(やーはり)が手で書いた、アニメ・ゲーム・ネットの言葉の読みと表記
- ライセンス: [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/deed.ja)(だれでも自由に使えます)
- 作品名やキャラクター名などは、それぞれの権利者のものです。権利者の関与や許可を示すものではありません

## zenz の補正のモデル(`zenz.gguf`)

**このファイルは、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: 配布するパッケージの `data\zenz.gguf`(リポジトリには入っていません)。出典・ライセンス・ハッシュは、隣の `zenz.gguf.meta.json` にもあります
- 中身: かな漢字変換のモデル zenz-v3.2-xsmall(GGUF、Q5_K_M)
- 作者・入手先: Keita Miwa(<https://huggingface.co/Miwa-Keita/zenz-v3.2-xsmall-gguf>、42cab8392a3727d1cf80932cf2275b7d523fbb9f)
- 変更: なし(ファイルの名前だけを変えています)
- ライセンス: Creative Commons 表示-継承 4.0 国際(CC BY-SA 4.0)。<https://creativecommons.org/licenses/by-sa/4.0/deed.ja>。改変して配るときは、同じライセンスで配る必要があります
- 無保証です

## haas-asr(音声入力の前処理とデコード)

- 対象: [crates/kinamoci-voice/src/mel.rs](crates/kinamoci-voice/src/mel.rs) と [crates/kinamoci-voice/src/haas.rs](crates/kinamoci-voice/src/haas.rs)。third-intelligence/haas-asr の `ondevice/common/`・`ondevice/onnx/` の Python のコードをもとに、Rust に書き直し、使わない機能を除いています
- 入手先: <https://github.com/third-intelligence/haas-asr>(e8764a8b01a3db66b1260eb43b424c3a3536828a)
- 作者: Third Intelligence
- ライセンス: Apache-2.0([LICENSE-APACHE](LICENSE-APACHE) と同じ文)

## ONNX Runtime(音声入力)

- 対象: 配布するパッケージの `bin\onnxruntime.dll`(リポジトリには入っていません)。ONNX Runtime 1.32.0 を、利用状況の収集を外して、手を加えずにビルドしたものです([作り方](docs/dev/voice-input.md))
- 入手先: <https://github.com/microsoft/onnxruntime>(fab30a46491a40f5e4c968b80e8a59acbbb91b53)
- 作者: Microsoft Corporation
- ライセンス: MIT。全文と、中に含まれるものの表示は、パッケージの `licenses\onnxruntime\` の `LICENSE` と `ThirdPartyNotices.txt`

### Eigen(`onnxruntime.dll` の中)

- ライセンス: **MPL-2.0**(<https://mozilla.org/MPL/2.0/>)。この条件は Eigen のファイルにだけかかり、KinaMoci のコードは MIT OR Apache-2.0 のままです
- 変更: ONNX Runtime が、ビルドのときに当てる 2 つの修正だけ
- **ソースコード: 修正を当てた Eigen 5.0.1 のソースを、KinaMoci の[リリース](https://github.com/Ya-hari/KinaMoci-ime/releases)に、`eigen-5.0.1-onnxruntime-1.32.0.tar.gz` として一緒に付けています**

## llama.cpp・ggml(変換の補正 zenz)

- 対象: 配布するパッケージの `bin\kinamoci-zenz.exe` に組み込まれます(リポジトリには入っていません)。crate `llama-cpp-sys-2` 0.1.161 に入っているものです
- 入手先: <https://github.com/ggml-org/llama.cpp>
- ライセンス: MIT(下の 3 つの著作権表示に、同じ許諾の文がかかります)

```text
Copyright (c) 2023-2026 The ggml authors
Copyright 2024 Mozilla Foundation (ggml/src/ggml-cpu/llamafile/sgemm.cpp)
Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng (ggml/src/ggml-cpu/ops.cpp)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## カタカナ語の英語のつづりの表

- 対象: [data/candidates/loanwords.tsv](data/candidates/loanwords.tsv)。カタカナ語の読みから、英語のつづりを引く表です。次のデータから、対応する組だけを取り出し、読みで引ける形に作り直しています(`kinamoci-dictool import-loanwords`)
  - SudachiDict の同義語辞書(`src/main/text/synonyms.txt`)
    - 入手先: <https://github.com/WorksApplications/SudachiDict>(830bf9e1313f6f75235ba87ee041e144dbcad8c1)
    - 著作権表示: Copyright (c) 2017-2023 Works Applications Co., Ltd.
    - ライセンス: Apache-2.0([LICENSE-APACHE](LICENSE-APACHE) と同じ文)
  - EJDict-hand(<https://github.com/kujirahand/EJDict>)。CC0 1.0 Universal(パブリックドメイン)
  - KinaMoci の作者が書いた一覧([data/english/loanwords.txt](data/english/loanwords.txt))。コードと同じライセンス
- 実行ファイルに組み込まれます(`kinamoci-core` を含むもの)

## Mozc のローマ字表と、記号・絵文字・顔文字・単漢字・異体字の表

- 対象: [data/romaji/default.tsv](data/romaji/default.tsv)。Mozc の `src/data/preedit/romanji-hiragana.tsv` をもとに、形式と並びを変え、項目を足し引きしています
- 対象: [data/candidates/](data/candidates/) の、`loanwords.tsv` を除く表。Mozc の `src/data/symbol/symbol.tsv`・`src/data/emoji/emoji_data.tsv`・`src/data/emoticon/emoticon.tsv`・`src/data/single_kanji/single_kanji.tsv`・`src/data/single_kanji/variant_rule.txt` から、読みで引ける形に作り直し、一部を除いています(`kinamoci-dictool import-candidates`)
- 実行ファイルに組み込まれます(`kinamoci-core` を含むもの)
- 入手先: <https://github.com/google/mozc>
- ライセンス: BSD-3-Clause

```text
Copyright 2010-2018, Google Inc.
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
  * Redistributions in binary form must reproduce the above
    copyright notice, this list of conditions and the following disclaimer
    in the documentation and/or other materials provided with the
    distribution.
  * Neither the name of Google Inc. nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## 薬と病名の一覧(打ち間違いの直しの守り)

**この一覧は、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: [data/medical/names.tsv](data/medical/names.tsv)。変換のサーバーの実行ファイルに組み込まれます
- 中身: 薬と病名の表記と、そのよみを打つキー。打ち間違いを直すときに、黙って別の名前に変えないために使います。診療や調剤の判断に使うものではありません
- 作り方と変更: `scripts/corpus/medical_names.py`。下の 3 つから名前を選び、塩や水和物などの部分を分け、よみを付け、打つキーに直しています。よみの一部は、Mozc の辞書と SudachiDict から取っています(表示は [sources.toml](sources.toml) と、辞書パックの中)
- 出典:
  - 「処方箋に記載する一般名処方の標準的な記載(一般名処方マスタ)」(厚生労働省、2026-12-04 版と、バイオ後続品の 2026-11-13 版。<https://www.mhlw.go.jp/>)を加工して作成。[公共データ利用規約(第1.0版)](https://www.digital.go.jp/resources/open_data/public_data_license_v1.0)
  - 万病辞書 2021-06 版(奈良先端科学技術大学院大学 ソーシャル・コンピューティング研究室。<https://sociocom.naist.jp/manbyou-dic/>)のうち、信頼度 A・B の語。[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/deed.ja)
  - Wikidata(<https://www.wikidata.org/>)の、薬と病気の項目の日本語の名前。[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/deed.ja)
- 無保証です。厚生労働省や作者の関与や許可を示すものではありません

## Tatoeba の文(評価セット)

**このファイルは、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: リポジトリの `data/eval/tatoeba/english.tsv`(英語 5000 文)と `japanese.tsv`(日本語 10000 文と、その読み)。変換の精度を測るためだけのもので、**配布するパッケージには入っていません**
- 出典: Tatoeba(<https://tatoeba.org/>)の執筆者。2026-12-26 の週次のファイル。文ごとの ID と作者は、各行の最後の列にあります(元の文は `https://tatoeba.org/sentences/show/<文の ID>`)
- 変更: 決まった乱数で一部の文を選びました。文は変えていません。日本語の読みは、Tatoeba のふりがなを、ひらがなだけの文に直したものです。全角の数字を半角にした文も、正解の 1 つとして足しています
- ライセンス: Creative Commons 表示 2.0 フランス(CC BY 2.0 FR)。<https://creativecommons.org/licenses/by/2.0/fr/>
- 無保証です。条件は、上のライセンスのとおりです

## Tatoeba から作った、英語の見分けの表

**このファイルは、KinaMoci のコード(MIT OR Apache-2.0)とは別のライセンスです。**

- 対象: `data/english/typed-lang.tsv`(配布するパッケージでは `data` フォルダの `typed-lang.tsv`)
- 出典: Tatoeba(<https://tatoeba.org/>)の執筆者。2026-12-26 の週次のファイル(英語と日本語の文)
- 変更: 文を語に分けて数え、「英語らしさ」の点に直しました。元の文は入っていません。1 人の作者の重みは、全体の 1% までに抑えています。作り方は `scripts/corpus/typed_lang.py`
- ライセンス: Creative Commons 表示 2.0 フランス(CC BY 2.0 FR)。<https://creativecommons.org/licenses/by/2.0/fr/>
- 無保証です。条件は、上のライセンスのとおりです

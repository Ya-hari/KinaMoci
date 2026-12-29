# ライセンスの詳しい説明

コードは **MIT OR Apache-2.0** です。[LICENSE-MIT](../../LICENSE-MIT) と [LICENSE-APACHE](../../LICENSE-APACHE) の、どちらか好きな方の条件で使えます。著作権は ya-hari にあります。

第三者の著作物の表示は [THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md) にあります。組み込みのローマ字表(`data/romaji/default.tsv`)は、Mozc の表(BSD-3-Clause)をもとにしています。

**辞書やデータのパック**(辞書パック・n-gram など)には、コードのライセンスは及びません。それぞれの元データのライセンスに従います(下の表)。

リポジトリに入れている自作のテストデータ(`data/eval/sample.tsv`、`data/testdict/` など)も、コードと同じ MIT OR Apache-2.0 です。ただし、`data/eval/sudachi-sample.tsv`(SudachiDict の語)と、その語を含む `data/eval/baseline/` の評価結果は、元データである SudachiDict(Apache-2.0)のライセンスに従います([data/eval/README.md](../../data/eval/README.md))。

辞書データには、それぞれの出典のライセンスが適用されます。出典とライセンスは [sources.toml](../../sources.toml) にまとめてあり、辞書ファイルの META にも同梱が必要な文書ごと入ります。パックごとのライセンスの一覧は、`kinamoci-dictool licenses <ファイル>` で出せます(使い方は [docs/dev/packs.md](packs.md))。

| 出典 | ライセンス | 備考 |
|---|---|---|
| Mozc の辞書(`src/data/dictionary_oss`) | BSD-3-Clause、NAIST-2003(IPAdic)、沖縄辞書(パブリックドメイン) | 配布するときは、Mozc の LICENSE と dictionary_oss/README.txt の文面を同梱する |
| SudachiDict(core の small_lex・core_lex) | Apache-2.0(UniDic の一部は BSD-3-Clause) | 配布するときは、LICENSE-2.0.txt と LEGAL の文面を同梱する。LEGAL には UniDic・NEologd とその元データ(はてなキーワード・郵便番号データなど)の表示がある |
| Wikipedia 英語版(語の一覧とつづりの表) | CC-BY-SA-4.0 | よく使われる語の一覧(`data/english/wikipedia-words.tsv`)と、その辞書パック `english-wiki`、英語のつづりの表(`data/english/wikipedia-spellings.tsv`。日本語版の題も使う)。コードや、ほかの英単語の辞書とは別のファイルにする |
| JMdict(EDRDG) | CC-BY-SA-4.0 | ふつうの言葉の一覧(`data/packs/jmdict.tsv`)と、その辞書パック `jmdict`。ほかの辞書とは別のファイルにする |
| JMdict(IT のパック) | CC-BY-SA-4.0 | IT の言葉の一覧(`data/packs/it.tsv`)と、その辞書パック `it` |
| Wikidata・一般名処方マスタ・万病辞書 | CC0-1.0・PDL1.0・CC-BY-4.0 | JMdict の医学の語と合わせた一覧(`data/packs/medical.tsv`)と、その辞書パック `medical`。パックの全体は CC BY-SA 4.0 で配る |
| 法令用語日英標準対訳辞書(法務省) | PDL1.0(公共データ利用規約) | JMdict の法律の語と合わせた一覧(`data/packs/law.tsv`)と、その辞書パック `law`。パックの全体は CC BY-SA 4.0 で配る |
| Wiktionary 英語版(英単語の一覧) | CC-BY-SA-4.0 | ふつうの英単語と変化形の一覧(`data/english/wiktionary-words.tsv`)と、その辞書パック `english-wiktionary`。ほかの英単語の辞書とは別のファイルにする |
| Wikipedia 日本語版(CirrusSearch のダンプ) | CC-BY-SA-4.0 | ここから作るデータ(n-gram、固有名詞パックなど)も CC BY-SA として扱い、base とは別のパックにする。コーパスと評価セットは、リポジトリに入れない。配布するときは、執筆者の表示(sources.toml の attribution)を同梱する |

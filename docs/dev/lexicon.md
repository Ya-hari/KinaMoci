# JMdict と Wiktionary の取り込み

ふつうの言葉・英単語・分野の辞書パック([計画](../plans/dictionary-plan-110.md))の材料を、JMdict と Wiktionary から作る道具の説明です。パックにする決まりと測った結果は、[packs.md](packs.md) に書きます。

**できるものは、どれも CC BY-SA 4.0 です。** `work/` に置き、リポジトリには入れません。

## 流れ

Linux の VM で動かします。

```sh
bash scripts/fetch/jmdict.sh
bash scripts/fetch/wiktionary.sh ja
bash scripts/fetch/wiktionary.sh en        # 約 1.7 GB

# 1. 材料の一覧(表記・よみ・品詞・印・分野)を作る
D=work/sources/wiktionary
python3 -I scripts/packs/jmdict.py
python3 -I scripts/packs/wiktionary.py ja $D/jawiktionary-20261201-pages-articles.xml.bz2
python3 -I scripts/packs/wiktionary.py en $D/enwiktionary-20261201-pages-articles.xml.bz2

# 2. Wikipedia の文に、語が何回出たかを数える
python3 scripts/corpus/wiki_names.py --out work/corpus/lexicon count --words <1 列目が表記の一覧> --jobs 5
```

| できるもの | 中身 |
|---|---|
| `work/packs/jmdict-words.tsv` | JMdict の語 |
| `work/packs/wiktionary-ja-words.tsv` | 日本語版 Wiktionary の、日本語の項目 |
| `work/packs/wiktionary-en-words.tsv` | 英語版 Wiktionary の、日本語の項目 |
| `work/packs/wiktionary-english.tsv` | 英語版 Wiktionary の、英語の見出しと変化形 |
| `work/corpus/lexicon/counts/` | 語が Wikipedia の文に出た回数 |

## 印

| 印 | 意味 |
|---|---|
| `old` | どの意味も、古い・まれ・歴史上の語 |
| `form` | JMdict で、古い・まちがい・検索のためだけ・めったに使わない、とされた表記やよみ |
| `uk` | JMdict で、ふつうはかなで書くとされた語の、漢字の表記 |
| `common` | JMdict で、よく使うとされた語 |
| `rude` | 性や差別に関わる語 |

## 気をつけること

- 使うのは、見出し・よみ・品詞・印・分野だけ。**Wiktionary の意味の文と例文、JMdict の英語の意味は、ここでは使わない**
- 回数は、表記ごとの数。よみが 2 つある表記(「四方」の「しほう」「よほう」)では、ふつうのよみの回数が混ざる
- 日本語版 Wiktionary は、書き方が決まっていない項目が多い。よみは、別の元データと合うものだけを使う
- JMdict は、マイナー版の前に新しくする([release.md](release.md))

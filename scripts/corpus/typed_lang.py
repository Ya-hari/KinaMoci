#!/usr/bin/env python3
"""打ったキーの 1 区切り(空白まで)が、英語か、日本語のローマ字かを見分ける表(data/english/typed-lang.tsv)を作る。

使い方(先に、scripts/corpus/tatoeba.py --prepare を動かしておく。Sudachi も要る):
  python3 scripts/corpus/typed_lang.py

表の中身: 語ごとの点と、3 文字の並びごとの点(どちらも、ln(英語で出る確率 / 日本語のローマ字で出る確率) の 10 倍)。
大きいほど英語らしい。表にない語は、3 文字の並びの点を足して決める。元の文は入っていない。
説明と、偏りの抑え方は docs/dev/english-context.md。できた表は、Tatoeba 由来(CC BY 2.0 FR)。
"""

import argparse
import bz2
import collections
import itertools
import json
import math
import os
import re
import subprocess
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
AUTHOR_CAP = 0.01  # 1 人の作者の重みは、全体の語の数の、この割合まで
WORD_FLOOR = 0.2  # 3 文字の並びから見た確率を、混ぜる割合
# 使う側(crates/kinamoci-core/src/typed_lang.rs)の決まりと同じ値。日本語が続いた形に見える英単語を、必ず表に入れる
ENTER, JAPANESE_TAIL = 80, -20
PARTICLES = ("no", "de", "to", "ni", "wo", "ha", "ga", "mo", "made")
ALPHABET = "abcdefghijklmnopqrstuvwxyz'^$"


# ---- 日本語: かな → ローマ字

ROWS = dict(zip(
    ["", "k", "s", "t", "n", "h", "m", "r", "g", "z", "d", "b", "p"],
    "あいうえお かきくけこ さしすせそ たちつてと なにぬねの はひふへほ まみむめも らりるれろ がぎぐげご ざじずぜぞ だぢづでど ばびぶべぼ ぱぴぷぺぽ".split(),
))
KUNREI = {k: c + v for c, row in ROWS.items() for k, v in zip(row, "aiueo")}
KUNREI |= {"や": "ya", "ゆ": "yu", "よ": "yo", "わ": "wa", "を": "wo", "ー": "-", "ゔ": "vu"}
KUNREI |= {"ぁ": "la", "ぃ": "li", "ぅ": "lu", "ぇ": "le", "ぉ": "lo"}
HEPBURN = KUNREI | {"し": "shi", "ち": "chi", "つ": "tsu", "ふ": "fu", "じ": "ji"}
SMALL = {"ゃ": "a", "ゅ": "u", "ょ": "o"}
FOREIGN = {"ふぁ": "fa", "ふぃ": "fi", "ふぇ": "fe", "ふぉ": "fo", "てぃ": "thi", "でぃ": "dhi", "うぃ": "wi", "うぇ": "we", "しぇ": "she", "じぇ": "je", "ちぇ": "che"}


def romaji(kana: str, hepburn: bool, double_n: bool) -> str:
    """打ち方の 1 つ。ローマ字にできなければ空。"""
    table, out, i, double = HEPBURN if hepburn else KUNREI, "", 0, False
    while i < len(kana):
        c, pair = kana[i], kana[i:i + 2]
        if c == "っ":
            double, i = True, i + 1
            continue
        if c == "ん":
            following = romaji(kana[i + 1:i + 2], hepburn, True) if kana[i + 1:i + 2] not in ("", "ん", "っ") else ""
            piece, i = "nn" if double_n or not following or following[0] in "aiueony" else "n", i + 1
        elif pair in FOREIGN:
            piece, i = FOREIGN[pair], i + 2
        elif len(pair) == 2 and pair[1] in SMALL and c in table:
            head = {"し": "sh", "ち": "ch", "じ": "j"}.get(c) if hepburn else None
            piece, i = (head or table[c][:-1] + "y") + SMALL[pair[1]], i + 2
        elif c in table:
            piece, i = table[c], i + 1
        else:
            return ""
        if double:
            piece, double = piece[0] + piece, False
        out += piece
    return out


def clauses(texts: list, sudachi: str, dic: str):
    """文ごとに、Space を押しそうな区切り(自立語 + 助詞など)のよみ。"""
    run = subprocess.run(
        [sudachi, "-a", "-m", "C", "--split-sentences", "no", "-l", dic],
        input="\n".join(texts) + "\n", capture_output=True, text=True, encoding="utf-8", check=True,
    )
    for sentence in run.stdout.split("EOS\n")[:-1]:
        out: list = []
        # splitlines() は、文の中の U+2028 などでも切ってしまう
        for line in filter(None, sentence.split("\n")):
            f = line.split("\t")
            reading = "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヴ" else c for c in f[4])
            if f[1].startswith(("補助記号", "空白")) or not reading:
                out.append("")
            elif out and out[-1] and f[1].startswith(("助詞", "助動詞", "接尾辞")):
                out[-1] += reading
            else:
                out.append(reading)
        yield [c for c in out if c]


# ---- 数える

def author_weights(totals: collections.Counter) -> dict:
    cap = sum(totals.values()) * AUTHOR_CAP
    return {author: min(1.0, cap / n) for author, n in totals.items() if n}


def english_counts(source: Path, evaluation: Path) -> collections.Counter:
    skip = {line.split("\t")[5].split(" ")[0] for line in open(evaluation, encoding="utf-8") if not line.startswith("#")}
    per_author: dict = collections.defaultdict(collections.Counter)
    with bz2.open(source, "rt", encoding="utf-8") as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            if p[0] not in skip and p[3] not in ("", "\\N"):
                per_author[p[3]].update(w.lower() for w in re.findall(r"[A-Za-z]+(?:'[A-Za-z]+)*", p[2].replace("’", "'")))
    weights = author_weights(collections.Counter({a: sum(c.values()) for a, c in per_author.items()}))
    counts: collections.Counter = collections.Counter()
    users: collections.Counter = collections.Counter()
    for author, words in per_author.items():
        for word, n in words.items():
            counts[word] += n * weights[author]
            users[word] += 1
    # 1 人しか使っていない語は、打ち間違いや、その人だけの語が多い
    return collections.Counter({w: n for w, n in counts.items() if users[w] >= 2 and len(w) <= 20})


def japanese_counts(readings: Path, sudachi: str, dic: str) -> collections.Counter:
    rows = [line.rstrip("\n").split("\t") for line in open(readings, encoding="utf-8") if not line.startswith("#")]
    rows = [r for r in rows if r[5] != "eval"]
    weights = author_weights(collections.Counter(r[1] for r in rows))
    counts: collections.Counter = collections.Counter()
    for row, sentence in zip(rows, clauses([r[2] for r in rows], sudachi, dic)):
        for clause in sentence:
            for hepburn in (True, False):
                for double_n in (True, False):
                    typed = romaji(clause, hepburn, double_n)
                    if typed:
                        counts[typed] += weights[row[1]] / 4
    return counts


def trigram_logs(counts: collections.Counter) -> dict:
    three: collections.Counter = collections.Counter()
    two: collections.Counter = collections.Counter()
    for word, n in counts.items():
        s = "^^" + "".join(c for c in word if c in ALPHABET) + "$"
        for i in range(2, len(s)):
            three[s[i - 2:i + 1]] += math.sqrt(n)  # よく出る語だけで決まらないように
            two[s[i - 2:i]] += math.sqrt(n)
    return {
        a + b + c: math.log((three[a + b + c] + 0.05) / (two[a + b] + 0.05 * 28))
        for a in ALPHABET[:-1] for b in ALPHABET[:-1] for c in ALPHABET if c != "^"
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", type=Path, default=ROOT / "work/sources/tatoeba/eng_sentences_detailed.tsv.bz2")
    parser.add_argument("--readings", type=Path, default=ROOT / "work/corpus/tatoeba/ja-readings.tsv")
    parser.add_argument("--evaluation", type=Path, default=ROOT / "data/eval/tatoeba/english.tsv")
    parser.add_argument("--out", type=Path, default=ROOT / "data/english/typed-lang.tsv")
    args = parser.parse_args()
    home = Path.home() / "src/sudachi.rs"
    sudachi = os.environ.get("SUDACHI", str(home / "target/release/sudachi"))
    dic = os.environ.get("SUDACHI_DIC", str(home / "system.dic"))

    with ProcessPoolExecutor(2) as pool:
        en_job = pool.submit(english_counts, args.source, args.evaluation)
        ja_job = pool.submit(japanese_counts, args.readings, sudachi, dic)
        en, ja = en_job.result(), ja_job.result()
    te, tj = trigram_logs(en), trigram_logs(ja)
    en_total, ja_total = sum(en.values()), sum(ja.values())

    def spelled(table: dict, word: str) -> float:
        s = "^^" + word + "$"
        return sum(table[s[i - 2:i + 1]] for i in range(2, len(s)))

    def log_p(counts, total, table, word) -> float:
        return math.log((1 - WORD_FLOOR) * counts[word] / total + WORD_FLOOR * math.exp(spelled(table, word)))

    grams = {g: round((te[g] - tj[g]) * 10) for g in te}

    def gram_scores(word: str) -> list:
        s = "^^" + word + "$"
        return [grams[s[i - 2:i + 1]] for i in range(2, len(s))]

    def looks_japanese(word: str) -> bool:
        tail = list(itertools.accumulate(reversed(gram_scores(word))))
        heads = [word.removesuffix(p) for p in PARTICLES if word.endswith(p)]
        return min(tail) < JAPANESE_TAIL or any(len(h) >= 3 and sum(gram_scores(h)) > ENTER for h in heads)

    words = {}
    for word in set(w for w, n in en.items() if n >= 1) | set(w for w, n in ja.items() if n >= 1):
        if any(c not in ALPHABET[:-2] for c in word) or len(word) > 20:
            continue
        score = round((log_p(en, en_total, te, word) - log_p(ja, ja_total, tj, word)) * 10)
        # 並びだけで見ても、同じ向きで、はっきりしている語は、入れなくてよい
        rough = sum(gram_scores(word))
        if max(score, rough) <= -60 or (min(score, rough) >= 100 and not looks_japanese(word)):
            continue
        words[word] = score
    meta = {
        "format": "kinamoci-typed-lang", "name": "typed-lang", "license": "LicenseRef-CC-BY-2.0-FR",
        "description": "打ったキーが英語か日本語のローマ字かを見分ける、語と 3 文字の並びの点",
        "sources": [{
            "id": "tatoeba", "name": "Tatoeba", "homepage": "https://tatoeba.org/", "revision": "2026-12-26 の週次のファイル",
            "license": "LicenseRef-CC-BY-2.0-FR",
            "attribution": "Tatoeba(https://tatoeba.org/)の執筆者の文から数えた統計。CC BY 2.0 FR(https://creativecommons.org/licenses/by/2.0/fr/)。英語と日本語の文を語に分けて数え、点に直した。元の文は含まない",
            "notices": [],
        }],
    }
    with open(args.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("#meta " + json.dumps(meta, ensure_ascii=False, sort_keys=True) + "\n")
        f.write("# scripts/corpus/typed_lang.py で作った。手で直さない。点は、大きいほど英語らしい\n")
        for gram, score in sorted(grams.items()):
            f.write(f"{gram}\t{score}\n")
        f.write("#words\n")
        for word, score in sorted(words.items()):
            f.write(f"{word}\t{score}\n")
    print(f"英語 {len(en)} 種類、日本語 {len(ja)} 種類 → 並び {len(grams)}、語 {len(words)}、{args.out.stat().st_size / 1e6:.2f} MB")
    show = "to the a you that in me have on he are do time like i no de ni wo ga go sore toki prisma uber git github page desu suru".split()
    print({w: words.get(w, "並び %d" % sum(grams[("^^" + w + "$")[i - 2:i + 1]] for i in range(2, len(w) + 3))) for w in show})


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""JMdict と Wiktionary の一覧から、ふつうの言葉の辞書パックのもとの TSV を作る。作り方と決まりは docs/dev/lexicon.md。

使い方:
  python3 -I scripts/packs/words.py jmdict --cut 10 -o work/packs/jmdict.tsv
  python3 -I scripts/packs/words.py wiktionary --cut 20 -o work/packs/wiktionary.tsv

- 今の辞書(Mozc・Sudachi)にない (よみ, 表記) だけを出す。--drop に渡した「もう 1 位に出る語」も外す
- 古い語、まれな語、ふつうはかなで書く語の漢字、性や差別に関わる語、分野の印だけの語(分野パックに入れる)は入れない
- --counts は、Wikipedia の文に出た回数(scripts/corpus/wiki_names.py count --words の結果のフォルダ)。--cut より少ない語は入れない
- 動詞と形容詞は、Mozc の辞書にある同じ活用の語をまねて、活用した形も作る
"""
import argparse
import collections
import csv
import json
import math
import pathlib
import re
import statistics
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from lexicon import KANA, ROOT, full_width, hiragana, read_words  # noqa: E402

KANJI = re.compile(r"[々〆ヶ一-鿿]")
NOUN = "名詞,一般,*,*,*,*,*"
POS = {
    "名詞": NOUN, "サ変": "名詞,サ変接続,*,*,*,*,*", "形容動詞": "名詞,形容動詞語幹,*,*,*,*,*", "副詞": "副詞,一般,*,*,*,*,*",
    "成句": NOUN, "感動詞": "感動詞,*,*,*,*,*,*",
}
# 活用の種類ごとの、まねる語(表記, よみ, 変わらない部分の字数)。よく使い、Mozc に活用が全部ある語
MODELS = {
    "一段": ("見上げる", "みあげる", 1), "五段カ": ("引き抜く", "ひきぬく", 1), "五段ガ": ("受け継ぐ", "うけつぐ", 1),
    "五段サ": ("押し出す", "おしだす", 1), "五段タ": ("解き放つ", "ときはなつ", 1), "五段バ": ("思い浮かぶ", "おもいうかぶ", 1),
    "五段マ": ("読み込む", "よみこむ", 1), "五段ラ": ("走り回る", "はしりまわる", 1), "五段ワ": ("話し合う", "はなしあう", 1),
    "形容詞": ("力強い", "ちからづよい", 1),
}
BAD = {"old", "form", "uk", "rude"}
SAME_READING = 3000  # 今の 1 位の語に負けるはずの語に足すコスト(今の語より上に来ないように)
CLEARLY = 10  # 今の 1 位の語の、この倍より多く出た語だけ、コストを足さない


def mozc_words(folder):
    for path in sorted(folder.glob("dictionary[0-9]*.txt")):
        with open(path, encoding="utf-8") as f:
            for line in f:
                reading, left, right, cost, surface = line.rstrip("\n").split("\t")[:5]
                yield reading, int(left), int(right), int(cost), surface


def load_counts(folder) -> collections.Counter:
    counts: collections.Counter = collections.Counter()
    for path in sorted(folder.glob("*.tsv")):
        with open(path, encoding="utf-8") as f:
            for line in f:
                if line.startswith("t\t"):
                    _, surface, n = line.rstrip("\n").split("\t")
                    counts[full_width(surface)] += int(n)
    return counts


def cost_line(mozc, counts, noun):
    """回数から見たコスト。Mozc の名詞の、回数とコストの関係に直線を当てる。"""
    bins = collections.defaultdict(list)
    best: dict = {}
    for reading, left, _, cost, surface in mozc:
        if left == noun and KANJI.search(surface) and len(surface) > 1:
            best[surface] = min(best.get(surface, cost), cost)
    for surface, cost in best.items():
        if counts[surface] >= 4:
            bins[int(math.log2(counts[surface]))].append(cost)
    points = [(b + 0.5, statistics.median(v), len(v)) for b, v in bins.items() if len(v) >= 30]
    total = sum(p[2] for p in points)
    mx, my = sum(p[0] * p[2] for p in points) / total, sum(p[1] * p[2] for p in points) / total
    slope = sum(p[2] * (p[0] - mx) * (p[1] - my) for p in points) / sum(p[2] * (p[0] - mx) ** 2 for p in points)
    return lambda n: round(min(max(my + slope * (math.log2(max(n, 1)) - mx), 2000), 12000))


def conjugations(mozc, inflects):
    """活用の種類 → [(よみの終わり, 左ID, 右ID, 辞書形とのコストの差, 表記の終わり)]。"""
    out = {}
    for kind, (surface, reading, tail) in MODELS.items():
        stem, sound = surface[:-tail], reading[:-tail]
        # 活用した形だけ(名詞になった形は、まねない)
        rows = [r for r in mozc if r[4].startswith(stem) and r[0].startswith(sound) and len(r[4]) - len(stem) <= 3
                and KANA.fullmatch(r[4][len(stem):] or "ー") and r[1] in inflects]
        base = [r[3] for r in rows if (r[0], r[4]) == (reading, surface)]
        if base:
            out[kind] = sorted({(r[0][len(sound):], r[1], r[2], r[3] - min(base), r[4][len(stem):]) for r in rows})
    return out


def variant(surface, top) -> bool:
    """今の 1 位の語を、別の書き方にしただけの語か(中黒の有無、漢字とかな、違う漢字の送りがなつきの語)。"""
    if surface.replace("・", "") == top.replace("・", ""):
        return True
    shared = set(KANJI.findall(surface)) & set(KANJI.findall(top))
    return bool(shared) and not all(KANJI.fullmatch(c) for c in surface + top)


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("what", choices=["jmdict", "wiktionary"])
    p.add_argument("-o", "--output", type=pathlib.Path, required=True)
    p.add_argument("--cut", type=int, default=10)
    p.add_argument("--lists", type=pathlib.Path, default=ROOT / "work/packs", help="jmdict.py と wiktionary.py の結果のフォルダ")
    p.add_argument("--counts", type=pathlib.Path, default=ROOT / "work/corpus/lexicon/counts")
    p.add_argument("--mozc", type=pathlib.Path, default=ROOT / "work/sources/mozc/src/data/dictionary_oss")
    p.add_argument("--sudachi", type=pathlib.Path, default=ROOT / "work/sources/sudachi")
    p.add_argument("--titles", type=pathlib.Path, help="Wikipedia の題とよみ(wiki_names.py titles の結果)。Wiktionary のよみを確かめる")
    p.add_argument("--drop", type=pathlib.Path, nargs="*", default=[], help="候補の語を今の変換にかけた、kinamoci-eval --save の結果。1 位に出た語を外し、出なかった語は、今の 1 位の語と回数を比べる")
    p.add_argument("--exclude", type=pathlib.Path, nargs="*", default=[], help="入れない語(表記、またはよみ<TAB>表記)")
    p.add_argument("--same-reading", type=int, default=SAME_READING)
    p.add_argument("--words", type=pathlib.Path, help="書いた語(辞書形だけ)を、kinamoci-eval に渡す形でも書く")
    args = p.parse_args()

    names = [line.rstrip("\n").split(" ", 1) for line in open(args.mozc / "id.def", encoding="utf-8")]
    ids = {kind: next(int(n) for n, name in names if name.startswith(head)) for kind, head in POS.items()}
    mozc = list(mozc_words(args.mozc))
    known = {(full_width(r[4]), r[0]) for r in mozc}
    cheapest: dict = {}
    for reading, *_, cost, _ in mozc:
        cheapest[reading] = min(cost, cheapest.get(reading, cost))
    for name in ("small_lex.csv", "core_lex.csv"):
        with open(args.sudachi / name, encoding="utf-8", newline="") as f:
            for row in csv.reader(f):
                if len(row) > 11:
                    known |= {(full_width(row[4]), hiragana(row[11])), (full_width(row[0]), hiragana(row[11]))}
    surfaces = {surface for surface, _ in known}
    counts = load_counts(args.counts)
    expected = cost_line(mozc, counts, ids["名詞"])
    forms = conjugations(mozc, {int(n) for n, name in names if name.startswith(("動詞,自立", "形容詞,自立"))})
    missing = set(MODELS) - set(forms)
    if missing:
        sys.exit(f"まねる語が Mozc の辞書にありません: {missing}")

    dropped, rivals = set(), {}
    for path in args.drop:
        for c in json.loads(path.read_text(encoding="utf-8"))["cases"]:
            if c["rank"] == 1:
                dropped.add((full_width(c["expected"][0]), c["reading"]))
            else:
                rivals[c["reading"]] = full_width(c["top1"])
    exclude = {tuple(line.rstrip("\n").split("\t")[:2]) for path in args.exclude for line in open(path, encoding="utf-8") if not line.startswith("#")}

    jmdict = read_words(args.lists / "jmdict-words.tsv")
    why: collections.Counter = collections.Counter()
    if args.what == "jmdict":
        words = jmdict
    else:
        ja, en = read_words(args.lists / "wiktionary-ja-words.tsv"), read_words(args.lists / "wiktionary-en-words.tsv")
        titles = set()
        if args.titles:
            titles = {(full_width(t[0]), t[1]) for t in (line.split("\t") for line in open(args.titles, encoding="utf-8")) if t[1]}
        written = {surface for surface, _ in jmdict}
        words = {}
        for key in sorted(ja.keys() | en.keys()):
            both = [w for w in (ja.get(key), en.get(key)) if w]
            if key in jmdict:
                continue  # JMdict のほうに入る
            if not KANA.fullmatch(hiragana(key[0])) and len(both) < 2 and key not in titles:
                why["よみが 1 つの元データだけ"] += 1
                continue
            if key[0] in written:
                why["JMdict とよみが違う"] += 1
                continue
            words[key] = tuple(list(dict.fromkeys(x for w in both for x in w[i])) for i in range(3))

    spellings = collections.defaultdict(list)  # よみ → JMdict での書き方
    for surface, reading in jmdict:
        spellings[reading].append(surface)

    out, tests, lower = {}, [], collections.Counter()
    for (surface, reading), (pos, flags, fields) in words.items():
        n = counts[surface]
        if (surface, reading) in known:
            reason = "今の辞書にある"
        elif BAD & set(flags):
            reason = "古い・まれ・ふつうはかな・性や差別"
        elif fields:
            reason = "分野の語"
        elif KANA.fullmatch(surface) or len(surface) < 2 or len(reading) < 2:
            reason = "ひらがなだけ・1 字"
        elif re.search(r"[Ａ-Ｚａ-ｚ０-９]", surface):
            reason = "英数字"
        elif (surface, reading) in dropped:
            reason = "もう 1 位に出る"
        elif (surface,) in exclude or (reading, surface) in exclude:
            reason = "除く一覧"
        elif surface in surfaces and "common" not in flags:
            reason = "表記は今の辞書にあり、よみが違う"  # 「四方/よほう」など。回数は、ふつうのよみのもの
        elif any(
            n < counts[other] or n == counts[other] and other == rivals.get(reading)
            for other in [*spellings[reading], *filter(None, [rivals.get(reading)])] if other != surface and variant(surface, other)
        ) or "・" in surface and (surface.replace("・", ""), reading) in known:
            reason = "もっとよく使う書き方がある"  # 「急がば廻れ」(1 位は「急がば回れ」)、「ジャズ・バンド」など
        elif n < args.cut:
            reason = "回数が少ない"
        else:
            reason = ""
        kind = next((k for k in pos if k in forms or k in ids), None)
        if not reason and "固有名詞" in pos:
            reason = "固有名詞"
        if not reason and (kind is None or (kind in forms and not surface.endswith(MODELS[kind][0][-1]))):
            reason = "品詞が使えない"
        if reason:
            why[reason] += 1
            continue
        rival = counts[rivals.get(reading, "")]
        loses = reading not in rivals or n < CLEARLY * rival or (reading in cheapest and rival == 0)
        lower[loses] += 1
        cost = expected(n) + (args.same_reading if loses else 0)
        rows = [(reading, ids[kind], ids[kind], cost, surface)] if kind in ids else [
            (reading[:-1] + r, left, right, max(cost + more, 1), surface[:-1] + s) for r, left, right, more, s in forms[kind]
        ]
        for r, left, right, c, s in rows:
            if (s, r) not in known:
                key = (r, left, right, s)
                out[key] = min(c, out.get(key, c))
        tests.append(f"{reading}\t{surface}\t{kind}")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with open(args.output, "w", encoding="utf-8", newline="\n") as f:
        for (r, left, right, s), c in sorted(out.items()):
            f.write(f"{r}\t{left}\t{right}\t{c}\t{s}\n")
    if args.words:
        args.words.write_text("".join(t + "\n" for t in sorted(tests)), encoding="utf-8")
    print(f"{args.what}: {len(tests)} 語(活用した形を入れて {len(out)} 行)。今の 1 位に負けるようにした語 {lower[True]}。外した語: " + "、".join(f"{k} {v}" for k, v in why.most_common()))
    print("品詞", collections.Counter(t.split("\t")[2] for t in tests).most_common())


if __name__ == "__main__":
    main()

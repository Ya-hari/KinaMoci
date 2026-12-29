#!/usr/bin/env python3
"""分野の辞書パック(法律など。既定はオフ)のもとの TSV を作る。作り方と決まりは docs/dev/lexicon.md と docs/dev/packs.md。

使い方:
  python3 -I scripts/packs/fields.py law --words work/packs/law-words.tsv -o work/packs/law.tsv   # 1. 候補を全部出す
  (law-words.tsv を今の変換にかけて、kinamoci-eval --save で work/packs/law-now.json に書く)
  python3 -I scripts/packs/fields.py law --drop work/packs/law-now.json --exclude data/packs/law-exclude.tsv -o work/packs/law.tsv     # 2. もう 1 位に出る語を外す

- 1 つのパックに、元データが 2 つ以上混ざる。語ごとに、出典の ID(sources.toml)を 6 列目に書く
- 今の辞書(Mozc・Sudachi)にない (よみ, 表記) だけを出す
- 名詞だけ。文に近い言い回し(「〜することができる」「権利を有する者」など)は入れない
- ふつうの語と同じよみの語は、ふつうの語に負けるようにする(words.py と同じ)。寄せ集めにしかならないよみ(「議決券講師書面」)なら、足した語が勝つ
"""
import argparse
import collections
import csv
import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import medical  # noqa: E402
from lexicon import KANA, ROOT, full_width, hiragana, read_words  # noqa: E402
from words import BAD, CLEARLY, KANJI, POS, SAME_READING, cost_line, load_counts, mozc_words, variant  # noqa: E402

# 名詞でない終わり方(「〜する」「〜により」など)
PHRASE = re.compile(r"(?:[うくすつぬぶむるただなにはのとでがを]|ない|から|より|して|及び|又は|場合|限り|者は)$")
FIELDS = {"law": "law", "it": "it", "medical": "medical"}  # パックの ID → JMdict の分野の印


def law_terms(path) -> dict:
    """法令用語日英標準対訳辞書の見出し。(表記, よみ) → 出典"""
    out = {}
    with open(path, encoding="utf-8-sig", newline="") as f:
        for row in list(csv.reader(f))[1:]:
            surface, reading = row[0].strip(), hiragana(row[1].strip())
            if KANA.fullmatch(reading) and not re.search(r"[…「」、。・()（）]", surface) and not PHRASE.search(surface):
                out[(full_width(surface), reading)] = "law-terms"
    return out


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("what", choices=sorted(FIELDS))
    p.add_argument("-o", "--output", type=pathlib.Path, required=True)
    p.add_argument("--words", type=pathlib.Path, help="書いた語を、kinamoci-eval に渡す形でも書く")
    p.add_argument("--jmdict", type=pathlib.Path, default=ROOT / "work/packs/jmdict-words.tsv")
    p.add_argument("--law-terms", type=pathlib.Path, default=ROOT / "work/sources/law-terms/law-terms.csv")
    p.add_argument("--medical", type=pathlib.Path, default=ROOT / "work/sources/medical", help="scripts/fetch/medical.sh の出力先")
    p.add_argument("--wiktionary", type=pathlib.Path, nargs="*", default=[ROOT / "work/packs/wiktionary-ja-words.tsv", ROOT / "work/packs/wiktionary-en-words.tsv"])
    p.add_argument("--titles", type=pathlib.Path, default=ROOT / "work/corpus/wiki-names/titles.tsv", help="Wikipedia の題とよみ")
    p.add_argument("--counts", type=pathlib.Path, default=ROOT / "work/corpus/lexicon/counts")
    p.add_argument("--mozc", type=pathlib.Path, default=ROOT / "work/sources/mozc/src/data/dictionary_oss")
    p.add_argument("--sudachi", type=pathlib.Path, default=ROOT / "work/sources/sudachi")
    p.add_argument("--drop", type=pathlib.Path, nargs="*", default=[], help="候補を今の変換にかけた、kinamoci-eval --save の結果")
    p.add_argument("--exclude", type=pathlib.Path, nargs="*", default=[], help="入れない語(よみ<TAB>表記)")
    args = p.parse_args()

    names = [line.rstrip("\n").split(" ", 1) for line in open(args.mozc / "id.def", encoding="utf-8")]
    noun, verbal = (next(int(n) for n, name in names if name.startswith(POS[k])) for k in ("名詞", "サ変"))
    mozc = list(mozc_words(args.mozc))
    known = {(full_width(r[4]), r[0]) for r in mozc}
    for name in ("small_lex.csv", "core_lex.csv"):
        with open(args.sudachi / name, encoding="utf-8", newline="") as f:
            for row in csv.reader(f):
                if len(row) > 11:
                    known |= {(full_width(s), hiragana(row[11])) for s in (row[0], row[4])}
    surfaces = {surface for surface, _ in known}
    counts = load_counts(args.counts)
    expected = cost_line(mozc, counts, noun)
    first, rivals = set(), {}
    for path in args.drop:
        for c in json.loads(path.read_text(encoding="utf-8"))["cases"]:
            if c["rank"] == 1:
                first.add((full_width(c["expected"][0]), c["reading"]))
            else:
                rivals[c["reading"]] = full_width(c["top1"])
    exclude = {tuple(line.rstrip("\n").split("\t")[:2]) for path in args.exclude for line in open(path, encoding="utf-8") if not line.startswith("#")}

    jmdict = read_words(args.jmdict)
    why: collections.Counter = collections.Counter()
    words = law_terms(args.law_terms) if args.what == "law" else {}
    if args.what == "medical":
        words = medical.readings(args.medical, args.jmdict, args.wiktionary, args.titles, known)
    for key, (pos, flags, fields) in jmdict.items():
        if FIELDS[args.what] in fields and "固有名詞" not in pos and not BAD & set(flags) and {"名詞", "サ変"} & set(pos):
            words.setdefault(key, "jmdict")

    # 足す語をつなげて読める語は、もう 1 位に出ていても入れる(「性交等」を足すと、「不同意性交等」が「不同意成功等」になるため)
    new = [key for key in words if key not in known and key not in first and key[::-1] not in exclude]
    added = {reading for _, reading in new if len(reading) > 4}

    out, tests, odd, lower = [], [], [], 0
    for (surface, reading), source in sorted(words.items(), key=lambda x: (x[0][1], x[0][0])):
        n = counts[surface]
        rival = rivals.get(reading, "")
        if (surface, reading) in known:
            reason = "今の辞書にある"
        elif not KANJI.search(surface) and not re.search("[ァ-ヶ]", surface) or len(surface) < 2 or len(reading) < 3:
            reason = "ひらがなだけ・1 字・よみが 2 字以下"  # 「図画/とが」が、助詞の「とが」に勝たないように
        elif re.search(r"[・＝=]", surface):
            reason = "中黒などの書き方"  # 「ハード・ディスク」は、「ハードディスク」より上に出さない
        elif re.search(r"[Ａ-Ｚａ-ｚ０-９]", surface):
            reason = "英数字"
        elif re.search(r"を|する|した|べき|又は|及び|若しくは", surface):
            reason = "文に近い言い回し"
        elif (reading, surface) in exclude:
            reason = "除く一覧"
        elif (surface, reading) in first and not any(a in reading and a != reading for a in added):
            reason = "もう 1 位に出る"
        elif rival and (rival, reading) in words and rival != surface or rival and variant(surface, rival) and counts[rival] > n:
            reason = "同じよみの、この分野の語が 1 位・もっとよく使う書き方がある"
        else:
            reason = ""
        if reason:
            why[reason] += 1
            continue
        if surface in surfaces:
            odd.append(f"{surface}/{reading}")
        # 今の 1 位が、1 つの語なら、はっきり多いときだけ勝たせる。寄せ集め(「昔つ」「再広告」)なら、それより多ければ勝たせる
        loses = n < CLEARLY * max(counts[rival], 1) if (rival, reading) in known else counts[rival] > n
        lower += loses
        pos = jmdict.get((surface, reading), ((),))[0]
        pid = verbal if "サ変" in pos else noun
        out.append(f"{reading}\t{pid}\t{pid}\t{expected(n) + (SAME_READING if loses else 0)}\t{surface}\t{source}\n")
        tests.append(f"{reading}\t{surface}\t{source}\n")
    for path, lines in ((args.output, out), (args.words, tests)):
        if path:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("".join(lines), encoding="utf-8", newline="\n")
    by = collections.Counter(t.rstrip("\n").split("\t")[2] for t in tests)
    print(f"{args.what}: {len(out)} 語({dict(by)})。負けるようにした語 {lower}。外した語: " + "、".join(f"{k} {v}" for k, v in why.most_common()))
    print("表記は今の辞書にあり、よみが違う語(目で見る):", " ".join(odd))


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Wikipedia の固有名詞の材料(docs/dev/wiki-names.md)から、パックのもとの TSV を作る。

使い方(Linux の VM で。追加のライブラリは要らない):
  python3 -I scripts/packs/wiki_names.py add 50 work/packs/names-add.tsv   # 辞書にない語を足す
  python3 -I scripts/packs/wiki_names.py fix 50 work/packs/names-fix.tsv   # 今の辞書の語を、出やすくする

- 数は「コーパスに何回以上出た語か」の区切り。「疑う理由」の印がある語は入れない
- fix は、回数から見たコストが、今のコストより 1500 以上小さい語。パックに同じ語を小さいコストで入れると、
  安いほうが使われる(出にくくする直しは、別のパックからはできない)
- 6 列目は、表記とよみの出典(sources.toml の ID)。出た回数は、どれも Wikipedia で数えたもの
- できるものは Wikipedia 由来(CC BY-SA 4.0)なので、リポジトリには入れない。同じ入力からは、同じファイルができる
"""
import argparse
import collections
import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[2]
GAP = 1500  # scripts/corpus/wiki_names.py と同じ
POS = {
    "人名": "名詞,固有名詞,人名,一般",
    "姓": "名詞,固有名詞,人名,姓",
    "名": "名詞,固有名詞,人名,名",
    "地名": "名詞,固有名詞,地域,一般",
    "地名・施設": "名詞,固有名詞,地域,一般",
    "国名": "名詞,固有名詞,地域,国",
    "組織名": "名詞,固有名詞,組織",
}
OTHER = "名詞,固有名詞,一般"


def rows(path):
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.startswith("#"):
                yield line.rstrip("\n").split("\t")


KANJI = re.compile(r"[々〆ヶ一-鿿]")
VOICED = str.maketrans("かきくけこさしすせそたちつてとはひふへほ", "がぎぐげござじずぜぞだぢづでどばびぶべぼ")
HALF_VOICED = str.maketrans("はひふへほ", "ぱぴぷぺぽ")


def hiragana(text: str) -> str:
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヴ" else c for c in text)


def kanji_readings(mozc) -> dict:
    """漢字 1 字の読み。1 字の語の読みに、2 字の語の「残り」(片方の読みが分かるときの、もう片方)を足す。"""
    single = collections.defaultdict(set)
    pairs = [(reading, surface) for reading, surface in mozc if len(surface) == 2 and all(map(KANJI.match, surface))]
    for reading, surface in mozc:
        if len(surface) == 1 and KANJI.match(surface):
            single[surface].add(reading)
    rest = collections.Counter()
    for reading, (a, b) in pairs:
        rest.update((b, reading[len(x):]) for x in single[a] if reading.startswith(x) and x != reading)
        rest.update((a, reading[: -len(x)]) for x in single[b] if reading.endswith(x) and x != reading)
    out = collections.defaultdict(set, {c: set(v) for c, v in single.items()})
    for (c, reading), n in rest.items():
        if n >= 3 and len(reading) <= 4:
            out[c].add(reading)
    return out


# 題にない、組織の種類や、旧制の学校の「きゅうせい」
EXTRA = re.compile(r"(こうえき|いっぱん)(ざいだん|しゃだん)ほうじん|どくりつぎょうせいほうじん|がっこうほうじん|しゃかいふくしほうじん|いりょうほうじん|^きゅうせい")


def misread(surface: str, reading: str, kind: str, readings: dict, words: dict) -> str:
    """記事の冒頭のよみが、題のよみでないと思われる理由。なければ空。

    冒頭のよみには、「一般社団法人」の付いたもの、もとの作品の名前、「市」を抜いたもの、2 つの読みがつながったものがある。
    """
    if re.search(r"[()（）]", surface):
        return "かっこ"
    if len(surface) > 2 and len(reading) > 2.75 * len(surface) and re.search(r"(.{3,}).*\1", reading):
        return "読みが 2 つ"
    if EXTRA.search(reading) and not re.search(r"法人|^(旧|急|救|九|球|丘)", surface):
        return "題にない言葉"
    wrong = 0
    for c, fits in ((surface[0], reading.startswith), (surface[-1], reading.endswith)):
        if c in readings:
            heads = {y for x in readings[c] for y in (x, x[0].translate(VOICED) + x[1:], x[0].translate(HALF_VOICED) + x[1:], x[:-1] + "っ")}
            # 「日本」のように、2 字以上の語でだけ使う読みは、今の辞書の語で確かめる
            for size in (2, 3, 4):
                heads |= words.get(surface[:size] if fits == reading.startswith else surface[-size:], set())
            if not any(map(fits, heads)):
                wrong += 1
        elif re.match(r"[ぁ-んァ-ヴ]", c) and c not in "はへハヘヶヵ" and not fits(hiragana(c)):
            wrong += 1
    # 人名は、決まりどおりでない読みが多く、記事の読みのほうが確か。両方の端が違うときだけ外す
    return "漢字の読みと違う" if wrong > (kind == "人名") else ""


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("what", choices=["add", "fix"])
    p.add_argument("cut", type=int)
    p.add_argument("output", type=pathlib.Path)
    p.add_argument("--data", type=pathlib.Path, default=ROOT / "work/corpus/wiki-names")
    p.add_argument("--mozc", type=pathlib.Path, default=ROOT / "work/sources/mozc/src/data/dictionary_oss")
    p.add_argument("--drop", type=pathlib.Path, nargs="*", default=[], help="入れない語。よみ<TAB>表記 の一覧か、kinamoci-eval --save の結果(1 位に出た語を外す)")
    p.add_argument("--exclude", type=pathlib.Path, default=ROOT / "data/packs/names-exclude.tsv", help="性に関する語の一覧(表記<TAB>基準)")
    p.add_argument("--adult", type=pathlib.Path, help="入れない成人向けの出演者(scripts/corpus/wiki_names.py adult の adult.tsv。add で必須)")
    p.add_argument("--people", type=pathlib.Path, help="人の記事の題の一覧を書く(build-pack --people に渡す)")
    p.add_argument("--jmdict", type=pathlib.Path, default=ROOT / "work/packs/jmdict-words.tsv", help="--people で、人名と見ない普通の語(scripts/packs/jmdict.py の結果)")
    p.add_argument("--words", type=pathlib.Path, help="書いた語を、kinamoci-eval に渡すテストセットの形でも書く")
    p.add_argument("--misread", type=pathlib.Path, help="読みが違うと見て外した語を、理由と一緒に書く")
    p.add_argument("--same-reading", type=int, default=0, help="add で、同じ読みの語が今の辞書にある語のコストに足す値(有名な人の名前が、同じ読みの別の人に負けないように)")
    p.add_argument("--without-other", action="store_true", help="種類の分からない語(そのほか・種類なし)を入れない")
    args = p.parse_args()
    if args.what == "add" and not args.adult:
        p.error("add には --adult が要る(成人向けの出演者を入れないため)")
    adult = {r[0] for r in rows(args.adult)} if args.adult else set()
    if args.people:
        # 芸名と同じ字の普通の語(「くじら」など)は、人名と見ない
        common = {r[0] for r in rows(args.jmdict) if "固有名詞" not in r[2]}
        # 出演者の記事は、グループ名のように、人名に分類されないものも入れる
        people = {r[0] for r in rows(args.data / "titles.tsv") if r[2] == "人名"} | adult
        args.people.write_text("".join(t + "\n" for t in sorted(people - common)), encoding="utf-8", newline="\n")

    names = [line.split(" ", 1) for line in open(args.mozc / "id.def", encoding="utf-8")]
    find = lambda head: next(number for number, name in names if name.startswith(head))
    ids = {kind: find(head) for kind, head in POS.items()}
    other = find(OTHER)
    exclude = {r[0]: r[1] for r in rows(args.exclude)}
    excluded = collections.Counter()
    drop = set()
    for path in args.drop:
        if path.suffix == ".json":
            cases = json.loads(path.read_text(encoding="utf-8"))["cases"]
            drop |= {(c["reading"], c["expected"][0]) for c in cases if c["rank"] == 1}
        else:
            drop |= {tuple(r[:2]) for r in rows(path)}

    mozc = {}
    for path in sorted(args.mozc.glob("dictionary[0-9]*.txt")):
        for r in rows(path):
            key, item = (r[0], r[4]), (int(r[3]), r[1], r[2])
            mozc[key] = min(mozc.get(key, item), item)

    out, wrong = [], []
    readings = kanji_readings(mozc)
    words = collections.defaultdict(set)
    for reading, surface in mozc:
        words[surface].add(reading)
    if args.what == "add":
        known = {reading for reading, _ in mozc} | {r[2] for r in rows(args.data / "known.tsv")}
        for n, surface, reading, kind, source, cost, doubt in rows(args.data / "new.tsv"):
            if args.without_other and kind not in POS and kind != "作品名":
                continue
            if int(n) >= args.cut and not doubt and (reading, surface) not in drop:
                if surface in adult:
                    excluded["成人向けの出演者"] += 1
                    continue
                if surface in exclude:
                    excluded[exclude[surface]] += 1
                    continue
                # Sudachi の語は、Sudachi の読みのまま使う
                why = misread(surface, reading, kind, readings, words) if source == "T" or "（" in surface else ""
                if why:
                    wrong.append((why, n, reading, surface, kind))
                    continue
                pos = ids.get(kind, other)
                out.append((reading, pos, pos, int(cost) + args.same_reading * (reading in known), surface, "wikipedia-ja" if source == "T" else "sudachi"))
    else:
        for n, surface, reading, kind, _, cost, _, _, doubt in rows(args.data / "known.tsv"):
            if int(n) < args.cut or doubt or (reading, surface) in drop:
                continue
            pos = ids.get(kind, other)
            now, left, right = mozc.get((reading, surface), (None, pos, pos))
            # Sudachi だけにある語は、コストが品詞ごとに 1 つ(およそ 7000〜10000)なので、全部付け直す
            if now is None or now - int(cost) >= GAP:
                out.append((reading, left, right, cost, surface, "mozc" if now is not None else "sudachi"))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with open(args.output, "w", encoding="utf-8", newline="\n") as f:
        f.writelines("\t".join(map(str, r)) + "\n" for r in sorted(out))
    if args.words:
        with open(args.words, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(f"{r[0]}\t{r[4]}\tnames\n" for r in sorted(out))
    if args.misread:
        with open(args.misread, "w", encoding="utf-8", newline="\n") as f:
            f.writelines("\t".join(r) + "\n" for r in wrong)
    print(f"性に関する語と出演者として外した語: {sum(excluded.values())} {dict(excluded)}")
    print(f"読みが違うと見て外した語: {len(wrong)} {dict(collections.Counter(r[0] for r in wrong))}")
    print(f"{args.what} {args.cut} 回以上: {len(out)} 語")


main()

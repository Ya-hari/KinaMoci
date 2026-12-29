#!/usr/bin/env python3
"""青空文庫のルビから、文学パックの TSV(data/packs/literature.tsv)を作る。

使い方(リポジトリの一番上で。追加のライブラリは要らない):
  scripts/fetch/mozc.sh; scripts/fetch/sudachi.sh; scripts/fetch/aozora.sh
  python3 -I scripts/packs/literature.py

- 作品の選び方: 作品の一覧(CSV)の「作品著作権フラグ」と「人物著作権フラグ」(関わる人の全員)が「なし」、
  「文字遣い種別」が「新字新仮名」。「役割フラグ」に「翻訳者」がいる作品と、「原題」がある作品は外す
- ルビは「漢字《かんじ》」と「|範囲《はんい》」の 2 つの形。表記に漢字がないものは使わない
- 残す組の条件は、`select` の一覧。差別的な語は data/packs/literature-exclude.tsv で外す
- 同じ入力からは、同じファイルができる
"""
import collections
import csv
import pathlib
import re
import statistics
from concurrent.futures import ProcessPoolExecutor

ROOT = pathlib.Path(__file__).resolve().parents[2]
SOURCES = ROOT / "work/sources"
OUTPUT = ROOT / "data/packs/literature.tsv"
EXCLUDE = ROOT / "data/packs/literature-exclude.tsv"
NOUN = "1851"  # Mozc の「名詞,一般,*,*,*,*,*」

KANJI = r"\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff\U00020000-\U0003ffff々〆〇仝ヶ"
UNREADABLE = "\ufffd"
RUBY = re.compile(
    r"(?:｜([^｜《》\n]{1,30})|([%s%s]+))《([^《》\n]{1,40})》" % (KANJI, UNREADABLE)
)
# 送り仮名にならない続き方(を・の・は・句読点・カタカナ・漢字)。動詞の途中で切れた組と見分ける
AFTER_NOUN = re.compile(r"[をのは、。」』！？\n｜・ァ-ヴ%s]" % KANJI)
VOICED = dict(zip("かきくけこさしすせそたちつてとはひふへほ", "がぎぐげござじずぜぞだぢづでどばびぶべぼ"))
BIG_KANA = str.maketrans("ぁぃぅぇぉっゃゅょゎ", "あいうえおつやゆよわ")


def gaiji(match):
    """外字の注記(※［＃…、第3水準1-14-1］など)を、その文字にする。"""
    code = re.search(r"U\+([0-9A-Fa-f]{4,5})", match[0])
    if code:
        return chr(int(code[1], 16))
    jis = re.search(r"([12])-(\d{1,2})-(\d{1,2})", match[0])
    if jis:
        plane, row, cell = map(int, jis.groups())
        data = (b"\x8f" if plane == 2 else b"") + bytes([0xA0 + row, 0xA0 + cell])
        try:
            return data.decode("euc_jis_2004")
        except UnicodeDecodeError:
            pass
    return UNREADABLE


def hiragana(text):
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in text)


def reading_of(ruby):
    """ルビを、ひらがなの読みにする(空白と「・」を除き、ゝ・ゞ を開く)。"""
    out = ""
    for c in hiragana(re.sub(r"[\s・]", "", ruby)):
        if c == "ゝ" and out:
            c = out[-1]
        elif c == "ゞ" and out:
            c = VOICED.get(out[-1], out[-1])
        out += c
    return out


def body(text):
    """記号の説明と、底本の情報を除いた本文。"""
    text = text.replace("\r\n", "\n")
    parts = text.split("-" * 55)
    if len(parts) >= 3:
        text = "".join(parts[2:])
    end = re.search(r"\n底本[:：]", text)
    return text[: end.start()] if end else text


def count_work(job):
    author, path = job
    text = body(pathlib.Path(path).read_bytes().decode("cp932", "replace"))
    text = re.sub(r"※［＃[^］]*］", gaiji, text)
    text = re.sub(r"［＃[^］]*］", "", text)
    counts = collections.Counter()
    for match in RUBY.finditer(text):
        surface, reading = match[1] or match[2], reading_of(match[3])
        if (
            re.search("[%s]" % KANJI, surface)
            and re.fullmatch("[%sぁ-んァ-ヴー]+" % KANJI, surface)
            and re.fullmatch("[ぁ-ゖー]+", reading)
        ):
            after = text[match.end() : match.end() + 1]
            counts[reading, surface, not after or bool(AFTER_NOUN.match(after))] += 1
    return author, counts


def choose_works(csv_path, text_root):
    """使う作品の (著者の ID, 本文のファイル)。"""
    works = collections.defaultdict(list)
    with open(csv_path, encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            works[row["作品ID"]].append(row)
    files = collections.defaultdict(list)
    for path in text_root.glob("cards/*/files/*/*.txt"):
        files[path.name.split("_")[0].lstrip("0")].append(path)
    jobs = []
    for work, rows in sorted(works.items()):
        if (
            any(r["作品著作権フラグ"] != "なし" or r["人物著作権フラグ"] != "なし" for r in rows)
            or rows[0]["文字遣い種別"] != "新字新仮名"
            or any(r["役割フラグ"] == "翻訳者" for r in rows)
            or rows[0]["原題"]
        ):
            continue
        # 一覧と同じ版のファイルを先に、なければルビありのファイルを使う
        listed = rows[0]["テキストファイルURL"].rsplit("/", 1)[-1].replace(".zip", "")
        found = sorted(
            files.get(work.lstrip("0"), []),
            key=lambda p: (p.stem != listed, "ruby" not in p.name, p.name),
        )
        if found:
            author = next((r["人物ID"] for r in rows if r["役割フラグ"] == "著者"), rows[0]["人物ID"])
            jobs.append((author, str(found[0])))
    return jobs


def rows_of(path):
    with open(path, encoding="utf-8") as f:
        for line in f:
            if line.strip() and not line.startswith("#"):
                yield line.rstrip("\n").split("\t")


def load_dictionaries():
    """今の辞書(Mozc・Sudachi の名詞・郵便番号)の 読み → 表記 と、名詞のコストの中央値。"""
    words = collections.defaultdict(set)
    costs = []
    for path in sorted((SOURCES / "mozc/src/data/dictionary_oss").glob("dictionary0*.txt")):
        with open(path, encoding="utf-8") as f:
            for line in f:
                reading, left, right, cost, surface = line.rstrip("\n").split("\t")[:5]
                words[reading].add(surface)
                if left == right == NOUN:
                    costs.append(int(cost))
    for name in ("small_lex.csv", "core_lex.csv"):
        with open(SOURCES / "sudachi" / name, encoding="utf-8", newline="") as f:
            for row in csv.reader(f):
                if row[5] == "名詞":
                    words[hiragana(row[11])].add(row[4])
    for row in rows_of(ROOT / "data/packs/zipcode.tsv"):
        words[row[0]].add(row[4])
    return words, int(statistics.median(costs))


def select(counts, authors, works, noun, words):
    """残す組の条件を、上から順にかける。"""
    single = {r[0]: set(r[1:]) for r in rows_of(ROOT / "data/candidates/single_kanji.tsv")}
    modern = {}
    for row in rows_of(ROOT / "data/candidates/variants.tsv"):
        for old in row[1:]:
            modern.setdefault(old, row[0])
    readings = collections.defaultdict(set)
    for reading, surface in counts:
        readings[surface].add(reading)
    for reading, surfaces in words.items():
        for surface in surfaces:
            readings[surface].add(reading)

    def big_kana(p):
        # 「びつくり」のように、小さい字を大きく書いた読み。小さい字の読みが別にあれば外す
        key = p[0].translate(BIG_KANA)
        small = lambda r: sum(a != b for a, b in zip(r, key))
        return any(r.translate(BIG_KANA) == key and small(r) > small(p[0]) for r in readings[p[1]])

    def old_form(p):
        new = "".join(modern.get(c, c) for c in p[1])
        return new != p[1] and new in words.get(p[0], ())

    def two_words(p):
        r, s = p
        return any(
            s[i:] in words.get(r[j:], ())
            for i in range(2, len(s) - 1)
            for j in range(1, len(r))
            if s[:i] in words.get(r[:j], ())
        )

    excluded = {(r[0], r[1]) for r in rows_of(EXCLUDE)}
    steps = [
        ("今の辞書と単漢字の表にない", lambda p: p[1] not in words.get(p[0], ()) and p[1] not in single.get(p[0], ())),
        ("2 回以上、2 作品以上", lambda p: counts[p] >= 2 and len(works[p]) >= 2),
        ("2 人以上の著者", lambda p: len(authors[p]) >= 2),
        ("表記が 2 字以上", lambda p: len(p[1]) >= 2),
        ("名詞らしい続き方が 2 回以上、かつ 2 割以上", lambda p: noun[p] >= 2 and noun[p] * 5 >= counts[p]),
        ("小さい字を大きく書いた読みを外す", lambda p: not big_kana(p)),
        ("読みが 2 字以上で、ゐ・ゑ・を がない", lambda p: len(p[0]) >= 2 and not re.search("[ゐゑを]", p[0])),
        ("旧字の形を外す", lambda p: not old_form(p)),
        ("辞書の語 2 つで作れる組を外す", lambda p: not two_words(p)),
        ("差別的な語を外す(literature-exclude.tsv)", lambda p: p not in excluded),
    ]
    pairs = sorted(counts)
    print(f"抜いた組: {len(pairs)}")
    for name, keep in steps:
        before = set(pairs)
        pairs = [p for p in pairs if keep(p)]
        print(f"  {name}: {len(pairs)}")
    unused = excluded - before
    if unused:
        raise SystemExit(f"外す一覧にあるのに、表に出てこない語があります: {sorted(unused)}")
    return pairs


def main():
    jobs = choose_works(SOURCES / "aozora/list_person_all_extended_utf8.csv", SOURCES / "aozora/text")
    print(f"使う作品: {len(jobs)}")
    counts, noun = collections.Counter(), collections.Counter()
    authors, works = collections.defaultdict(set), collections.defaultdict(set)
    with ProcessPoolExecutor() as pool:
        for index, (author, found) in enumerate(pool.map(count_work, jobs, chunksize=50)):
            for (reading, surface, is_noun), n in found.items():
                pair = (reading, surface)
                counts[pair] += n
                noun[pair] += n if is_noun else 0
                authors[pair].add(author)
                works[pair].add(index)
    words, cost = load_dictionaries()
    pairs = select(counts, authors, works, noun, words)
    with open(OUTPUT, "w", encoding="utf-8", newline="\n") as f:
        f.write(
            f"# 文学パック(literature)に入る {len(pairs):,} 語。青空文庫の、著作権の切れた作品({len(jobs):,} 作品)のルビから作った。\n"
            "# scripts/packs/literature.py が作る(手で直さない)。外す語は literature-exclude.tsv。出どころは sources.toml の aozora と、aozora/NOTICE.txt\n"
            "# コストは、Mozc の「名詞,一般」の中央値。パックを作るときに、--extra-cost 4000 で出にくくする(docs/dev/packs.md)\n"
            "# 読み<TAB>左ID<TAB>右ID<TAB>コスト<TAB>表記\n"
        )
        for reading, surface in pairs:
            f.write(f"{reading}\t{NOUN}\t{NOUN}\t{cost}\t{surface}\n")
    print(f"{OUTPUT.relative_to(ROOT)} に書きました")


if __name__ == "__main__":
    main()

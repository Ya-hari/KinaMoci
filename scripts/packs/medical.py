"""医療のパックの候補(薬・病気・体の部位・検査の名前)と、そのよみ。fields.py の medical が使う。

よみは、自動で付けたものをそのまま使わない。次のどれかのときだけ使う(持ち主の決定、2026-12-29):

- 名前がかなだけ
- 別々の元データ(今の辞書・JMdict・Wiktionary の日本語版と英語版・Wikipedia の題・万病辞書)の 2 つ以上が、同じよみ
- 1 つの元データのよみが、今の辞書の語をつないだよみと同じ。万病辞書だけのときは、つなぎ方のよみが 1 通りに決まるときだけ
"""
import collections
import csv
import glob
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "corpus"))
from lexicon import KANA, full_width, hiragana, read_words  # noqa: E402
from medical_names import ACID, SALT_AFTER, sheet_rows, wikidata  # noqa: E402

JAPANESE = re.compile("[ぁ-んァ-ヴー一-鿿々]")
# 1 字でも、つなぎ方に使う字
SINGLE = "症炎癌薬剤病腫群型性痛熱斑疹膜骨筋腱管腺節液圧値率核体部科師"
# 生き物の分類の名前(DrugBank の番号は、食べ物や植物の項目にも付いている)
TAXON = re.compile(r"(?:科|目|属)$")
# 万病辞書の、語ではなく所見の言い回し
FINDING = re.compile(r"(?:なし|あり|症状|発症|転移|再発|不良)$")


def readings(folder, jmdict, wiktionary, titles, base):
    """(表記, よみ) → 出典の ID。`base` は、今の辞書の (表記, よみ)。"""
    found: dict = collections.defaultdict(lambda: collections.defaultdict(set))  # 表記 → よみ → 元データ
    for surface, reading in base:
        found[surface][reading].add("今の辞書")
    for name, path in [("JMdict", jmdict)] + [(p.stem, p) for p in wiktionary]:
        for surface, reading in read_words(path):
            found[surface][reading].add(name)
    with open(titles, encoding="utf-8") as f:
        for line in f:
            title, reading = line.rstrip("\n").split("\t")[:2]
            if reading:
                found[full_width(title)][reading].add("Wikipedia")
    manbyo = {}
    with open(folder / "manbyo.csv", encoding="utf-8-sig", errors="replace") as f:
        for i, row in enumerate(csv.reader(f)):
            if i and len(row) > 4 and row[4] in ("A", "B"):
                surface, reading = full_width(row[0]), hiragana(row[1])
                if not FINDING.search(surface):
                    manbyo[surface] = reading
                    if KANA.fullmatch(reading):
                        found[surface][reading].add("万病")

    def joined(name):
        """今の辞書の語を、3 つまでつないだよみ。"""
        out: set = set()

        def walk(at, reading, count):
            if at == len(name):
                out.add(reading)
                return
            if count == 3 or len(out) > 40:
                return
            for end in range(len(name), at, -1):
                word = name[at:end]
                if len(word) < 2 and word not in SINGLE:
                    continue
                kana = hiragana(word)
                if KANA.fullmatch(kana):
                    tails = [kana]
                else:
                    tails = [y for y, by in found.get(word, {}).items() if "今の辞書" in by]
                for tail in tails:
                    walk(end, reading + tail, count + 1)

        walk(0, "", 0)
        return out

    def reading_of(name):
        plain = re.sub("[・＝=]", "", name)
        if KANA.fullmatch(hiragana(plain)):
            return hiragana(plain)
        known = found.get(name) or found.get(plain) or {}
        agreed = [(len(by), reading) for reading, by in known.items() if len(by) >= 2]
        if agreed:
            return max(agreed)[1]
        if known:
            parts = joined(plain)
            one = [y for y in known if y in parts]
            if len(one) == 1 and (len(parts) == 1 or known[one[0]] != {"万病"}):
                return one[0]
        return None

    general = set()
    salt = re.compile(f"^(?:{ACID})(?=[ァ-ヴー])")
    for path in glob.glob(str(folder / "ippan-*.xlsx")):
        for row in sheet_rows(path):
            name = row.get("D", "")
            if row.get("A") is None or name in ("", "成分名"):
                continue
            for part in re.split("[・,，、]", re.sub("（.*?）|(配合剤|配合)$", "", name)):
                part = salt.sub("", SALT_AFTER.sub("", part))
                if len(part) > 1:
                    general.add(full_width(part))
    wiki = set()
    for kind in ("disease", "drug", "anatomy", "test"):
        wiki |= wikidata(str(folder), f"label-{kind}")
    if len(general) < 300 or len(manbyo) < 3000 or len(wiki) < 4000:
        sys.exit("一般名処方マスタ・万病辞書・Wikidata のどれかが読めていません")

    out: dict = {}
    # 出典は、先に書いたものを優先する
    for source, names in (("mhlw-ippan", general), ("wikidata", wiki), ("manbyo", set(manbyo))):
        for name in sorted(names):
            if not JAPANESE.search(name) or re.search("[　 ,，;；/／|]", name) or len(name) > 20:
                continue
            if source == "wikidata" and TAXON.search(name):
                continue
            reading = reading_of(name)
            if reading and KANA.fullmatch(reading) and 1 < len(reading) <= 30:
                out.setdefault((name, reading), source)
    return out

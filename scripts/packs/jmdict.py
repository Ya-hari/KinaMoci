#!/usr/bin/env python3
"""JMdict(JMdict_e)から、辞書パックの材料の一覧(表記・よみ・品詞・印・分野)を作る。作り方は docs/dev/lexicon.md。

使い方: python3 -I scripts/packs/jmdict.py [--input work/sources/jmdict/JMdict_e.gz] [-o work/packs/jmdict-words.tsv]

できるものは JMdict 由来(CC BY-SA 4.0。James William Breen と EDRDG)なので、リポジトリには入れない。
英語の意味は、ここでは使わない。同じ入力からは、同じファイルができる。
"""
import argparse
import collections
import gzip
import pathlib
import re
import sys
import xml.etree.ElementTree as ET

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from lexicon import KANA, ROOT, full_width, hiragana, write_words  # noqa: E402

OLD_SENSE = {"arch", "obs", "rare"}
# 表記・よみの印: 古い・まちがい・検索のためだけ・めったに使わない
OLD_FORM = {"sK", "sk", "rK", "rk", "ik", "iK", "ok", "oK", "io"}
RUDE = {"vulg", "derog", "X", "sens"}
FIELDS = {
    "it": {"comp", "internet", "telec"},
    "medical": {"med", "anat", "pharm", "dent", "physiol", "surg", "genet", "biochem", "psych", "psy"},
    "law": {"law"},
}
POS = {
    "n": "名詞", "vs": "サ変", "vt": "", "vi": "", "adj-na": "形容動詞", "adj-no": "名詞", "adv": "副詞", "adv-to": "副詞",
    "adj-i": "形容詞", "v1": "一段", "exp": "成句", "int": "感動詞", "conj": "接続詞", "adj-pn": "連体詞", "adj-f": "名詞",
    "v5k": "五段カ", "v5g": "五段ガ", "v5s": "五段サ", "v5t": "五段タ", "v5n": "五段ナ", "v5b": "五段バ", "v5m": "五段マ",
    "v5r": "五段ラ", "v5u": "五段ワ", "pn": "名詞", "num": "数", "suf": "接尾", "n-suf": "接尾", "pref": "接頭", "n-pref": "接頭", "ctr": "接尾",
}


def words(root):
    """(表記, よみ, 品詞の並び, 印の並び, 分野の並び)。"""
    for entry in root.iter("entry"):
        written = [
            (full_width(k.findtext("keb")), {i.text for i in k.findall("ke_inf")}, k.find("ke_pri") is not None)
            for k in entry.findall("k_ele")
        ]
        senses, pos = [], []
        for sense in entry.findall("sense"):
            pos = [p.text for p in sense.findall("pos")] or pos  # 省略された品詞は、前の意味と同じ
            senses.append((pos, {m.text for m in sense.findall("misc")}, {f.text for f in sense.findall("field")}, sense))
        for r in entry.findall("r_ele"):
            reading = hiragana(re.sub("[・ 　]", "", r.findtext("reb")))
            if not KANA.fullmatch(reading):
                continue
            only = {x.text for x in r.findall("re_restr")}
            info = {i.text for i in r.findall("re_inf")}
            common = r.find("re_pri") is not None
            forms = [f for f in written if not only or f[0] in only] if r.find("re_nokanji") is None else []
            for surface, marks, pri in forms or [(full_width(r.findtext("reb")), set(), True)]:
                # この表記・よみに当たる意味だけを見る
                mine = [
                    s for s in senses
                    if all(not (t := {x.text for x in s[3].findall(tag)}) or v in t
                           for tag, v in (("stagk", surface), ("stagr", r.findtext("reb"))))
                ] or senses
                kinds = list(dict.fromkeys(POS.get(p, "その他") for s in mine for p in s[0]))
                flags = []
                if all(s[1] & OLD_SENSE for s in mine):
                    flags.append("old")
                if (marks | info) & OLD_FORM:
                    flags.append("form")
                if pri and common:
                    flags.append("common")
                if surface != r.findtext("reb") and any("uk" in s[1] for s in mine):
                    flags.append("uk")  # ふつうは、かなで書く
                if any(s[1] & RUDE for s in mine):
                    flags.append("rude")
                fields = [name for name, tags in FIELDS.items() if all(s[2] & tags for s in mine)]
                yield surface, reading, [k for k in kinds if k], flags, fields


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("--input", type=pathlib.Path, default=ROOT / "work/sources/jmdict/JMdict_e.gz")
    p.add_argument("-o", "--output", type=pathlib.Path, default=ROOT / "work/packs/jmdict-words.tsv")
    args = p.parse_args()
    with gzip.open(args.input, "rt", encoding="utf-8") as f:
        text = f.read()
    # 印(&n; など)は、説明の文に開かず、短い名前のまま使う
    text = re.sub(r'<!ENTITY (\S+) "[^"]*">', r'<!ENTITY \1 "\1">', text)
    created = re.search(r"JMdict created: (\S+)", text)
    found = write_words(args.output, words(ET.fromstring(text)), f"JMdict_e {created.group(1) if created else ''}")
    print(f"JMdict {created.group(1) if created else '(日付なし)'}: {len(found)} 組")
    print(collections.Counter(flag for w in found.values() for flag in w[1]).most_common())


if __name__ == "__main__":
    main()

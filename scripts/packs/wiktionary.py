#!/usr/bin/env python3
"""Wiktionary のダンプから、辞書パックの材料の一覧を作る。作り方は docs/dev/lexicon.md。

使い方:
  python3 -I scripts/packs/wiktionary.py ja <jawiktionary の pages-articles.xml.bz2>   → work/packs/wiktionary-ja-words.tsv
  python3 -I scripts/packs/wiktionary.py en <enwiktionary の pages-articles.xml.bz2>
      → work/packs/wiktionary-en-words.tsv(日本語の項目)と work/packs/wiktionary-english.tsv(英語の見出しと変化形)

見出し・よみ・品詞・分野の印だけを使う。意味の文と例文は使わない。
できるものは Wiktionary 由来(CC BY-SA 4.0)なので、リポジトリには入れない。同じ入力からは、同じファイルができる。
"""
import argparse
import bz2
import collections
import html
import multiprocessing
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from lexicon import KANA, ROOT, full_width, hiragana, write_words  # noqa: E402


def pages(path):
    """(題, 本文)。記事の名前空間だけ。"""
    title, wanted, body = "", False, None
    with bz2.open(path, "rt", encoding="utf-8") as f:
        for line in f:
            if body is None:
                if "<title>" in line:
                    title = html.unescape(line.split("<title>", 1)[1].split("</title>", 1)[0])
                elif "<ns>" in line:
                    wanted = "<ns>0<" in line
                elif wanted and "<text" in line and "/>" not in line:
                    body = [line.split(">", 1)[1]]
            else:
                body.append(line)
            if body is not None and "</text>" in body[-1]:
                yield title, html.unescape("".join(body).split("</text>", 1)[0])
                body, wanted = None, False


def section(text: str, wanted) -> str:
    """見出し(== … ==)が `wanted` に合う言語の部分。"""
    heads = list(re.finditer(r"^==([^=].*?)==\s*$", text, re.M))
    ends = [h.start() for h in heads[1:]] + [len(text)]
    return "".join(text[h.end():end] for h, end in zip(heads, ends) if wanted.search(h.group(1)))


FIELDS = {
    "it": re.compile(r"コンピュータ|情報技術|インターネット|プログラミング|ソフトウェア|\b(computing|internet|programming|software|networking|databases|telecommunications)\b", re.I),
    "medical": re.compile(r"医学|医療|疾病|病気|薬学|医薬品|解剖学|生理学|歯科|\b(medicine|pathology|anatomy|pharmacology|diseases?|surgery|physiology|dentistry|psychiatry|drugs)\b", re.I),
    "law": re.compile(r"法律|法学|司法|\b(law|legal|criminal law|copyright)\b", re.I),
}

# ---- 日本語版

JA = re.compile(r"日本語|\{\{(ja|jpn)\}\}|\{\{L\|ja|\{\{ja\|")
JA_BOLD = re.compile(r"'''.{1,60}?'''\s*(?:【[^】]*】)?\s*[（(]\s*'*([ぁ-ゖァ-ヶー 　・]+)")
JA_HEAD = re.compile(r"\{\{(?:ja-(?:noun|noun-suru|verb|adj|adjective|adjnoun|adv|name|pron|phrase|int|suffix)[a-z-]*|kana-DEFAULTSORT)((?:\|[^{}]*)?)\}\}")
JA_CHARS = re.compile(r"\{\{jachars?[^}]*\}\}\s*[（(]\s*(?:\[\[)?([ぁ-ゖァ-ヶー]+)")
JA_OLD = re.compile(r"古語|文語|廃語|死語|歴史的仮名遣|旧字体|kyujitai|の別表記|別表記。|漢文")
JA_POS = [
    ("固有名詞", r"固有名詞|\{\{name|人名|地名|\{\{ja-name"), ("サ変", r"サ変|サ行変格|ja-noun-suru|\{\{日本語サ変"),
    ("形容動詞", r"形容動詞|adjnoun"), ("形容詞", r"\{\{(adj|adjective)[}|]|形容詞"), ("副詞", r"副詞|\{\{adv"),
    ("動詞", r"\{\{verb|動詞|ja-verb"), ("成句", r"成句|idiom|慣用句|ことわざ|proverb|phrase"), ("感動詞", r"感動詞|間投詞"), ("名詞", r"名詞|noun"),
]


def ja_page(page):
    title, text = page
    body = section(text, JA)
    kana = hiragana(re.sub("[・ 　]", "", title))
    if not body or re.fullmatch("[ -~]+", title) or (len(title) == 1 and not KANA.fullmatch(kana)):
        return []
    found = [hiragana(re.sub("[ 　・]", "", y)) for y in JA_BOLD.findall(body) + JA_CHARS.findall(body)]
    for args in JA_HEAD.findall(text if "kana-DEFAULTSORT" in text else body):
        found += [hiragana(re.sub(r"[\[\]' 　・]", "", v)) for v in args.split("|")[1:] if "=" not in v]
    if KANA.fullmatch(kana):
        found = [kana]
    heads = " ".join(re.findall(r"^={3,5}.*?={3,5}\s*$", body, re.M)) + " ".join(re.findall(r"\[\[(?:[Cc]ategory|カテゴリ):[^\]]*", body))
    pos = [name for name, p in JA_POS if re.search(p, heads)]
    flags = ["old"] if JA_OLD.search(body) else []
    fields = [name for name, p in FIELDS.items() if p.search(heads) or p.search(" ".join(re.findall(r"\{\{(?:context|文脈|タグ|label|lb)\|[^{}]*", body)))]
    return [(full_width(title), y, pos, flags, fields) for y in dict.fromkeys(found) if KANA.fullmatch(y)]


# ---- 英語版

EN_JA = re.compile(r"^Japanese$")
EN_EN = re.compile(r"^English$")
EN_POS = {
    "Noun": "名詞", "Proper noun": "固有名詞", "Verb": "動詞", "Adjective": "形容詞", "Adverb": "副詞", "Phrase": "成句",
    "Interjection": "感動詞", "Idiom": "成句", "Proverb": "成句", "Conjunction": "接続詞",
}
OLD = re.compile(
    r"\b(obsolete|archaic|rare|dated|historical|dialect\w*|nonce word|Scotland|Middle English|nonstandard|misspelling|uncommon|eye dialect|slang|vulgar"
    r"|Classical|neologism|offensive|derogatory|Early Modern)\b", re.I)
FORM = re.compile(
    r"\{\{(?:(plural of|en-past of|past participle of|present participle of|en-ing form of|en-third-person singular of|infl of|inflection of"
    r"|en-comparative of|en-superlative of|comparative of|superlative of|en-simple past of)|(?:alternative|alt|obsolete|archaic|misspelling|abbreviation|initialism|acronym|short)[^|}]*)\|")
HEADING = re.compile(r"^={3,5}([A-Z][a-z ]+?)={3,5}\s*$(.*?)(?=^={2,5}[^=]|\Z)", re.M | re.S)


def en_page(page):
    title, text = page
    japanese, english = [], None
    if "==Japanese==" in text and not re.fullmatch("[ -~]+", title):
        body = section(text, EN_JA)
        for heading, part in HEADING.findall(body):
            if heading not in EN_POS:
                continue
            m = re.search(r"\{\{ja-(noun|adj|pos|verb|verb form|verb-suru|phrase|proper|idiom)\b((?:[^{}]|\{\{[^{}]*\}\})*)\}\}", part)
            args = [v for v in m.group(2).split("|")[1:] if "=" not in v] if m else []
            found = [hiragana(re.sub(r"[%^.\-' 　・]", "", v)) for v in args]
            found = [y for y in found if KANA.fullmatch(y)]
            kana = hiragana(re.sub("[・ 　]", "", title))
            if KANA.fullmatch(kana):
                found = [kana]
            senses = re.findall(r"^# ?([^:*#].*)", part, re.M)
            flags = ["old"] if senses and all(OLD.search(s[:160]) for s in senses) else []
            whole = "|".join(args) + (m.group(2) if m else "")
            pos = EN_POS[heading]
            if pos == "形容詞" and "infl=i" not in whole and not title.endswith("い"):
                pos = "形容動詞"
            if pos == "動詞" and (m and m.group(1) == "verb-suru"):
                pos = "サ変"
            labels = " ".join(re.findall(r"\{\{(?:lb|label|lbl|C|topics|c)\|ja\|[^{}]*", body))
            fields = [name for name, p in FIELDS.items() if p.search(labels)]
            japanese += [(full_width(title), y, [pos], flags, fields) for y in dict.fromkeys(found)]
    if "==English==" in text and re.fullmatch("[a-z]{3,}", title):
        kinds, lemma, form, names = set(), False, False, set()
        for heading, part in HEADING.findall(section(text, EN_EN)):
            if heading not in ("Noun", "Verb", "Adjective", "Adverb", "Preposition", "Conjunction", "Pronoun", "Determiner"):
                continue
            for sense in re.findall(r"^# ?([^:*#].*)", part, re.M):
                if OLD.search(sense[:160]):
                    continue
                f = FORM.search(sense)
                if f and not f.group(1):
                    continue  # 別のつづり・略語
                kinds.add(heading)
                names |= {n for n, p in FIELDS.items() if p.search(" ".join(re.findall(r"\{\{(?:lb|label|lbl)\|en\|[^{}]*", sense)))}
                if f:
                    form = True
                else:
                    lemma = True
        if lemma or form:
            english = (title, "見出し" if lemma else "変化形", sorted(kinds), sorted(names))
    return japanese, english


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("edition", choices=["ja", "en"])
    p.add_argument("dump", type=pathlib.Path)
    p.add_argument("--out", type=pathlib.Path, default=ROOT / "work/packs")
    p.add_argument("--jobs", type=int, default=3)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    name = args.dump.name.split("-pages")[0]
    with multiprocessing.Pool(args.jobs) as pool:
        if args.edition == "ja":
            found = write_words(args.out / "wiktionary-ja-words.tsv", (w for ws in pool.imap(ja_page, pages(args.dump), 200) for w in ws), name)
        else:
            japanese, english = [], []
            for ja, en in pool.imap(en_page, pages(args.dump), 200):
                japanese += ja
                if en:
                    english.append(en)
            found = write_words(args.out / "wiktionary-en-words.tsv", japanese, name)
            with open(args.out / "wiktionary-english.tsv", "w", encoding="utf-8", newline="\n") as f:
                f.write(f"# {name}\n# 語\t見出しか変化形か\t品詞\t分野\n")
                f.writelines(f"{w}\t{k}\t{','.join(ps)}\t{','.join(fs)}\n" for w, k, ps, fs in sorted(english))
            print("英語", len(english), collections.Counter(e[1] for e in english).most_common())
    print("日本語", len(found), "組", collections.Counter(pos for w in found.values() for pos in w[0]).most_common(12))


if __name__ == "__main__":
    main()

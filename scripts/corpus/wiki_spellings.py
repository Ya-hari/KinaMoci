#!/usr/bin/env python3
"""候補に出す英語のつづりの表(data/english/wikipedia-spellings.tsv)を、Wikipedia の題と、英語版の本文の書き方から作る。

説明は docs/dev/english-pack.md の「英語のつづりと書き方の表」。できる表は CC BY-SA 4.0(このスクリプトはコードのライセンス)。

  python3 -I wiki_spellings.py links <jawiki のダンプの場所> --out links.tsv
  python3 -I wiki_spellings.py table --links links.tsv --lexicon lex.tsv --counts known.tsv new.tsv

- links: 日本語版の題(カタカナだけのもの。転送も)と、対応する英語版の題。英語の題の大文字の使い方(`GitHub`)も
  使う。要るファイルは langlinks・page・redirect の .sql.gz(1 行ずつ流して読む)
- lex.tsv は enwiki.py lexicon の出力。counts は scripts/corpus/wiki_names.py の出力(`回数<TAB>表記`)
"""
import argparse
import collections
import gzip
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STRING = r"'((?:[^'\\]|\\.)*)'"
KATAKANA = re.compile(r"[ァ-ヴー・=＝]+")


def rows(folder, name, pattern):
    pattern = re.compile(pattern)
    (path,) = Path(folder).glob(f"jawiki-*-{name}.sql.gz")
    with gzip.open(path, "rt", encoding="utf-8", errors="replace") as fh:
        for line in fh:
            yield from pattern.finditer(line)


def unquote(text):
    return re.sub(r"\\(.)", r"\1", text).replace("_", " ")


def links(args):
    english = {int(m[1]): unquote(m[2]) for m in rows(args.dumps, "langlinks", r"\((\d+),'en'," + STRING + r"\)")}
    pages, redirects = {}, set()
    for m in rows(args.dumps, "page", r"\((\d+),0," + STRING + r",(\d),"):
        pages[unquote(m[2])] = int(m[1])
        if m[3] == "1":
            redirects.add(int(m[1]))
    target = {int(m[1]): unquote(m[2]) for m in rows(args.dumps, "redirect", r"\((\d+),0," + STRING + ",")}
    bare = lambda title: re.sub(r" \(.*\)$", "", title)
    with open(args.out, "w", encoding="utf-8", newline="\n") as o:
        for title in english.values():
            if re.fullmatch(r"[A-Za-z]{3,20}", bare(title)):
                o.write(f"\t{bare(title)}\t書き方\t0\n")
        for title, page in pages.items():
            if not KATAKANA.fullmatch(bare(title)):
                continue
            moved = page in redirects
            page = pages.get(target.get(page, "")) if moved else page
            if page in english:
                kind = "転送" if moved else "題"
                o.write(f"{bare(title)}\t{bare(english[page])}\t{kind}\t{int(title != bare(title))}\n")


# --- 音の比べ方: 子音の並びにして、近いものだけを使う ---

KANA_SOUNDS = {
    "カキクケコガギグゲゴ": "k", "サシスセソザジズゼゾ": "s", "タツテトダヅデド": "t", "チヂ": "c", "ナニヌネノン": "n",
    "ハヒヘホ": "h", "フ": "f", "バビブベボヴ": "b", "パピプペポ": "p", "マミムメモ": "m", "ラリルレロ": "r",
}
KANA_SOUND = {kana: sound for row, sound in KANA_SOUNDS.items() for kana in row}
LETTER_SOUND = {
    **dict.fromkeys("gkq", "k"), **dict.fromkeys("lr", "r"), **dict.fromkeys("vb", "b"),
    **dict.fromkeys("dt", "t"), **dict.fromkeys("zjs", "s"), **{c: c for c in "cnmpfh"},
}
LETTERS = [
    ("tion", "sn"), ("sion", "sn"), ("ture", "c"), ("ph", "f"), ("th", "s"), ("sh", "s"), ("tch", "c"), ("ch", "c"),
    ("ck", "k"), ("qu", "k"), ("x", "ks"), ("ce", "s"), ("ci", "s"), ("cy", "s"), ("ge", "s"), ("gi", "s"), ("wh", ""),
]


def squeeze(sounds):
    return [s for i, s in enumerate(sounds) if i == 0 or sounds[i - 1] != s]


def kana_sounds(word):
    out, after_n = [], False
    for c in word:
        sound = KANA_SOUND.get(c)
        if sound:
            if after_n and sound in "bpm":
                out[-1] = "m"
            out.append(sound)
        after_n = c == "ン"
    return squeeze(out)


def letter_sounds(text):
    text = re.sub("[^a-z]", "", text.lower())
    for a, b in LETTERS:
        text = text.replace(a, b)
    return squeeze([LETTER_SOUND[c] for c in text if c in LETTER_SOUND])


def edits(a, b):
    row = [float(i) for i in range(len(b) + 1)]
    for i, x in enumerate(a):
        new = [i + 1.0]
        for j, y in enumerate(b):
            change = 0 if x == y else 0.5 if x in "ckst" and y in "ckst" else 1
            new.append(min(row[j + 1] + 1, new[j] + 1, row[j] + change))
        row = new
    return row[-1]


def distance(katakana, english):
    """0 なら同じ音。`r` は、かなに出ないことが多いので、除いたものとも比べる"""
    a, b = kana_sounds(katakana), letter_sounds(english)
    without_r = lambda s: [c for c in s if c != "r"]
    return min(edits(a, b), edits(without_r(a), without_r(b)) + 0.3) / max(len(a), len(b), 1)


def alike(katakana, english):
    d = distance(katakana, english)
    if d > 0.3:
        return False
    # 1 語少ないほうが近いなら、題に余分な語がある(ファルケン と Falken Tire)
    parts = english.split(" ")
    return len(parts) == 1 or d <= min(distance(katakana, " ".join(p)) for p in (parts[:-1], parts[1:]))


# --- 表 ---

# 配布物のライセンスの一覧(`kinamoci-dictool licenses`)が、先頭の行から読む。THIRD-PARTY-NOTICES.md と合わせる
CC_BY_SA = "CC BY-SA 4.0(https://creativecommons.org/licenses/by-sa/4.0/deed.ja)"
META = {
    "format": "kinamoci-spellings", "name": "wikipedia-spellings", "license": "CC-BY-SA-4.0",
    "description": "候補に出す英語のつづり(カタカナ語の読み → 英語)と、英単語のふつうの書き方",
    "sources": [
        {
            "id": "wikipedia-ja", "name": "Wikipedia 日本語版", "homepage": "https://ja.wikipedia.org/", "revision": "2026-12-01 のダンプ",
            "license": "CC-BY-SA-4.0",
            "attribution": f"Wikipedia 日本語版の執筆者(https://ja.wikipedia.org/)。{CC_BY_SA}。"
            "記事の題と言語間のリンクから、英語版の題と音の近いものだけを残し、読みで引ける形にした。記事の文章は含まない",
            "notices": [],
        },
        {
            "id": "wikipedia-en", "name": "Wikipedia 英語版", "homepage": "https://en.wikipedia.org/", "revision": "2026-12-01 のダンプ",
            "license": "CC-BY-SA-4.0",
            "attribution": f"Wikipedia 英語版の執筆者(https://en.wikipedia.org/)。{CC_BY_SA}。"
            "記事の題と、本文の一部で多い書き方を使った。記事の文章は含まない",
            "notices": [],
        },
        {
            "id": "kinamoci-spellings", "name": "KinaMoci の自作の一覧(data/english/spellings.txt)",
            "homepage": "https://github.com/Ya-hari/KinaMoci-ime", "revision": "リポジトリのもの", "license": "MIT OR Apache-2.0",
            "attribution": "KinaMoci の作者が書いた、英単語のふつうの書き方", "notices": [],
        },
    ],
}

MIN_ARTICLES = 20
# 頭だけ大文字の名前は多いので、よく出るものだけ
MIN_ARTICLES_CAPITAL = 50


def table(args):
    lex = {}
    for line in open(args.lexicon, encoding="utf-8"):
        if line[0] != "#":
            word, n, style, share, seen = line.rstrip("\n").split("\t")
            lex[word] = (int(n), style, float(share), int(seen))
    linked = [line.rstrip("\n").split("\t") for line in open(args.links, encoding="utf-8")]
    own = [l.strip() for l in open(args.own, encoding="utf-8") if l.strip() and l[0] != "#"]

    # 小文字の語 → ふつうの書き方
    out = {}
    for word, (n, style, share, seen) in lex.items():
        plain = style[1:] == style[1:].lower()
        if re.fullmatch(r"[a-z]{3,20}", word) and style != word and share >= 0.7 and seen >= 10:
            if n >= (MIN_ARTICLES_CAPITAL if plain else MIN_ARTICLES):
                out[word] = [style]
    for _, title, kind, _ in linked:  # 本文に少ない語は、題の途中に大文字があるもの(GitLab)。ふつう小文字で書く語は除く
        word = title.lower()
        if kind == "書き方" and title[1:] != title[1:].lower() and word not in out:
            if not (word in lex and lex[word][1] == word):
                out[word] = [title]
    out.update({w.lower(): [w] for w in own})
    styles = len(out)

    # カタカナ語の読み → 英語のつづり
    count = collections.Counter()
    for path in args.counts:
        for line in open(path, encoding="utf-8"):
            f = line.split("\t")
            if f[0].isdigit() and KATAKANA.fullmatch(f[1]):
                key = re.sub("[・=＝]", "", f[1])
                count[key] = max(count[key], int(f[0]))
    have = {}
    for line in open(args.loanwords, encoding="utf-8"):
        if line[0] != "#":
            key, *spellings = line.rstrip("\n").split("\t")
            have[key] = {s.lower() for s in spellings}

    def usual(title):
        """題は頭がいつも大文字なので、ふつうは小文字で書く語は、小文字に戻す"""
        first, *rest = title.split(" ")
        found = lex.get(first.lower())
        if found and first[1:] == first[1:].lower() and all(r == r.lower() for r in rest) and found[2] >= 0.5:
            first = found[1]
        return " ".join([first, *rest])

    spellings = collections.defaultdict(list)
    order = {"題": 0, "転送": 1}
    for katakana, title, kind, extra in sorted((r for r in linked if r[2] in order), key=lambda r: (order[r[2]], r[3])):
        word = re.sub("[・=＝]", "", katakana)
        if len(word) < 3 or count[word] < args.min_count:
            continue
        if not re.fullmatch(r"[A-Za-z][A-Za-z .'\-]*[A-Za-z.]", title) or re.fullmatch("[A-Z]{1,5}", title):
            continue
        if title.startswith("USS ") or not alike(word, title):  # 地名などと同じ名前の、軍艦の題
            continue
        key = "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in word)
        spelling = usual(title)
        seen = have.get(key, set()) | {s.lower() for s in spellings[key]}
        if spelling.lower() not in seen and len(spellings[key]) < 3:
            spellings[key].append(spelling)
    out.update({k: v for k, v in spellings.items() if v})

    with open(args.out, "w", encoding="utf-8", newline="\n") as o:
        o.write("#meta " + json.dumps(META, ensure_ascii=False, sort_keys=True) + "\n")
        o.write(
            "# 候補に出す英語のつづり(カタカナ語の読み → 英語)と、英単語のふつうの書き方(小文字 → 大文字を含む書き方)。CC BY-SA 4.0(コードとは別のライセンス)\n"
            "# 出典: 日本語版と英語版の Wikipedia の執筆者(https://ja.wikipedia.org/、https://en.wikipedia.org/)と、自作の data/english/spellings.txt。版と変更点は THIRD-PARTY-NOTICES.md\n"
            "# scripts/corpus/wiki_spellings.py が作った(手で直さない)。見出し<TAB>候補…(見出しのバイト順)\n"
        )
        for key in sorted(out, key=lambda k: k.encode()):
            o.write(key + "\t" + "\t".join(out[key]) + "\n")
    print("書き方", styles, "カタカナ語", len(out) - styles, f"{Path(args.out).stat().st_size / 1e6:.2f} MB")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(required=True)
    p = sub.add_parser("links")
    p.add_argument("dumps")
    p.add_argument("--out", default="links.tsv")
    p.set_defaults(run=links)
    p = sub.add_parser("table")
    p.add_argument("--links", default="links.tsv")
    p.add_argument("--lexicon", default="lex.tsv")
    p.add_argument("--counts", nargs="+", required=True)
    p.add_argument("--min-count", type=int, default=3)
    p.add_argument("--own", default=ROOT / "data/english/spellings.txt")
    p.add_argument("--loanwords", default=ROOT / "data/candidates/loanwords.tsv")
    p.add_argument("--out", default=ROOT / "data/english/wikipedia-spellings.tsv")
    p.set_defaults(run=table)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()

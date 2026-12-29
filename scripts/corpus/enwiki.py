#!/usr/bin/env python3
"""英語版 Wikipedia のダンプから、英単語の辞書に足す語の一覧(data/english/wikipedia-words.tsv)を作る。

説明は docs/dev/english-pack.md の「英語版 Wikipedia の語」。できる一覧は CC BY-SA 4.0(このスクリプトはコードのライセンス)。

  python3 -I enwiki.py count <pages-articles の .xml.bz2> <出力.tsv>     # ファイルごと。並べて回してよい
  python3 -I enwiki.py lexicon <count の出力>... --out lex.tsv
  python3 -I enwiki.py words --lexicon lex.tsv --readings yomi.tsv --dictool target/release/kinamoci-dictool \\
      --connection build/mozc.kmcon                                      # data/english/wikipedia-words.tsv
  python3 -I enwiki.py questions --lexicon lex.tsv ...                   # 知っている語が崩れないかの問題(known.tsv)

- ダンプは 1 行ずつ流して読む(1 本あたり数百 MB まで)
- 数えるのは、語ごとの、出た記事の数と、書き方だけ。文章は残さない
- yomi.tsv は、日本語の読みと回数(`読み<TAB>回数`)。全部かなとして読める英単語を、日本語の読みとぶつけないために使う
"""
import argparse
import bz2
import collections
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# --- 数える ---

TOKEN = re.compile(r"(?<![A-Za-z0-9_])([a-z,;]+ |\()?([A-Za-z]{2,24}|I|a)(?![A-Za-z0-9_])")
CLEAN = [
    re.compile(r"&lt;!--.*?--&gt;", re.S),
    re.compile(r"&lt;ref[^&]*?/&gt;"),
    re.compile(r"&lt;ref.*?&lt;/ref&gt;", re.S),
    re.compile(r"&lt;(math|code|syntaxhighlight|gallery|nowiki|pre|timeline).*?&lt;/\1&gt;", re.S),
    re.compile(r"\{\|.*?\n\|\}", re.S),
]
TEMPLATE = re.compile(r"\{\{[^{}]*\}\}")
FILE = re.compile(r"\[\[(?:File|Image|Category|[a-z-]{2,12}):[^\[\]]*(?:\[\[[^\]]*\]\][^\[\]]*)*\]\]")
LINK = re.compile(r"\[\[(?:[^|\]]*\|)?([^\]]*)\]\]")
URL = re.compile(r"\[?https?://\S+")
TAG = re.compile(r"&lt;.*?&gt;|&amp;[a-z]+;|&[a-z]+;")
TAIL = re.compile(r"\n==+ *(?:References|External links|Further reading|Notes|Bibliography|Sources|See also) *==+.*", re.S)


def pages(path):
    """記事の本文を 1 つずつ(転送と、記事でないページは除く)"""
    buf, on, article = [], False, False
    with bz2.open(path, "rt", encoding="utf-8", errors="replace") as fh:
        for line in fh:
            if not on:
                if "<ns>" in line:
                    article = "<ns>0</ns>" in line
                elif article and "<text " in line and "/>" not in line[-6:]:
                    buf, on, line = [], True, line.split(">", 1)[1]
            if on:
                end = "</text>" in line
                buf.append(line.split("</text>")[0] if end else line)
                if end:
                    on = False
                    if not buf[0].lstrip().upper().startswith("#REDIRECT"):
                        yield "".join(buf)


def plain(text):
    text = TAIL.sub(" ", text)
    for pattern in CLEAN:
        text = pattern.sub(" ", text)
    for _ in range(4):  # テンプレートの入れ子
        text, n = TEMPLATE.subn(" ", text)
        if not n:
            break
    text = LINK.sub(r"\1", FILE.sub(" ", text))
    return TAG.sub(" ", URL.sub(" ", text)).replace("'''", "").replace("''", "")


def count(args):
    docs, forms, total = collections.Counter(), collections.defaultdict(collections.Counter), 0
    for text in pages(args.dump):
        seen, styles = set(), collections.Counter()
        for m in TOKEN.finditer(plain(text)):
            seen.add(m[2].lower())
            if m[1]:  # 前が小文字の語か読点なら、文の始まりではないので、書き方が分かる
                styles[m[2]] += 1
        if len(seen) < 20:
            continue
        total += 1
        docs.update(seen)
        for word, n in styles.items():
            forms[word.lower()][word] += min(n, 5)  # 1 つの記事の書き方に、引っぱられない
    with open(args.out, "w", encoding="utf-8", newline="\n") as o:
        o.write(f"#\t{total}\n")
        for word, n in docs.items():
            if n >= 2:
                o.write(f"{word}\t{n}\t" + " ".join(f"{k}:{v}" for k, v in forms[word].most_common(4)) + "\n")


def lexicon(args):
    docs, forms, total = collections.Counter(), collections.defaultdict(collections.Counter), 0
    for path in args.counts:
        for line in open(path, encoding="utf-8"):
            f = line.rstrip("\n").split("\t")
            if f[0] == "#":
                total += int(f[1])
                continue
            docs[f[0]] += int(f[1])
            for x in f[2].split():
                k, v = x.rsplit(":", 1)
                forms[f[0]][k] += int(v)
    with open(args.out, "w", encoding="utf-8", newline="\n") as o:
        o.write(f"#\t{total}\n")
        for word, n in sorted(docs.items(), key=lambda x: (-x[1], x[0])):
            if n < 10:
                break
            seen = sum(forms[word].values())
            style, most = forms[word].most_common(1)[0] if seen else (word, 0)
            o.write(f"{word}\t{n}\t{style}\t{most / seen if seen else 0:.2f}\t{seen}\n")


# --- 足す語を選ぶ ---

MIN_ARTICLES = 100
MIN_LENGTH = 4
# 打ったキーが、これより英語らしい語だけを、打ったキーで引く語にする(typed-lang.tsv の点)
KEYED_SCORE = 100
# 知っている語の記事の数が、この逆数より多ければ、知っている語を優先して、足さない
KEEP = 4
# 助詞などのローマ字の始まりと、助詞
HEADS = "hwgdntmky"
PARTICLES = ("ha", "ga", "wo", "ni", "de", "to", "no", "mo", "wa")
KANA_PARTICLES = re.compile(r"[ａ-ｚ]{1,2}(に|は|で|の|を|が|と|も|や|へ|って|から|まで|です|する)")
# 日本語のローマ字の途中に見える、短い語(`demon` は「でもn」、`nash` は「なsh」)
ROMAJI = re.compile(
    r"(?:(?:[kgsztdnhbpmr]y?|sh|ch|j|f|w|y|ts)?[aiueo]|n)+(?:[kgsztdnhbpmrjfwy]|sh|ch|ts|[kgnhbpmr]y)?"
)
# 決まりで外せないもの(読みが違うが、`telecommunications` `locomotives` の途中の形と同じ打ち方になる)
EXCLUDE = {"telekom", "lokomotiv"}


def entries(args, words, name):
    """import-ejdict に通して、(読み, 表記) にする。words が None なら、今の英単語の辞書"""
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / f"{name}.tsv"
        command = [args.dictool, "import-ejdict", "--connection", args.connection, "-o", out]
        if words is None:
            command += ["--source", args.ejdict, "--terms", args.terms]
        else:
            listed = Path(tmp) / f"{name}.words"
            listed.write_text("".join(w + "\n" for w in words), encoding="utf-8", newline="\n")
            command += ["--words", listed]
        subprocess.run([str(c) for c in command], check=True, stdout=subprocess.DEVNULL)
        rows = [l.rstrip("\n").split("\t") for l in open(out, encoding="utf-8") if l[0] != "#"]
    return [(r[0], r[4]) for r in rows]


def to_kana():
    """ローマ字が全部かなとして読めるなら、かなにする関数"""
    sys.path.insert(0, str(ROOT / "scripts/corpus"))
    import typed_lang as tl

    table = {}
    for rows in (tl.KUNREI, tl.HEPBURN):
        for kana, keys in rows.items():
            table.setdefault(keys, kana)
    for kana in "きしちにひみりぎじびぴ":
        for small, vowel in tl.SMALL.items():
            table.setdefault(tl.KUNREI[kana][:-1] + "y" + vowel, kana + small)
            if head := {"し": "sh", "ち": "ch", "じ": "j"}.get(kana):
                table.setdefault(head + vowel, kana + small)
    for kana, keys in tl.FOREIGN.items():
        table.setdefault(keys, kana)

    def convert(word):
        out, i = "", 0
        while i < len(word):
            if word[i] == "n" and word[i + 1 : i + 2] not in tuple("aiueoy"):
                out += "ん"
                i += 2 if word[i : i + 2] == "nn" else 1
                continue
            if word[i + 1 : i + 2] == word[i] and word[i] not in "aiueon":
                out += "っ"
                i += 1
                continue
            for n in (3, 2, 1):
                part = word[i : i + n]
                if len(part) == n and part in table:
                    out += table[part]
                    i += n
                    break
            else:
                return None
        return out

    return convert


def english_score(path):
    """打ったキーの英語らしさ(crates/kinamoci-core/src/typed_lang.rs と同じ点)"""
    grams, words, into = {}, {}, None
    for line in open(path, encoding="utf-8"):
        if line.startswith("#words"):
            into = words
        elif line[0] != "#":
            key, value = line.rstrip("\n").split("\t")
            (grams if into is None else into)[key] = int(value)

    def score(word):
        text = "^^" + word + "$"
        return words.get(word, sum(grams[text[i - 2 : i + 1]] for i in range(2, len(text))))

    return score


def words(args):
    lex = {}
    for line in open(args.lexicon, encoding="utf-8"):
        if line[0] != "#":
            word, n, style, share, seen = line.rstrip("\n").split("\t")
            lex[word] = (int(n), style, float(share), int(seen))
    articles = lambda w: lex[w][0] if w in lex else 0
    terms = [l.split("\t")[0].strip() for l in open(args.terms, encoding="utf-8") if l.strip() and l[0] != "#"]
    known = entries(args, None, "known")
    have = {surface for _, surface in known}
    if args.only:  # Wiktionary の語を足すときは、もうある Wikipedia の語も「知っている語」
        known += entries(args, [l.rstrip("\n") for l in open(args.wikipedia, encoding="utf-8") if l[0] != "#"], "wikipedia")
        have = {surface for _, surface in known}
        only = {l.split("\t", 1)[0] for l in open(args.only, encoding="utf-8") if l[0] != "#"}
    readings = {reading for reading, _ in known}
    listed = {t.lower() for t in terms}

    candidates = [
        w for w, (n, *_) in lex.items()
        if n >= args.min_articles and re.fullmatch(r"[a-z]{3,20}", w) and w not in have and w not in listed
    ]
    if args.only:  # 本文では大文字で始めるほうが多い語(人の名前など)は、入れない
        candidates = [w for w in candidates if w in only and not (lex[w][1] != w and lex[w][2] >= 0.5)]
    # 全部かなとして読める語(`online` は「おんぃね」)は、打ったキーが、はっきり英語で、小文字で書き、
    # 日本語の読みとしてほとんど使われないものだけ
    japanese = dict(l.rstrip("\n").split("\t") for l in open(args.readings, encoding="utf-8"))
    kana, score = to_kana(), english_score(args.typed_lang)
    keyed = set()
    for w, (n, style, _, seen) in lex.items():
        if n < args.min_articles or not re.fullmatch(r"[a-z]{4,20}", w) or w in listed:
            continue
        reading = kana(w)
        if reading is None or score(w) < KEYED_SCORE or int(japanese.get(reading, 0)) * 20 > n:
            continue
        if not args.only and (style == w or seen < 5):
            keyed.add(w)
    found = entries(args, [f"{w}\tk" if w in keyed else w for w in sorted({*candidates, *keyed})], "new")

    # 知っている語を打つ途中や、打ったあとの助詞で、切る所がずれる語は、足さない
    weight = lambda w: 10**9 if w in listed else articles(w)
    inside, head_readings, tails = {}, {}, {}

    def note(table, key, value):
        table[key] = max(table.get(key, 0), value)

    for reading, surface in known:
        w = surface.lower()
        for i in range(len(w) - 3):
            for end in range(i + 4, len(w)):
                note(inside, w[i:end], weight(w) / (1 if i == 0 else 4))
        for end in range(3, len(reading)):
            note(head_readings, reading[:end], weight(w))
        for n in range(3, len(w) + 1):
            note(tails, w[-n:], weight(w))
    fresh = {surface for _, surface in found} - have

    def breaks_known(w, reading):
        _, style, share, _ = lex[w]
        mine = articles(w) * (4 if style[0].isupper() and share >= 0.9 else 1)  # 名前は、残りやすくする
        if max(head_readings.get(reading, 0), inside.get(w, 0)) * KEEP > mine:  # kubernete、architec、liam(parliament)
            return True
        if w[-1] in HEADS and w[:-1] in have and weight(w[:-1]) * KEEP > articles(w):  # cath(cat + は)、cleary(clear + や)
            return True
        if w[-1] in "ty" and len(w) <= 6 and tails.get(w[:-1], 0) * KEEP > mine:  # bert(number + って)、leary(clear + や)
            return True
        if any(w.startswith(PARTICLES, i) and tails.get(w[:i], 0) * KEEP > mine for i in range(3, len(w) - 1)):
            return True  # singha(sing + は)
        for end in ("na", "tte"):  # khanna(khan + な)、claudette(claude + って)
            if w.endswith(end) and w[: -len(end)] in have | listed and weight(w[: -len(end)]) * KEEP > mine:
                return True
        if w[-1] in HEADS and w[:-1] in fresh and articles(w[:-1]) > mine:
            return True
        return any(w + c in fresh and articles(w + c) > mine for c in "sktnhmrgdbpcjzy")

    chosen = []
    for reading, w in found:
        if w in have or w in EXCLUDE or len(w) < MIN_LENGTH or reading in readings:
            continue
        if breaks_known(w, reading) or KANA_PARTICLES.fullmatch(reading):
            continue
        if len(w) <= 6 and ROMAJI.fullmatch(w):
            continue
        chosen.append(f"{w}\tk" if w in keyed else w)
    chosen = sorted(set(chosen))
    with open(args.out, "w", encoding="utf-8", newline="\n") as o:
        o.write(WIKTIONARY_HEAD if args.only else
            "# 英語版 Wikipedia でよく使われる語のうち、英単語の辞書(EJDict-hand と terms.txt)にないもの。CC BY-SA 4.0(コードとは別のライセンス)\n"
            "# 出典: 英語版 Wikipedia の執筆者(https://en.wikipedia.org/)。版と変更点は sources.toml の [sources.wikipedia-en] と THIRD-PARTY-NOTICES.md\n"
            "# scripts/corpus/enwiki.py が作った(手で直さない)。語<TAB>印(k は、打ったキーで引く語)\n"
        )
        o.write("\n".join(chosen) + "\n")
    print(len(chosen), "語。うち、打ったキーで引く語", sum(c.endswith("\tk") for c in chosen))


WIKTIONARY_HEAD = (
    "# 英語版 Wiktionary にあるふつうの英単語と変化形のうち、英単語の辞書と wikipedia-words.tsv にないもの。CC BY-SA 4.0(コードとは別のライセンス)\n"
    "# 出典: 英語版 Wiktionary の執筆者(https://en.wiktionary.org/)。よく使う語かは、英語版 Wikipedia で数えた。版と変更点は sources.toml と THIRD-PARTY-NOTICES.md\n"
    "# scripts/corpus/enwiki.py words --only が作った(手で直さない)\n"
)

# 知っている語のあとに続ける形(読み, 表記)
FOLLOW = [(p + "みる", p + "見る") for p in "はがをにでとのも"] + [("ってなに", "って何")]
FOLLOW += [(w, w) for w in ("とか", "から", "まで", "する", "した", "だよ", "です", "じゃない", "やる", "へ", "なの")]


def questions(args):
    """足した語で、知っている語が崩れないかを確かめる問題(kinamoci-eval --english-check で、足す前とあとを比べる)"""
    rows = [l.rstrip("\n").split("\t") for l in open(args.terms, encoding="utf-8") if l.strip() and l[0] != "#"]
    named = {r[0].lower(): r[2] for r in rows if len(r) > 2}
    chosen = [r[0].lower() for r in rows if re.fullmatch(r"[A-Za-z]{2,}", r[0])]
    have = {surface for _, surface in entries(args, None, "known")}
    common = (l.split("\t")[0] for l in open(args.lexicon, encoding="utf-8") if l[0] != "#")
    common = [w for w in common if w in have and re.fullmatch(r"[a-z]{3,}", w)][: args.common]
    with open(args.out, "w", encoding="utf-8", newline="\n") as o:
        for w in dict.fromkeys(chosen + common):
            for reading, surface in FOLLOW:
                right = dict.fromkeys([w + surface, named.get(w, w) + surface])
                o.write(f"{w}{reading}\t{'|'.join(right)}\tknown\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(required=True)
    p = sub.add_parser("count")
    p.add_argument("dump")
    p.add_argument("out")
    p.set_defaults(run=count)
    p = sub.add_parser("lexicon")
    p.add_argument("counts", nargs="+")
    p.add_argument("--out", default="lex.tsv")
    p.set_defaults(run=lexicon)
    p = sub.add_parser("words")
    p.add_argument("--readings", default="yomi.tsv")
    p.add_argument("--typed-lang", default=ROOT / "data/english/typed-lang.tsv")
    p.add_argument("--min-articles", type=int, default=MIN_ARTICLES)
    p.add_argument("--out", default=ROOT / "data/english/wikipedia-words.tsv")
    p.add_argument("--only", help="wiktionary.py en が作った英語の一覧。この中の語だけを選ぶ(data/english/wiktionary-words.tsv を作るとき)")
    p.add_argument("--wikipedia", default=ROOT / "data/english/wikipedia-words.tsv", help="--only のときに除く、もうある語")
    p.set_defaults(run=words)
    q = sub.add_parser("questions")
    q.add_argument("--common", type=int, default=2000)
    q.add_argument("--out", default="known.tsv")
    q.set_defaults(run=questions)
    for p in (p, q):
        p.add_argument("--lexicon", default="lex.tsv")
        p.add_argument("--dictool", default=ROOT / "target/release/kinamoci-dictool")
        p.add_argument("--connection", default=ROOT / "build/mozc.kmcon")
        p.add_argument("--ejdict", default=ROOT / "work/sources/ejdict")
        p.add_argument("--terms", default=ROOT / "data/english/terms.txt")
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()

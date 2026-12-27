#!/usr/bin/env python3
"""Tatoeba(https://tatoeba.org/)の文から、評価セット data/eval/tatoeba/*.tsv を作る。

使い方:
  python3 scripts/corpus/tatoeba.py            # 取得して、作る
  python3 scripts/corpus/tatoeba.py --check    # 取得済みのファイルから作って、リポジトリのものと比べる
  python3 scripts/corpus/tatoeba.py --prepare  # 全部の文の、読みの一覧と、英語の単語の回数を work/ に作る

元のファイル(work/sources/tatoeba に置く。リポジトリには入れない):
  <言語>_sentences_detailed.tsv.bz2  文の ID、言語、文、作者、日付
  jpn_transcriptions.tsv.bz2         文の ID、言語、文字、見直した人、ふりがな付きの文

配布元のファイルは毎週置き換わる。リポジトリの評価セットは、scripts/corpus/tatoeba.sha256 のファイルから作った。
違う週のファイルでも作れるが、文が足されたり直されたりした分だけ、結果が変わる(そのことを表示する)。

選び方: 条件に合う文を「種 + 文の ID」の SHA-256 の順に並べて、先頭から取る。乱数の作りや元の並びによらず、
同じ文が残っていれば、同じ文が選ばれる。

ライセンス: 文は CC BY 2.0 FR。作者の名前を示す条件なので、作者の分からない文は使わず、note の列に「文の ID 作者」を書く。
"""

import argparse
import bz2
import collections
import hashlib
import re
import sys
import unicodedata
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUMS = Path(__file__).with_suffix(".sha256")
BASE = "https://downloads.tatoeba.org/exports/per_language"
SEED = "kinamoci-tatoeba-1"
COUNTS = {"english": 5000, "japanese": 10000}
FILES = [
    "eng/eng_sentences_detailed.tsv.bz2",
    "jpn/jpn_sentences_detailed.tsv.bz2",
    "jpn/jpn_transcriptions.tsv.bz2",
]
# [漢字|よみ] か、1 字ずつの [漢字|よ|み]
RUBY = re.compile(r"\[([^\[\]|]+)((?:\|[^\[\]|]*)+)\]")
# 打てる読み(ひらがな・長音・算用数字・句読点・かぎかっこ)
TYPABLE = re.compile(r"[ぁ-んー0-9、。！？「」]+")


def fetch(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for name in FILES:
        path = out / Path(name).name
        if not path.exists():
            print(f"取得: {name}", file=sys.stderr)
            part = path.with_suffix(".part")
            urllib.request.urlretrieve(f"{BASE}/{name}", part)
            part.replace(path)


def verify(out: Path) -> bool:
    """元のファイルが、リポジトリの評価セットを作ったときと同じか。"""
    same = True
    for line in SUMS.read_text(encoding="utf-8").splitlines():
        digest, name = line.split()
        if hashlib.sha256((out / name).read_bytes()).hexdigest() != digest:
            print(f"注意: {name} は、評価セットを作ったときのファイルと違います", file=sys.stderr)
            same = False
    return same


def rows(path: Path):
    with bz2.open(path, "rt", encoding="utf-8", newline="\n") as f:
        for line in f:
            yield line.rstrip("\n").split("\t")


def known(name: str) -> bool:
    return name not in ("", "\\N")


def pick(found: list, count: int) -> list:
    """`found` は (文の ID, …)。同じ文は 1 つにして、決まった順に `count` 件。"""
    found.sort(key=lambda r: hashlib.sha256(f"{SEED}:{r[0]}".encode()).digest())
    seen, out = set(), []
    for row in found:
        if row[1] not in seen:
            seen.add(row[1])
            out.append(row)
            if len(out) == count:
                break
    return sorted(out, key=lambda r: int(r[0]))


def english_tags(text: str) -> list:
    words = len(text.split())
    tags = ["english-only"]
    tags.append("words-1-4" if words <= 4 else "words-5-8" if words <= 8 else "words-9-12" if words <= 12 else "words-13")
    if re.search(r"\d", text):
        tags.append("digit")
    if "'" in text:
        tags.append("apostrophe")
    return tags


def english(src: Path) -> list:
    found = []
    for p in rows(src / "eng_sentences_detailed.tsv.bz2"):
        text, author = p[2], p[3]
        # 印字できる ASCII だけ。`|` は、正解の区切りに使う
        if known(author) and re.fullmatch(r"[ -{}~]+", text) and re.search("[A-Za-z]", text) and text == " ".join(text.split()):
            found.append((p[0], text, text, english_tags(text), author))
    return found


def to_hiragana(text: str) -> str:
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヴ" else c for c in text)


def japanese_tags(text: str) -> list:
    n = len(text)
    tags = ["japanese-only", "chars-1-10" if n <= 10 else "chars-11-20" if n <= 20 else "chars-21-30" if n <= 30 else "chars-31"]
    if re.search("[ァ-ヴ]", text):
        tags.append("katakana")
    if re.search(r"[0-9]", unicodedata.normalize("NFKC", text)):
        tags.append("digit")
    return tags


def japanese(src: Path) -> list:
    sentences = {p[0]: (p[2], p[3]) for p in rows(src / "jpn_sentences_detailed.tsv.bz2")}
    found = []
    for p in rows(src / "jpn_transcriptions.tsv.bz2"):
        if p[2] != "Hrkt" or not known(p[3]) or p[0] not in sentences:
            continue  # 人が見直していない読みは使わない
        text, author = sentences[p[0]]
        if not known(author) or RUBY.sub(lambda m: m[1], p[4]) != text:
            continue
        reading = RUBY.sub(lambda m: m[2].replace("|", ""), p[4])
        digits = "".join(unicodedata.normalize("NFKC", c) if c.isdigit() else c for c in text)
        reading = to_hiragana("".join(unicodedata.normalize("NFKC", c) if c.isdigit() else c for c in reading))
        if not TYPABLE.fullmatch(reading) or re.search("[A-Za-zＡ-Ｚａ-ｚ|]", text):
            continue
        expected = text if digits == text else f"{text}|{digits}"
        found.append((p[0], reading, expected, japanese_tags(text), author))
    return found


def render(found: list, kind: str) -> str:
    head = {
        "english": "英語だけの文。reading は打つ文そのまま(空白と大文字を含む)",
        "japanese": "日本語だけの文。reading は、Tatoeba のふりがな(人が見直した印のあるもの)から作った",
    }[kind]
    lines = [
        f"# {head}",
        "# Tatoeba(https://tatoeba.org/)、CC BY 2.0 FR(https://creativecommons.org/licenses/by/2.0/fr/)",
        "# note は「文の ID 作者」。元の文は https://tatoeba.org/sentences/show/<文の ID>",
        "# scripts/corpus/tatoeba.py で作った。手で直さない",
        "# reading\texpected\ttags\tleft_context\tunwanted\tnote",
    ]
    lines += [f"{reading}\t{expected}\t{','.join(tags)}\t\t\t{id_} {author}" for id_, reading, expected, tags, author in found]
    return "\n".join(lines) + "\n"


def write_table(path: Path, head: str, lines) -> None:
    """途中で止まっても、半端なファイルを残さない。"""
    part = path.with_suffix(".part")
    with open(part, "w", encoding="utf-8", newline="\n") as f:
        f.write(f"# Tatoeba(https://tatoeba.org/)、CC BY 2.0 FR\n# {head}\n")
        f.writelines(line + "\n" for line in lines)
    part.replace(path)
    print(f"{path.name}: {path.stat().st_size / 1e6:.1f} MB")


def prepare(src: Path, sets: Path, out: Path) -> None:
    """2 段階目の材料。どれも、評価セットの文には印を付けるか、除く(評価の答えを、材料に混ぜない)。"""
    out.mkdir(parents=True, exist_ok=True)
    used = {}
    for kind in COUNTS:
        lines = (sets / f"{kind}.tsv").read_text(encoding="utf-8").splitlines()
        used[kind] = {line.split("\t")[5].split(" ")[0] for line in lines if not line.startswith("#")}

    readings = {}
    for p in rows(src / "jpn_transcriptions.tsv.bz2"):
        if p[2] == "Hrkt":
            readings[p[0]] = (p[4], "reviewed" if known(p[3]) else "auto")
    states = collections.Counter()

    def japanese_lines():
        for p in rows(src / "jpn_sentences_detailed.tsv.bz2"):
            ruby, state = readings.get(p[0], ("", "none"))
            if state != "none" and RUBY.sub(lambda m: m[1], ruby) != p[2]:
                state = "mismatch"  # 文が直されたのに、ふりがなが前のまま
            reading = to_hiragana(RUBY.sub(lambda m: m[2].replace("|", ""), ruby)) if state in ("reviewed", "auto") else ""
            if reading and re.search("[一-鿿々]", reading):
                state, reading = "partial", ""  # 読みの付いていない漢字がある
            states[state] += 1
            yield "\t".join((p[0], p[3], p[2], reading, state, "eval" if p[0] in used["japanese"] else ""))

    write_table(out / "ja-readings.tsv", "文の ID\t作者\t文\tよみ\tよみの状態\t評価セットの文か", japanese_lines())
    print(f"  日本語 {sum(states.values())} 文: {dict(states.most_common())}")

    words, authors, inner = collections.Counter(), collections.defaultdict(set), collections.Counter()
    sentences = 0
    numbers: dict = {}
    for p in rows(src / "eng_sentences_detailed.tsv.bz2"):
        if p[0] in used["english"]:
            continue
        sentences += 1
        author = numbers.setdefault(p[3], len(numbers))
        for i, word in enumerate(re.findall(r"[A-Za-z]+(?:'[A-Za-z]+)*", p[2].replace("’", "'"))):
            key = word.lower()
            words[key] += 1
            authors[key].add(author)
            if i and word[0].isupper():
                inner[key] += 1
    write_table(
        out / "en-words.tsv",
        "単語(小文字)\t回数\t使った作者の数\t文の途中で、大文字で始まった回数",
        (f"{w}\t{n}\t{len(authors[w])}\t{inner[w]}" for w, n in sorted(words.items(), key=lambda x: (-x[1], x[0]))),
    )
    total = sum(words.values())
    print(f"  英語 {sentences} 文(評価セットの {len(used['english'])} 文を除く)、のべ {total} 語、{len(words)} 種類")
    for cut in (1, 2, 5, 10, 100, 1000):
        kept = [w for w, n in words.items() if n >= cut]
        print(f"  {cut} 回以上: {len(kept)} 種類(のべの {sum(words[w] for w in kept) / total:.2%})")


def main() -> int:
    parser = argparse.ArgumentParser(description="Tatoeba の文から、評価セットを作る")
    parser.add_argument("--source", type=Path, default=ROOT / "work/sources/tatoeba", help="元のファイルを置く所")
    parser.add_argument("--out", type=Path, default=ROOT / "data/eval/tatoeba", help="評価セットの出力先")
    parser.add_argument("--check", action="store_true", help="書かずに、出力先のものと同じかを確かめる")
    parser.add_argument("--prepare", action="store_true", help="全部の文の、読みの一覧と、英語の単語の回数を作る")
    parser.add_argument("--prepared", type=Path, default=ROOT / "work/corpus/tatoeba", help="--prepare の出力先")
    args = parser.parse_args()
    fetch(args.source)
    verify(args.source)
    if args.prepare:
        prepare(args.source, args.out, args.prepared)
        return 0
    failed = False
    for kind, collect in (("english", english), ("japanese", japanese)):
        found = collect(args.source)
        chosen = pick(found, COUNTS[kind])
        text, path = render(chosen, kind), args.out / f"{kind}.tsv"
        print(f"{kind}: 条件に合う文 {len(found)} から {len(chosen)} 文")
        if args.check:
            same = path.read_text(encoding="utf-8") == text
            failed |= not same
            print(f"  {path.name}: {'同じ' if same else '違う'}")
        else:
            args.out.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8", newline="\n")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())

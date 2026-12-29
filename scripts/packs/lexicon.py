"""JMdict と Wiktionary から作る辞書パックの、共通の部品(docs/dev/lexicon.md)。"""
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[2]
KANA = re.compile(r"[ぁ-ゖー]+")


def hiragana(text: str) -> str:
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in text)


def full_width(text: str) -> str:
    """英数字と記号を全角にする(Mozc の辞書の表記と同じ)。"""
    return "".join(chr(ord(c) + 0xFEE0) if "!" <= c <= "~" else c for c in text)


def usable(surface: str) -> bool:
    return 1 <= len(surface) <= 30 and not re.search(r"[\s　:：/／#|<>＜＞]", surface)


def write_words(path: pathlib.Path, words, title: str) -> dict:
    """材料の一覧を書く。同じ (表記, よみ) は 1 つにまとめる。どれかに付いていない「悪い印」は外す。"""
    found: dict = {}
    for surface, reading, pos, flags, fields in words:
        if not usable(surface) or len(reading) > 30:
            continue
        old = found.get((surface, reading))
        if old is None:
            found[(surface, reading)] = (list(pos), set(flags), set(fields))
            continue
        good = (old[1] | set(flags)) & {"common", "rude", "uk"}
        bad = (old[1] & set(flags)) - {"common", "rude", "uk"}
        found[(surface, reading)] = (list(dict.fromkeys(old[0] + list(pos))), good | bad, old[2] & set(fields))
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(f"# {title}\n# 表記\tよみ\t品詞\t印\t分野\n")
        for (surface, reading), (pos, flags, fields) in sorted(found.items()):
            f.write("\t".join((surface, reading, ",".join(pos), ",".join(sorted(flags)), ",".join(sorted(fields)))) + "\n")
    return found


def read_words(path: pathlib.Path) -> dict:
    out = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.startswith("#"):
                surface, reading, *rest = line.rstrip("\n").split("\t")
                out[(surface, reading)] = tuple([x for x in r.split(",") if x] for r in rest)
    return out

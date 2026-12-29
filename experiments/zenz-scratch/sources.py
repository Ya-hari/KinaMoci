#!/usr/bin/env python3
"""Wikipedia のほかの材料を、Wikipedia と同じ「文のファイル」の形にする(VM で動かす)。

使い方は README.md。標準のライブラリだけで動く。

    python3 -I experiments/zenz-scratch/sources.py tatoeba <ja-readings.tsv> <出力>
    python3 -I experiments/zenz-scratch/sources.py rpc <real-persona-chat のフォルダ> <出力>
    python3 -I experiments/zenz-scratch/sources.py aozora <aozora のフォルダ> <出力> [--talk]

出力は <出力>/sentences/sentences-NN.tsv(1 行は「文書の ID(数)<TAB>train<TAB>文」。ID は Tatoeba の文の ID、対話の ID、作品の ID)。
文は通し番号で NN に順に振り分ける(docs/dev/corpus.md の extract と同じ)。このあと Sudachi と
`kinamoci-corpus realign` で、Wikipedia と同じ aligned/aligned-NN.tsv.gz を作る(build_sources.sh)。

- tatoeba: scripts/corpus/tatoeba.py が作った ja-readings.tsv から。**評価セットの文(6 列目が空でないもの)は書かない**。
  文はばらばらなので、1 文を 1 つの文書にする(左の文脈は付かない)
- rpc: RealPersonaChat の dialogues/*.json から、**発話の文だけ**を読む(ペルソナ・性格特性などの話者のデータは読まない)。
  1 対話を 1 つの文書にし、発話の順に並べる(前の発話が左の文脈になる)。
  マスクの印(`<話者ID>` と `＊＊`)を含む発話は書かない(配布元の注意: 話者を特定しない、なりすましに使わない)
- aozora: 文学パックと同じ作品だけ(scripts/packs/literature.py の choose_works。著作権フラグ「なし」、新字新仮名、翻訳を除く)。
  ルビと注記を除いた本文を、句点などで文に分ける。`--talk` なら「」の中だけを、1 つずつ文にする。
  **差別的な語(data/packs/literature-exclude.tsv の表記)を含む文は書かない**
"""

import argparse
import importlib.util
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SHARDS = 8
MIN_CHARS = 3
MAX_CHARS = 200


def load_literature():
    spec = importlib.util.spec_from_file_location("literature", ROOT / "scripts/packs/literature.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Writer:
    def __init__(self, out: Path):
        d = out / "sentences"
        d.mkdir(parents=True, exist_ok=True)
        for old in d.glob("sentences-*.tsv"):
            old.unlink()
        self.files = [open(d / f"sentences-{s:02d}.tsv", "w", encoding="utf-8", newline="\n") for s in range(SHARDS)]
        self.n = 0
        self.skipped = {}

    def skip(self, why):
        self.skipped[why] = self.skipped.get(why, 0) + 1

    def write(self, doc: str, text: str):
        # 改行やタブ、U+2028 などの空白の文字は、半角の空白にする(区切り直しは空白を除くので、元の文と合わせるため)
        text = "".join(" " if c.isspace() and c != "\u3000" else c for c in text).strip(" \u3000")
        if len(text) < MIN_CHARS:
            return self.skip("短い")
        if len(text) > MAX_CHARS:
            return self.skip("長い")
        self.files[self.n % SHARDS].write(f"{doc}\ttrain\t{text}\n")
        self.n += 1

    def close(self, out: Path, extra: dict):
        for f in self.files:
            f.close()
        info = {"sentences": self.n, "skipped": self.skipped} | extra
        (out / "sources.json").write_text(json.dumps(info, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(info, ensure_ascii=False))


def tatoeba(src: Path, out: Path):
    w = Writer(out)
    evals = 0
    with open(src, encoding="utf-8") as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            cols = line.rstrip("\n").split("\t")
            if len(cols) >= 6 and cols[5]:
                evals += 1
                continue
            w.write(cols[0], cols[2])
    w.close(out, {"source": "tatoeba", "eval_sentences_left_out": evals})


MASK = re.compile(r"<[A-Z]{2}>|＊＊|\*\*")


def rpc(src: Path, out: Path):
    w = Writer(out)
    dialogues = sorted((src / "real_persona_chat" / "dialogues").glob("*.json"))
    if not dialogues:
        sys.exit(f"{src} に real_persona_chat/dialogues/*.json がありません")
    for path in dialogues:
        d = json.loads(path.read_text(encoding="utf-8"))
        for u in d["utterances"]:  # 発話の文だけを使う
            text = u["text"]
            if MASK.search(text):
                w.skip("マスクの印")
                continue
            w.write(str(d['dialogue_id']), text)
    w.close(out, {"source": "real-persona-chat", "dialogues": len(dialogues)})


SENTENCE_END = re.compile(r"(?<=[。！？!?])")
TALK = re.compile(r"「([^「」\n]{1,120})」")


def aozora_text(lit, path: Path) -> str:
    text = lit.body(path.read_bytes().decode("cp932", "replace"))
    text = re.sub(r"※［＃[^］]*］", lit.gaiji, text)
    text = re.sub(r"［＃[^］]*］", "", text)
    text = re.sub(r"《[^《》\n]*》", "", text)  # ルビ
    return text.replace("｜", "")


def aozora(src: Path, out: Path, talk: bool):
    lit = load_literature()
    excluded = sorted({cols[1] for cols in lit.rows_of(ROOT / "data/packs/literature-exclude.tsv")})
    jobs = lit.choose_works(src / "list_person_all_extended_utf8.csv", src / "text")
    w = Writer(out)
    for _, path in jobs:
        work = Path(path).name.split("_")[0].lstrip("0")
        text = aozora_text(lit, Path(path))
        for para in text.split("\n"):
            para = para.strip(" \u3000")
            if not para:
                continue
            pieces = TALK.findall(para) if talk else SENTENCE_END.split(para)
            for s in pieces:
                s = s.strip(" \u3000")
                if not s:
                    continue
                if lit.UNREADABLE in s:
                    w.skip("読めない外字")
                    continue
                if any(e in s for e in excluded):
                    w.skip("差別的な語")
                    continue
                w.write(work, s)
    w.close(out, {"source": "aozora-talk" if talk else "aozora", "works": len(jobs)})


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("kind", choices=["tatoeba", "rpc", "aozora"])
    ap.add_argument("src", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--talk", action="store_true", help="aozora: 「」の中だけ")
    a = ap.parse_args()
    if a.kind == "tatoeba":
        tatoeba(a.src, a.out)
    elif a.kind == "rpc":
        rpc(a.src, a.out)
    else:
        aozora(a.src, a.out, a.talk)


if __name__ == "__main__":
    main()

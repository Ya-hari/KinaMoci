#!/usr/bin/env python3
"""make_data.sh の出力を、語彙でトークンの番号の列にして、Kaggle に上げるフォルダを作る(VM で動かす)。

    python3 experiments/zenz-scratch/tokenize_data.py <make_data.sh の出力> <語彙のフォルダ> <Kaggle に上げるフォルダ>

できるもの(Kaggle に上げるフォルダ):
- dataset.json: 材料の一覧、件数、平均の長さ、ライセンス(format は zenz-scratch-v1)
- tokenizer/: 語彙(vocab.py の出力)
- <材料>/train.bin・val.bin: 全部の件をつないだトークンの番号(uint16)
- <材料>/train.idx.npy・val.idx.npy: 各件の始まり(int64、件数 + 1 個)。train.plen.npy・val.plen.npy: 各件のプロンプトの長さ(uint16)
- <材料>/val.jsonl.gz: 検証用の文(完全一致を見るため)。<材料>/README.md・meta.json: 元とライセンス

1 件は `\\uEE02文脈\\uEE00カタカナ\\uEE01表記</s>`(文脈が空なら \\uEE02 を付けない)。空白は全角の空白にする。
256 トークンより長い件は除く。トークンにするのは 1 文字ずつ(つなぎ方は文字をまたがないので、文を丸ごとトークンにしたのと同じ。
初めの 2 万件で、transformers のトークナイザーと同じことを確かめる)。
"""

import gzip
import json
import shutil
import sys
from pathlib import Path

import numpy as np

MAX_LEN = 256
TAG_CONTEXT, TAG_INPUT, TAG_OUTPUT = "\uee02", "\uee00", "\uee01"
SOURCES = ["wiki-ja", "wiki-en", "aozora", "aozora-talk", "tatoeba", "rpc"]
LICENSES = {
    "wiki-ja": "CC-BY-SA-4.0",
    "wiki-en": "CC-BY-SA-4.0",
    "aozora": "public-domain",
    "aozora-talk": "public-domain",
    "tatoeba": "CC-BY-2.0-FR",
    "rpc": "CC-BY-SA-4.0",
}
README = """# KinaMoci の一から学習するモデル(B)のデータ

KinaMoci の experiments/zenz-scratch で作った、かな漢字変換の学習のデータです。トークンの番号の列です。

| 材料 | 元 | ライセンス |
|---|---|---|
| wiki-ja・wiki-en | Wikipedia 日本語版の記事の文 | CC BY-SA 4.0 |
| aozora・aozora-talk | 青空文庫の、著作権の切れた作品(新字新仮名)。差別的な語を含む文は除いた | パブリックドメイン |
| tatoeba | Tatoeba の日本語の文 | CC BY 2.0 FR |
| rpc | RealPersonaChat(名古屋大学)の発話の文だけ。話者を特定しない、なりすましに使わないこと | CC BY-SA 4.0 |

まとめたデータのライセンスは **CC BY-SA 4.0** です。読みは Sudachi(SudachiDict)で付けました。
"""


def prompt_of(r):
    c = r["c"].replace(" ", "\u3000")
    k = r["k"].replace(" ", "\u3000")
    return (TAG_CONTEXT + c if c else "") + TAG_INPUT + k + TAG_OUTPUT


def read_rows(path):
    with gzip.open(path, "rt", encoding="utf-8") as f:
        for line in f:
            yield json.loads(line)


class CharTokenizer:
    def __init__(self, tok):
        self.tok = tok
        self.cache = {}
        self.eos = tok.convert_tokens_to_ids("</s>")

    def ids(self, text):
        out = []
        for ch in text:
            got = self.cache.get(ch)
            if got is None:
                got = self.cache[ch] = self.tok(ch, add_special_tokens=False).input_ids
            out += got
        return out


def convert(src: Path, dst: Path, split: str, ct: CharTokenizer, check: list):
    files = [src / "val.jsonl.gz"] if split == "val" else sorted(src.glob("train-*.jsonl.gz"))
    tokens = open(dst / f"{split}.bin", "wb")
    idx, plen = [0], []
    dropped = 0
    buf = []
    for path in files:
        for r in read_rows(path):
            p = ct.ids(prompt_of(r))
            o = ct.ids(r["o"].replace(" ", "\u3000"))
            seq = p + o + [ct.eos]
            if len(seq) > MAX_LEN:
                dropped += 1
                continue
            if len(check) < 20000:
                check.append((prompt_of(r), r["o"].replace(" ", "\u3000"), p, o))
            buf.append(np.asarray(seq, dtype=np.uint16))
            idx.append(idx[-1] + len(seq))
            plen.append(len(p))
            if len(buf) >= 100000:
                tokens.write(np.concatenate(buf).tobytes())
                buf = []
    if buf:
        tokens.write(np.concatenate(buf).tobytes())
    tokens.close()
    np.save(dst / f"{split}.idx.npy", np.asarray(idx, dtype=np.int64))
    np.save(dst / f"{split}.plen.npy", np.asarray(plen, dtype=np.uint16))
    return len(plen), idx[-1], dropped


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    data, vocab_dir, out = map(Path, sys.argv[1:])
    from transformers import AutoTokenizer

    tok = AutoTokenizer.from_pretrained(vocab_dir, use_fast=True)
    if len(tok) > 65535:
        sys.exit("語彙が uint16 に入りません")
    ct = CharTokenizer(tok)
    out.mkdir(parents=True, exist_ok=True)
    shutil.copytree(vocab_dir, out / "tokenizer", dirs_exist_ok=True)
    manifest = {"format": "zenz-scratch-v1", "max_len": MAX_LEN, "vocab_size": len(tok), "sources": {}}
    for name in SOURCES:
        src = data / name
        if not (src / "meta.json").exists():
            sys.exit(f"{src}/meta.json がありません")
        dst = out / name
        dst.mkdir(exist_ok=True)
        check = []
        info = {"license": LICENSES[name]}
        for split in ("train", "val"):
            n, ntok, dropped = convert(src, dst, split, ct, check)
            info[split] = n
            info[f"{split}_tokens"] = ntok
            info[f"{split}_dropped_long"] = dropped
        info["avg_tokens"] = round(info["train_tokens"] / max(1, info["train"]), 2)
        # 1 文字ずつのトークンと、文を丸ごとトークンにしたものが同じか
        bad = sum(
            tok(pt, add_special_tokens=False).input_ids != p or tok(ot, add_special_tokens=False).input_ids != o
            for pt, ot, p, o in check
        )
        info["tokenizer_check"] = {"rows": len(check), "mismatch": bad}
        if bad:
            sys.exit(f"{name}: 1 文字ずつのトークンが、文を丸ごとトークンにしたものと {bad} 件違います")
        shutil.copy(src / "val.jsonl.gz", dst / "val.jsonl.gz")
        shutil.copy(src / "README.md", dst / "README.md")
        meta = json.loads((src / "meta.json").read_text(encoding="utf-8"))
        meta.pop("excluded_sets", None)
        meta.pop("source", None)  # VM のパスは上げない
        meta.get("options", {}).pop("reviewed_readings", None)
        (dst / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        manifest["sources"][name] = info
        print(name, json.dumps(info, ensure_ascii=False), flush=True)
    (out / "dataset.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    (out / "README.md").write_text(README, encoding="utf-8")


if __name__ == "__main__":
    main()

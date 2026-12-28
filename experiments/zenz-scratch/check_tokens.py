#!/usr/bin/env python3
"""gguf にしたあとの llama.cpp のトークン化が、transformers と同じかを確かめる(VM で動かす)。

    python experiments/zenz-scratch/check_tokens.py <Kaggle に上げるフォルダ> <モデル.gguf> <llama.cpp の build/bin> [文の数]

kinamoci-zenz は llama.cpp でトークンにするので、学習のとき(transformers)と同じ番号にならないと、
正しく変換できない。材料ごとの検証用の文(と、絵文字・外字・全角の英数字などの文)で比べる。
"""

import gzip
import json
import subprocess
import sys
from pathlib import Path

EXTRA = ["gitとGitHubで", "１２３ＡＢＣ", "😀絵文字", "\u3000空白\u3000", "𠮷野家", "ｶﾀｶﾅ", "①②", "</s>"]


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    data, gguf, bin_dir = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
    limit = int(sys.argv[4]) if len(sys.argv) > 4 else 10000
    from transformers import AutoTokenizer

    tok = AutoTokenizer.from_pretrained(data / "tokenizer")
    manifest = json.loads((data / "dataset.json").read_text(encoding="utf-8"))
    names = sorted(manifest["sources"])
    texts = list(EXTRA)
    per = max(1, limit // len(names))
    for name in names:
        with gzip.open(data / name / "val.jsonl.gz", "rt", encoding="utf-8") as f:
            for _, line in zip(range(per), f):
                r = json.loads(line)
                c = r["c"].replace(" ", "\u3000")
                texts.append(("\uee02" + c if c else "") + "\uee00" + r["k"] + "\uee01" + r["o"].replace(" ", "\u3000") + "</s>")
    bad = 0
    for t in texts:
        hf = tok(t, add_special_tokens=False).input_ids
        out = subprocess.run(
            [str(bin_dir / "llama-tokenize"), "-m", gguf, "-p", t, "--ids", "--log-disable", "--no-bos"],
            capture_output=True,
            text=True,
        )
        ids = json.loads(out.stdout.strip().splitlines()[-1]) if out.returncode == 0 and out.stdout.strip() else None
        if ids != hf:
            bad += 1
            if bad <= 3:
                print("違う:", repr(t[:40]), hf[:10], ids[:10] if ids else out.stderr[-200:])
    print(f"文 {len(texts)}、違い {bad}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()

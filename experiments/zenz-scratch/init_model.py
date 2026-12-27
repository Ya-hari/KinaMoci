#!/usr/bin/env python3
"""学習する前の(乱数で始めた)モデルを、transformers の形で書き出す(VM で動かす)。

    python experiments/zenz-scratch/init_model.py <語彙のフォルダ> <出力のフォルダ> <S1|S0|S2>

Kaggle で回す前に、大きさごとの答えまでの速さ(llama-bench)と、gguf にしたあとのトークン化(llama-tokenize)を
VM で確かめるためのもの。重みは意味のない値なので、変換の正しさは見られない。
"""

import shutil
import sys
from pathlib import Path

SIZES = {
    "S1": {"n_layer": 4, "n_embd": 384, "n_head": 6},
    "S0": {"n_layer": 6, "n_embd": 512, "n_head": 8},
    "S2": {"n_layer": 8, "n_embd": 512, "n_head": 8},
}


def main():
    if len(sys.argv) != 4 or sys.argv[3] not in SIZES:
        sys.exit(__doc__)
    vocab, out, name = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
    import json

    import torch
    from transformers import GPT2Config, GPT2LMHeadModel

    torch.manual_seed(0)
    size = len(json.loads((vocab / "vocab.json").read_text(encoding="utf-8")))
    cfg = GPT2Config(vocab_size=size, n_positions=512, n_ctx=512, bos_token_id=2, eos_token_id=3, pad_token_id=1, **SIZES[name])
    model = GPT2LMHeadModel(cfg)
    model.save_pretrained(out, safe_serialization=True)
    for f in vocab.iterdir():
        if f.name != "vocab-info.json":
            shutil.copy(f, out / f.name)
    print(out, sum(p.numel() for p in model.parameters()))


if __name__ == "__main__":
    main()

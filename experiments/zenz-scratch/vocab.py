#!/usr/bin/env python3
"""学習のデータの文字を数えて、語彙(GPT-2 のバイト単位の BPE で、1 文字が 1 トークン)を作る(VM で動かす)。

    python3 experiments/zenz-scratch/vocab.py <make_data.sh の出力> <語彙の出力のフォルダ> [--size 6000]

zenz の語彙のファイルは写さない。形だけを同じにする(kinamoci-zenz が使う llama.cpp の GPT-2 のトークナイザーで読める)。

- 番号: 0 `[UNK]`、1 `[PAD]`、2 `<s>`、3 `</s>`、4〜259 は 256 のバイト(GPT-2 の bytes_to_unicode の順)、そのあとがつなぎ方で作るトークン
- 必ず入れる文字: 印 U+EE00〜EE02、全角の空白、ひらがな・カタカナ、JIS 第 1 水準の漢字。残りは、学習のデータで多い順に
- つなぎ方(merges): 2 バイト以上の文字は、先頭から 1 バイトずつつなぐ(「1・2 バイト目」→「それ + 3 バイト目」)。
  途中のトークンも語彙に数える。語彙にない文字はバイトに分かれる(`[UNK]` にはならない)
- できるもの: vocab.json、merges.txt、tokenizer_config.json、special_tokens_map.json、vocab-info.json(数え方と、文字の割合)
- 確かめること: 語彙の文字がどれも 1 トークンになる、遅い版と速い版のトークナイザーが同じ番号を出す(transformers が要る)
"""

import argparse
import collections
import glob
import gzip
import json
from pathlib import Path

SPECIALS = ["[UNK]", "[PAD]", "<s>", "</s>"]
TAGS = "\uee00\uee01\uee02"


def bytes_to_unicode():
    """GPT-2 のバイトと文字の対応(transformers の GPT2Tokenizer と同じ)。"""
    bs = list(range(ord("!"), ord("~") + 1)) + list(range(ord("¡"), ord("¬") + 1)) + list(range(ord("®"), ord("ÿ") + 1))
    cs = bs[:]
    n = 0
    for b in range(256):
        if b not in bs:
            bs.append(b)
            cs.append(256 + n)
            n += 1
    return dict(zip(bs, map(chr, cs)))


def jis_level1():
    out = []
    for row in range(0xB0, 0xD0):
        for cell in range(0xA1, 0xFF):
            try:
                out.append(bytes([row, cell]).decode("euc_jp"))
            except UnicodeDecodeError:
                pass
    return out


def required_chars():
    chars = list(TAGS) + ["\u3000"]
    chars += [chr(c) for c in range(0x3041, 0x3097)] + list("ゝゞー")
    chars += [chr(c) for c in range(0x30A1, 0x30FB)] + list("ヽヾ")
    chars += jis_level1()
    return chars


def prompt_text(r):
    return r["c"] + r["k"] + r["o"]


def count(data: Path):
    counts = collections.Counter()
    for path in sorted(glob.glob(str(data / "*" / "*.jsonl.gz"))):
        with gzip.open(path, "rt", encoding="utf-8") as f:
            for line in f:
                r = json.loads(line)
                counts.update(prompt_text(r).replace(" ", "\u3000"))
    return counts


def build(counts, size):
    b2u = bytes_to_unicode()
    vocab = {s: i for i, s in enumerate(SPECIALS)}
    for b in range(256):
        vocab[b2u[b]] = len(vocab)
    merges = []
    chosen = []
    seen = set()
    order = required_chars() + [c for c, _ in counts.most_common()]
    for ch in order:
        if ch in seen:
            continue
        seen.add(ch)
        bs = ch.encode("utf-8")
        if len(bs) == 1:
            chosen.append(ch)
            continue
        pieces = [b2u[b] for b in bs]
        need = []
        cur = pieces[0]
        for p in pieces[1:]:
            nxt = cur + p
            if nxt not in vocab and all(nxt != t for _, _, t in need):
                need.append((cur, p, nxt))
            cur = nxt
        if len(vocab) + len(need) > size:
            break
        for a, b, t in need:
            merges.append(f"{a} {b}")
            vocab[t] = len(vocab)
        chosen.append(ch)
    return vocab, merges, set(chosen)


def write(out: Path, vocab, merges):
    out.mkdir(parents=True, exist_ok=True)
    (out / "vocab.json").write_text(json.dumps(vocab, ensure_ascii=False), encoding="utf-8")
    (out / "merges.txt").write_text("#version: 0.2\n" + "".join(m + "\n" for m in merges), encoding="utf-8")
    tok = lambda s: {"__type": "AddedToken", "content": s, "lstrip": False, "normalized": True, "rstrip": False, "single_word": False}
    cfg = {
        "add_bos_token": False,
        "add_prefix_space": False,
        "bos_token": tok("<s>"),
        "eos_token": tok("</s>"),
        "pad_token": tok("[PAD]"),
        "unk_token": tok("[UNK]"),
        "clean_up_tokenization_spaces": False,
        "errors": "replace",
        "model_max_length": 512,
        "tokenizer_class": "GPT2Tokenizer",
    }
    (out / "tokenizer_config.json").write_text(json.dumps(cfg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    smap = {"bos_token": "<s>", "eos_token": "</s>", "pad_token": "[PAD]", "unk_token": "[UNK]"}
    (out / "special_tokens_map.json").write_text(json.dumps(smap, indent=2) + "\n", encoding="utf-8")


def check(out: Path, chosen, data: Path):
    from transformers import AutoTokenizer, GPT2Tokenizer

    slow = GPT2Tokenizer.from_pretrained(out)
    fast = AutoTokenizer.from_pretrained(out, use_fast=True)
    multi = [c for c in chosen if len(slow(c, add_special_tokens=False).input_ids) != 1]
    if multi:
        raise SystemExit(f"1 トークンにならない文字があります: {multi[:20]}")
    assert slow.convert_tokens_to_ids("</s>") == 3 and slow.convert_tokens_to_ids("[PAD]") == 1
    rows = []
    for path in sorted(glob.glob(str(data / "*" / "val.jsonl.gz"))):
        with gzip.open(path, "rt", encoding="utf-8") as f:
            rows += [json.loads(line) for _, line in zip(range(3000), f)]
    bad = sum(
        slow(t, add_special_tokens=False).input_ids != fast(t, add_special_tokens=False).input_ids
        for r in rows
        for t in ("\uee02" + r["c"] + "\uee00" + r["k"] + "\uee01", r["o"])
    )
    return {"single_token_chars": len(chosen), "slow_fast_mismatch": bad, "checked_texts": len(rows) * 2}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("data", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--size", type=int, default=6000)
    a = ap.parse_args()
    counts = count(a.data)
    vocab, merges, chosen = build(counts, a.size)
    write(a.out, vocab, merges)
    total = sum(counts.values())
    covered = sum(n for c, n in counts.items() if c in chosen or len(c.encode("utf-8")) == 1)
    info = {
        "size": len(vocab),
        "merges": len(merges),
        "chars": len(chosen),
        "distinct_chars_in_data": len(counts),
        "coverage": round(covered / total, 6),
        "uncovered_distinct": sum(1 for c in counts if c not in chosen and len(c.encode("utf-8")) > 1),
    }
    info |= check(a.out, chosen, a.data)
    (a.out / "vocab-info.json").write_text(json.dumps(info, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(info, ensure_ascii=False))
    if info["slow_fast_mismatch"]:
        raise SystemExit("遅い版と速い版のトークナイザーが違う番号を出しました")


if __name__ == "__main__":
    main()

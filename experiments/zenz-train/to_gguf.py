#!/usr/bin/env python3
"""transformers の形の zenz を、gguf(f32)に直す。llama.cpp の convert_hf_to_gguf.py を包んで使う。

    python to_gguf.py <llama.cpp のフォルダ> <モデルのフォルダ> <出力.gguf> [--like 公式の.gguf]
    python to_gguf.py --check-types <llama.cpp のフォルダ> <量子化した.gguf> <公式の.gguf>
    python to_gguf.py --types-file <llama.cpp のフォルダ> <公式の.gguf> <書き出す.txt>

ふつうは to_gguf.sh から使う。

- 今の llama.cpp の変換は、zenz のトークナイザーの前処理を知らず、止まる
  (「BPE pre-tokenizer was not recognized」)。公式の gguf には `gpt2-small-japanese-char` と書かれているので、
  同じ名前を渡す(トークンの切り方は、公式の gguf と同じになる)
- 元のモデルは、出力の重みを入力の埋め込み(wte)と共有している。公式の gguf には、その写しが `output.weight`
  として別に入っている(量子化も別で、Q5_K_M では Q6_K)。今の変換は写しを書かないので、公式に合わせて書く
- 今の変換が足す `tokenizer.ggml.clean_spaces`(値は True で、llama.cpp の既定と同じ)は、公式にないので書かない
- `--like` を付けると、できた gguf の設定(general.* 以外)が、公式の gguf と同じかを確かめる
"""

import os
import sys
from pathlib import Path

# B(experiments/zenz-scratch/to_gguf.sh)は、ZT_PRE=gpt-2 で、llama.cpp が知っている名前を書く
PRE = os.environ.get("ZT_PRE", "gpt2-small-japanese-char")


def metadata(path):
    import gguf

    r = gguf.GGUFReader(path)
    out = {}
    for f in r.fields.values():
        if f.name.startswith("general.") or f.name.startswith("GGUF."):
            continue
        if f.name in ("tokenizer.ggml.tokens", "tokenizer.ggml.merges", "tokenizer.ggml.token_type"):
            out[f.name] = hash(tuple(bytes(f.parts[i]) for i in f.data))
        else:
            out[f.name] = [bytes(f.parts[i]).hex() for i in f.data]
    tensors = {t.name: (tuple(int(x) for x in t.shape)) for t in r.tensors}
    return out, tensors


def check_types(a, b):
    """2 つの gguf の、テンソルごとの量子化の種類が同じかを確かめる。"""
    import gguf

    ta = {t.name: t.tensor_type.name for t in gguf.GGUFReader(a).tensors}
    tb = {t.name: t.tensor_type.name for t in gguf.GGUFReader(b).tensors}
    bad = sorted(k for k in set(ta) | set(tb) if ta.get(k) != tb.get(k))
    if bad:
        print("量子化の種類が違うテンソル:", [(k, ta.get(k), tb.get(k)) for k in bad[:10]])
        sys.exit(1)
    print(f"量子化の種類は、公式の gguf と同じ({len(ta)} テンソル)")


def types_file(official, out):
    """公式の gguf のテンソルごとの量子化の種類を、llama-quantize の --tensor-type-file の形で書く。

    今の llama-quantize の Q5_K_M は、どのテンソルを Q6_K にするかが、公式を作った版と違う
    (attn_qkv の一部)。公式と同じ種類にそろえて、量子化の違いが結果に混ざらないようにする。
    """
    import gguf

    lines = []
    for t in gguf.GGUFReader(official).tensors:
        kind = t.tensor_type.name
        if kind in ("F32", "F16", "BF16"):
            continue
        if t.name == "output.weight":
            lines.append(f"--output-tensor-type {kind.lower()}")
        elif t.name == "token_embd.weight":
            lines.append(f"--token-embedding-type {kind.lower()}")
        else:
            lines.append(f"{t.name}={kind.lower()}")
    opts = [x for x in lines if x.startswith("--")]
    Path(out).write_text("\n".join(x for x in lines if not x.startswith("--")) + "\n", encoding="utf-8")
    print(" ".join(opts))


def main():
    args = sys.argv[1:]
    if args and args[0] == "--types-file":
        sys.path.insert(0, str(Path(args[1]) / "gguf-py"))
        types_file(args[2], args[3])
        return
    if args and args[0] == "--check-types":
        sys.path.insert(0, str(Path(args[1]) / "gguf-py"))
        check_types(args[2], args[3])
        return
    like = None
    if "--like" in args:
        k = args.index("--like")
        like = args[k + 1]
        del args[k : k + 2]
    llama, model, out = args
    sys.path.insert(0, llama)
    sys.path.insert(0, str(Path(llama) / "gguf-py"))
    import conversion.base as base

    def pre(self, tokenizer):
        return PRE

    base.TextModel.get_vocab_base_pre = pre
    base.gguf.GGUFWriter.add_clean_spaces = lambda self, value: None

    from conversion.gpt2 import GPT2Model

    original = GPT2Model.modify_tensors

    def modify_tensors(self, data_torch, name, bid):
        for new_name, tensor in original(self, data_torch, name, bid):
            yield new_name, tensor
            if new_name == "token_embd.weight":
                yield "output.weight", tensor.clone()

    GPT2Model.modify_tensors = modify_tensors
    import convert_hf_to_gguf

    sys.argv = ["convert_hf_to_gguf.py", model, "--outtype", "f32", "--outfile", out]
    convert_hf_to_gguf.main()

    if like:
        a, ta = metadata(out)
        b, tb = metadata(like)
        bad = [k for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)]
        if bad or ta != tb:
            print("公式の gguf と違う設定:", bad, "テンソルの違い:", sorted(set(ta.items()) ^ set(tb.items()))[:10])
            sys.exit(1)
        print(f"設定とテンソルの形は、公式の gguf と同じ({len(a)} 項目、{len(ta)} テンソル)")


if __name__ == "__main__":
    main()

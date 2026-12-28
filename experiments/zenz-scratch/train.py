#!/usr/bin/env python3
"""zenz と同じ形(GPT-2・文字単位)のモデルを、重みゼロから学習する。Kaggle の T4 ×2 で、torchrun から動かす。

    torchrun --standalone --nproc_per_node=2 train.py config.json

experiments/zenz-train/train.py(A)をもとに、次を変えたもの:
- 重みを読まない。設定(`n_layer`・`n_embd`・`n_head`)から作ったモデルを、乱数で始める
- データは tokenize_data.py の出力(dataset.json の format が zenz-scratch-v1)。材料ごとのトークンの列を、
  ファイルから少しずつ読む(全部をメモリに載せない)
- 材料を、決めた割合で混ぜる。割合は学習の進み(`phases`)で変える(最後の「仕上げ」で話し言葉を増やす)。
  同じ材料を使い切ったら、並べ替えて、もう一周する(くり返し)
- 検証は、材料ごとの loss と、いくつかの材料の完全一致

入力の形は zenz v3: `\\uEE02文脈\\uEE00カタカナ\\uEE01表記</s>`(データの側で作ってある)。損失は表記と `</s>` だけで数える。
チェックポイント・時間の上限・書き出しは A と同じ。
"""

import contextlib
import glob
import gzip
import hashlib
import json
import math
import os
import random
import shutil
import sys
import time
from pathlib import Path

# GPU のメモリの切れ端を減らす。torch を読み込む前に決める必要がある
os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")

import numpy as np
import torch
import torch.distributed as dist
from torch.nn.parallel import DistributedDataParallel as DDP

DEFAULTS = {
    "name": "S0",
    "n_layer": 6,
    "n_embd": 512,
    "n_head": 8,
    "n_positions": 512,  # kinamoci-zenz の文脈(512)より短くしない
    "data_globs": ["/kaggle/input/**/dataset.json"],
    "out_dir": "/kaggle/working/S0",
    "resume_globs": [],  # 空なら out_dir/ckpt だけ。前の回の出力から続けるときは、入力のパスを足す
    "total_tokens": 3_000_000_000,  # 学習率の下げ方と「仕上げ」の位置は、この量で決まる
    "phases": [
        {"until": 0.85, "weights": {"wiki-ja": 0.72, "wiki-en": 0.10, "aozora": 0.14, "tatoeba": 0.02, "rpc": 0.02}},
        {"until": 1.0, "weights": {"wiki-ja": 0.45, "wiki-en": 0.10, "aozora-talk": 0.20, "tatoeba": 0.10, "rpc": 0.15}},
    ],
    "time_limit_hours": 11.0,
    "save_every_min": 30,
    "export_every_min": 120,
    "keep_ckpt": 2,
    "batch_size": 128,  # GPU 1 枚あたり(1 step は batch_size × GPU の数)
    # 1 回に流す件数。batch_size より小さければ、何回かに分けて流し、勾配をためて 1 step にする。
    # 0 なら batch_size。始める前に一番長い文の長さで試し、メモリに収まらなければ半分にしていく
    "micro_batch_size": 0,
    "memory_margin": 0.9,  # 試しのときのメモリの最大が、GPU のメモリのこの割合を超えたら、件数を半分にする
    "attn_implementation": "sdpa",  # 注意の計算。sdpa は、長さ×長さの表をメモリに持たない
    "pool_batches": 50,  # これだけのバッチ分を一度に引いて、長さの近いものをまとめる
    "lr": 1e-3,
    "min_lr_ratio": 0.1,
    "warmup_steps": 2000,
    "weight_decay": 0.1,
    "grad_clip": 1.0,
    "dropout": 0.0,
    "eval_every": 2000,
    "val_loss_samples": 2000,  # 材料ごと
    "val_exact_sources": ["wiki-ja", "tatoeba", "rpc"],
    "val_exact_samples": 100,  # 材料ごと
    "seed": 1234,
    "log_every": 100,
}

PAD_ID = 1
CUDA = torch.cuda.is_available()  # GPU がなければ CPU で動く(VM で小さく試すため)


def amp():
    return torch.autocast("cuda", dtype=torch.float16) if CUDA else torch.autocast("cpu", enabled=False)


def stable_int(*parts) -> int:
    return int.from_bytes(hashlib.blake2b(":".join(map(str, parts)).encode(), digest_size=8).digest(), "big")


class Run:
    def __init__(self, cfg):
        self.cfg = cfg
        self.rank = int(os.environ.get("RANK", 0))
        self.world = int(os.environ.get("WORLD_SIZE", 1))
        self.local = int(os.environ.get("LOCAL_RANK", 0))
        self.main = self.rank == 0
        self.start = time.time()
        self.out = Path(cfg["out_dir"])
        self.logf = None
        if self.main:
            self.out.mkdir(parents=True, exist_ok=True)
            self.logf = open(self.out / "log.jsonl", "a", encoding="utf-8")

    def log(self, msg, **rec):
        if not self.main:
            return
        print(msg, flush=True)
        if rec:
            rec["time"] = round(time.time() - self.start, 1)
            self.logf.write(json.dumps(rec, ensure_ascii=False) + "\n")
            self.logf.flush()

    def hours(self):
        return (time.time() - self.start) / 3600


class Split:
    """1 つの材料の train か val。トークンの列はファイルから少しずつ読む(np.memmap)。"""

    def __init__(self, d: Path, split: str):
        self.tokens = np.memmap(d / f"{split}.bin", dtype=np.uint16, mode="r")
        self.idx = np.load(d / f"{split}.idx.npy")
        self.plen = np.load(d / f"{split}.plen.npy")
        self.lengths = np.diff(self.idx)

    def __len__(self):
        return len(self.plen)

    def get(self, i):
        return self.tokens[self.idx[i] : self.idx[i + 1]], int(self.plen[i])


def find_data(cfg):
    for pattern in cfg["data_globs"]:
        for path in sorted(glob.glob(pattern, recursive=True)):
            try:
                m = json.loads(Path(path).read_text(encoding="utf-8"))
            except (OSError, ValueError):
                continue
            if m.get("format") == "zenz-scratch-v1":
                return Path(path).parent, m
    sys.exit("学習のデータ(dataset.json の format が zenz-scratch-v1)が、入力に見つかりません")


SPLIT_FILES = [f"{s}{ext}" for s in ("train", "val") for ext in (".bin", ".idx.npy", ".plen.npy")]
TOKENIZER_FILES = ["vocab.json", "merges.txt", "tokenizer_config.json", "special_tokens_map.json"]


def find_file(d: Path, name: str):
    """d の中の name を探す。見つからなければ None。

    Kaggle は、上げた .gz を展開して置くことがある。そのため .gz のない名前も見る。
    展開したものが、同じ名前のフォルダの中に 1 つだけ入っている場合も見る。
    """
    stem = name[:-3] if name.endswith(".gz") else name
    for c in dict.fromkeys([name, stem, stem + ".gz"]):
        p = d / c
        if p.is_file():
            return p
        if p.is_dir():
            inner = [q for q in sorted(p.rglob("*")) if q.is_file()]
            if len(inner) == 1:
                return inner[0]
    return None


def open_text(path):
    """gzip なら展開して、そうでなければそのまま、文字として読む。名前ではなく、中身の始めの 2 バイトで見分ける。"""
    with open(path, "rb") as f:
        magic = f.read(2)
    if magic == b"\x1f\x8b":
        return gzip.open(path, "rt", encoding="utf-8")
    return open(path, encoding="utf-8")


def read_jsonl(d: Path, name: str, limit):
    path = find_file(d, name)
    if path is None:
        sys.exit(f"{d / name} が見つかりません(.gz のない名前も探しました)")
    with open_text(path) as f:
        return [json.loads(line) for _, line in zip(range(limit), f)]


def check_data(data_dir: Path, cfg):
    """学習の前に、要るファイルが全部あるかを見る。足りないものの一覧を返す(空なら全部ある)。"""
    used = sorted({n for p in cfg["phases"] for n in p["weights"]})
    missing = [f"{n}/{f}" for n in used for f in SPLIT_FILES if not (data_dir / n / f).is_file()]
    missing += [
        f"{n}/val.jsonl.gz(か val.jsonl)"
        for n in cfg["val_exact_sources"]
        if n in used and find_file(data_dir / n, "val.jsonl.gz") is None
    ]
    missing += [f"tokenizer/{f}" for f in TOKENIZER_FILES if not (data_dir / "tokenizer" / f).is_file()]
    return missing


def check_main(cfg):
    """`train.py --check [config.json]`: データセットの中のファイルを一覧で出して、足りないものがあれば 1 で終わる。"""
    data_dir, _ = find_data(cfg)
    print("データ:", data_dir)
    for p in sorted(data_dir.rglob("*")):
        if p.is_file():
            print(f"  {p.relative_to(data_dir)}  {p.stat().st_size:,} バイト")
    missing = check_data(data_dir, cfg)
    if missing:
        print("足りないもの:", *missing, sep="\n  ")
        sys.exit(1)
    for n in cfg["val_exact_sources"]:
        print(f"  {n} の検証用の文: {find_file(data_dir / n, 'val.jsonl.gz').relative_to(data_dir)}")
    print("要るファイルは全部あります")


def phase_at(cfg, frac):
    for p in cfg["phases"]:
        if frac < p["until"]:
            return p
    return cfg["phases"][-1]


class Mixer:
    """材料を割合で混ぜて、バッチを作る。並びは seed と状態だけで決まる(続きから回しても同じ並びになる)。

    状態: pool(何個目の束か)、pos(束の中の何バッチ目か)、cursors(束の始めの、材料ごとの「何周目・何件目」)。
    """

    def __init__(self, cfg, train, world):
        self.cfg = cfg
        self.train = train
        self.gb = cfg["batch_size"] * world
        self.perms = {}

    def perm(self, name, cycle):
        key = (name, cycle)
        if key not in self.perms:
            if len(self.perms) > 8:
                self.perms.clear()
            rng = np.random.default_rng(stable_int(self.cfg["seed"], "perm", name, cycle))
            self.perms[key] = rng.permutation(len(self.train[name]))
        return self.perms[key]

    def take(self, name, k, cursors):
        cycle, pos = cursors.get(name, (0, 0))
        n = len(self.train[name])
        out = []
        while k > 0:
            p = self.perm(name, cycle)
            m = min(k, n - pos)
            out.append(p[pos : pos + m])
            pos += m
            k -= m
            if pos >= n:
                cycle, pos = cycle + 1, 0
        cursors[name] = (cycle, pos)
        return [(name, int(i)) for i in np.concatenate(out)] if out else []

    def pool(self, state, frac):
        """state["pool"] 個目の束を、state["cursors"] から作る。作ったあとの cursors も返す。"""
        weights = phase_at(self.cfg, frac)["weights"]
        names = sorted(weights)
        probs = np.array([weights[n] for n in names], dtype=np.float64)
        probs /= probs.sum()
        size = self.gb * self.cfg["pool_batches"]
        rng = np.random.default_rng(stable_int(self.cfg["seed"], "pool", state["pool"]))
        counts = rng.multinomial(size, probs)
        cursors = {k: tuple(v) for k, v in state["cursors"].items()}
        items = []
        for name, k in zip(names, counts):
            items += self.take(name, int(k), cursors)
        items.sort(key=lambda t: int(self.train[t[0]].lengths[t[1]]))
        batches = [items[j : j + self.gb] for j in range(0, len(items) - self.gb + 1, self.gb)]
        order = rng.permutation(len(batches))
        return [batches[j] for j in order], cursors, dict(zip(names, map(int, counts)))


def collate(splits, items, device):
    seqs = [splits[name].get(i) for name, i in items]
    n = max(len(s) for s, _ in seqs)
    x = torch.full((len(seqs), n), PAD_ID, dtype=torch.long)
    y = torch.full((len(seqs), n), -100, dtype=torch.long)
    mask = torch.zeros((len(seqs), n), dtype=torch.long)
    for row, (s, p) in enumerate(seqs):
        t = torch.from_numpy(s.astype(np.int64))
        x[row, : len(t)] = t
        y[row, p : len(t)] = t[p:]
        mask[row, : len(t)] = 1
    return x.to(device, non_blocking=True), y.to(device, non_blocking=True), mask.to(device, non_blocking=True)


def loss_sum(logits, y):
    """表記と </s> の部分の損失の合計(平均ではない)。勾配をためるときに、件数ではなくトークンの数で割るため。"""
    return torch.nn.functional.cross_entropy(
        logits[:, :-1].float().reshape(-1, logits.size(-1)), y[:, 1:].reshape(-1), ignore_index=-100, reduction="sum"
    )


def gib(n):
    return round(n / 2**30, 2)


def memory_stats(device):
    """この GPU の、学習を始めてからのメモリの最大(GiB)。"""
    if not CUDA:
        return None
    return {
        "max_allocated_gib": gib(torch.cuda.max_memory_allocated(device)),
        "max_reserved_gib": gib(torch.cuda.max_memory_reserved(device)),
        "total_gib": gib(torch.cuda.get_device_properties(device).total_memory),
    }


def all_memory(run, device):
    """すべての GPU の memory_stats を、rank の順に集める。"""
    mine = memory_stats(device)
    if mine is None or run.world == 1:
        return [mine]
    out = [None] * run.world
    dist.all_gather_object(out, mine)
    return out


def fit_micro_batch(run, model, cfg, vocab_size, max_len, n_params, device):
    """1 回に流す件数を決める。一番長い文の長さで、前向きと後ろ向きを試し、収まらなければ半分にする。

    GPU ごとに結果が違っても困らないように、どれか 1 枚でも収まらなければ、全部で半分にする。
    最大のメモリに、AdamW の状態(パラメータの 2 倍、fp32)を足して、memory_margin を超えないことも見る。
    """
    micro = min(cfg["micro_batch_size"] or cfg["batch_size"], cfg["batch_size"])
    if not CUDA:
        return micro
    limit = torch.cuda.get_device_properties(device).total_memory * cfg["memory_margin"]
    while True:
        torch.cuda.empty_cache()
        torch.cuda.reset_peak_memory_stats(device)
        ok, err = 1, ""
        try:
            x = torch.randint(4, vocab_size, (micro, max_len), device=device)
            with amp():
                logits = model(input_ids=x, attention_mask=torch.ones_like(x)).logits
            loss_sum(logits, x).backward()
            peak = torch.cuda.max_memory_allocated(device) + 2 * 4 * n_params
            if peak > limit:
                ok, err = 0, f"最大 {gib(peak)} GiB(AdamW の分を含む)が上限 {gib(limit)} GiB を超える"
        except torch.OutOfMemoryError:
            ok, err = 0, "メモリ不足"
        x = logits = None
        model.zero_grad(set_to_none=True)
        torch.cuda.empty_cache()
        flag = torch.tensor([ok], device=device)
        if run.world > 1:
            dist.all_reduce(flag, op=dist.ReduceOp.MIN)
        if flag.item():
            run.log(
                f"1 回に流す件数: {micro}({max_len} トークンで試した。最大 {gib(torch.cuda.max_memory_allocated(device))} GiB)",
                event="micro_batch",
                micro_batch=micro,
                probe_len=max_len,
                probe_max_allocated_gib=gib(torch.cuda.max_memory_allocated(device)),
            )
            torch.cuda.reset_peak_memory_stats(device)
            return micro
        run.log(f"  {micro} 件では収まらない({err or 'ほかの GPU'})。半分にする")
        if micro == 1:
            sys.exit("1 件でもメモリに収まりません")
        micro //= 2


def lr_at(step, total, cfg):
    if step < cfg["warmup_steps"]:
        return cfg["lr"] * (step + 1) / cfg["warmup_steps"]
    p = min(1.0, (step - cfg["warmup_steps"]) / max(1, total - cfg["warmup_steps"]))
    lo = cfg["lr"] * cfg["min_lr_ratio"]
    return lo + (cfg["lr"] - lo) * 0.5 * (1 + math.cos(math.pi * p))


def latest_checkpoint(cfg):
    found = []
    patterns = list(cfg["resume_globs"]) + [str(Path(cfg["out_dir"]) / "ckpt" / "step-*" / "state.pt")]
    for pattern in patterns:
        for p in glob.glob(pattern, recursive=True):
            try:
                step = int(Path(p).parent.name.split("-")[1])
            except (IndexError, ValueError):
                continue
            found.append((step, p))
    return max(found) if found else None


@torch.no_grad()
def val_loss(run, model, val, cfg, device, micro):
    """材料ごとの検証用の loss(表記と </s> の部分だけ)。"""
    out = {}
    model.eval()
    for name in sorted(val):
        n = min(cfg["val_loss_samples"], len(val[name]))
        ids = list(range(run.rank, n, run.world))
        total = torch.zeros(2, device=device)
        for k in range(0, len(ids), micro):
            x, y, m = collate(val, [(name, i) for i in ids[k : k + micro]], device)
            with amp():
                logits = model(input_ids=x, attention_mask=m).logits
            total[0] += loss_sum(logits, y)
            total[1] += (y[:, 1:] != -100).sum()
        if run.world > 1:
            dist.all_reduce(total)
        out[name] = round((total[0] / total[1].clamp(min=1)).item(), 5)
    model.train()
    return out


@torch.no_grad()
def val_exact(model, tok, rows, eos, device):
    """検証用の文を、貪欲法で変換して、完全に一致した割合を見る(rank 0 だけ)。"""
    model.eval()
    out = {}
    for name, rs in rows.items():
        hit = 0
        for r in rs:
            c = r["c"].replace(" ", "\u3000")
            prompt = ("\uee02" + c if c else "") + "\uee00" + r["k"].replace(" ", "\u3000") + "\uee01"
            ids = tok(prompt, add_special_tokens=False, return_tensors="pt").input_ids.to(device)
            gen = model.generate(
                ids,
                attention_mask=torch.ones_like(ids),
                max_new_tokens=len(r["o"]) * 2 + 10,
                do_sample=False,
                eos_token_id=eos,
                pad_token_id=PAD_ID,
            )
            text = tok.decode(gen[0, ids.shape[1] :].tolist(), skip_special_tokens=False)
            hit += int(text.split("</s>")[0].replace("\u3000", " ") == r["o"])
        out[name] = round(hit / max(1, len(rs)), 4)
    model.train()
    return out


def save_checkpoint(run, model, opt, scaler, state, cfg):
    d = run.out / "ckpt" / f"step-{state['step']:07d}"
    tmp = d.with_name(d.name + ".tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    tmp.mkdir(parents=True)
    torch.save(
        {
            "model": model.state_dict(),
            "opt": opt.state_dict(),
            "scaler": scaler.state_dict(),
            "state": state,
            "cfg": cfg,
            "rng": {"python": random.getstate(), "torch": torch.get_rng_state()},
        },
        tmp / "state.pt",
    )
    shutil.rmtree(d, ignore_errors=True)
    tmp.rename(d)
    olds = sorted((run.out / "ckpt").glob("step-???????"))
    for old in olds[: -cfg["keep_ckpt"]]:
        shutil.rmtree(old, ignore_errors=True)
    run.log(f"保存した: {d}", event="ckpt", step=state["step"])


def export(run, model, cfg, state, data_dir, info):
    d = run.out / "export" / f"step-{state['step']:07d}"
    model.save_pretrained(d, safe_serialization=True)
    for f in (data_dir / "tokenizer").iterdir():
        if f.name != "vocab-info.json":
            shutil.copy(f, d / f.name)
    (d / "train-info.json").write_text(json.dumps(info | {"state": state}, ensure_ascii=False, indent=2), encoding="utf-8")
    (d / "README.md").write_text(
        "# KinaMoci の一から学習したかな漢字変換のモデル(実験)\n\n"
        "- 形: GPT-2・文字単位(zenz v3 と同じ入力の形)。重みはゼロから学習した\n"
        "- 学習のデータ: Wikipedia 日本語版(CC BY-SA 4.0)、青空文庫の著作権の切れた作品、"
        "Tatoeba(CC BY 2.0 FR)、RealPersonaChat の発話(CC BY-SA 4.0)\n"
        "- このモデルのライセンス: **CC BY-SA 4.0**\n"
        "- 実験のためのもので、製品には入っていない\n",
        encoding="utf-8",
    )
    run.log(f"書き出した: {d}", event="export", step=state["step"])


def main():
    args = sys.argv[1:]
    check = "--check" in args
    args = [a for a in args if a != "--check"]
    cfg = dict(DEFAULTS)
    if args:
        cfg |= json.loads(Path(args[0]).read_text(encoding="utf-8"))
    if check:
        return check_main(cfg)
    run = Run(cfg)
    if run.world > 1:
        dist.init_process_group("nccl" if CUDA else "gloo")
    if CUDA:
        torch.cuda.set_device(run.local)
    device = torch.device("cuda", run.local) if CUDA else torch.device("cpu")
    torch.manual_seed(cfg["seed"] + run.rank)
    random.seed(cfg["seed"] + run.rank)

    import transformers
    from transformers import AutoTokenizer, GPT2Config, GPT2LMHeadModel

    data_dir, manifest = find_data(cfg)
    missing = check_data(data_dir, cfg)
    if missing:
        sys.exit(f"データ {data_dir} に、足りないファイルがあります: " + "、".join(missing))
    run.log(
        f"{cfg['name']}: torch {torch.__version__}、transformers {transformers.__version__}、"
        f"{torch.cuda.get_device_name(device) if CUDA else 'CPU'} ×{run.world}、データ {data_dir}",
        event="start",
        torch=torch.__version__,
        transformers=transformers.__version__,
        world=run.world,
        alloc_conf=os.environ.get("PYTORCH_CUDA_ALLOC_CONF", ""),
        cfg=cfg,
    )
    used = sorted({n for p in cfg["phases"] for n in p["weights"]})
    train = {n: Split(data_dir / n, "train") for n in used}
    val = {n: Split(data_dir / n, "val") for n in used}
    for n in used:
        run.log(f"  {n}: train {len(train[n])} 件、平均 {manifest['sources'][n]['avg_tokens']} トークン")

    # 1 step の平均のトークンの数(割合 × 材料の平均の長さ)から、全体の step の数を決める
    def tokens_per_sample(phase):
        w = phase["weights"]
        return sum(w[n] * manifest["sources"][n]["avg_tokens"] for n in w) / sum(w.values())

    gb = cfg["batch_size"] * run.world
    total, prev = 0, 0.0
    for p in cfg["phases"]:
        total += (p["until"] - prev) * cfg["total_tokens"] / (tokens_per_sample(p) * gb)
        prev = p["until"]
    total = int(total)

    p = cfg["dropout"]
    mcfg = GPT2Config(
        vocab_size=manifest["vocab_size"],
        n_positions=cfg["n_positions"],
        n_ctx=cfg["n_positions"],  # llama.cpp の変換が読む(zenz の config.json にもある)
        n_embd=cfg["n_embd"],
        n_layer=cfg["n_layer"],
        n_head=cfg["n_head"],
        resid_pdrop=p,
        embd_pdrop=p,
        attn_pdrop=p,
        bos_token_id=2,
        eos_token_id=3,
        pad_token_id=PAD_ID,
        attn_implementation=cfg["attn_implementation"],
    )
    model = GPT2LMHeadModel(mcfg).to(device)
    nparams = sum(q.numel() for q in model.parameters())
    attn = getattr(model.config, "_attn_implementation", "?")
    run.log(
        f"モデル: {cfg['n_layer']} 層 × {cfg['n_embd']}、{nparams / 1e6:.1f}M パラメータ、注意の計算 {attn}",
        params=nparams,
        attn=attn,
    )
    decay = [q for _, q in model.named_parameters() if q.dim() >= 2]
    no_decay = [q for _, q in model.named_parameters() if q.dim() < 2]
    opt = torch.optim.AdamW(
        [{"params": decay, "weight_decay": cfg["weight_decay"]}, {"params": no_decay, "weight_decay": 0.0}],
        lr=cfg["lr"],
        betas=(0.9, 0.95),
        fused=CUDA,
    )
    scaler = torch.amp.GradScaler("cuda", enabled=CUDA)
    state = {"step": 0, "pool": 0, "pos": 0, "pool_start": 0, "cursors": {}, "tokens": 0, "total": total, "drawn": {}}

    ck = latest_checkpoint(cfg)
    if ck:
        blob = torch.load(ck[1], map_location=device, weights_only=False)
        model.load_state_dict(blob["model"])
        opt.load_state_dict(blob["opt"])
        scaler.load_state_dict(blob["scaler"])
        state = blob["state"]
        if state["total"] != total:
            run.log(f"注意: 全体の step の数が前の回({state['total']})と違う({total})。前の回の値で続ける")
            total = state["total"]
        random.setstate(blob["rng"]["python"])
        torch.set_rng_state(blob["rng"]["torch"])
        run.log(f"続きから始める: {ck[1]}(step {state['step']})", event="resume", step=state["step"], path=ck[1])
        del blob
    else:
        run.log("最初から始める", event="fresh")
    run.log(f"全体 {total} step(1 step {gb} 件)", total=total)

    tok = AutoTokenizer.from_pretrained(data_dir / "tokenizer", use_fast=True)
    eos = tok.convert_tokens_to_ids("</s>")
    exact_rows = {}
    if run.main:
        for n in cfg["val_exact_sources"]:
            if n in val:
                exact_rows[n] = read_jsonl(data_dir / n, "val.jsonl.gz", cfg["val_exact_samples"])

    raw = model
    model.train()
    max_len = max(int(s.lengths.max()) for s in list(train.values()) + list(val.values()))
    micro = fit_micro_batch(run, model, cfg, manifest["vocab_size"], max_len, nparams, device)
    run.log(f"1 step {gb} 件 = GPU {run.world} 枚 × {cfg['batch_size']} 件(1 回 {micro} 件ずつ流して、勾配をためる)")
    if run.world > 1:
        model = DDP(model, device_ids=[run.local] if CUDA else None)

    info = {"name": cfg["name"], "params": nparams, "data": manifest}
    mixer = Mixer(cfg, train, run.world)

    def evaluate(tag):
        vl = val_loss(run, model, val, cfg, device, micro)
        ex = val_exact(raw, tok, exact_rows, eos, device) if run.main else None
        run.log(f"  {tag} val loss {vl} 一致 {ex}", event="val", step=state["step"], val_loss=vl, exact=ex)
        if run.world > 1:
            dist.barrier()

    last_save = last_export = time.time()
    t_log, tok_log = time.time(), 0
    stop = False
    while state["step"] < total and not stop:
        if state["pos"] == 0:
            state["pool_start"] = state["step"]  # 続きから回すときに、同じ束を作り直すため
        batches, after, drawn = mixer.pool(state, state["pool_start"] / total)
        while state["pos"] < len(batches):
            gbatch = batches[state["pos"]]
            mine = gbatch[run.rank :: run.world]
            chunks = [collate(train, mine[k : k + micro], device) for k in range(0, len(mine), micro)]
            # この GPU の 1 step 分の、損失を数えるトークンの数。これで割ると、分けずに流したときの平均と同じになる
            n_target = max(1, sum(int((y[:, 1:] != -100).sum()) for _, y, _ in chunks))
            for g in opt.param_groups:
                g["lr"] = lr_at(state["step"], total, cfg)
            opt.zero_grad(set_to_none=True)
            loss = torch.zeros((), device=device)
            for j, (x, y, m) in enumerate(chunks):
                # 最後の回だけ、GPU どうしで勾配を合わせる
                sync = model.no_sync() if run.world > 1 and j < len(chunks) - 1 else contextlib.nullcontext()
                with sync:
                    with amp():
                        logits = model(input_ids=x, attention_mask=m).logits
                    part = loss_sum(logits, y) / n_target
                    scaler.scale(part).backward()
                loss += part.detach()
                logits = part = None
            scaler.unscale_(opt)
            torch.nn.utils.clip_grad_norm_(model.parameters(), cfg["grad_clip"])
            scaler.step(opt)
            scaler.update()
            state["step"] += 1
            state["pos"] += 1
            n_tok = sum(int(m.sum()) for _, _, m in chunks) * run.world
            state["tokens"] += n_tok
            tok_log += n_tok

            if state["step"] % cfg["log_every"] == 0:
                dt = time.time() - t_log
                mem = memory_stats(device)
                run.log(
                    f"step {state['step']}/{total} loss {loss.item():.4f} lr {opt.param_groups[0]['lr']:.2e} "
                    f"{tok_log / dt:.0f} tok/s {state['tokens'] / 1e6:.0f}M tok {run.hours():.2f} h"
                    + (f" メモリ最大 {mem['max_allocated_gib']} GiB" if mem else ""),
                    step=state["step"],
                    loss=round(loss.item(), 5),
                    lr=opt.param_groups[0]["lr"],
                    tok_s=round(tok_log / dt),
                    tokens=state["tokens"],
                    hours=round(run.hours(), 3),
                    mem=mem,
                )
                t_log, tok_log = time.time(), 0

            if state["step"] % cfg["eval_every"] == 0:
                evaluate("")

            flags = torch.tensor(
                [
                    run.hours() >= cfg["time_limit_hours"],
                    time.time() - last_save >= cfg["save_every_min"] * 60,
                    time.time() - last_export >= cfg["export_every_min"] * 60,
                ],
                device=device,
                dtype=torch.int32,
            )
            if run.world > 1:
                dist.broadcast(flags, 0)
            if flags[0]:
                run.log(f"時間の上限({cfg['time_limit_hours']} h)に達した", event="time_limit", step=state["step"])
                stop = True
                break
            if flags[1] and run.main:
                save_checkpoint(run, raw, opt, scaler, state, cfg)
            if flags[2] and run.main:
                export(run, raw, cfg, state, data_dir, info)
            if flags[1]:
                last_save = time.time()
            if flags[2]:
                last_export = time.time()
            if state["step"] >= total:
                break
        if not stop and state["pos"] >= len(batches):
            for k, v in drawn.items():
                state["drawn"][k] = state["drawn"].get(k, 0) + v
            state["pool"] += 1
            state["pos"] = 0
            state["cursors"] = {k: list(v) for k, v in after.items()}

    evaluate("終わり:")
    mems = all_memory(run, device)
    if mems[0]:
        run.log(
            "GPU のメモリの最大: "
            + "、".join(f"GPU {r} {m['max_allocated_gib']} GiB(確保 {m['max_reserved_gib']} / {m['total_gib']} GiB)" for r, m in enumerate(mems)),
            event="memory",
            micro_batch=micro,
            gpus=mems,
        )
    run.log(f"終わり: step {state['step']}、{state['tokens'] / 1e6:.0f}M トークン", event="end", step=state["step"], tokens=state["tokens"])
    if run.main:
        save_checkpoint(run, raw, opt, scaler, state, cfg)
        export(run, raw, cfg, state, data_dir, info)
        (run.out / "export" / "LATEST").write_text(f"step-{state['step']:07d}\n", encoding="utf-8")
    if run.world > 1:
        dist.barrier()
        dist.destroy_process_group()


if __name__ == "__main__":
    try:
        main()
    except torch.OutOfMemoryError:
        # どこで、どれだけ使っていたかを残してから落ちる(ノートブックのまとめで見る)
        rank = int(os.environ.get("RANK", 0))
        mem = memory_stats(torch.device("cuda", int(os.environ.get("LOCAL_RANK", 0))))
        rec = {"event": "oom", "rank": rank, "mem": mem}
        print(f"GPU のメモリ不足(rank {rank}): {mem}", flush=True)
        if rank == 0 and len(sys.argv) > 1 and not sys.argv[1].startswith("--"):
            out = Path(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8")).get("out_dir", DEFAULTS["out_dir"]))
            with open(out / "log.jsonl", "a", encoding="utf-8") as f:
                f.write(json.dumps(rec, ensure_ascii=False) + "\n")
        raise

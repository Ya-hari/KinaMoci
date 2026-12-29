#!/usr/bin/env python3
"""1 つの材料のコーパスから、一から学習するモデル(B)のデータを作る(VM で動かす)。

使い方は README.md。標準のライブラリだけで動く(Python 3.10 以上)。
experiments/zenz-train/prepare.py(A)を写して、次を足したもの:
- --ascii: skip(英字の入った読みの文を使わない。A と違い、数字だけの文は使う)か only(英字の入った文だけ。読みの英字は小文字にする)
- --train 0 で、候補を全部使う(Tatoeba などの小さな材料)
- --source-name と --license を meta.json と README.md に書く

- 入力: <corpus>/sentences/sentences-NN.tsv と aligned/aligned-NN.tsv.gz(docs/dev/corpus.md。ほかの材料は sources.py と build_sources.sh で同じ形にする)。
  文は通し番号で NN に順に振り分けてあるので、8 つを順に読んで元の並びに戻し、前の文を左の文脈にする
- `train` の記事だけを使う。`held`(評価セットの元)は読み飛ばす
- 評価セットと my.tsv の表記を含む文は除く。出すのは除いた数だけで、文字は出さない。
  my.tsv の数は、--out(Kaggle に上げるフォルダ)には入れず、--log-dir の prepare-private.json に書く
- 出力(Wikipedia 由来なので CC BY-SA 4.0): train-NN.jsonl.gz、val.jsonl.gz、meta.json
  1 行は {"c": 左の文脈, "k": 読み(カタカナ), "o": 表記, "f": 断片なら 1}
"""

import argparse
import gzip
import hashlib
import json
import multiprocessing
import random
import shutil
import subprocess
import sys
import time
import unicodedata
from pathlib import Path

DATA_README = """# KinaMoci の一から学習するモデル(B)のデータ: {name}

- 作り方: KinaMoci の experiments/zenz-scratch/prepare.py。読みは Sudachi(SudachiDict)で付けた
- 元とライセンス: {license}
- 形: 1 行に {{"c": 左の文脈, "k": 読み(カタカナ), "o": 表記, "f": 断片なら 1}}。くわしくは meta.json
"""

URL_HINTS = ("http", "www.", ".com", ".jp", "@")
MAX_ASCII_RATIO = 0.3  # --ascii only: 表記の英数字がこれより多い文は使わない(英語の文に近い)


# Sudachi の読みのうち、打つときの読みと違うことが多いもの((Sudachi の読み, 表記) → 打つときの読み)。
# Tatoeba の人が見直した読みと比べて、多かったものだけ(「何」の なに/なん のように、どちらもあるものは直さない)
READING_FIXES = {
    ("わたくし", "私"): "わたし",
    ("あす", "明日"): "あした",
    ("にっぽん", "日本"): "にほん",
    ("ゆう", "言う"): "いう",
    ("ふじやま", "富士山"): "ふじさん",
    ("いちにちちゅう", "一日中"): "いちにちじゅう",
    ("いちばんちゅう", "一晩中"): "ひとばんじゅう",
    ("いちしゅうかん", "一週間"): "いっしゅうかん",
    ("いちかい", "一回"): "いっかい",
    ("いちさつ", "一冊"): "いっさつ",
    ("いちぽん", "一本"): "いっぽん",
}


def kana_only(s: str) -> str:
    return "".join(c for c in s if "ぁ" <= c <= "ゖ" or c == "ー")


def load_reviewed(path: Path | None) -> dict[str, str]:
    """Tatoeba の ja-readings.tsv から、人が見直した読み(5 列目が reviewed)を、文の ID ごとに読む。"""
    out = {}
    if path is None:
        return out
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        c = line.split("\t")
        if len(c) >= 5 and c[4] == "reviewed":
            out[c[0]] = "".join(ch for ch in c[3] if not ch.isspace())
    return out


def ascii_ok(surface: str) -> bool:
    """--ascii only で使える文か。全角の英数字、URL、英字の多すぎる文は使わない。"""
    if any("\uff10" <= c <= "\uff5a" for c in surface):
        return False
    low = surface.lower()
    if any(h in low for h in URL_HINTS):
        return False
    n = sum(1 for c in surface if c.isascii() and c.isalnum())
    return n <= len(surface) * MAX_ASCII_RATIO


def typed_reading(reading: str) -> str:
    """読みの英字を、打つとおりの小文字にする。"""
    return "".join(c.lower() if c.isascii() else c for c in reading)

CONTEXT_CHARS = 40  # azooKey と同じ(左の文脈の末尾 40 文字)
MAX_READING = 128  # これより長い読みの文は使わない(学習の長さを抑える)
INDEX_CHARS = 8  # 評価セットの表記を、部分一致で探すときの先頭の文字の数


def unit(seed: str, key: str) -> float:
    """seed と key から決まる、0 以上 1 未満の数。"""
    h = hashlib.blake2b(f"{seed}:{key}".encode(), digest_size=8).digest()
    return int.from_bytes(h, "big") / 2**64


def strip_spaces(s: str) -> str:
    return s.replace(" ", "").replace("\u3000", "").replace("\t", "")


def to_katakana(s: str) -> str:
    return "".join(chr(ord(c) + 0x60) if "ぁ" <= c <= "ゖ" else c for c in s)


def has_ascii_alnum(s: str) -> bool:
    return any(c.isascii() and c.isalnum() for c in s)


def has_ascii_alpha(s: str) -> bool:
    return any(c.isascii() and c.isalpha() for c in s)


class Excluder:
    """評価セットの表記を含む文を見つける。8 文字以上は部分一致、短いものは完全一致。"""

    def __init__(self):
        self.prefix: dict[str, list[str]] = {}
        self.exact: set[str] = set()
        self.count = 0

    def add(self, text: str):
        t = unicodedata.normalize("NFKC", strip_spaces(text))
        if not t:
            return
        self.count += 1
        if len(t) >= INDEX_CHARS:
            self.prefix.setdefault(t[:INDEX_CHARS], []).append(t)
        else:
            self.exact.add(t)

    def add_tsv(self, path: Path):
        """評価セットの形式(data/eval/README.md)の 2 列目(正解。| で区切る)を足す。"""
        for line in path.read_text(encoding="utf-8").splitlines():
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 2:
                for e in cols[1].split("|"):
                    self.add(e)

    def hit(self, text: str, exact_too: str | None = None) -> bool:
        t = unicodedata.normalize("NFKC", text)
        if exact_too is not None and unicodedata.normalize("NFKC", exact_too) in self.exact:
            return True
        if t in self.exact:
            return True
        for p in range(len(t) - INDEX_CHARS + 1):
            cands = self.prefix.get(t[p : p + INDEX_CHARS])
            if cands and any(t.startswith(c, p) for c in cands):
                return True
        return False


def zcat(path: Path):
    """gzip を別のプロセスで展開して、行を読む(8 つを並べて展開できる)。"""
    if shutil.which("zcat") is None:  # Windows などで試すとき
        f = gzip.open(path, "rt", encoding="utf-8")
        return None, iter(f.readline, "")
    p = subprocess.Popen(["zcat", str(path)], stdout=subprocess.PIPE, bufsize=1 << 20)
    assert p.stdout is not None
    return p, iter(lambda: p.stdout.readline().decode("utf-8"), "")


def words_of(reading: str, surface: str, field: str):
    """aligned の語の列から、各語の (読み, 表記) を取り出す。"""
    out = []
    r = s = 0
    for w in field.split(" "):
        parts = w.split(",")
        rl, sl = int(parts[0]), int(parts[1])
        out.append((reading[r : r + rl], surface[s : s + sl]))
        r += rl
        s += sl
    if r != len(reading) or s != len(surface):
        return None
    return out


OFFSET_EVERY = 1000  # 文のファイルの、この行ごとの位置を覚える(2 段目で、途中から読むため)
STAT_KEYS = ["sentences", "aligned", "held", "ascii", "long", "bad_words", "candidates_train", "candidates_val"]


def scan_shard(job):
    """1 段目(ファイルごと): 区切り直した行と元の文を突き合わせ、候補を集める(文脈はまだ付けない)。

    文は通し番号で n 個のファイルに順に振り分けてあるので、ファイル s の j 行目の通し番号は
    i = j * n + s + 1(1 から数える。乱数の値はこの i から決まる)。
    """
    seed, rate, val_articles, sent_path, aligned_path, s, n, ascii_mode = job
    stats = dict.fromkeys(STAT_KEYS, 0)
    train, val = [], []
    offsets = []
    proc, aligned = zcat(aligned_path)
    pending = next(aligned, None)
    val_cache: dict[str, bool] = {}
    with open(sent_path, "rb") as f:
        j = -1
        while True:
            if (j + 1) % OFFSET_EVERY == 0:
                offsets.append(f.tell())
            raw = f.readline()
            if not raw:
                break
            j += 1
            stats["sentences"] += 1
            if pending is None:
                continue
            aid, split, text = raw.decode("utf-8").rstrip("\r\n").split("\t", 2)
            stripped = strip_spaces(text)
            acols = pending.rstrip("\r\n").split("\t")
            if acols[0] != aid or acols[3] != stripped:
                continue  # 区切り直しで落ちた文
            pending = next(aligned, None)
            stats["aligned"] += 1
            if split != "train":
                stats["held"] += 1
                continue
            reading, surface = acols[2], acols[3]
            # 製品は、英字の入った読みを zenz に頼まない(数字は頼む)。数字だけの文は skip の側に入れる
            if has_ascii_alpha(reading) != (ascii_mode == "only"):
                stats["ascii"] += 1
                continue
            if ascii_mode == "only" and not ascii_ok(surface):
                stats["ascii"] += 1
                continue
            if len(reading) > MAX_READING:
                stats["long"] += 1
                continue
            i = j * n + s + 1
            u = unit(seed, f"pick:{i}")
            if u >= rate:
                continue
            if aid not in val_cache:
                val_cache[aid] = unit(seed, "val:" + aid) < val_articles
            item = (u, i, None, reading, surface, acols[4], aid)
            if val_cache[aid]:
                val.append(item)
                stats["candidates_val"] += 1
            else:
                train.append(item)
                stats["candidates_train"] += 1
    if proc is not None:
        proc.wait()
    if pending is not None:
        raise RuntimeError(f"{aligned_path.name}: 区切り直した文が、元の文に対応しないまま残りました")
    if stats["aligned"] < stats["sentences"] * 0.7:
        raise RuntimeError(f"{aligned_path.name}: 区切り直した文と、元の文がほとんど対応しません")
    return s, train, val, stats, offsets, j + 1


def context_range(job):
    """2 段目(行の範囲ごと): 全部のファイルを元の順に読み、候補の左の文脈を作る。

    範囲の始まりより前から読み始めて(OFFSET_EVERY 行。文は 3 文字以上なので、80 文字には足りる)、
    1 本で順に読んだときと同じ文脈にする。
    """
    paths, offsets, rows, first, last, wanted = job
    n = len(paths)
    begin = max(0, first - OFFSET_EVERY) // OFFSET_EVERY
    files = []
    for s in range(n):
        f = open(paths[s], "rb")
        if begin < len(offsets[s]):
            f.seek(offsets[s][begin])
        else:
            f.seek(0, 2)
        files.append(f)
    out = {}
    article, ctx = None, ""
    for j in range(begin * OFFSET_EVERY, last):
        for s in range(n):
            if j >= rows[s]:
                continue
            raw = files[s].readline()
            aid, _, text = raw.decode("utf-8").rstrip("\r\n").split("\t", 2)
            if aid != article:
                article, ctx = aid, ""
            i = j * n + s + 1
            if j >= first and i in wanted:
                out[i] = ctx[-CONTEXT_CHARS:]
            ctx = (ctx + strip_spaces(text))[-2 * CONTEXT_CHARS :]
    for f in files:
        f.close()
    return out


def scan(args, log):
    """全部の文から候補(乱数の値が小さいもの)を集め、左の文脈を付ける。ファイルごとに並べて動かす。"""
    sdir = args.corpus / "sentences"
    adir = args.corpus / "aligned"
    shards = sorted(sdir.glob("sentences-*.tsv"))
    n = len(shards)
    if n == 0 or len(sorted(adir.glob("aligned-*.tsv.gz"))) != n:
        sys.exit("sentences と aligned のファイルの数が合いません")
    if [p.name for p in shards] != [f"sentences-{s:02d}.tsv" for s in range(n)]:
        sys.exit("sentences のファイルの名前が、00 からの通し番号になっていません")
    workers = args.jobs or n

    t0 = time.time()
    jobs = [
        (args.seed, args.rate, args.val_articles, shards[s], adir / f"aligned-{s:02d}.tsv.gz", s, n, args.ascii)
        for s in range(n)
    ]
    with multiprocessing.Pool(min(workers, n)) as pool:
        results = pool.map(scan_shard, jobs)
    results.sort(key=lambda r: r[0])
    stats = dict.fromkeys(STAT_KEYS, 0)
    train, val = [], []
    offsets, rows = [], []
    for _, tr, va, st, off, nrows in results:
        train += tr
        val += va
        for k in STAT_KEYS:
            stats[k] += st[k]
        offsets.append(off)
        rows.append(nrows)
    del results
    log(f"1 段目(ファイルごと): {stats['sentences']} 文、候補 {len(train)} + {len(val)}、{time.time() - t0:.0f} 秒")

    t0 = time.time()
    total_rows = max(rows)
    step = -(-total_rows // workers // OFFSET_EVERY) * OFFSET_EVERY
    ranges = [(a, min(a + step, total_rows)) for a in range(0, total_rows, step)]
    ids = sorted(item[1] for item in train + val)
    jobs = []
    for a, b in ranges:
        lo, hi = a * n + 1, b * n + 1
        jobs.append((shards, offsets, rows, a, b, {i for i in ids if lo <= i < hi}))
    del ids
    contexts = {}
    with multiprocessing.Pool(len(jobs)) as pool:
        for part in pool.imap_unordered(context_range, jobs):
            contexts.update(part)
    del jobs
    train = [(u, i, contexts[i], r, s, w, a) for u, i, _, r, s, w, a in train]
    val = [(u, i, contexts[i], r, s, w, a) for u, i, _, r, s, w, a in val]
    log(f"2 段目(行の範囲ごと): 文脈 {len(contexts)} 件、{time.time() - t0:.0f} 秒")
    return train, val, stats


def make_sample(args, item):
    """候補から 1 件を作る。断片か文全体か、文脈を空にするかは、乱数の種で決まる。"""
    _, gid, left, reading, surface, field, aid = item
    words = words_of(reading, surface, field)
    if words is None:
        return None
    words = [(READING_FIXES.get(w, w[0]), w[1]) for w in words]
    rng = random.Random(f"{args.seed}:make:{gid}")
    fragment = rng.random() < args.fragments and len(words) >= 2
    reviewed = args.reviewed.get(aid)
    if reviewed is not None:
        fixed = "".join(w[0] for w in words)
        if kana_only(fixed) != kana_only(reviewed) and not has_ascii_alnum(surface):
            # 人が見直した読みと違うときは、文全体をその読みにする(語の境目がわからないので、断片にしない)
            words = [(reviewed, surface)]
            fragment = False
    if fragment:
        size = rng.randint(2, min(args.fragment_words, len(words)))
        a = rng.randint(0, len(words) - size)
        reading = "".join(w[0] for w in words[a : a + size])
        out = "".join(w[1] for w in words[a : a + size])
        before = "".join(w[1] for w in words[:a])
        if len(reading) < 2:
            fragment = False
        else:
            left = (left + before)[-CONTEXT_CHARS:]
    if not fragment:
        reading = "".join(w[0] for w in words)
        out = surface
    if rng.random() < args.empty_context:
        left = ""
    if args.ascii == "only":
        reading = typed_reading(reading)
    return {"c": left, "k": to_katakana(reading), "o": out, "f": int(fragment)}


def pick(args, items, count, excl_eval, excl_my, stats, private, name):
    items.sort()
    out = []
    for item in items:
        if len(out) >= count:
            break
        left, surface = item[2], item[4]
        if excl_eval.hit(surface) or excl_eval.hit(left):
            stats[f"excluded_eval_{name}"] = stats.get(f"excluded_eval_{name}", 0) + 1
            continue
        if excl_my.hit(surface) or excl_my.hit(left):
            private[f"excluded_{name}"] = private.get(f"excluded_{name}", 0) + 1
            continue
        sample = make_sample(args, item)
        if sample is None:
            stats["bad_words"] += 1
            continue
        # 断片は、断片そのものが短い正解と同じでないかも見る
        if sample["f"] and excl_eval.hit(sample["o"]):
            stats[f"excluded_fragment_{name}"] = stats.get(f"excluded_fragment_{name}", 0) + 1
            continue
        if sample["f"] and excl_my.hit(sample["o"]):
            private[f"excluded_fragment_{name}"] = private.get(f"excluded_fragment_{name}", 0) + 1
            continue
        out.append(sample)
    if count < 10**12 and len(out) < count:
        sys.exit(f"{name} の候補が足りません({len(out)} < {count})。--rate を上げてください")
    return out


def write_jsonl(path: Path, rows):
    with gzip.open(path, "wt", encoding="utf-8", compresslevel=6) as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False, separators=(",", ":")) + "\n")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--corpus", type=Path, default=Path("work/corpus/wiki"))
    ap.add_argument("--exclude", type=Path, action="append", default=[], help="除く評価セット(何度でも)")
    ap.add_argument("--exclude-private", type=Path, action="append", default=[], help="除く個人用のセット。数だけ出す")
    ap.add_argument("--out", type=Path, required=True, help="Kaggle に上げるフォルダ(個人用のセットの数は入れない)")
    ap.add_argument("--log-dir", type=Path, help="記録と、個人用のセットの数を置くフォルダ(既定は --out の親)")
    ap.add_argument("--train", type=int, default=2_000_000, help="0 なら候補を全部")
    ap.add_argument("--val", type=int, default=20_000)
    ap.add_argument("--rate", type=float, default=0.1, help="候補に残す割合(足りなければ上げる)")
    ap.add_argument("--val-articles", type=float, default=0.01, help="検証用にする記事の割合")
    ap.add_argument("--fragments", type=float, default=0.3, help="断片にする割合")
    ap.add_argument("--fragment-words", type=int, default=6, help="断片の語の数の上限(下限は 2)")
    ap.add_argument("--empty-context", type=float, default=0.5, help="文脈を空にする割合")
    ap.add_argument("--shard-size", type=int, default=250_000)
    ap.add_argument("--seed", default="zenz-scratch-1")
    ap.add_argument("--ascii", choices=["skip", "only"], default="skip")
    ap.add_argument("--reviewed-readings", type=Path, help="Tatoeba の ja-readings.tsv(人が見直した読みを優先する)")
    ap.add_argument("--source-name", required=True, help="材料の名前(wiki-ja など)")
    ap.add_argument("--license", required=True, help="材料の元とライセンス(README と meta.json に書く)")
    ap.add_argument("--jobs", type=int, default=0, help="並べて動かす数(既定はファイルの数)")
    args = ap.parse_args()

    args.out.mkdir(parents=True, exist_ok=True)
    args.reviewed = load_reviewed(args.reviewed_readings)
    log_dir = args.log_dir or args.out.parent
    log_dir.mkdir(parents=True, exist_ok=True)
    logf = open(log_dir / "prepare.log", "w", encoding="utf-8")

    def log(msg):
        print(msg, flush=True)
        logf.write(msg + "\n")
        logf.flush()

    excl_eval, excl_my = Excluder(), Excluder()
    for p in args.exclude:
        excl_eval.add_tsv(p)
    for p in args.exclude_private:
        excl_my.add_tsv(p)
    log(f"除く表記: 評価セット {excl_eval.count} 件")
    private = {"entries": excl_my.count}

    t0 = time.time()
    train_items, val_items, stats = scan(args, log)
    log(f"読み終わり {time.time() - t0:.0f} 秒")
    train = pick(args, train_items, args.train or 10**12, excl_eval, excl_my, stats, private, "train")
    val = pick(args, val_items, args.val, excl_eval, excl_my, stats, private, "val")
    del train_items, val_items

    shards = []
    for k in range(0, len(train), args.shard_size):
        name = f"train-{k // args.shard_size:02d}.jsonl.gz"
        write_jsonl(args.out / name, train[k : k + args.shard_size])
        shards.append(name)
    write_jsonl(args.out / "val.jsonl.gz", val)

    def ratio(rows, key):
        return round(sum(1 for r in rows if (r[key] if key == "f" else not r[key])) / len(rows), 4)

    meta = {
        "format": "zenz-train-v1",
        "source_name": args.source_name,
        "ascii": args.ascii,
        "prompt": "\\uEE02<c>\\uEE00<k>\\uEE01<o></s>(c が空なら \\uEE02 は付けない)",
        "license": args.license,
        "source": str(args.corpus),
        "seed": args.seed,
        "train": len(train),
        "val": len(val),
        "train_files": shards,
        "fragment_ratio_train": ratio(train, "f"),
        "empty_context_ratio_train": ratio(train, "c"),
        "options": {
            k: str(v) if isinstance(v, Path) else v
            for k, v in vars(args).items()
            if k in ("rate", "val_articles", "fragments", "fragment_words", "empty_context", "reviewed_readings")
        },
        "stats": stats,
        "reading_fixes": len(READING_FIXES),
        "reviewed_readings": len(args.reviewed),
        "excluded_sets": [p.name for p in args.exclude],
    }
    (args.out / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    (args.out / "README.md").write_text(DATA_README.format(name=args.source_name, license=args.license), encoding="utf-8")
    (log_dir / "prepare-private.json").write_text(json.dumps(private) + "\n", encoding="utf-8")
    log(json.dumps(stats, ensure_ascii=False))
    log(f"できた: train {len(train)}、val {len(val)}。{time.time() - t0:.0f} 秒")


if __name__ == "__main__":
    main()

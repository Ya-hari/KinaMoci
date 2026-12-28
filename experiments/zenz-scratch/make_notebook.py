#!/usr/bin/env python3
"""Kaggle に取り込むノートブックを、train.py から作る。

    python3 experiments/zenz-scratch/make_notebook.py work/zenz-scratch/kaggle/zenz-scratch-smoke.ipynb

最初の小さな試し(1 時間以内): S1・S2 を 5 分ずつ、S0 を 25 分回し、そのあと S0 を続きから 5 分回す。
train.py の中身は、ノートブックの中に写す。インターネットは使わない(元のモデルを取らないため)。
"""

import json
import sys
from pathlib import Path

INTRO = """# KinaMoci の一から学習するモデル(B): 最初の小さな試し

- 設定: **Accelerator は GPU T4 ×2**。Internet は要らない
- 入力: データセット(tokenize_data.py の出力。dataset.json があるもの)。
  Kaggle が val.jsonl.gz を展開して val.jsonl にしていても読める。学習の前に、ファイルの一覧と足りないものを出す
- 1 時間以内に、S1・S2(5 分ずつ)、S0(25 分)、S0 の続き(5 分)を順に回す。変換の正しさはまだ見ない。
  一から学習が始まるか、速さ、続きから回せるか、メモリ、材料ごとの検証を見る
- 学習のデータのライセンスは CC BY-SA 4.0 など(データセットの README.md)。学習したモデルも **CC BY-SA 4.0**
- Save Version → Save & Run All で回す
"""

SIZES = {
    "S1": {"n_layer": 4, "n_embd": 384, "n_head": 6},
    "S0": {"n_layer": 6, "n_embd": 512, "n_head": 8},
    "S2": {"n_layer": 8, "n_embd": 512, "n_head": 8},
}

CONFIG = f"""# 設定(ここだけ変える)
RUNS = [            # (名前, 分)。同じ名前をもう一度書くと、前の回の続きから回る
    ("S1", 5),
    ("S2", 5),
    ("S0", 25),
    ("S0", 5),
]
TOTAL_TOKENS = 500_000_000   # 学習率の下げ方の基準(大きさの比べの量)。試しでは、ここまでは回らない
MICRO_BATCH = 0              # 1 回に流す件数。0 なら、始める前に試して自動で決める(1 step は 256 件のまま)

import json
SIZES = {json.dumps(SIZES)}
def config(name, minutes):
    cfg = {{
        "name": name,
        **SIZES[name],
        "out_dir": f"/kaggle/working/{{name}}",
        "total_tokens": TOTAL_TOKENS,
        "micro_batch_size": MICRO_BATCH,
        "time_limit_hours": minutes / 60,
        "save_every_min": 10,
        "export_every_min": 600,
        "eval_every": 2000,
        "log_every": 100,
    }}
    path = f"/kaggle/working/config-{{name}}.json"
    with open(path, "w") as f:
        json.dump(cfg, f, indent=2)
    return path
print(RUNS)
"""

CHECK = """# 学習の前に、データセットの中のファイルを一覧で出す。足りないものがあれば、ここで止まる
import subprocess
r = subprocess.run(["python", "/kaggle/working/train.py", "--check", config(RUNS[0][0], RUNS[0][1])])
if r.returncode != 0:
    raise RuntimeError("データセットに足りないファイルがあります(上の一覧)。学習は始めていません")
"""

RUN = """# 1 つの大きさが落ちても、止めずに次へ進む。止まったまま終わらないときは、時間の上限 + 15 分で止める
import os, signal, subprocess, time, torch
n = torch.cuda.device_count()
print("GPU:", n)
!nvidia-smi --query-gpu=name,memory.total --format=csv
RESULTS = []
for name, minutes in RUNS:
    path = config(name, minutes)
    t0 = time.time()
    p = subprocess.Popen(
        ["torchrun", "--standalone", f"--nproc_per_node={n}", "/kaggle/working/train.py", path],
        start_new_session=True,  # 止めるときに、この回で起動したものだけを、まとめて止めるため
    )
    try:
        code = p.wait(timeout=minutes * 60 + 15 * 60)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.wait()
        code = "時間切れで止めた"
    RESULTS.append((name, minutes, code, round(time.time() - t0)))
    print(f"== {name}({minutes} 分): 終わりのコード {code}、{time.time() - t0:.0f} 秒", flush=True)
print()
for name, minutes, code, sec in RESULTS:
    print(f"{name}({minutes} 分): {'OK' if code == 0 else '落ちた(' + str(code) + ')'}、{sec} 秒")
"""

SUMMARY = """# 結果のまとめ(VM に持っていくのは、各フォルダの export/ の一番新しいもの)
import json, glob
for log in sorted(glob.glob("/kaggle/working/*/log.jsonl")):
    print("==", log)
    speeds = []
    for line in open(log):
        r = json.loads(line)
        if "tok_s" in r:
            speeds.append(r["tok_s"])
        if r.get("event") in ("start", "resume", "fresh", "micro_batch", "val", "time_limit", "memory", "oom", "end", "export") or "params" in r:
            r.pop("cfg", None)
            print(r)
    if speeds:
        tail = speeds[len(speeds) // 3 :]
        print("1 秒あたりのトークン(始めの 3 分の 1 を除いた中央値):", sorted(tail)[len(tail) // 2])
!nvidia-smi --query-gpu=memory.used --format=csv
!du -sh /kaggle/working/*
"""


def code(src):
    return {"cell_type": "code", "metadata": {}, "execution_count": None, "outputs": [], "source": src.splitlines(True)}


def markdown(src):
    return {"cell_type": "markdown", "metadata": {}, "source": src.splitlines(True)}


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else "work/zenz-scratch/kaggle/zenz-scratch-smoke.ipynb")
    train = (Path(__file__).parent / "train.py").read_text(encoding="utf-8")
    nb = {
        "cells": [
            markdown(INTRO),
            code(CONFIG),
            code("%%writefile /kaggle/working/train.py\n" + train),
            code(CHECK),
            code(RUN),
            code(SUMMARY),
        ],
        "metadata": {
            "kernelspec": {"display_name": "Python 3", "language": "python", "name": "python3"},
            "language_info": {"name": "python"},
            "kaggle": {"accelerator": "nvidiaTeslaT4", "isInternetEnabled": False, "isGpuEnabled": True},
        },
        "nbformat": 4,
        "nbformat_minor": 5,
    }
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(nb, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(out)


if __name__ == "__main__":
    main()

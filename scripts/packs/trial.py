#!/usr/bin/env python3
"""R2 の試しの場所に、本番と同じ手順(r2.py)で上げて、確かめて、消す(packs.yml の trial)。

    python3 scripts/packs/trial.py <index.py が作ったフォルダ> test/packs-<番号>/

本番の packs/ には触らない。証明は付けていないので、代わりの中身を置く。途中で失敗しても、置いたものは消す。
"""

import datetime
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import r2

SITE = "https://pkg.kinamoci.app/"
ROOT = re.compile(r"test/packs-[0-9]+-[0-9]+/")


def fetch(url):
    """公開した URL から読む。(中身, Cache-Control)"""
    with tempfile.TemporaryDirectory() as d:
        head, body = Path(d, "head"), Path(d, "body")
        subprocess.run(
            ["curl", "-sSf", "--retry", "3", "-A", "KinaMoci-update/trial", "-D", str(head), "-o", str(body), url], check=True
        )
        found = re.findall(r"(?im)^cache-control:\s*(.*?)\s*$", head.read_text("latin-1"))
        return body.read_bytes(), found[-1] if found else ""


def same(read, key, expected, cache):
    body, got = read(key)
    if body != expected:
        sys.exit(f"::error::{key} を公開した URL から読むと、中身が違います({len(body)} バイト)")
    if got != cache:
        sys.exit(f"::error::{key} の Cache-Control が違います: {got!r}")
    print("読めた:", key, f"({len(body)} バイト、{got})")


def small(folder, serial):
    """版と通し番号が `serial` の、小さな一覧を作る(残す数を試すため)"""
    body = f"trial {serial}".encode()
    (folder / f"trial-{serial}.kmdic").write_bytes(body)
    pack = {"id": "trial", "pack_version": serial, "sha256": hashlib.sha256(body).hexdigest()}
    index = {"serial": serial, "release": f"packs-{serial}", "packs": [pack]}
    (folder / "index.json").write_text(json.dumps(index), "utf-8")
    (folder / "index.sigstore.json").write_text("{}", "utf-8")


def trial(store, folder, read):
    now = datetime.datetime.now(datetime.timezone.utc)
    if store.list():
        sys.exit("::error::試しの場所が、空ではありません")
    try:
        # 1. 本物のパックを上げて、公開した URL から読む。同じものをもう一度上げても、止まらない
        (folder / "index.sigstore.json").write_text("{}", "utf-8")
        index = json.loads((folder / "index.json").read_text("utf-8"))
        r2.publish(store, folder, now)
        r2.publish(store, folder, now)
        same(read, r2.INDEX[r2.track_of(index)], (folder / "index.json").read_bytes(), r2.FRESH)
        for key, pack in r2.files_of(index).items():
            same(read, key, (folder / f"{pack['id']}-{pack['pack_version']}.kmdic").read_bytes(), r2.FOREVER)

        # 2. 5 版を、2 日おきに上げたことにして、新しい 3 版だけが残るか
        for serial in range(1, 6):
            with tempfile.TemporaryDirectory() as d:
                small(Path(d), serial)
                r2.publish(store, Path(d), now + datetime.timedelta(days=2 * serial))
        left = sorted(int(m[2]) for m in map(r2.FILE.fullmatch, store.list()) if m and m[1] == "trial")
        if left != [3, 4, 5]:
            sys.exit(f"::error::残った版が違います: {left}")

        # 3. もうある版と中身が違えば、断るか
        with tempfile.TemporaryDirectory() as d:
            small(Path(d), 6)
            store.put("packs/files/trial/6/trial.kmdic", folder / "index.json", r2.FOREVER, "application/octet-stream")
            try:
                r2.publish(store, Path(d), now)
            except SystemExit:
                print("上の error は、試しどおり(差し替えを断った)")
            else:
                sys.exit("::error::差し替えを断りませんでした")
    finally:
        for key in store.list():
            store.delete(key)
        left = store.list()
        print("試しの場所を片付けました" if not left else f"::error::残っています: {sorted(left)}")
    if left:
        sys.exit(1)


if __name__ == "__main__":
    folder, root = Path(sys.argv[1]), sys.argv[2]
    if not ROOT.fullmatch(root):
        sys.exit("::error::場所は test/packs-<番号>-<番号>/ だけです")
    if not all(os.environ.get(k) for k in ("R2_ACCOUNT_ID", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY")):
        sys.exit("::error::R2 のシークレットがそろっていません")
    trial(r2.R2(root), folder, lambda key: fetch(SITE + root + key))

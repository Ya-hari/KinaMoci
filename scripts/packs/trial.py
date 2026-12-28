#!/usr/bin/env python3
"""R2 の試しの場所に、本番と同じ手順(r2.py)で上げて、確かめて、消す(packs.yml の trial)。

    python3 scripts/packs/trial.py up <index.py が作ったものと証明のフォルダ> test/packs-<番号>/
    python3 scripts/packs/trial.py clean test/packs-<番号>/

本番の packs/ は、一覧を見る(試しの前後で変わっていないかを確かめる)だけで、書かない。
up は、上げたものを残す(続けて、設定画面の部品で取ってみるため)。clean は、いつでも最後に動かす。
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


def rules(store, now):
    """決まりどおりに断り、決まりどおりに消すか(小さな試しのパックで)"""
    # 5 版を、2 日おきに上げたことにして、新しい 3 版だけが残るか
    for serial in range(1, 6):
        with tempfile.TemporaryDirectory() as d:
            small(Path(d), serial)
            r2.publish(store, Path(d), now + datetime.timedelta(days=2 * serial))
    left = sorted(int(m[2]) for m in map(r2.FILE.fullmatch, store.list()) if m)
    if left != [3, 4, 5]:
        sys.exit(f"::error::残った版が違います: {left}")
    # もうある版と中身が違えば、断るか
    with tempfile.TemporaryDirectory() as d:
        small(Path(d), 6)
        store.put("packs/files/trial/6/trial.kmdic", Path(d, "index.json"), r2.FOREVER, "application/octet-stream")
        try:
            r2.publish(store, Path(d), now)
        except SystemExit as e:
            print("差し替えを断った:", str(e).removeprefix("::error::"))
        else:
            sys.exit("::error::差し替えを断りませんでした")


def up(store, folder, read):
    now = datetime.datetime.now(datetime.timezone.utc)
    if store.list():
        sys.exit("::error::試しの場所が、空ではありません")
    rules(store, now)
    clean(store)
    # 本物のパックと証明を上げて、公開した URL から読む。同じものをもう一度上げても、止まらない
    index = json.loads((folder / "index.json").read_text("utf-8"))
    r2.publish(store, folder, now)
    r2.publish(store, folder, now)
    place = r2.INDEX[r2.track_of(index)]
    same(read, place, (folder / "index.json").read_bytes(), r2.FRESH)
    bundle = place.replace("index.json", "index.sigstore.json")
    same(read, bundle, (folder / "index.sigstore.json").read_bytes(), r2.FRESH)
    for key, pack in r2.files_of(index).items():
        same(read, key, (folder / f"{pack['id']}-{pack['pack_version']}.kmdic").read_bytes(), r2.FOREVER)


def clean(store):
    """全部消す。消したものの名前を返す"""
    gone = sorted(store.list())
    for key in gone:
        store.delete(key)
    if left := sorted(store.list()):
        sys.exit(f"::error::残っています: {left}")
    print(f"消した: {len(gone)} 個。試しの場所は空です")
    return gone


def status(url):
    out = subprocess.run(
        ["curl", "-sS", "-A", "KinaMoci-update/trial", "-o", os.devnull, "-w", "%{http_code}", url], check=True, stdout=subprocess.PIPE
    ).stdout
    return out.decode()


def main():
    action, *folder, root = sys.argv[1:]
    if not ROOT.fullmatch(root):
        sys.exit("::error::場所は test/packs-<番号>-<番号>/ だけです")
    if not all(os.environ.get(k) for k in ("R2_ACCOUNT_ID", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY")):
        sys.exit("::error::R2 のシークレットがそろっていません")
    store = r2.R2(root)
    real = sorted((k, t.isoformat()) for k, t in r2.R2().list().items())
    if action == "up":
        # 本番の packs/ の今の姿。clean が、変わっていないかを見る
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as f:
            f.write(f"real={json.dumps(real)}\n")
        print(f"本番の packs/ には、いま {len(real)} 個")
        up(store, Path(folder[0]), lambda key: fetch(SITE + root + key))
    elif action == "clean":
        for key in clean(store):
            if (code := status(SITE + root + key)) != "404":
                sys.exit(f"::error::消したのに、公開した URL から {code} が返ります: {key}")
        print("公開した URL も、全部 404 になりました")
        before = os.environ.get("REAL")
        if before and json.loads(before) != [list(o) for o in real]:
            sys.exit("::error::本番の packs/ が、試しの間に変わりました")
        print(f"本番の packs/ は、変わらず {len(real)} 個")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()

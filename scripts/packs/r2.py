#!/usr/bin/env python3
"""GitHub のリリースにあるパックと一覧を、R2(pkg.kinamoci.app)に置く(.github/workflows/packs.yml。決まりは docs/dev/pkg.md)。

    python3 scripts/packs/r2.py <リリースの添付を置いたフォルダ>

環境変数: R2_ACCOUNT_ID、AWS_ACCESS_KEY_ID、AWS_SECRET_ACCESS_KEY(AWS CLI を使う)

- 触るのは packs/ の下だけ
- 順番は、ファイル → 証明 → 一覧。途中で失敗しても、前の一覧がそのまま使える
- 同じ名前のファイルは差し替えない。中身が違えば止める
- 消すのは、ID ごとに新しい 3 版より古く、どの一覧にもなく、今の一覧を置いてから 1 日以上たったファイルだけ
- 今ある一覧より古い一覧は置かない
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

from index import track_of

BUCKET = "kinamoci-pkg"
INDEX = {"stable": "packs/v1/index.json", "rc": "packs/rc/v1/index.json"}
KEEP = 3
WAIT = datetime.timedelta(days=1)
FOREVER = "public, max-age=31536000, immutable"
FRESH = "no-cache"
FILE = re.compile(r"packs/files/([a-z0-9-]+)/([0-9]+)/\1\.kmdic")


class R2:
    """AWS CLI で R2 を読み書きする。`root` は、試すときの場所(`test/…/`)。本番は空"""

    def __init__(self, root=""):
        self.root = root
        self.endpoint = f"https://{os.environ['R2_ACCOUNT_ID']}.r2.cloudflarestorage.com"
        # R2 は、新しい AWS CLI が既定で付けるチェックサムの一部を受け付けない
        self.env = os.environ | {
            "AWS_DEFAULT_REGION": "auto",
            "AWS_REQUEST_CHECKSUM_CALCULATION": "when_required",
            "AWS_RESPONSE_CHECKSUM_VALIDATION": "when_required",
        }

    def run(self, *args):
        command = ["aws", "s3api", *args, "--bucket", BUCKET, "--endpoint-url", self.endpoint, "--output", "json"]
        out = subprocess.run(command, env=self.env, check=True, stdout=subprocess.PIPE).stdout
        return json.loads(out) if out.strip() else {}

    def list(self):
        """packs/ の下の {名前: 置いた時刻}(AWS CLI が、続きのページも読む)"""
        found = self.run("list-objects-v2", "--prefix", f"{self.root}packs/").get("Contents") or []
        return {o["Key"].removeprefix(self.root): datetime.datetime.fromisoformat(o["LastModified"]) for o in found}

    def get(self, key):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d, "object")
            self.run("get-object", "--key", self.root + key, str(path))
            return path.read_bytes()

    def put(self, key, path, cache, kind):
        self.run("put-object", "--key", self.root + key, "--body", str(path), "--cache-control", cache, "--content-type", kind)

    def delete(self, key):
        self.run("delete-object", "--key", self.root + key)


def files_of(index):
    return {f"packs/files/{p['id']}/{p['pack_version']}/{p['id']}.kmdic": p for p in index["packs"]}


def stale(listing, live, new, now):
    """消してよいファイル。`live` は、置く前に出ている一覧(通道 → 中身)"""
    # 一覧を置き換えた直後は、前の一覧を読んだ人が、まだファイルを取りに来る
    if any(now - listing[INDEX[track]] < WAIT for track in live):
        return []
    keep = set(files_of(new)).union(*(files_of(index) for index in live.values()))
    versions = {}
    for key in set(listing) | set(files_of(new)):
        if m := FILE.fullmatch(key):
            versions.setdefault(m[1], []).append((int(m[2]), key))
    for found in versions.values():
        keep.update(key for _, key in sorted(found, reverse=True)[:KEEP])
    return sorted(key for key in listing if FILE.fullmatch(key) and key not in keep)


def publish(store, folder, now):
    index_file, bundle = folder / "index.json", folder / "index.sigstore.json"
    index = json.loads(index_file.read_text("utf-8"))
    track = track_of(index)
    listing = store.list()
    live = {t: json.loads(store.get(key)) for t, key in INDEX.items() if key in listing}
    if track in live and live[track]["serial"] > index["serial"]:
        sys.exit(f"::error::今の一覧({live[track]['release']})より古い一覧は置きません")
    if not bundle.is_file():
        sys.exit("::error::証明(index.sigstore.json)がありません")
    # 何か 1 つでもおかしければ、何も置かないうちに止める
    new = []
    for key, pack in files_of(index).items():
        path = folder / f"{pack['id']}-{pack['pack_version']}.kmdic"
        if hashlib.sha256(path.read_bytes()).hexdigest() != pack["sha256"]:
            sys.exit(f"::error::{path.name} の中身が、一覧と違います")
        if key not in listing:
            new.append((key, path))
        elif hashlib.sha256(store.get(key)).hexdigest() != pack["sha256"]:
            sys.exit(f"::error::{key} が、違う中身でもうあります。公開したファイルは差し替えません")
    old = stale(listing, live, index, now)
    for key, path in new:
        store.put(key, path, FOREVER, "application/octet-stream")
        print("置いた:", key)
    place = INDEX[track]
    store.put(place.replace("index.json", "index.sigstore.json"), bundle, FRESH, "application/json")
    store.put(place, index_file, FRESH, "application/json")
    print("置いた:", place, index["release"])
    for key in old:
        store.delete(key)
        print("消した:", key)


if __name__ == "__main__":
    publish(R2(), Path(sys.argv[1]), datetime.datetime.now(datetime.timezone.utc))

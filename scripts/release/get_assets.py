#!/usr/bin/env python3
"""リリースに添付したファイルを、ダウンロード数を増やさずに取る。Actions の中で使う。

    python3 scripts/release/get_assets.py <タグ> <出力先> [ファイル名…]     名前がなければ、添付の全部

GitHub は、リリースから落とした分を全部数える(GITHUB_TOKEN でも)。サイトの「累計ダウンロード」に、CI の分が混ざってしまう。
そこで、同じファイルを Actions の成果物(artifact)に残しておき、どの実行からも、それを使う。

- 成果物の名前は release-<タグ> か、release-<タグ>-<何か>。名前と中身のフォルダの形は問わない
- 使う前に、GitHub が出しているリリースのファイルの SHA-256 と照合する(読むだけなら、数は増えない)
- 成果物がない・期限(90 日)が切れたときだけ、リリースから落とす。そのときは GITHUB_OUTPUT に from_release=true と書くので、
  呼んだ側が、成果物に残し直す

環境変数: GH_TOKEN(contents: read と actions: read)、GITHUB_REPOSITORY
"""

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

TRIES = 5  # 新しい順に見る成果物の数


def gh(*args, **kwargs):
    return subprocess.run(["gh", *args], check=True, **kwargs)


def api(path):
    return json.loads(gh("api", path, stdout=subprocess.PIPE).stdout)


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def artifacts(repo, tag):
    """この版の成果物を、新しい順に。fork の PR が作ったものは使わない"""
    # 名前の一部では探せないので、全部の名前を見る代わりに、決まった名前を 1 つずつ聞く
    found = []
    for suffix in ("", "-linux", "-packages"):
        for a in api(f"repos/{repo}/actions/artifacts?per_page=30&name=release-{tag}{suffix}")["artifacts"]:
            run = a.get("workflow_run") or {}
            if not a["expired"] and run.get("head_repository_id") == run.get("repository_id"):
                found.append(a)
    return sorted(found, key=lambda a: a["created_at"], reverse=True)[:TRIES]


def take(archive, wanted, out):
    """zip の中の、大きさと SHA-256 が合うものだけを取り出す"""
    with zipfile.ZipFile(archive) as z:
        for info in z.infolist():
            name = info.filename.rsplit("/", 1)[-1]
            asset = wanted.get(name)
            if asset is None or info.file_size != asset["size"]:
                continue
            part = out / f"{name}.part"
            with z.open(info) as source, open(part, "wb") as target:
                while block := source.read(1 << 20):
                    target.write(block)
            if f"sha256:{sha256(part)}" == asset["digest"]:
                part.replace(out / name)
                del wanted[name]
            else:
                part.unlink()


def main(tag, out, *names):
    if not re.fullmatch(r"[0-9A-Za-z.-]+", tag):
        sys.exit(f"::error::タグの形が違います: {tag}")
    repo = os.environ["GITHUB_REPOSITORY"]
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    assets = {a["name"]: a for a in api(f"repos/{repo}/releases/tags/{tag}")["assets"]}
    missing = [n for n in names if n not in assets]
    if missing or not assets:
        sys.exit(f"::error::{tag} のリリースに、ファイルがありません: {' '.join(missing)}")
    wanted = {n: assets[n] for n in (names or assets)}
    for name, asset in wanted.items():
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", asset.get("digest") or ""):
            sys.exit(f"::error::{tag} の {name} の SHA-256 が分かりません")

    for a in artifacts(repo, tag):
        if not wanted:
            break
        with tempfile.TemporaryDirectory() as tmp:
            archive = Path(tmp) / "a.zip"
            before = len(wanted)
            try:
                with open(archive, "wb") as f:
                    gh("api", f"repos/{repo}/actions/artifacts/{a['id']}/zip", stdout=f)
                take(archive, wanted, out)
            except (subprocess.CalledProcessError, zipfile.BadZipFile) as e:
                print(f"成果物 {a['name']}({a['id']})を読めません: {e}")
            print(f"成果物 {a['name']}({a['id']})から取りました: {before - len(wanted)} 個")

    if wanted:
        print(f"::warning::{tag} の成果物がないので、リリースから落とします(ダウンロード数が 1 増えます): {' '.join(wanted)}")
        for name, asset in wanted.items():
            gh("release", "download", tag, "--repo", repo, "--pattern", name, "--dir", str(out), "--clobber")
            if f"sha256:{sha256(out / name)}" != asset["digest"]:
                sys.exit(f"::error::{name} の SHA-256 が合いません")
        if output := os.environ.get("GITHUB_OUTPUT"):
            with open(output, "a", encoding="utf-8") as f:
                f.write("from_release=true\n")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])

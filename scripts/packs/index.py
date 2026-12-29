#!/usr/bin/env python3
"""pkg.kinamoci.app のパックの一覧と、GitHub のリリースに添付するものを作る(.github/workflows/packs.yml。決まりは docs/dev/pkg.md)。

    python3 scripts/packs/index.py --track rc|stable --entries entries.json --files build \\
        --previous <前の一覧のフォルダ> --released 1.1.0 --out dist

- 通し番号は、同じ通道(正式な版・RC)の、前の一覧の次。前の一覧は、GitHub のリリースにあるもの(R2 は見ない)
- 公開した版の中身は変えられない。前の一覧と同じ版なのに中身が違えば、止める(versions.toml の増やし忘れ)
- 正式な版の一覧には、もう出した KinaMoci で使えるものだけを載せる(リリース PR のマージが、承認になる)
"""

import argparse
import datetime
import hashlib
import json
import shutil
import sys
from pathlib import Path

PREFIX = {"stable": "packs-", "rc": "packs-rc-"}


class Refused(Exception):
    """公開してはいけないわけ"""


def number(version):
    return tuple(int(n) for n in version.split("."))


def track_of(index):
    """一覧の通道。タグの形が違えば KeyError"""
    return {f"{prefix}{index['serial']}": track for track, prefix in PREFIX.items()}[index["release"]]


def make(track, entries, previous, released, now):
    """一覧を作る。`previous` は、これまでの一覧(通道ごとに、少なくともいちばん新しいもの)"""
    for entry in entries:
        for index in previous:
            for old in index["packs"]:
                if old["id"] != entry["id"]:
                    continue
                name, version = entry["id"], entry["pack_version"]
                if old["pack_version"] == version and old["sha256"] != entry["sha256"]:
                    raise Refused(
                        f"{name} の中身が、公開した版 {version}({index['release']})と違います。"
                        "data/packs/versions.toml の版を 1 増やしてください"
                    )
                if old["pack_version"] > version:
                    raise Refused(f"{name} の版 {version} は、公開した版 {old['pack_version']}({index['release']})より古いです")
        if track == "stable" and number(entry["ime_min"]) > number(released):
            raise Refused(
                f"{entry['id']} は KinaMoci {entry['ime_min']} から使えますが、出してある正式な版は {released} です。先に RC の一覧へ出してください"
            )
    same = [index for index in previous if track_of(index) == track]
    newest = max(same, key=lambda index: index["serial"], default=None)
    serial = newest["serial"] + 1 if newest else 1
    index = {
        "format": "kinamoci-pack-index",
        "version": 1,
        "serial": serial,
        "generated": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "release": f"{PREFIX[track]}{serial}",
        "packs": entries,
    }
    return index, newest is None or newest["packs"] != entries


def notes(index):
    """GitHub のリリースの説明文(1 行目は題)"""
    rc = "(先行版)" if track_of(index) == "rc" else ""
    lines = [
        f"KinaMoci の辞書パック{rc} {index['serial']}",
        "",
        "KinaMoci の設定画面の「辞書パック」のページから入れるパックです。ふつうは、ここから手でダウンロードする必要はありません。",
        "pkg.kinamoci.app につながらないときは、設定画面の「GitHub から取る」が、ここのファイルを使います。",
        "",
        "| パック | 版 | 使える KinaMoci | ライセンス | 出どころ |",
        "|---|---|---|---|---|",
    ]
    for pack in index["packs"]:
        ime = f"{pack['ime_min']} から" + (f" {pack['ime_max']} まで" if pack["ime_max"] else "")
        sources = "、".join(f"[{s['name']}]({s['homepage']})" if s["homepage"] else s["name"] for s in pack["sources"])
        lines.append(f"| {pack['name']}(`{pack['id']}`) | {pack['pack_version']} | {ime} | {pack['license']} | {sources} |")
    lines += ["", "著作権表示と許諾の全文は、それぞれのファイルの中に入っています。"]
    return "\n".join(lines) + "\n"


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--track", choices=PREFIX, required=True)
    p.add_argument("--entries", type=Path, required=True)
    p.add_argument("--files", type=Path, required=True)
    p.add_argument("--previous", type=Path, required=True)
    p.add_argument("--released", required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--notes", type=Path, required=True)
    a = p.parse_args()
    entries = json.loads(a.entries.read_text("utf-8"))
    previous = [json.loads(f.read_text("utf-8")) for f in sorted(a.previous.rglob("index.json"))]
    try:
        index, changed = make(a.track, entries, previous, a.released, datetime.datetime.now(datetime.timezone.utc))
    except Refused as e:
        sys.exit(f"::error::{e}")
    a.out.mkdir(parents=True)
    for pack in entries:
        target = a.out / f"{pack['id']}-{pack['pack_version']}.kmdic"
        shutil.copyfile(a.files / f"{pack['id']}.kmdic", target)
        if sha256(target) != pack["sha256"]:
            sys.exit(f"::error::{target.name} の中身が、項目と違います")
    (a.out / "index.json").write_text(json.dumps(index, ensure_ascii=False, indent=2) + "\n", "utf-8", newline="\n")
    a.notes.write_text(notes(index), "utf-8", newline="\n")
    print(f"release={index['release']}")
    print(f"changed={'true' if changed else 'false'}")


if __name__ == "__main__":
    main()

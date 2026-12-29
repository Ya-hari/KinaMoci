#!/usr/bin/env python3
"""apt と dnf の置き場所(pkg.kinamoci.app)を作る。設計は docs/dev/pkg.md。GitHub Actions の pkg.yml が使う。

使い方:
  pkg-repo.py check-key  --public-key ASC --primary FPR --signing-key FPR
  pkg-repo.py import-key --public-key ASC --primary FPR --signing-key FPR
  pkg-repo.py sign-rpm   --public-key ASC --signing-key FPR FILE...
  pkg-repo.py publish    --store STORE --channel stable|rc --public-key ASC --signing-key FPR
                         --repo-file FILE [--attest-repo OWNER/REPO] DEB RPM
  pkg-repo.py check-trial --store STORE/test/<名前> --public-key ASC DEB
  pkg-repo.py clean-trial --store STORE/test/<名前>

STORE は s3://<バケット>[/<場所>](AWS CLI を使う。R2 の鍵は、AWS の環境変数で渡す)か、手元のフォルダ(検査用)。
GPG は GNUPGHOME の鍵を使う。秘密鍵とパスフレーズは PKG_GPG_SUBKEY と PKG_GPG_PASSPHRASE で渡す。

守ること:
- 公開した名前のファイルは、差し替えない(中身が違えば止まる)
- 上げる順番は、ファイル → 目次 → 署名つきの目次。途中で失敗しても、前の版がそのまま使える
- 目次から外れたファイルは、外れた目次を置いて 1 日たってから、次に公開するときに消す
"""

import argparse
import datetime
import gzip
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

KEEP = {"stable": 3, "rc": 2}
KEEP_INDEX_GENERATIONS = 3
DAY = 24 * 60 * 60

IMMUTABLE = "public, max-age=31536000, immutable"
NO_CACHE = "no-cache"
SHORT = "public, max-age=3600"

POOL = "apt/pool/main/k/kinamoci-ime"
VERSION = r"(\d+)\.(\d+)\.(\d+)(?:~rc\.(\d+))?-(\d+)"
NAMES = {
    "deb": re.compile(rf"kinamoci-ime_{VERSION}_amd64\.deb"),
    "rpm": re.compile(rf"kinamoci-ime-{VERSION}\.x86_64\.rpm"),
}


class Error(Exception):
    pass


def run(*cmd, **kwargs):
    kwargs.setdefault("check", True)
    return subprocess.run([str(c) for c in cmd], **kwargs)


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def parse_name(kind, name):
    """(通道, 並べる順番)。決まった形でなければ None"""
    m = NAMES[kind].fullmatch(name)
    if not m:
        return None
    major, minor, patch, rc, release = m.groups()
    order = (int(major), int(minor), int(patch), rc is None, int(rc or 0), int(release))
    return ("stable" if rc is None else "rc"), order


# ---- 置き場所 ----


class DirStore:
    """手元のフォルダ。検査用"""

    def __init__(self, root):
        self.root = Path(root)

    def list(self, prefix):
        base = self.root / prefix
        return {
            p.relative_to(self.root).as_posix(): p.stat().st_mtime
            for p in (base.rglob("*") if base.is_dir() else [])
            if p.is_file()
        }

    def get(self, key, path):
        shutil.copyfile(self.root / key, path)

    def put(self, key, path, cache, new_only=False):
        target = self.root / key
        if new_only and target.exists():
            raise Error(f"もうあります: {key}")
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)

    def delete(self, key):
        (self.root / key).unlink()


class S3Store:
    TYPES = {".gz": "application/gzip", ".xml": "application/xml", ".asc": "text/plain", ".repo": "text/plain; charset=utf-8"}

    def __init__(self, url):
        self.bucket, _, path = url.removeprefix("s3://").strip("/").partition("/")
        self.prefix = f"{path}/" if path else ""

    def api(self, operation, *args, **kwargs):
        return run("aws", "s3api", operation, "--bucket", self.bucket, *args, **kwargs)

    def list(self, prefix):
        # 1,000 件を超えても、AWS CLI が続きを読む
        out = self.api("list-objects-v2", "--prefix", self.prefix + prefix, "--output", "json", stdout=subprocess.PIPE).stdout
        objects = json.loads(out or b"{}").get("Contents") or []
        return {o["Key"].removeprefix(self.prefix): datetime.datetime.fromisoformat(o["LastModified"]).timestamp() for o in objects}

    def get(self, key, path):
        self.api("get-object", "--key", self.prefix + key, path, stdout=subprocess.DEVNULL)

    def put(self, key, path, cache, new_only=False):
        args = ["--key", self.prefix + key, "--body", path, "--cache-control", cache]
        args += ["--content-type", self.TYPES.get(Path(key).suffix, "application/octet-stream")]
        if new_only:
            args += ["--if-none-match", "*"]  # 同じ名前があれば、R2 が断る
        self.api("put-object", *args, stdout=subprocess.DEVNULL)

    def delete(self, key):
        self.api("delete-object", "--key", self.prefix + key, stdout=subprocess.DEVNULL)


def open_store(url):
    return S3Store(url) if url.startswith("s3://") else DirStore(url)


# ---- 鍵 ----


def key_info(text):
    """gpg --with-colons の出力から、(種類, 指紋, 秘密鍵の印)。印が「#」なら、秘密鍵は入っていない"""
    keys = []
    kind = token = None
    for line in text.splitlines():
        f = line.split(":")
        if f[0] in ("pub", "sub", "sec", "ssb"):
            kind, token = f[0], (f[14] if len(f) > 14 else "")
        elif f[0] == "fpr" and kind:
            keys.append((kind, f[9], token))
            kind = None
    return keys


def check_key(args):
    text = Path(args.public_key).read_text()
    if "PRIVATE KEY" in text:
        raise Error(f"{args.public_key} に、秘密鍵が入っています。すぐに消して、鍵を作り直してください")
    out = run("gpg", "--batch", "--show-keys", "--with-colons", args.public_key, stdout=subprocess.PIPE, text=True).stdout
    keys = [(kind, fpr) for kind, fpr, _ in key_info(out)]
    if [fpr for kind, fpr in keys if kind == "pub"] != [args.primary]:
        raise Error(f"公開鍵の主鍵が、決めた指紋と違います: {keys}")
    if ("sub", args.signing_key) not in keys:
        raise Error(f"公開鍵に、署名用の副鍵がありません: {keys}")
    print("公開鍵: OK")


def import_key(args):
    check_key(args)
    run("gpg", "--batch", "--quiet", "--import", args.public_key)
    run("gpg", "--batch", "--quiet", "--import", input=os.environ["PKG_GPG_SUBKEY"].encode())
    out = run("gpg", "--batch", "--list-secret-keys", "--with-colons", stdout=subprocess.PIPE, text=True).stdout
    keys = key_info(out)
    # 主鍵の秘密鍵は、Actions に置かない。副鍵だけを書き出すと、主鍵のところに「#」が付く
    if any(kind == "sec" and token != "#" for kind, _, token in keys):
        raise Error("PKG_GPG_SUBKEY に、主鍵の秘密鍵が入っています。副鍵だけを書き出したものに替えてください(gpg --export-secret-subkeys)")
    usable = [fpr for kind, fpr, token in keys if kind == "ssb" and token != "#"]
    if usable != [args.signing_key]:
        raise Error(f"PKG_GPG_SUBKEY の副鍵が、決めたものと違います: {usable}")
    print("署名用の副鍵: OK")


def passphrase_file():
    path = Path(os.environ["GNUPGHOME"]) / "passphrase"
    if not path.exists():
        path.touch(mode=0o600)
        path.write_text(os.environ["PKG_GPG_PASSPHRASE"])
    return path


def gpg_sign(args, mode, source, target):
    run(
        "gpg", "--batch", "--yes", "--pinentry-mode", "loopback", "--passphrase-file", passphrase_file(),
        "--digest-algo", "SHA256", "--local-user", args.signing_key + "!", "--armor", mode, "--output", target, source,
    )  # fmt: skip
    # clearsign はそれ自身、detach-sign は元のファイルと並べて確かめる
    run("gpg", "--batch", "--verify", target, *([] if mode == "--clearsign" else [source]), stderr=subprocess.DEVNULL)


def check_rpm(public_key, path):
    with tempfile.TemporaryDirectory() as db:
        run("rpmkeys", "--dbpath", db, "--import", public_key)
        r = run("rpmkeys", "--dbpath", db, "--checksig", path, check=False, stdout=subprocess.PIPE, text=True)
    if r.returncode != 0 or "signatures OK" not in r.stdout:
        raise Error(f".rpm の署名を確かめられません: {r.stdout.strip()}")


def sign_rpm(args):
    for path in args.files:
        run(
            "rpmsign", "--define", f"__gpg {shutil.which('gpg')}", "--define", f"_gpg_name {args.signing_key}!", "--define", "_gpg_digest_algo sha256",
            "--define", f"_gpg_sign_cmd_extra_args --batch --pinentry-mode loopback --passphrase-file {passphrase_file()}",
            "--addsign", path,
        )  # fmt: skip
        check_rpm(args.public_key, path)
        print(f"署名しました: {path}")


# ---- 目次 ----


class Repo:
    """apt と dnf に共通の、版を選ぶところと、消すところ"""

    def __init__(self, args, store, work, package):
        self.args, self.store, self.package = args, store, Path(package)
        self.channel = args.channel
        self.work = work / self.kind
        self.uploads = []  # (場所, ファイル, Cache-Control)。この順番で上げる

    def packages(self):
        """この通道の、置いてあるパッケージ(名前 → 日時)"""
        found = {}
        for key, mtime in self.store.list(self.pool + "/").items():
            name = key.removeprefix(self.pool + "/")
            parsed = parse_name(self.kind, name)
            if parsed and parsed[0] == self.channel:
                found[name] = mtime
        return found

    def prepare(self):
        """何も上げないうちに、残す版をそろえて、目次を作る"""
        name = self.package.name
        parsed = parse_name(self.kind, name)
        if not parsed or parsed[0] != self.channel:
            raise Error(f"{self.channel} に置く名前ではありません: {name}")
        self.existing = self.packages()
        self.now = datetime.datetime.now(datetime.timezone.utc)
        self.live = self.live_packages()
        order = lambda n: parse_name(self.kind, n)[1]  # noqa: E731
        self.keep = sorted({*self.existing, name}, key=order, reverse=True)[: KEEP[self.channel]]
        if name not in self.keep:
            raise Error(f"{name} は、残す {KEEP[self.channel]} 版より古いので、公開しません")
        local = self.work / self.local_pool
        local.mkdir(parents=True)
        for kept in self.keep:
            if kept in self.existing:
                self.store.get(f"{self.pool}/{kept}", local / kept)
                if kept == name:
                    if sha256(local / kept) != sha256(self.package):
                        raise Error(f"同じ名前で中身の違うファイルが、もう公開されています: {kept}")
                else:
                    self.verify_old(local / kept)
            else:
                shutil.copyfile(self.package, local / kept)
        print(f"{self.kind}: 載せる版: {' '.join(self.keep)}")
        self.build()

    def verify_old(self, path):
        """置き場所から取った前の版が、差し替えられていないこと。ここを通ったものだけに署名する"""
        if self.args.attest_repo:
            run(
                "gh", "attestation", "verify", path, "--repo", self.args.attest_repo, "--source-ref", "refs/heads/main",
                "--signer-workflow", f"{self.args.attest_repo}/.github/workflows/pkg.yml", stdout=subprocess.DEVNULL,
            )  # fmt: skip

    def upload(self):
        name = self.package.name
        if name not in self.existing:
            self.store.put(f"{self.pool}/{name}", self.package, IMMUTABLE, new_only=True)
        for key, path, cache in self.uploads:
            self.store.put(key, path, cache)

    def clean(self):
        """1 日より前の目次で、もう外れていたものを消す。今回の目次で外れたものは、次に回す"""
        if self.live is None:
            return
        names, since = self.live
        if self.now.timestamp() - since < DAY:
            print(f"{self.kind}: 前の目次から 1 日たっていないので、消しません")
            return
        for name in self.existing:
            if name not in names and name not in self.keep:
                self.delete(f"{self.pool}/{name}")
        # 目次の本体は、名前が中身のハッシュなので、新しい順に残す(今回の分は、いちばん新しい)
        old = self.store.list(self.hashed_index + "/")
        new = {key for key, _, _ in self.uploads}
        files = [k for k in sorted(old, key=old.get, reverse=True) if self.is_hashed(k)]
        for key in files[KEEP_INDEX_GENERATIONS * self.files_per_index :]:
            if key not in new:
                self.delete(key)

    def delete(self, key):
        print(f"消します: {key}")
        self.store.delete(key)


class Apt(Repo):
    kind = "deb"
    local_pool = POOL.removeprefix("apt/")
    files_per_index = 2  # Packages と Packages.gz

    def __init__(self, args, store, work, package):
        super().__init__(args, store, work, package)
        self.pool = POOL
        self.dist = f"apt/dists/{self.channel}"
        self.binary = f"{self.dist}/main/binary-amd64"
        self.hashed_index = f"{self.binary}/by-hash/SHA256"

    def is_hashed(self, _key):
        return True

    def live_packages(self):
        dates = self.store.list(self.dist + "/")
        if f"{self.dist}/InRelease" not in dates:
            return None
        # 署名つきの目次が指しているほうを読む(途中で失敗したときは、Packages だけが新しいことがある)
        path = self.work.with_suffix(".live")
        self.store.get(f"{self.dist}/InRelease", path)
        digest = re.search(r"^ ([0-9a-f]{64}) \d+ main/binary-amd64/Packages$", path.read_text(), re.M)[1]
        self.store.get(f"{self.hashed_index}/{digest}", path)
        names = {Path(line.split(" ", 1)[1]).name for line in path.read_text().splitlines() if line.startswith("Filename: ")}
        return names, dates[f"{self.dist}/InRelease"]

    def build(self):
        packages = self.work / "Packages"
        with open(packages, "wb") as f:
            run("apt-ftparchive", "packages", "pool", cwd=self.work, stdout=f)
        compressed = self.work / "Packages.gz"
        compressed.write_bytes(gzip.compress(packages.read_bytes(), mtime=0))
        date = self.now.strftime("%a, %d %b %Y %H:%M:%S UTC")
        lines = [
            "Origin: KinaMoci",
            "Label: KinaMoci",
            f"Suite: {self.channel}",
            f"Codename: {self.channel}",
            f"Date: {date}",
            "Architectures: amd64",
            "Components: main",
            "Description: KinaMoci packages",
            "Acquire-By-Hash: yes",
            "SHA256:",
        ]
        for path in (packages, compressed):
            digest = sha256(path)
            lines.append(f" {digest} {path.stat().st_size} main/binary-amd64/{path.name}")
            self.uploads.append((f"{self.hashed_index}/{digest}", path, IMMUTABLE))
        for path in (packages, compressed):
            self.uploads.append((f"{self.binary}/{path.name}", path, NO_CACHE))
        release = self.work / "Release"
        release.write_text("\n".join(lines) + "\n")
        signed = self.work / "InRelease"
        gpg_sign(self.args, "--clearsign", release, signed)
        self.uploads.append((f"{self.dist}/InRelease", signed, NO_CACHE))


class Dnf(Repo):
    kind = "rpm"
    local_pool = "Packages"
    files_per_index = 3  # primary・filelists・other

    def __init__(self, args, store, work, package):
        super().__init__(args, store, work, package)
        self.base = f"rpm/{self.channel}/x86_64"
        self.pool = f"{self.base}/Packages"
        self.hashed_index = f"{self.base}/repodata"

    def is_hashed(self, key):
        return re.match(r"[0-9a-f]{64}-", Path(key).name) is not None

    def live_packages(self):
        dates = self.store.list(self.hashed_index + "/")
        repomd = f"{self.hashed_index}/repomd.xml"
        if repomd not in dates:
            return None
        path = self.work.with_suffix(".live")
        self.store.get(repomd, path)
        primary = ET.parse(path).find("{*}data[@type='primary']/{*}location").get("href")
        self.store.get(f"{self.base}/{primary}", path)
        locations = ET.fromstring(gzip.decompress(path.read_bytes())).iterfind(".//{*}package/{*}location")
        return {Path(x.get("href")).name for x in locations}, dates[repomd]

    def prepare(self):
        check_rpm(self.args.public_key, self.package)
        super().prepare()

    def verify_old(self, path):
        check_rpm(self.args.public_key, path)
        super().verify_old(path)

    def build(self):
        run("createrepo_c", "--quiet", "--no-database", "--general-compress-type", "gz", self.work)
        data = self.work / "repodata"
        repomd = data / "repomd.xml"
        for path in sorted(data.iterdir()):
            if path != repomd:
                key = f"{self.hashed_index}/{path.name}"
                if not self.is_hashed(key):
                    raise Error(f"目次の名前に、ハッシュがありません: {path.name}")
                self.uploads.append((key, path, IMMUTABLE))
        if len(self.uploads) != self.files_per_index:
            raise Error(f"目次のファイルの数が違います: {self.uploads}")
        signature = data / "repomd.xml.asc"
        gpg_sign(self.args, "--detach-sign", repomd, signature)
        self.uploads.append((f"{self.hashed_index}/repomd.xml.asc", signature, NO_CACHE))
        self.uploads.append((f"{self.hashed_index}/repomd.xml", repomd, NO_CACHE))


def publish(args):
    store = open_store(args.store)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        repos = [Apt(args, store, work, args.deb), Dnf(args, store, work, args.rpm)]
        # 両方の目次ができてから、上げ始める
        for repo in repos:
            repo.prepare()
        binary_key = work / "keyring.gpg"
        run("gpg", "--batch", "--yes", "--dearmor", "--output", binary_key, args.public_key)
        store.put("keys/kinamoci-archive-keyring.gpg", binary_key, SHORT)
        store.put("keys/kinamoci-archive-keyring.asc", args.public_key, SHORT)
        for repo in repos:
            repo.upload()
        store.put("rpm/kinamoci.repo", args.repo_file, SHORT)
        for repo in repos:
            repo.clean()
    print(f"公開しました: {args.channel}")


# ---- 試し(test/ の下だけ) ----


def open_trial(url):
    if not re.search(r"/test/[0-9A-Za-z-]+$", url):
        raise Error(f"試しの場所は、test/<名前> だけです: {url}")
    return open_store(url)


def check_trial(args):
    """公開した名前のファイルの差し替えを、置き場所が断ること"""
    store = open_trial(args.store)
    key = f"{POOL}/{Path(args.deb).name}"
    if key not in store.list(POOL + "/"):
        raise Error(f"試しのファイルが見つかりません: {key}")
    try:
        store.put(key, args.public_key, IMMUTABLE, new_only=True)
    except (Error, subprocess.CalledProcessError):
        pass
    with tempfile.TemporaryDirectory() as tmp:
        got = Path(tmp) / "got"
        store.get(key, got)
        if sha256(got) != sha256(args.deb):
            raise Error("同じ名前のファイルを差し替えられました")
    print("差し替えを断る: OK")


def clean_trial(args):
    store = open_trial(args.store)
    keys = store.list("")
    for key in keys:
        store.delete(key)
    left = store.list("")
    if left:
        raise Error(f"試しのファイルが残っています: {sorted(left)}")
    print(f"試しのファイルを消しました: {len(keys)} 個")
    root = open_store(args.store[: args.store.rindex("/test/")])
    for prefix in ("apt/", "rpm/", "keys/", "test/"):
        print(f"{prefix}: {len(root.list(prefix))} 個")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)

    def command(name, func, *options):
        p = commands.add_parser(name)
        for option in options:
            p.add_argument(option, required=True)
        p.set_defaults(func=func)
        return p

    command("check-key", check_key, "--public-key", "--primary", "--signing-key")
    command("import-key", import_key, "--public-key", "--primary", "--signing-key")
    command("sign-rpm", sign_rpm, "--public-key", "--signing-key").add_argument("files", nargs="+")
    p = command("publish", publish, "--store", "--public-key", "--signing-key", "--repo-file")
    p.add_argument("--channel", required=True, choices=KEEP)
    p.add_argument("--attest-repo")
    p.add_argument("deb")
    p.add_argument("rpm")

    command("check-trial", check_trial, "--store", "--public-key").add_argument("deb")
    command("clean-trial", clean_trial, "--store")

    args = parser.parse_args()
    try:
        args.func(args)
    except Error as e:
        sys.exit(f"::error::{e}")
    except subprocess.CalledProcessError as e:
        # 引数に秘密のものは入れていない(パスフレーズはファイルで渡す)
        sys.exit(f"::error::{e.cmd[0]} が失敗しました(終了コード {e.returncode})")


if __name__ == "__main__":
    main()

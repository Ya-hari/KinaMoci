#!/usr/bin/env python3
"""配布物に入れた文書のリンクを、配布物の形に合わせて直し、全部開けることを確かめる。

  python3 scripts/docs/package_links.py <配布物のフォルダ> <配布物の中の道>=<リポジトリの道> …

直すのは、配布物にコピーした文書だけ(リポジトリの文書は変えない)。相手も配布物に入っていれば、そこへのリンクにする。
入っていなければ、GitHub の、作ったときのコミットのページにする。
そのあと、配布物の中のすべての .md を調べて、開けないリンクがあれば、1 で終わる。
"""

import os
import posixpath
import subprocess
import sys
from urllib.parse import quote, unquote

from check_links import REPOSITORY, SCHEME, Checker, links

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def rewrite(text, source, packaged, sources, url_of):
    """source(リポジトリの道)の中身 text を、配布物の packaged に置くときの形にする。

    sources は {リポジトリの道: 配布物の中の道}。url_of(道) は GitHub の URL。なければ None
    """
    lines = text.split("\n")
    for number, url in links(text.removeprefix("\ufeff")):
        target, mark, anchor = url.partition("#")
        if SCHEME.match(url) or not target or target.startswith("/"):
            continue
        path = posixpath.normpath(posixpath.join(posixpath.dirname(source), unquote(target)))
        if path in sources:
            new = posixpath.relpath(sources[path], posixpath.dirname(packaged) or ".")
        else:
            new = url_of(path)
        if new is None:
            continue  # このあとの検査で止まる
        lines[number - 1] = lines[number - 1].replace(f"]({url})", f"]({new}{mark}{anchor})")
    return "\n".join(lines)


def problems(files):
    """配布物の {道: 中身} の、開けないリンク"""
    checker = Checker({path: text and text.removeprefix("\ufeff") for path, text in files.items()})
    return [found for path in sorted(files) if path.endswith(".md") for found in checker.markdown(path)]


def github(ref):
    def url_of(path):
        full = os.path.join(ROOT, path)
        if path.startswith("..") or not os.path.exists(full):
            return None
        kind = "tree" if os.path.isdir(full) else "blob"
        return f"{REPOSITORY}/{kind}/{ref}/{quote(path)}"

    return url_of


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    package, *pairs = sys.argv[1:]
    documents = dict(pair.replace("\\", "/").split("=", 1) for pair in pairs)
    sources = {source: packaged for packaged, source in documents.items()}
    ref = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()

    for packaged, source in documents.items():
        if not packaged.endswith(".md"):
            continue
        with open(os.path.join(package, packaged), encoding="utf-8", newline="") as file:
            text = file.read()
        with open(os.path.join(package, packaged), "w", encoding="utf-8", newline="") as file:
            file.write(rewrite(text, source, packaged, sources, github(ref)))

    files = {}
    for folder, _, names in os.walk(package):
        for name in names:
            path = os.path.join(folder, name)
            text = None
            if name.endswith(".md"):
                with open(path, encoding="utf-8") as file:
                    text = file.read()
            files[os.path.relpath(path, package).replace("\\", "/")] = text
    found = problems(files)
    for source, number, url, why in found:
        print(f"{source}:{number}: {url} — {why}")
    print(f"配布物の文書 {sum(path.endswith('.md') for path in files)} 個の、リンク切れ: {len(found)} 個")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())

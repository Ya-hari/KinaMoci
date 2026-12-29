#!/usr/bin/env python3
"""文書のリンク切れを調べる。

  python3 scripts/docs/check_links.py             リポジトリの中のリンク(CI が PR のたびに動かす)
  python3 scripts/docs/check_links.py --external  外のサイトへのリンク(週に 1 回。links.yml)

リポジトリの中で見るもの:
- Markdown のリンクと画像。見出しへのリンク(#…)も見る
- このリポジトリの main のファイルを指す、GitHub の URL(どのファイルに書いてあっても)
- コードのコメントなどに書いた docs/….md の道
"""

import argparse
import concurrent.futures
import os
import posixpath
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
from urllib.parse import quote, unquote

REPOSITORY = "https://github.com/Ya-hari/KinaMoci-ime"

# 昔の記録や、わざと無い名前を書いているファイル。docs/….md の道は調べない
IGNORE_PATHS_IN = {
    "CHANGELOG.md",
    ".github/scripts/test-classify-changes.sh",
    "scripts/docs/test_check_links.py",
    "scripts/docs/test_package_links.py",
}

FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})")
HEADING = re.compile(r"^ {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$")
INLINE_CODE = re.compile(r"(`+)(?!`).+?(?<!`)\1(?!`)")
LINK = re.compile(r"\]\(\s*(?:<([^>\n]+)>|((?:[^\s()]|\([^\s()]*\))+))(?:\s+(?:\"[^\"\n]*\"|'[^'\n]*'))?\s*\)")
REFERENCE = re.compile(r"^ {0,3}\[(?!\^)[^\]\n]+\]:\s*<?([^\s>]+)>?")
ATTRIBUTE = re.compile(r"<[a-zA-Z][^>]*?\b(?:href|src|srcset)=[\"']([^\"']+)[\"']")
ANCHOR = re.compile(r"<[a-zA-Z][^>]*?\b(?:id|name)=[\"']([^\"']+)[\"']")
AUTOLINK = re.compile(r"<(https?://[^\s>]+)>")
SCHEME = re.compile(r"^(?:[a-zA-Z][a-zA-Z0-9+.-]*:|//)")
DOCS_PATH = re.compile(r"(?<![\w./-])docs/[\w./-]+?\.md\b")
BLOB = re.compile(re.escape(REPOSITORY) + r"/(?:blob|tree|raw)/main/([^\s)\"'`<>」、。]+)")


def text_lines(text):
    """コードのかたまりを除いた (行の番号, 行)"""
    fence = None
    for number, line in enumerate(text.split("\n"), 1):
        mark = FENCE.match(line)
        if fence is None and mark:
            fence = mark[1]
        elif fence is not None:
            if mark and mark[1].startswith(fence) and not line.strip().strip(fence[0]):
                fence = None
        else:
            yield number, line


def links(text):
    """Markdown の中のリンク先を (行の番号, リンク先) で返す"""
    for number, line in text_lines(text):
        line = INLINE_CODE.sub("``", line)
        for match in LINK.finditer(line):
            yield number, match[1] or match[2]
        for pattern in (REFERENCE, ATTRIBUTE, AUTOLINK):
            for match in pattern.finditer(line):
                yield number, match[1]


def slug(heading):
    """GitHub が見出しに付ける名前"""
    heading = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", heading)
    heading = re.sub(r"<[^>]+>", "", heading)
    return re.sub(r"[^\w\- ]", "", heading.strip().lower()).replace(" ", "-")


def anchors(text):
    found, seen = set(), {}
    for _, line in text_lines(text):
        found.update(ANCHOR.findall(line))
        heading = HEADING.match(line)
        if heading:
            name = slug(heading[1])
            count = seen.get(name, 0)
            seen[name] = count + 1
            found.add(f"{name}-{count}" if count else name)
    return found


class Checker:
    def __init__(self, files):
        """files: {道: 中身}。文字でないファイルの中身は None"""
        self.files = files
        self.folders = {""}
        for path in files:
            while path := posixpath.dirname(path):
                self.folders.add(path)
        self.anchors = {}

    def problem(self, path, anchor):
        """リンク先に問題があれば、その説明"""
        if path not in self.files and path not in self.folders:
            return "ファイルがありません"
        if anchor and path.endswith(".md"):
            if path not in self.anchors:
                self.anchors[path] = anchors(self.files[path])
            if anchor not in self.anchors[path] and anchor.lower() not in self.anchors[path]:
                return "見出しがありません"
        return None

    def markdown(self, source):
        for number, url in links(self.files[source]):
            if SCHEME.match(url):
                continue
            target, _, anchor = url.partition("#")
            target = unquote(target.partition("?")[0])
            if target.startswith("/"):
                path = target.strip("/")
            elif target:
                path = posixpath.normpath(posixpath.join(posixpath.dirname(source), target))
                path = "" if path == "." else path
            else:
                path = source
            if problem := self.problem(path, unquote(anchor)):
                yield source, number, url, problem

    def plain(self, source):
        text = self.files[source]
        if "docs/" not in text and REPOSITORY not in text:
            return
        for number, line in enumerate(text.split("\n"), 1):
            for match in BLOB.finditer(line):
                target, _, anchor = match[1].rstrip(".,").partition("#")
                if "$" in target or "{" in target:
                    continue
                if problem := self.problem(unquote(target).rstrip("/"), unquote(anchor)):
                    yield source, number, match[0], problem
            if source in IGNORE_PATHS_IN:
                continue
            # リンク先の URL の中の docs/… は、上か markdown() で見ている
            for match in DOCS_PATH.finditer(re.sub(r"https?://\S+", "", line)):
                if problem := self.problem(match[0], ""):
                    yield source, number, match[0], problem

    def run(self):
        for source, text in self.files.items():
            if text is None:
                continue
            if source.endswith(".md"):
                yield from self.markdown(source)
            yield from self.plain(source)


def read_repository():
    names = subprocess.run(["git", "ls-files", "-z"], check=True, capture_output=True).stdout.decode()
    files = {}
    for name in filter(None, names.split("\0")):
        try:
            with open(name, encoding="utf-8") as file:
                files[name] = file.read()
        except (UnicodeDecodeError, IsADirectoryError, FileNotFoundError):
            files[name] = None
    return files


def external_urls(files):
    urls = {}
    for source, text in files.items():
        if text is None or not source.endswith(".md") or source == "CHANGELOG.md":
            continue
        for number, url in links(text):
            if url.startswith(("https://", "http://")):
                urls.setdefault(url.partition("#")[0], f"{source}:{number}")
    return urls


def fetch(url):
    """("ok" | "ng" | "?", 説明)。断られただけのもの(403・429 など)は、切れているとは言えないので「?」"""
    result = ("?", "")
    for attempt in range(3):
        if attempt:
            time.sleep(3 * attempt)
        request = urllib.request.Request(
            quote(url, safe="%/:=&?~#+!$,;'@()*[]"),
            headers={"User-Agent": "Mozilla/5.0 (link check)", "Accept": "text/html,*/*"},  # crates.io は Accept がないと 404
        )
        try:
            with urllib.request.urlopen(request, timeout=20):
                return "ok", ""
        except urllib.error.HTTPError as error:
            if error.code in (404, 410):
                return "ng", str(error.code)
            result = ("?", str(error.code))
            if error.code < 500 and error.code != 429:
                return result
        except Exception as error:  # つながらない、証明書の期限切れなど
            result = ("ng", str(getattr(error, "reason", error)))
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--external", action="store_true", help="外のサイトへのリンクを調べる")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    os.chdir(subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True, capture_output=True).stdout.decode().strip())
    files = read_repository()

    if args.external:
        urls = external_urls(files)
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            results = dict(zip(urls, pool.map(fetch, urls)))
        for url, (state, why) in results.items():
            if state != "ok":
                print(f"{'切れています' if state == 'ng' else '確かめられません'}: {url} ({why}) {urls[url]}")
        bad = sum(state == "ng" for state, _ in results.values())
        print(f"外へのリンク {len(urls)} 個のうち、{bad} 個が切れています")
    else:
        problems = sorted(set(Checker(files).run()))
        for source, number, url, why in problems:
            print(f"{source}:{number}: {url} — {why}")
            if os.environ.get("GITHUB_ACTIONS"):
                print(f"::error file={source},line={number}::{url} — {why}")
        bad = len(problems)
        print(f"リンク切れ: {bad} 個")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())

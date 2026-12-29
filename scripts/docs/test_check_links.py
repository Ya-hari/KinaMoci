#!/usr/bin/env python3
"""check_links.py のテスト。CI の links ジョブが、調べる前に動かす。"""

import unittest

from check_links import Checker, anchors, external_urls, links


def problems(files):
    return [(source, url) for source, _, url, _ in Checker(files).run()]


class CheckLinks(unittest.TestCase):
    def test_files_and_folders(self):
        files = {"README.md": "[a](docs/a.md) [b](docs/) [c](docs/none.md) ![d](x.png)", "docs/a.md": "[top](../README.md)"}
        self.assertEqual(problems(files), [("README.md", "docs/none.md"), ("README.md", "x.png"), ("README.md", "docs/none.md")])

    def test_headings(self):
        files = {
            "a.md": "[x](b.md#キーの形) [y](b.md#キーの形-1) [z](b.md#ない) [w](#自分)\n\n## 自分",
            "b.md": "## キーの形\n\n## キーの形\n",
        }
        self.assertEqual(problems(files), [("a.md", "b.md#ない")])

    def test_heading_names(self):
        self.assertEqual(anchors("## 1. `Hello` と [リンク](a.md)(案) ##"), {"1-hello-と-リンク案"})
        self.assertEqual(anchors('<a id="here"></a>\n```\n# コード\n```'), {"here"})

    def test_code_is_not_a_link(self):
        self.assertEqual(problems({"a.md": "`[x](none.md)`\n\n```md\n[x](none.md)\n```\n"}), [])

    def test_html(self):
        text = '<source srcset="dark.png"><img src="light.png"> <a href="none.md">x</a>'
        self.assertEqual(problems({"a.md": text, "dark.png": None, "light.png": None}), [("a.md", "none.md")])

    def test_references_and_brackets(self):
        self.assertEqual(problems({"a.md": "[x]: none.md\n[^1]: 注\n[y](b_(c).md)", "b_(c).md": ""}), [("a.md", "none.md")])

    def test_urls_to_this_repository(self):
        url = "https://github.com/Ya-hari/KinaMoci-ime/blob/main/docs/"
        files = {"a.yml": f"[x]({url}a.md#見出し) {url}none.md {url}a.md#ない", "docs/a.md": "# 見出し"}
        self.assertEqual(problems(files), [("a.yml", f"{url}none.md"), ("a.yml", f"{url}a.md#ない")])

    def test_paths_in_code(self):
        files = {"a.rs": "// docs/a.md と docs/none.md\n// other/docs/none.md", "docs/a.md": ""}
        self.assertEqual(problems(files), [("a.rs", "docs/none.md")])

    def test_external(self):
        text = "<https://a.example/> [b](https://b.example/x#y) `https://c.example/`"
        self.assertEqual(sorted(external_urls({"a.md": text})), ["https://a.example/", "https://b.example/x"])
        self.assertEqual(list(links("[a](https://a.example)")), [(1, "https://a.example")])


if __name__ == "__main__":
    unittest.main()

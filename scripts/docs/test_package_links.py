import unittest

from package_links import problems, rewrite


def url_of(path):
    return f"https://example.invalid/{path}" if path == "docs/dev/other.md" else None


class Test(unittest.TestCase):
    sources = {"docs/guide/recovery.md": "docs/recovery.md", "docs/dev/safety.md": "docs/safety.md"}

    def test_配布物に入る相手は中の道に_入らない相手はGitHubにする(self):
        text = "[a](../dev/safety.md#x) [b](../dev/other.md) [c](#y) [d](https://example.com/)"
        self.assertEqual(
            rewrite(text, "docs/guide/recovery.md", "docs/recovery.md", self.sources, url_of),
            "[a](safety.md#x) [b](https://example.invalid/docs/dev/other.md) [c](#y) [d](https://example.com/)",
        )

    def test_BOMと改行は変えない(self):
        text = "\ufeff# 題\r\n[a](../dev/safety.md)\r\n"
        self.assertEqual(
            rewrite(text, "docs/guide/recovery.md", "docs/recovery.md", self.sources, url_of),
            "\ufeff# 題\r\n[a](safety.md)\r\n",
        )

    def test_開けないリンクと見出しを見つける(self):
        files = {"docs/a.md": "\ufeff# 見出し\n[a](#見出し) [b](none.md) [c](../INSTALL.md#ない)", "INSTALL.md": ""}
        self.assertEqual([url for _, _, url, _ in problems(files)], ["none.md", "../INSTALL.md#ない"])


if __name__ == "__main__":
    unittest.main()

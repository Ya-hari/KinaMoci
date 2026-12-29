#!/usr/bin/env python3
"""jmdict.py と wiktionary.py のテスト。python3 scripts/packs/test_lexicon.py"""

import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

import jmdict
import wiktionary
from lexicon import read_words, write_words

ENTRY = """<JMdict><entry>
<k_ele><keb>試し語</keb><ke_pri>news1</ke_pri></k_ele>
<k_ele><keb>験し語</keb><ke_inf>rK</ke_inf></k_ele>
<r_ele><reb>ためしご</reb><re_pri>news1</re_pri></r_ele>
<r_ele><reb>タメシゴ</reb><re_nokanji/></r_ele>
<sense><pos>n</pos><pos>vs</pos><field>comp</field></sense>
<sense><field>comp</field><misc>arch</misc></sense>
</entry></JMdict>"""


class Jmdict(unittest.TestCase):
    def test_words(self):
        got = list(jmdict.words(ET.fromstring(ENTRY)))
        self.assertEqual(got[0], ("試し語", "ためしご", ["名詞", "サ変"], ["common"], ["it"]))
        self.assertEqual(got[1][:2] + (got[1][3],), ("験し語", "ためしご", ["form"]))
        # 漢字と結び付かないよみは、そのよみだけの語になる
        self.assertEqual(got[2][:2], ("タメシゴ", "ためしご"))


class Wiktionary(unittest.TestCase):
    def test_japanese_edition(self):
        text = "==漢字==\n字\n==日本語==\n===名詞===\n'''試語'''(しご)\n#意味\n[[Category:日本語 コンピュータ]]\n==中国語==\n'''試語'''(ちがう)\n"
        self.assertEqual(wiktionary.ja_page(("試語", text)), [("試語", "しご", ["名詞"], [], ["it"])])
        self.assertEqual(wiktionary.ja_page(("试", "==中国語==\n'''试'''(し)\n")), [])

    def test_english_edition(self):
        ja = "==Japanese==\n===Noun===\n{{ja-noun|し ご}}\n\n# {{lb|ja|medicine}} [[word]]\n"
        self.assertEqual(wiktionary.en_page(("試語", ja))[0], [("試語", "しご", ["名詞"], [], ["medical"])])
        old = "==Japanese==\n===Noun===\n{{ja-noun|しご}}\n\n# {{lb|ja|archaic}} [[word]]\n"
        self.assertEqual(wiktionary.en_page(("試語", old))[0][0][3], ["old"])

    def test_english_words(self):
        def one(title, sense):
            return wiktionary.en_page((title, f"==English==\n===Noun===\n{{{{en-noun}}}}\n\n# {sense}\n#: an example\n"))[1]

        self.assertEqual(one("codec", "{{lb|en|computing}} A device."), ("codec", "見出し", ["Noun"], ["it"]))
        self.assertEqual(one("codecs", "{{plural of|en|codec}}")[1], "変化形")
        for sense in ("{{lb|en|obsolete}} A thing.", "{{alternative form of|en|codec}}", "{{misspelling of|en|codec}}"):
            self.assertIsNone(one("codeck", sense))
        self.assertIsNone(one("Codec", "A device."))


class Lists(unittest.TestCase):
    def test_same_words_are_joined(self):
        rows = [
            ("語", "ご", ["名詞"], ["old"], ["it"]),
            ("語", "ご", ["サ変"], ["common"], []),
            ("空 白", "くうはく", ["名詞"], [], []),
        ]
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "words.tsv"
            write_words(path, rows, "試し")
            # どちらかが古くなければ、古い語ではない。どちらかが分野の語でなければ、分野の語ではない
            self.assertEqual(read_words(path), {("語", "ご"): (["名詞", "サ変"], ["common"], [])})


if __name__ == "__main__":
    unittest.main()

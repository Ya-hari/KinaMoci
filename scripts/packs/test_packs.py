#!/usr/bin/env python3
"""index.py と r2.py のテスト。python3 scripts/packs/test_packs.py"""

import contextlib
import datetime
import hashlib
import io
import json
import re
import tempfile
import unittest
from pathlib import Path

import index
import r2
import trial

ROOT = Path(__file__).resolve().parents[2]
NOW = datetime.datetime(2027, 1, 10, tzinfo=datetime.timezone.utc)
DAY = datetime.timedelta(days=1)


def body(name, version):
    return f"{name} {version}".encode()


def entry(name, version, **more):
    return {
        "id": name,
        "name": "名前",
        "pack_version": version,
        "sha256": hashlib.sha256(body(name, version)).hexdigest(),
        "license": "CC0-1.0",
        "sources": [{"name": "元", "homepage": ""}],
        "ime_min": "1.1.0",
        "ime_max": None,
    } | more


def make(track, entries, previous=(), released="1.1.0"):
    return index.make(track, entries, list(previous), released, NOW)


class Index(unittest.TestCase):
    def test_serials_are_counted_for_each_track(self):
        first, changed = make("stable", [entry("a", 1)])
        self.assertEqual((first["release"], first["generated"], changed), ("packs-1", "2027-01-10T00:00:00Z", True))
        rc, _ = make("rc", [entry("a", 2)], [first])
        self.assertEqual((rc["serial"], rc["release"]), (1, "packs-rc-1"))
        rc, _ = make("rc", [entry("a", 3)], [first, rc])
        self.assertEqual(rc["release"], "packs-rc-2")
        second, changed = make("stable", [entry("a", 3)], [first, rc])
        self.assertEqual((second["release"], changed), ("packs-2", True))
        self.assertFalse(make("stable", [entry("a", 3)], [first, rc, second])[1])

    def test_a_published_version_never_changes(self):
        rc, _ = make("rc", [entry("a", 2)])
        for bad in (entry("a", 2, sha256="0" * 64), entry("a", 1)):
            for track in ("stable", "rc"):
                with self.assertRaises(index.Refused):
                    make(track, [bad], [rc])

    def test_stable_waits_for_the_released_app(self):
        with self.assertRaises(index.Refused):
            make("stable", [entry("a", 1)], released="1.0.9")
        make("rc", [entry("a", 1)], released="1.0.9")
        make("stable", [entry("a", 1)], released="1.10.0")

    def test_notes_show_every_pack(self):
        text = index.notes(make("rc", [entry("a", 1), entry("b", 4, ime_max="1.2.0")])[0])
        self.assertTrue(text.startswith("KinaMoci の辞書パック(先行版) 1\n"))
        self.assertIn("(`b`) | 4 | 1.1.0 から 1.2.0 まで |", text)


class Fake:
    def __init__(self):
        self.objects, self.log, self.now = {}, [], NOW

    def list(self):
        return {k: v[1] for k, v in self.objects.items()}

    def get(self, key):
        return self.objects[key][0]

    def put(self, key, path, cache, kind):
        self.log.append(key)
        self.objects[key] = (Path(path).read_bytes(), self.now, cache)

    def delete(self, key):
        del self.objects[key]


class Publish(unittest.TestCase):
    def setUp(self):
        self.store = Fake()

    def publish(self, track, serial, packs, at, broken=None):
        made = {"serial": serial, "release": f"{index.PREFIX[track]}{serial}", "packs": [entry(*p) for p in packs]}
        self.store.now, self.store.log = at, []
        with tempfile.TemporaryDirectory() as d, contextlib.redirect_stdout(io.StringIO()):
            folder = Path(d)
            (folder / "index.json").write_text(json.dumps(made), "utf-8")
            (folder / "index.sigstore.json").write_text("b", "utf-8")
            for name, version in packs:
                (folder / f"{name}-{version}.kmdic").write_bytes(broken or body(name, version))
            r2.publish(self.store, folder, at)

    def versions(self, name="a"):
        found = (r2.FILE.fullmatch(k) for k in self.store.objects)
        return sorted(int(m[2]) for m in found if m and m[1] == name)

    def test_files_come_first_and_the_index_last(self):
        self.publish("rc", 1, [("a", 1)], NOW)
        self.assertEqual(
            self.store.log, ["packs/files/a/1/a.kmdic", "packs/rc/v1/index.sigstore.json", "packs/rc/v1/index.json"]
        )
        self.assertEqual(self.store.objects["packs/files/a/1/a.kmdic"][2], r2.FOREVER)
        self.assertEqual(self.store.objects["packs/rc/v1/index.json"][2], r2.FRESH)
        # 同じ中身は、正式な版の一覧に載せるときも置き直さない
        self.publish("stable", 1, [("a", 1)], NOW)
        self.assertEqual(self.store.log, ["packs/v1/index.sigstore.json", "packs/v1/index.json"])

    def test_nothing_is_replaced_or_rolled_back(self):
        self.publish("stable", 2, [("a", 1)], NOW)
        before = dict(self.store.objects)
        with self.assertRaises(SystemExit):
            self.publish("stable", 1, [("a", 1)], NOW)
        with self.assertRaises(SystemExit):
            self.publish("stable", 3, [("a", 2)], NOW, broken=b"x")
        self.store.objects["packs/files/a/2/a.kmdic"] = (b"other", NOW, "")
        with self.assertRaises(SystemExit):
            self.publish("stable", 3, [("a", 2)], NOW)
        del self.store.objects["packs/files/a/2/a.kmdic"]
        self.assertEqual(self.store.objects, before)
        # 同じ一覧の上げ直しはできる
        self.publish("stable", 2, [("a", 1)], NOW)

    def test_three_versions_are_kept_and_old_ones_wait_a_day(self):
        for n in range(1, 5):
            self.publish("stable", n, [("a", n), ("b", 1)], NOW + n * DAY)
        self.assertEqual(self.versions(), [2, 3, 4])
        # 前の一覧から 1 日たっていなければ、消さない
        self.publish("stable", 5, [("a", 5), ("b", 1)], NOW + 4 * DAY + DAY / 2)
        self.assertEqual(self.versions(), [2, 3, 4, 5])
        self.publish("stable", 6, [("a", 5), ("b", 1)], NOW + 7 * DAY)
        self.assertEqual(self.versions(), [3, 4, 5])
        self.assertEqual(self.versions("b"), [1])

    def test_the_stable_file_stays_while_rc_moves_on(self):
        self.publish("stable", 1, [("a", 1)], NOW)
        for n in range(1, 7):
            self.publish("rc", n, [("a", n + 1)], NOW + n * 2 * DAY)
        self.assertEqual(self.versions(), [1, 5, 6, 7])
        # 正式な一覧から外れても、その一覧を置き換えたときには、まだ消さない
        self.publish("stable", 2, [("a", 7)], NOW + 20 * DAY)
        self.assertEqual(self.versions(), [1, 5, 6, 7])
        self.publish("rc", 7, [("a", 7)], NOW + 22 * DAY)
        self.assertEqual(self.versions(), [5, 6, 7])

    def test_other_objects_are_left_alone(self):
        for key in ("packs/files/a/readme.txt", "packs/files/a/1/b.kmdic"):
            self.store.objects[key] = (b"", NOW - 9 * DAY, "")
        self.publish("stable", 1, [("a", 9)], NOW)
        self.assertEqual(len(self.store.objects), 5)


class Trial(unittest.TestCase):
    def test_up_leaves_the_real_packs_and_clean_removes_all(self):
        store = Fake()
        store.now = datetime.datetime.now(datetime.timezone.utc)
        read = lambda key: (store.objects[key][0], store.objects[key][2])
        for track, place in r2.INDEX.items():
            folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
            (folder / "index.json").write_text(json.dumps(make(track, [entry("a", 1)])[0]), "utf-8")
            (folder / "index.sigstore.json").write_text("proof", "utf-8")
            (folder / "a-1.kmdic").write_bytes(body("a", 1))
            with contextlib.redirect_stdout(io.StringIO()):
                trial.up(store, folder, read)
                names = [place, place.replace("index.json", "index.sigstore.json"), "packs/files/a/1/a.kmdic"]
                self.assertEqual(sorted(store.objects), sorted(names))
                self.assertEqual(trial.clean(store), sorted(names))
                self.assertEqual(store.objects, {})
                # 公開した URL から、違うもの(人かどうかの確認の画面など)が返ってきたら、止まる
                with self.assertRaises(SystemExit):
                    trial.up(store, folder, lambda key: (b"challenge", r2.FRESH))
                trial.clean(store)

    def test_only_the_test_folder_is_accepted(self):
        for root in ("", "packs/", "test/", "test/../", "test/a", "/test/a/"):
            self.assertIsNone(trial.ROOT.fullmatch(root), root)
        self.assertTrue(trial.ROOT.fullmatch("test/packs-123-1/"))


class SameRecipe(unittest.TestCase):
    """KinaMoci に入れるパックと、ここで作るパックの、作り方が同じか(版が同じなら、中身も同じにする)"""

    def test_all_builds_use_the_same_options(self):
        def recipe(path):
            text = (ROOT / path).read_text("utf-8")
            joined = re.sub(r"\\\n\s*", "", text)
            found = {}
            for line in re.findall(r"build-pack data/packs/(?:literature|otaku|law|it|medical)\.tsv .*", joined):
                options = sorted(re.findall(r'--?[a-z-]+(?: (?:"[^"]*"|[^-\s]\S*|-\d+))?', line))
                found[re.search(r"--name (\S+)", line)[1]] = options
            found["names"] = re.findall(r"NAMES_(?:TAG|SHA256): (\S+)", text)
            return found

        ours = recipe(".github/workflows/packs.yml")
        self.assertEqual(sorted(ours), ["it", "law", "literature", "medical", "names", "otaku"])
        self.assertEqual(len(ours["names"]), 2)
        for action in ("build-package", "build-linux-package"):
            self.assertEqual(recipe(f".github/actions/{action}/action.yml"), ours)


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""get_assets.py を、偽の gh で確かめる。ネットワークは使わない: python3 scripts/release/test_get_assets.py"""

import contextlib
import hashlib
import io
import os
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

import get_assets

FILES = {"a.tar.zst": b"linux", "b.deb": b"package"}


def packed(files):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as z:
        for name, body in files.items():
            z.writestr(name, body)
    return data.getvalue()


class GetAssets(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name) / "out"
        self.output = Path(tmp.name) / "output"
        self.artifacts = []  # (名前, 時刻, zip, 期限切れか, fork か)
        self.downloads = []
        self.digests = {n: "sha256:" + hashlib.sha256(b).hexdigest() for n, b in FILES.items()}

    def api(self, path):
        if "/releases/tags/" in path:
            return {"assets": [{"name": n, "size": len(b), "digest": self.digests[n]} for n, b in FILES.items()]}
        name = path.rsplit("name=", 1)[1]
        return {
            "artifacts": [
                {"id": i, "name": a[0], "created_at": a[1], "expired": a[3], "workflow_run": {"repository_id": 1, "head_repository_id": 2 if a[4] else 1}}
                for i, a in enumerate(self.artifacts)
                if a[0] == name
            ]
        }

    def gh(self, *args, stdout=None):
        if args[0] == "api":
            stdout.write(self.artifacts[int(args[1].split("/")[-2])][2])
        elif args[:2] == ("release", "download"):
            name = args[args.index("--pattern") + 1]
            self.downloads.append(name)
            (self.out / name).write_bytes(FILES[name])
        else:
            raise AssertionError(args)

    def get(self, *names):
        env = {"GITHUB_REPOSITORY": "o/r", "GITHUB_OUTPUT": str(self.output)}
        with (
            mock.patch.object(get_assets, "api", self.api),
            mock.patch.object(get_assets, "gh", self.gh),
            mock.patch.dict(os.environ, env),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            get_assets.main("v1.0.0", str(self.out), *names)
        for name in names or FILES:
            self.assertEqual((self.out / name).read_bytes(), FILES[name])
        self.assertEqual(sorted(p.name for p in self.out.iterdir()), sorted(names or FILES))
        self.assertEqual(self.output.exists(), bool(self.downloads))

    def add(self, files, name="release-v1.0.0-linux", at="2026-01-01", expired=False, fork=False):
        self.artifacts.append((name, at, files if isinstance(files, bytes) else packed(files), expired, fork))

    def test_uses_artifacts_only(self):
        self.add({"dist/a.tar.zst": FILES["a.tar.zst"]})
        self.add({"b.deb": FILES["b.deb"], "x": b"x"}, name="release-v1.0.0-packages")
        self.get()
        self.assertEqual(self.downloads, [])

    def test_downloads_once_when_there_is_no_artifact(self):
        self.get("a.tar.zst")
        self.assertEqual(self.downloads, ["a.tar.zst"])

    def test_skips_changed_broken_expired_and_fork(self):
        good = {"a.tar.zst": FILES["a.tar.zst"]}
        self.add({"a.tar.zst": b"LINUX"}, at="2026-01-05")
        self.add(b"not a zip", at="2026-01-04")
        self.add(good, at="2026-01-03", expired=True)
        self.add(good, at="2026-01-02", fork=True)
        self.get("a.tar.zst")
        self.assertEqual(self.downloads, ["a.tar.zst"])

    def test_falls_back_to_an_older_artifact(self):
        self.add({"a.tar.zst": b"LINUX"}, at="2026-01-05")
        self.add({"a.tar.zst": FILES["a.tar.zst"]}, at="2026-01-02")
        self.get("a.tar.zst")
        self.assertEqual(self.downloads, [])

    def test_does_not_write_outside(self):
        self.add({"../../a.tar.zst": FILES["a.tar.zst"]})
        self.get("a.tar.zst")
        self.assertEqual(self.downloads, [])

    def test_stops_when_the_release_file_is_wrong(self):
        self.digests["a.tar.zst"] = "sha256:" + "0" * 64
        with self.assertRaises(SystemExit):
            self.get("a.tar.zst")

    def test_stops_when_the_name_or_the_hash_is_unknown(self):
        with self.assertRaises(SystemExit):
            self.get("none")
        self.digests["a.tar.zst"] = None
        with self.assertRaises(SystemExit):
            self.get("a.tar.zst")

    def test_a_failed_artifact_download_is_not_fatal(self):
        self.add({"a.tar.zst": FILES["a.tar.zst"]})
        real = self.gh

        def gh(*args, **kwargs):
            if args[0] == "api":
                raise subprocess.CalledProcessError(1, "gh")
            return real(*args, **kwargs)

        self.gh = gh
        self.get("a.tar.zst")
        self.assertEqual(self.downloads, ["a.tar.zst"])


if __name__ == "__main__":
    unittest.main()

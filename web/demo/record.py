#!/usr/bin/env python3
"""トップの見本に出す変換を、本物の KinaMoci に 1 キーずつ打って記録する(Linux で動かす)。

  python3 web/demo/record.py <配布物を展開したフォルダ> <kinamoci-zenz> <zenz.gguf>           src/demo/recorded.ts を書く
  python3 web/demo/record.py <配布物を展開したフォルダ> <kinamoci-zenz> <zenz.gguf> --check   今の記録と違えば、1 で終わる

配布物は kinamoci-<版>-linux-x86_64.tar.zst。zenz の補正は Linux 版に入っていないので、crates/kinamoci-zenz を
ビルドしたものと、配布しているモデル(scripts/fetch/zenz.sh)を渡す。
打つキーは keys.json。予測は、打つ途中で人名や会社名も出るので、predictions を付けたものだけで出す。
<correct> は、Space のあとに少し遅れて出る補正を待つ。
設定・学習・辞書は一時フォルダに置き、この PC のものには触らない。
"""

import json
import os
import re
import socket
import struct
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
OUTPUT = os.path.join(HERE, "../src/demo/recorded.ts")
# 候補の窓に出す数(設定の「一度に出す候補の数」の 5 件)
PAGE = 5
# 「Ctrl+F7 で登録できる」の見本に使う語
USER_DICTIONARY = "# kinamoci-user-dictionary 1\nきなもち\tKinaMoci\t名詞\t\n"


def find(root, name):
    for directory, _, files in os.walk(root):
        if name in files:
            return os.path.join(directory, name)
    sys.exit(f"{name} がありません: {root}")


class Server:
    def __init__(self, package, zenz, model, predictions):
        self.directory = tempfile.TemporaryDirectory()
        at = lambda name: os.path.join(self.directory.name, name)
        # 前に打ったものを覚えて順番が変わらないように、学習は止める
        settings = {"format": "kinamoci-settings", "version": 1, "learning": {"enabled": False}}
        if not predictions:
            settings["conversion"] = {"prediction": False}
        for name, text in {"settings.json": json.dumps(settings), "user.tsv": USER_DICTIONARY}.items():
            with open(at(name), "w", encoding="utf-8") as file:
                file.write(text)
        self.process = subprocess.Popen(
            [find(package, "kinamoci-server"), "--data-dir", os.path.dirname(find(package, "base-mozc.kmdic")),
             "--settings", at("settings.json"), "--pipe", at("control.sock"), "--ime-pipe", at("ime.sock"),
             "--learning", at("learning"), "--user-dictionary", at("user.tsv"), "--typo-log", at("typo"),
             "--dictionaries", at("dictionaries"), "--packs", at("packs"), "--zenz-exe", zenz, "--zenz-model", model],
            env={**os.environ, "XDG_STATE_HOME": at("state"), "XDG_RUNTIME_DIR": at("run"), "HOME": self.directory.name},
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.path = at("ime.sock")
        for _ in range(100):
            time.sleep(0.1)
            try:
                # 言語モデルと予測の表は、engine が running になったあとに入り、つなぎ直すと使われる
                if self.connect() == "running" and (not predictions or self.play("yoroshiku")[-1]["composing"].get("window")):
                    # zenz が読み込まれるのを待つ
                    time.sleep(5)
                    self.socket.close()
                    self.connect()
                    return
                self.socket.close()
            except OSError:
                pass
        self.close()
        sys.exit("サーバーの準備ができませんでした")

    def connect(self):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(10)
        self.socket.connect(self.path)
        self.id = 0
        return self.call("Hello", protocol=1, client="demo", client_version="0", app="app:demo")["engine"]

    def call(self, method, **params):
        self.id += 1
        body = json.dumps({"id": self.id, "method": method, "params": params}).encode()
        self.socket.sendall(struct.pack("<I", len(body)) + body)
        answer = json.loads(self.read(struct.unpack("<I", self.read(4))[0]))
        if "error" in answer:
            sys.exit(f"{method}: {answer['error']}")
        return answer["result"]

    def read(self, size):
        data = b""
        while len(data) < size:
            part = self.socket.recv(size - len(data))
            if not part:
                raise OSError("切れました")
            data += part
        return data

    def correct(self, session):
        """少し遅れて出る補正。出なければ None"""
        while True:
            answer = self.call("Correct", session=session)
            if "retry_after_ms" not in answer:
                return answer.get("output")
            time.sleep(answer["retry_after_ms"] / 1000)

    def play(self, keys):
        session, committed, steps = self.call("CreateSession")["session"], "", []
        for key in re.findall(r"<[a-z]+>|[^<]", keys):
            if key == "<correct>":
                output = self.correct(session) or sys.exit(f"補正が出ませんでした: {keys}")
            else:
                sent = {"kind": key[1:-1]} if len(key) > 1 else {"kind": "char", "char": key}
                output = self.call("SendKey", session=session, key=sent, modifiers={})
            committed += output.get("committed") or ""
            steps.append({"key": key, "committed": committed, **shown(output)})
        self.call("DeleteSession", session=session)
        return steps

    def close(self):
        self.process.terminate()
        self.process.wait()
        self.directory.cleanup()


def shown(output):
    """画面に出るもの"""
    preedit, candidates = output.get("preedit"), output.get("candidates")
    if not preedit:
        return {"composing": None}
    composing = {"text": preedit["text"]}
    if candidates:
        converting = candidates.get("kind", "conversion") == "conversion"
        selected = None if candidates.get("unselected") else candidates["selected"]
        if converting and selected >= PAGE:
            sys.exit(f"1 ページ目の候補だけにしてください: {preedit['text']}")
        composing["window"] = {
            "start": candidates["clause_start"], "length": candidates["clause_len"],
            "items": candidates["items"][:PAGE], "selected": selected,
            "total": len(candidates["items"]) if converting else None,
        }
    return {"composing": composing}


def record(package, zenz, model):
    with open(os.path.join(HERE, "keys.json"), encoding="utf-8") as file:
        scripts = json.load(file)
    recorded = {}
    for predictions in (True, False):
        server = Server(package, zenz, model, predictions)
        try:
            for name, script in scripts.items():
                if script.get("predictions", False) == predictions:
                    recorded[name] = server.play(script["keys"])
        finally:
            server.close()
    lines = ["// web/demo/record.py が、本物の KinaMoci に打って書いたもの。手で直さない",
             "import type { Step } from './step'", "", "export const RECORDED = {"]
    for name in scripts:
        lines += [f"  {json.dumps(name)}: ["]
        lines += [f"    {json.dumps(step, ensure_ascii=False)}," for step in recorded[name]]
        lines += ["  ],"]
    return "\n".join([*lines, "} as const satisfies Record<string, readonly Step[]>", ""])


def main():
    text = record(*sys.argv[1:4])
    if "--check" not in sys.argv:
        with open(OUTPUT, "w", encoding="utf-8", newline="\n") as file:
            file.write(text)
        return
    with open(OUTPUT, encoding="utf-8", newline="") as file:
        old, new = file.read().replace("\r\n", "\n").split("\n"), text.split("\n")
    different = [(a, b) for a, b in zip(old, new) if a != b]
    for a, b in different[:20]:
        print(f"記録: {a.strip()}\n今:   {b.strip()}")
    print("違い:", len(different) + abs(len(old) - len(new)))
    sys.exit(old != new)


if __name__ == "__main__":
    main()

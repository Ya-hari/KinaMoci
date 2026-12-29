#!/usr/bin/env python3
"""README の画像に載せる変換が、本物の KinaMoci の答えかを確かめる。

Linux の配布物(kinamoci-<版>-linux-x86_64.tar.zst)を展開したフォルダを渡すと、中のサーバーと辞書を
一時フォルダの設定で動かし、1 キーずつ送って、画面に出る文字・候補・知らせを JSON で書き出す。
この PC の設定・学習には触らない。

  python3 capture.py <展開したフォルダ> kyouhaiitenkidesune '<space>'
  python3 capture.py <展開したフォルダ> --scenes scenes.json     画像の例文と比べる。違えば 1 で終わる

キーは <space> <enter> <tab> <esc> <down> <left> <right> のように書く。<review> は、手が止まったときの知らせを聞く。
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

NAMES = {"esc": "escape"}


def find(root, name):
    for directory, _, files in os.walk(root):
        if name in files:
            return os.path.join(directory, name)
    sys.exit(f"{name} がありません: {root}")


class Server:
    def __init__(self, package, without_pack=None):
        self.directory = tempfile.TemporaryDirectory()
        at = lambda name: os.path.join(self.directory.name, name)
        # 前の例文を覚えて順番が変わらないように、学習は止める
        settings = {"format": "kinamoci-settings", "version": 1, "learning": {"enabled": False}}
        if without_pack:
            settings["packs"] = {without_pack: False}
        with open(at("settings.json"), "w", encoding="utf-8") as file:
            json.dump(settings, file)
        self.process = subprocess.Popen(
            [find(package, "kinamoci-server"), "--data-dir", os.path.dirname(find(package, "base-mozc.kmdic")),
             "--settings", at("settings.json"), "--pipe", at("control.sock"), "--ime-pipe", at("ime.sock"),
             "--learning", at("learning"), "--user-dictionary", at("user.tsv"), "--typo-log", at("typo"),
             "--dictionaries", at("dictionaries"), "--packs", at("packs")],
            env={**os.environ, "XDG_STATE_HOME": at("state"), "XDG_RUNTIME_DIR": at("run"), "HOME": self.directory.name},
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.path = at("ime.sock")
        for _ in range(300):
            try:
                self.connect()
                # 言語モデルと予測の表は、engine が running になったあとに入る。予測が出るまで待つ
                if self.hello["engine"] == "running" and self.play("yoroshiku")["candidates"]:
                    return
                self.socket.close()
            except (OSError, struct.error):
                pass
            time.sleep(0.1)
        self.close()
        sys.exit("サーバーの準備ができませんでした")

    def connect(self):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(10)
        self.socket.connect(self.path)
        self.id = 0
        self.hello = self.call("Hello", protocol=1, client="readme-capture", client_version="0", app="app:readme")

    def call(self, method, **params):
        self.id += 1
        body = json.dumps({"id": self.id, "method": method, "params": params}).encode()
        self.socket.sendall(struct.pack("<I", len(body)) + body)
        size = struct.unpack("<I", self.read(4))[0]
        answer = json.loads(self.read(size))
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

    def play(self, *texts):
        """キーを送って、最後の状態を返す"""
        session = self.call("CreateSession")["session"]
        state = {"committed": "", "text": "", "candidates": [], "selected": None, "marks": []}
        for token in re.findall(r"<[a-z]+>|[^<]", "".join(texts)):
            name = token.strip("<>")
            if token == "<review>":
                state["marks"] = self.call("Review", session=session)["marks"]
                continue
            if token == "<accept>":  # 「もしかして」を Tab で選ぶ
                chosen = state["marks"][0]["suggestion"]
                result = self.call("AcceptSuggestion", session=session, start=chosen["start"], text=chosen["text"])
                state["text"] = (result.get("preedit") or {}).get("text", "")
                continue
            key = {"kind": NAMES.get(name, name)} if len(token) > 1 else {"kind": "char", "char": token}
            if token == " ":
                key = {"kind": "space"}
            result = self.call("SendKey", session=session, key=key, modifiers={})
            window = result.get("candidates") or {}
            state["committed"] += result.get("committed") or ""
            state["text"] = (result.get("preedit") or {}).get("text", "")
            state["candidates"] = window.get("items", [])
            state["count"] = len(state["candidates"])
            state["selected"] = None if not window or window.get("unselected") else window["selected"]
            state["kind"] = window.get("kind")
            state["prediction_start"] = window.get("prediction_start", 0)
            state["clause"] = [window.get("clause_start"), window.get("clause_len")]
            state["marks"] = []
        self.call("DeleteSession", session=session)
        return state

    def close(self):
        self.process.terminate()
        self.process.wait()
        self.directory.cleanup()


def compare(package, scenes):
    """画像の例文と、本物の答えの違いの数"""
    wrong = 0
    steps = [(name, step) for name, scene in scenes.items() for step in scene["steps"]]
    for pack in sorted({step.get("without_pack", "") for _, step in steps}):
        server = Server(package, pack)
        try:
            for name, step in steps:
                if step.get("without_pack", "") != pack:
                    continue
                got = server.play(step["keys"])
                for field, expected in step["expect"].items():
                    # 候補は、画像に載せた数だけ比べる。空と書いてあれば、窓が出ないこと
                    actual = got[field][: len(expected) or None] if field == "candidates" else got[field]
                    if actual != expected:
                        wrong += 1
                        print(f"違う: {name} {step['keys']} の {field}\n  画像: {expected}\n  実際: {actual}")
        finally:
            server.close()
    print("違い:", wrong)
    return wrong


def main():
    package, arguments = sys.argv[1], sys.argv[2:]
    if arguments[0] == "--scenes":
        with open(arguments[1], encoding="utf-8") as file:
            sys.exit(compare(package, json.load(file)) > 0)
    server = Server(package)
    try:
        for text in arguments:
            print(text, json.dumps(server.play(text), ensure_ascii=False))
    finally:
        server.close()


if __name__ == "__main__":
    main()

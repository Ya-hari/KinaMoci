#!/usr/bin/env python3
"""README の画像(assets/readme/)を作る。

  python3 scripts/docs/readme/shoot.py            画像を作り直す(Chrome か Edge と、web/ の bun install が要る)
  python3 scripts/docs/readme/shoot.py --check    画像が、いまの元ファイルから作ったものかを確かめる(CI。ブラウザーは要らない)

例文は scenes.json。本物の KinaMoci の答えだけを載せる(確かめ方は capture.py)。
色はサイト(web/src/styles/global.css)のものを使う。
"""

import hashlib
import html
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OUTPUT = ROOT / "assets/readme"
RECORD = HERE / "images.sha256"
FONTS = ROOT / "web/node_modules/@fontsource"
# README では 2 枚ずつ並べる。高さは、並ぶ 2 枚でそろえる
SIZES = {"hero": (880, 344), "typo": (430, 192), "english": (430, 192), "live": (430, 254), "notice": (430, 254), "packs": (430, 236), "voice": (430, 236)}


def read(path):
    return path.read_bytes().decode("utf-8").replace("\r\n", "\n")


def palette():
    """サイトの色の変数だけ(* より前)"""
    return read(ROOT / "web/src/styles/global.css").split("\n*,\n")[0]


def font_versions():
    return "\n".join(line.strip() for line in read(ROOT / "web/package.json").split("\n") if "@fontsource/ibm" in line)


def recorded():
    """元ファイルと画像のハッシュ"""
    sources = {
        "色(web/src/styles/global.css)": palette(),
        "フォント(web/package.json)": font_versions(),
        **{f"scripts/docs/readme/{name}": read(HERE / name) for name in ("page.css", "scenes.json", "shoot.py")},
    }
    lines = [f"{hashlib.sha256(text.encode()).hexdigest()}  {name}" for name, text in sources.items()]
    lines += [f"{hashlib.sha256(path.read_bytes()).hexdigest()}  assets/readme/{path.name}" for path in sorted(OUTPUT.glob("*.png"))]
    return "\n".join(lines) + "\n"


def wave(width):
    points = " ".join(f"{x / 2:.1f},{4 + 1.8 * math.sin(math.tau * x / 2 / 9):.2f}" for x in range(0, width * 2 + 1))
    return f'<svg width="{width}" height="8"><polyline points="{points}" fill="none" stroke="#0A6668" stroke-width="2.6"/></svg>'


def composing(expect):
    text, clause, marks = expect["text"], expect.get("clause"), expect.get("marks")
    if clause and expect.get("kind") != "input":
        start, end = clause[0], clause[0] + clause[1]
        parts = [(text[:start], ""), (text[start:end], "clause"), (text[end:], "")]
        return '<div class="text converting">' + "".join(f'<span class="{c}">{t}</span>' for t, c in parts if t) + "</div>"
    if marks:
        start, end = marks[0]["start"], marks[0]["start"] + marks[0]["len"]
        marked = f'<span class="marked" style="border:0">{text[start:end]}{wave(24 * (end - start))}</span>'
        rest = f"<span>{text[end:]}</span>" if text[end:] else ""
        return f'<div class="text composing">{text[:start]}{marked}{rest}<i class="caret"></i></div>'
    return f'<div class="text composing"><span>{text}</span><i class="caret"></i></div>'


def committed(expect):
    return f'<div class="text">{expect["committed"]}<i class="caret"></i></div>'


def window(rows, selected=None, footer=""):
    """rows は (番号, 文字, 右に出すキー)"""
    lines = []
    for i, (number, text, hint) in enumerate(rows):
        number = f'<span class="number">{number}</span>' if number else ""
        hint = f'<span class="hint">{hint}</span>' if hint else ""
        lines.append(f'<div class="row{" selected" if i == selected else ""}">{number}<span>{text}</span>{hint}</div>')
    footer = f'<div class="footer">{footer}</div>' if footer else ""
    return f'<div class="window">{"".join(lines)}{footer}</div>'


def candidates(expect):
    """候補の数を 5 件にしたときの窓"""
    rows = [(i, text, None) for i, text in enumerate(expect["candidates"], 1)]
    return window(rows, expect["selected"], f'候補 {expect["selected"] + 1}/{expect["count"]}')


def predictions(expect):
    start = expect["prediction_start"]
    return window([(None, text, "Tab" if i == start else None) for i, text in enumerate(expect["candidates"])])


def keys(text, wrong="", *names):
    """打ったキー。wrong は、打ち間違えたところ"""
    shown = html.escape(text)
    if wrong:
        at = shown.rindex(wrong)
        shown = f"{shown[:at]}<em>{wrong}</em>{shown[at + len(wrong):]}"
    shown = f"<span>{shown}</span>" if shown else ""
    return f'<div class="keys">{shown}{"".join(f"<kbd>{name}</kbd>" for name in names)}</div>'


def note(*parts):
    return f'<div class="note">{"".join(parts)}</div>'


def typed(step):
    return re.sub(r"<[a-z]+>", "", step["keys"])


def body(name, scene):
    steps = scene["steps"]
    expect = steps[0]["expect"] if steps else {}
    if name == "hero":
        first, second, third = steps
        title = lambda number, text: f'<div class="title"><b>{number}</b>{text}</div>'
        frames = [
            title(1, "急いで打つ") + keys(typed(first), "se") + composing(first["expect"]) + note("s と e が逆でも、直して変換"),
            title(2, "候補を選ぶ") + keys("", "", "Space") + composing(second["expect"]) + candidates(second["expect"]),
            title(3, "確定する") + keys("", "", "Enter") + committed(third["expect"]) + note("選んだ言葉は、次から先に出る"),
        ]
        return "".join(f'<div class="scene">{frame}</div>' for frame in frames)
    if name == "typo":
        return keys(typed(steps[0]), "ms") + composing(expect) + note("a が抜けても、前後の言葉から直す")
    if name == "english":
        return keys(typed(steps[0])) + committed(expect) + note("切り替えのキーは、押さなくてよい")
    if name == "live":
        return keys(typed(steps[0])) + composing(expect) + predictions(expect)
    if name == "notice":
        suggestion = expect["marks"][0]["suggestion"]["text"]
        return keys(typed(steps[0])) + composing(expect) + window([(None, f"もしかして\u3000{suggestion}", "Tab")]) + note("迷った所だけを、手が止まったときに知らせる")
    if name == "packs":
        without, name = steps[1]["expect"]["committed"], expect["committed"]
        new = "".join(f"<em>{c}</em>" if c not in without else c for c in name)
        return keys(typed(steps[0]), "", "Space", "Enter") + (
            f'<div class="compare">パックなし<div class="text old">{without}</div>固有名詞パック<div class="text">{new}</div></div>')
    return keys("", "", "Ctrl", "Alt", "H") + '<div class="text"><i class="caret"></i></div>' + window([(None, "聞いています", None)]) + note("話した言葉を、PC の中だけで文字にする")


def page(name, scene, theme):
    width, height = SIZES[name]
    title = f"<h2>{scene['title']}</h2>" if "title" in scene else ""
    faces = "".join(
        f"@font-face {{ font-family: '{family}'; font-weight: {weight}; src: url('{(FONTS / file).as_uri()}'); }}\n"
        for family, weight, file in [
            *(("IBM Plex Sans JP", w, f"ibm-plex-sans-jp/files/ibm-plex-sans-jp-japanese-{w}-normal.woff2") for w in (400, 500, 700)),
            *(("IBM Plex Sans", w, f"ibm-plex-sans/files/ibm-plex-sans-latin-{w}-normal.woff2") for w in (400, 500, 700)),
            *(("IBM Plex Mono", w, f"ibm-plex-mono/files/ibm-plex-mono-latin-{w}-normal.woff2") for w in (400, 700)),
        ]
        if (FONTS / file).exists() or sys.exit(f"フォントがありません(web/ で bun install): {file}")
    )
    return (
        f'<!doctype html><html lang="ja" data-theme="{theme}"><meta charset="utf-8"><style>{faces}{palette()}\n{read(HERE / "page.css")}</style>'
        f'<body style="--width:{width}px;--height:{height}px"><div class="board {name}">{title}{body(name, scene)}</div></body></html>'
    )


def browser():
    names = ("google-chrome", "chromium", "chrome", "msedge")
    paths = [r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
             "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
    found = next((path for path in (*map(shutil.which, names), *paths) if path and os.path.exists(path)), None)
    return found or sys.exit("Chrome か Edge がありません")


def shoot():
    scenes, chrome = json.loads(read(HERE / "scenes.json")), browser()
    OUTPUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as directory:

        def one(job):
            name, theme = job
            source, picture = Path(directory, f"{name}-{theme}.html"), OUTPUT / f"{name}-{theme}.png"
            source.write_text(page(name, scenes[name], theme), encoding="utf-8")
            picture.unlink(missing_ok=True)
            width, height = SIZES[name]
            subprocess.run(
                [chrome, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", f"--user-data-dir={directory}/{threading.get_ident()}",
                 "--force-device-scale-factor=2", "--default-background-color=00000000", f"--window-size={width},{height}",
                 "--virtual-time-budget=3000", f"--screenshot={picture}", source.as_uri()],
                check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
            print(f"{picture.name} {picture.stat().st_size // 1024} KB")

        with ThreadPoolExecutor(4) as pool:
            list(pool.map(one, [(name, theme) for name in scenes for theme in ("light", "dark")]))
    RECORD.write_text(recorded(), encoding="utf-8", newline="\n")


def check():
    before, now = set(read(RECORD).splitlines()), set(recorded().splitlines())
    changed = sorted({line.split("  ", 1)[1] for line in before ^ now})
    if changed:
        sys.exit("README の画像が古くなっています。python3 scripts/docs/readme/shoot.py で作り直してください。変わったもの:\n- " + "\n- ".join(changed))
    print("README の画像: OK")


if __name__ == "__main__":
    check() if "--check" in sys.argv[1:] else shoot()

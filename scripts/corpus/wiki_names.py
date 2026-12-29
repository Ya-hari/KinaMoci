#!/usr/bin/env python3
"""Wikipedia のコーパスから、固有名詞の一覧(読み・表記・種類・出た回数)を作る。説明は docs/dev/wiki-names.md。

使い方(順に動かす。どれも、途中で止めても、同じ命令で続きから始まる):
  wiki_names.py titles <ダンプ(json.gz)>   記事の題・よみ・種類を取り出す
  wiki_names.py count [--jobs N]            コーパスの文を Sudachi で区切って、数える
  wiki_names.py report                      今の辞書と比べて、一覧と、区切りごとの数を出す

できるものは、どれも Wikipedia 由来(CC BY-SA 4.0)。リポジトリには入れない。
"""

import argparse
import collections
import concurrent.futures
import math
import multiprocessing
import os
import re
import resource
import statistics
import subprocess
import sys
import threading
import time
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHUNK = 64_000_000  # 1 つの塊の大きさ(バイト)
MAX_TOKENS = 8  # 題を、つながった何語までで探すか
MAX_TITLE = 20
KINDS = [  # 記事の分類から決める種類(上から順に見る)
    ("人名", r"年生$|年没$|存命人物|^生年"),
    ("作品名", r"漫画|アニメ|映画|小説|アルバム|楽曲|シングル|ゲーム|テレビドラマ|番組|作品|架空の|登場人物"),
    ("組織名", r"企業|会社|団体|法人|大学|学校|政党|クラブ|省庁|機関|銀行|病院|組織|グループ"),
    ("地名・施設", r"市町村|自治体|地理|地名|地域|駅|河川|の川|の山|の島|の湖|道路|の城|公園|神社|の寺|建築物|の町|の村|の区"),
]
KINDS = [(name, re.compile(pattern)) for name, pattern in KINDS]


def hiragana(text: str) -> str:
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヴ" else c for c in text)


# ---- 記事の題

def clean_title(title: str) -> str:
    """曖昧さをなくすかっこを取る。語として使わない題は空にする。"""
    title = re.sub(r"\s*[(（][^()（）]*[)）]$", "", title).replace(" ", "").replace("\u3000", "")
    if not 2 <= len(title) <= MAX_TITLE or title.endswith("一覧") or re.search(r"[A-Za-zＡ-Ｚａ-ｚ\t]", title):
        return ""
    if re.fullmatch(r"[\d年月日世紀のー・]+", title) or not re.search(r"[ぁ-んァ-ヶ一-鿿々]", title):
        return ""
    return title


def reading_pattern(title: str) -> "re.Pattern":
    """題のかなの部分は、よみにもその順で出てくるはず。漢字などは、1 字以上の何か。"""
    out, other = [], False
    for c in hiragana(title):
        if "ぁ" <= c <= "ん" or c in "ゔー":
            out.append({"は": "[はわ]", "へ": "[へえ]", "を": "[をお]"}.get(c, c))
            other = False
        elif c in "・=＝":
            other = False
        elif not other:
            out.append(".+?")
            other = True
    return re.compile("".join(out))


def title_reading(title: str, opening: str) -> str:
    """冒頭の「題(よみ、…)」のよみ。かなだけの題は、題そのもの。見つからない・題と合わないなら空。"""
    plain = re.sub(r"[・=＝]", "", hiragana(title))
    if re.fullmatch(r"[ぁ-んゔー]+", plain):
        return plain
    head = re.sub(r"[\s『』「」]", "", opening[:400])
    at = head.find(title)
    while at >= 0:
        rest = head[at + len(title):]
        if rest[:1] in ("（", "("):
            inner = re.split(r"[）)]", rest[1:], maxsplit=1)[0]
            pattern = reading_pattern(title)
            for part in re.split(r"[、,，;；/／:：]", inner)[:3]:
                part = re.sub(r"[・=＝]", "", hiragana(part))
                if re.fullmatch(r"[ぁ-んゔー]{2,}", part) and pattern.fullmatch(part):
                    return part
            return ""
        at = head.find(title, at + 1)
    return ""


def titles_part(out: Path) -> None:
    import json

    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for line in sys.stdin.buffer:
            if line.startswith(b'{"index"'):
                continue
            doc = json.loads(line)
            if doc.get("namespace") != 0:
                continue
            title = clean_title(doc["title"])
            if not title:
                continue
            categories = doc.get("category") or []
            kind = next((name for name, p in KINDS if any(p.search(c) for c in categories)), "そのほか")
            reading = title_reading(title, doc.get("opening_text") or doc.get("text") or "")
            f.write(f"{title}\t{reading}\t{kind}\t{doc.get('incoming_links') or 0}\t{doc.get('page_id')}\n")


def titles(args) -> None:
    done = args.out / "titles.tsv"
    if done.exists():
        print(f"{done.name} は、もうある")
        return
    parts = args.out / "titles-parts"
    parts.mkdir(parents=True, exist_ok=True)
    # ダンプは「番号の行」と「記事の行」が交互なので、奇数の本数に分ける(偶数だと、片方に記事が集まる)
    jobs = args.jobs | 1
    filter_command = f"{sys.executable} {__file__} --out {args.out} titles-part {parts}/$FILE"
    with subprocess.Popen(["zcat", str(args.dump)], stdout=subprocess.PIPE) as zcat:
        subprocess.run(["split", "-n", f"r/{jobs}", "--filter", filter_command, "-", "t"], stdin=zcat.stdout, check=True)
    if zcat.returncode != 0:
        sys.exit("ダンプを最後まで読めませんでした")
    # 同じ題(曖昧さをなくすかっこの前が同じ記事)は、リンクの多いものを使う。よみは、ある方を残す
    best: dict = {}
    articles = 0
    for path in sorted(parts.iterdir()):
        for line in open(path, encoding="utf-8"):
            title, reading, kind, links, _ = line.rstrip("\n").split("\t")
            articles += 1
            new, old = (int(links), reading, kind), best.get(title)
            if old is None:
                best[title] = new
            else:
                top, other = (new, old) if new[0] > old[0] else (old, new)
                best[title] = (top[0], top[1] or other[1], top[2])
    with open(done.with_suffix(".part"), "w", encoding="utf-8", newline="\n") as f:
        for title in sorted(best):
            links, reading, kind = best[title]
            f.write(f"{title}\t{reading}\t{kind}\t{links}\n")
    done.with_suffix(".part").replace(done)
    print(f"使える題 {articles} 記事 → {len(best)} 語(よみあり {sum(1 for v in best.values() if v[1])})")


# 成人向けの出演者の分類。当たった分類は adult.tsv の 2 列目に書くので、増やすときは目で見る
ADULT = re.compile(r"AV女優|AV男優|ポルノ女優|ポルノ男優|ポルノ俳優|アダルトモデル|ストリッパー|アダルトビデオ(関連)?の?人物")


def adult_part(out: Path) -> None:
    """標準入力の記事から、成人向けの出演者の項目の題と、当たった分類を書き出す。"""
    import json

    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for line in sys.stdin:
            if '"category"' not in line:
                continue
            doc = json.loads(line)
            title = doc.get("namespace") == 0 and clean_title(doc["title"])
            found = [c for c in doc.get("category") or [] if ADULT.search(c)]
            if title and found:
                f.write(f"{title}\t{','.join(found)}\n")


def adult(args) -> None:
    parts = args.out / "adult-parts"
    parts.mkdir(parents=True, exist_ok=True)
    filter_command = f"{sys.executable} {__file__} --out {args.out} adult-part {parts}/$FILE"
    with subprocess.Popen(["zcat", str(args.dump)], stdout=subprocess.PIPE) as zcat:
        subprocess.run(["split", "-n", f"r/{args.jobs | 1}", "--filter", filter_command, "-", "a"], stdin=zcat.stdout, check=True)
    if zcat.returncode != 0:
        sys.exit("ダンプを最後まで読めませんでした")
    lines = sorted({line for path in parts.iterdir() for line in open(path, encoding="utf-8")})
    (args.out / "adult.tsv").write_text("".join(lines), encoding="utf-8", newline="\n")
    print(f"成人向けの出演者の項目: {len(lines)}")


# ---- 数える

TITLES: set = set()
STARTS = ("名詞", "接頭", "形状", "動詞", "感動", "副詞", "連体")  # 題の始まりになれる語の品詞


def sentences(path: Path, start: int):
    """`start` バイト目のあとに始まる行から、`CHUNK` バイトの間に始まる行まで。取り置きの記事は除く。"""
    with open(path, "rb") as f:
        if start:
            f.seek(start - 1)
            f.readline()
        while f.tell() < start + CHUNK:
            line = f.readline()
            if not line:
                break
            fields = line.split(b"\t")
            if fields[1] == b"train":
                yield fields[2].rstrip(b"\n") + b"\n"


def count_chunk(job) -> tuple:
    path, start, out, sudachi, dic = job
    began = time.time()
    nouns: collections.Counter = collections.Counter()
    found: collections.Counter = collections.Counter()
    process = subprocess.Popen(
        [sudachi, "-a", "-m", "C", "--split-sentences", "no", "-l", dic],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    )

    def feed():
        with process.stdin as pipe:
            pipe.writelines(sentences(path, start))

    feeder = threading.Thread(target=feed)
    feeder.start()
    lines = 0
    surfaces: list = []
    starts: list = []  # 題の始まりになれる語か(名詞・接頭辞など)
    for raw in process.stdout:
        if raw == b"EOS\n":
            lines += 1
            i, n = 0, len(surfaces)
            while i < n:
                step = 1
                if starts[i]:
                    joined = "".join(surfaces[i:i + MAX_TOKENS])
                    ends, length = [], 0
                    for s in surfaces[i:i + MAX_TOKENS]:
                        length += len(s)
                        ends.append(length)
                    for k in range(len(ends) - 1, -1, -1):
                        if 2 <= ends[k] <= MAX_TITLE and joined[:ends[k]] in TITLES:
                            found[joined[:ends[k]]] += 1
                            step = k + 1
                            break
                i += step
            surfaces.clear()
            starts.clear()
            continue
        fields = raw.decode("utf-8").rstrip("\n").split("\t")
        surface, pos = fields[0], fields[1]
        surfaces.append(surface)
        starts.append(pos[:2] in STARTS)
        # 5 列目が -1 の語は、Sudachi の辞書にない(よみも推測)
        if pos.startswith("名詞") and fields[5] != "-1" and len(surface) >= 2:
            nouns[(surface, fields[4], pos)] += 1
    feeder.join()
    if process.wait() != 0:
        raise RuntimeError(f"Sudachi が失敗しました: {out.name}")
    part = out.with_suffix(".part")
    with open(part, "w", encoding="utf-8", newline="\n") as f:
        for (surface, reading, pos), n in nouns.items():
            f.write(f"n\t{surface}\t{hiragana(reading)}\t{','.join(pos.split(',')[1:4])}\t{n}\n")
        for title, n in found.items():
            f.write(f"t\t{title}\t{n}\n")
    part.replace(out)
    mine = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss // 1024
    child = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss // 1024
    return out.name, lines, time.time() - began, mine, child


def count(args) -> None:
    sudachi = os.environ.get("SUDACHI", str(Path.home() / "src/sudachi.rs/target/release/sudachi"))
    dic = os.environ.get("SUDACHI_DIC", str(Path.home() / "src/sudachi.rs/system.dic"))
    global STARTS
    if args.words:
        STARTS += ("形容", "接続", "代名")  # ふつうの言葉は、形容詞などからも始まる
    for line in open(args.words or args.out / "titles.tsv", encoding="utf-8"):
        TITLES.add(line.rstrip("\n").split("\t", 1)[0])
    chunks = args.out / "counts"
    chunks.mkdir(parents=True, exist_ok=True)
    jobs = []
    total = 0
    for path in sorted(args.sentences.glob("sentences-*.tsv")):
        for start in range(0, path.stat().st_size, CHUNK):
            total += 1
            out = chunks / f"{path.stem[-2:]}-{start // CHUNK:04}.tsv"
            if not out.exists():
                jobs.append((path, start, out, sudachi, dic))
    print(f"塊 {total}(残り {len(jobs)})、並列 {args.jobs}", flush=True)
    if args.limit:
        jobs = jobs[: args.limit]
    # 題の一覧は、fork で分け合う。塊ごとに作り直して、数えた分のメモリを返す
    with multiprocessing.get_context("fork").Pool(args.jobs, maxtasksperchild=1) as pool:
        for i, (name, lines, seconds, mine, child) in enumerate(pool.imap_unordered(count_chunk, jobs), 1):
            print(f"{i}/{len(jobs)} {name} {lines} 文 {seconds:.0f} 秒 メモリ {mine}+{child} MB", flush=True)


# ---- まとめ

# 種類ごとの、Mozc の品詞の名前(id.def の頭)
MOZC_POS = {
    "人名": "名詞,固有名詞,人名,一般",
    "姓": "名詞,固有名詞,人名,姓",
    "名": "名詞,固有名詞,人名,名",
    "地名": "名詞,固有名詞,地域,一般",
    "地名・施設": "名詞,固有名詞,地域,一般",
    "国名": "名詞,固有名詞,地域,国",
    "組織名": "名詞,固有名詞,組織",
}
SUDACHI_KIND = {
    "固有名詞,人名,一般": "人名",
    "固有名詞,人名,姓": "姓",
    "固有名詞,人名,名": "名",
    "固有名詞,地名,一般": "地名",
    "固有名詞,地名,国": "国名",
}
CUTS = [1, 2, 3, 5, 10, 20, 50, 100, 300, 1000]
GAP = 1500  # 回数から見たコストとの差が、これ以上なら「直すべき」


def merge_counts(out: Path) -> tuple:
    """塊ごとの数を足す。(表記, よみ) → {品詞: 数} と、題 → 数。"""
    nouns: dict = {}
    found: collections.Counter = collections.Counter()
    for path in sorted((out / "counts").glob("*.tsv")):
        for line in open(path, encoding="utf-8"):
            f = line.rstrip("\n").split("\t")
            if f[0] == "t":
                found[f[1]] += int(f[2])
            else:
                by_pos = nouns.setdefault((f[1], f[2]), {})
                pos = sys.intern(f[3])
                by_pos[pos] = by_pos.get(pos, 0) + int(f[4])
    return nouns, found


def mozc_costs(source: Path) -> dict:
    costs: dict = {}
    for path in sorted(source.glob("src/data/dictionary_oss/dictionary[0-9]*.txt")):
        for line in open(path, encoding="utf-8"):
            reading, _, _, cost, surface = line.rstrip("\n").split("\t")[:5]
            key = (surface, reading)
            costs[key] = min(costs.get(key, 1 << 20), int(cost))
    return costs


def sudachi_words(source: Path) -> set:
    """今の Sudachi のパックのもとになっている名詞の (表記, よみ)。"""
    import csv

    words = set()
    for name in ("small_lex.csv", "core_lex.csv"):
        with open(source / name, encoding="utf-8", newline="") as f:
            for row in csv.reader(f):
                if len(row) > 11 and row[5] == "名詞" and row[6] in ("普通名詞", "固有名詞"):
                    words.add((row[4], hiragana(row[11])))
    return words


def suspicion(surface: str, reading: str, known_readings: dict) -> str:
    """記事の題から拾った語の、使う前に疑うべき理由。なければ空。"""
    if surface in known_readings and reading not in known_readings[surface]:
        return "別のよみ"  # 「東海」という船の記事など。数は、ふつうのよみのものが混ざっている
    if re.search(r"\d|[〇一二三四五六七八九十百]+(年|月|日|回|人|つ)", surface):
        return "数字"
    if re.search(r"[ぁ-ん]$", surface):
        return "ひらがなで終わる"  # 「見て」「一緒に」のような、曲の名前と同じ言い回し
    return ""


def report(args) -> None:
    nouns, found = merge_counts(args.out)
    known_readings = collections.defaultdict(set)
    for surface, reading in nouns:
        known_readings[surface].add(reading)
    title_info = {}
    for line in open(args.out / "titles.tsv", encoding="utf-8"):
        title, reading, kind, links = line.rstrip("\n").split("\t")
        title_info[title] = (reading, kind)
    latin = re.compile(r"[A-Za-zＡ-Ｚａ-ｚ]")
    rows: dict = {}  # (表記, よみ) → [数, 種類, 出どころ]
    common: collections.Counter = collections.Counter()  # 普通の名詞としての数
    proper: collections.Counter = collections.Counter()
    for (surface, reading), by_pos in nouns.items():
        names = {pos: n for pos, n in by_pos.items() if pos.startswith("固有名詞")}
        common[surface] += sum(by_pos.values()) - sum(names.values())
        if not names:
            continue
        proper[surface] += sum(names.values())
        if latin.search(surface) or surface == reading or not re.fullmatch(r"[ぁ-んゔー]+", reading):
            continue
        kind = SUDACHI_KIND.get(max(names, key=names.get)) or title_info.get(surface, ("", ""))[1] or "種類なし"
        rows[(surface, reading)] = [sum(names.values()), "種類なし" if kind == "そのほか" else kind, "S"]
    unread: collections.Counter = collections.Counter()
    for title, n in found.items():
        reading, kind = title_info[title]
        # 普通の名詞と同じ表記の題(作品の名前の「りぼん」など)は、数が普通の名詞のものになるので、入れない
        if title == reading or common[title] > proper[title]:
            continue
        if not reading:
            unread["語"] += 1
            unread["回数"] += n
            continue
        row = rows.get((title, reading))
        if row is None:
            rows[(title, reading)] = [n, kind, "T"]
        else:
            row[2] = "ST"  # 数は、よみごとに分かれている Sudachi のもの

    mozc, sudachi = mozc_costs(args.mozc), sudachi_words(args.sudachi)
    # 出た回数から見た、ふつうのコスト: 両方にある固有名詞で、回数を 2 倍ごとに分けた、コストの中央値に、直線を当てる
    bins = collections.defaultdict(list)
    for key, (n, _, _) in rows.items():
        if key in mozc and n >= 16:
            bins[int(math.log2(n))].append(mozc[key])
    points = [(b + 0.5, statistics.median(v), len(v)) for b, v in bins.items() if len(v) >= 30]
    w = sum(p[2] for p in points)
    mx, my = sum(p[0] * p[2] for p in points) / w, sum(p[1] * p[2] for p in points) / w
    slope = sum(p[2] * (p[0] - mx) * (p[1] - my) for p in points) / sum(p[2] * (p[0] - mx) ** 2 for p in points)

    def expected(n: int) -> int:
        return round(min(max(my + slope * (math.log2(n) - mx), 1000), 12000))

    pos_ids = {}
    for line in open(args.mozc / "src/data/dictionary_oss/id.def", encoding="utf-8"):
        number, name = line.rstrip("\n").split(" ", 1)
        for kind, head in MOZC_POS.items():
            if name.startswith(head):
                pos_ids.setdefault(kind, number)
        if name.startswith("名詞,固有名詞,一般"):
            pos_ids.setdefault("", number)

    new, known = [], []
    for (surface, reading), (n, kind, source) in rows.items():
        cost = expected(n)
        doubt = suspicion(surface, reading, known_readings) if source == "T" else ""
        if (surface, reading) in mozc:
            known.append((n, surface, reading, kind, source, cost, "mozc", mozc[(surface, reading)], doubt))
        elif (surface, reading) in sudachi:
            known.append((n, surface, reading, kind, source, cost, "sudachi", "", doubt))
        else:
            new.append((n, surface, reading, kind, source, cost, doubt))
    order = lambda r: (-r[0], r[1], r[2])
    new.sort(key=order)
    known.sort(key=order)
    with open(args.out / "new.tsv", "w", encoding="utf-8", newline="\n") as f:
        f.write("# 回数\t表記\tよみ\t種類\t出どころ(S=Sudachi T=記事の題)\t回数から見たコスト\t疑う理由\n")
        f.writelines("\t".join(map(str, r)) + "\n" for r in new)
    with open(args.out / "known.tsv", "w", encoding="utf-8", newline="\n") as f:
        f.write("# 回数\t表記\tよみ\t種類\t出どころ\t回数から見たコスト\tある辞書\tMozc のコスト\t疑う理由\n")
        f.writelines("\t".join(map(str, r)) + "\n" for r in known)

    say = lambda text="": print(text, flush=True)
    say(f"固有名詞 {len(rows)} 語: 新しい語 {len(new)}、今の辞書にある語 {len(known)}")
    say(f"よみが分からず、入れなかった題 {unread['語']} 語(のべ {unread['回数']} 回)")
    say(f"回数から見たコスト = {my:.0f} + {slope:.0f} × (log2(回数) − {mx:.1f})")
    clean = [r for r in new if not r[6]]
    say("新しい語のうち、疑う印の付いた語: " + "、".join(f"{k} {n}" for k, n in collections.Counter(r[6] for r in new if r[6]).most_common()))
    say("\n新しい語(印のないもの)の、種類ごとの数(回数の区切りごと)")
    kinds = [k for k, _ in collections.Counter(r[3] for r in clean).most_common()]
    say("回数\t印つき\t計\t" + "\t".join(kinds))
    for cut in CUTS:
        c = collections.Counter(r[3] for r in clean if r[0] >= cut)
        say(f"{cut}\t{sum(r[0] >= cut for r in new) - sum(c.values())}\t{sum(c.values())}\t" + "\t".join(str(c[k]) for k in kinds))
    say(f"\n今の辞書にある語(出やすさ)。Mozc の語は、コストの差が {GAP} 以上のもの。よみを疑う語は除く")
    say("回数\tMozc にある\tもっと出やすく\tもっと出にくく\tSudachi だけにある(コストが品詞ごとに 1 つ)")
    for cut in CUTS:
        m = [r for r in known if r[0] >= cut and r[6] == "mozc" and r[8] != "別のよみ"]
        up, down = sum(r[7] - r[5] >= GAP for r in m), sum(r[5] - r[7] >= GAP for r in m)
        say(f"{cut}\t{len(m)}\t{up}\t{down}\t{sum(r[0] >= cut and r[6] == 'sudachi' for r in known)}")
    say("\n新しい語の大きさ(測るために作った .kmdic。今の辞書にある語は build-pack が除く)")
    say("回数\tTSV の語\t.kmdic の語\tTSV MB\t.kmdic MB\tzstd -19 MB")
    trial = args.out / "size"
    trial.mkdir(exist_ok=True)
    bases = [x for name in ("base-mozc", "sudachi", "zipcode") for x in ("--base", str(args.dictionaries / f"{name}.kmdic"))]

    def size(job) -> str:
        number, words, cut = job
        tsv, pack, written = (trial / f"{number}-{cut}{x}" for x in (".tsv", ".kmdic", ".written"))
        picked = [r for r in words if r[0] >= cut]
        with open(tsv, "w", encoding="utf-8", newline="\n") as f:
            for _, surface, reading, kind, _, cost, _ in picked:
                pos = pos_ids.get(kind, pos_ids[""])
                f.write(f"{reading}\t{pos}\t{pos}\t{cost}\t{surface}\n")
        subprocess.run(
            [str(args.dictool), "build-pack", str(tsv), "-o", str(pack), "--source", "wikipedia-ja", "--name", "size-check",
             "--sources", str(args.sources), "--connection", str(args.dictionaries / "mozc.kmcon"),
             "--write-tsv", str(written), *bases],
            check=True, stdout=subprocess.DEVNULL,
        )
        with open(written, encoding="utf-8") as f:
            kept = sum(not line.startswith("#") for line in f)
        packed = len(subprocess.run(["zstd", "-19", "-q", "-c", str(pack)], check=True, capture_output=True).stdout)
        line = f"{cut}\t{len(picked)}\t{kept}\t{tsv.stat().st_size / 1e6:.2f}\t{pack.stat().st_size / 1e6:.2f}\t{packed / 1e6:.2f}"
        for path in (tsv, pack, written):
            path.unlink()
        return line

    groups = [("全部", new), ("疑う印のないもの", clean), ("印がなく、種類が分かるもの", [r for r in clean if r[3] not in ("そのほか", "種類なし")])]
    jobs = [(i, words, cut) for i, (_, words) in enumerate(groups) for cut in CUTS if cut <= 100]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for (number, _, cut), line in zip(jobs, pool.map(size, jobs)):
            if cut == CUTS[0]:
                say(f"({groups[number][0]})")
            say(line)
    trial.rmdir()


def main() -> None:
    parser = argparse.ArgumentParser(description="Wikipedia のコーパスから、固有名詞の一覧を作る")
    parser.add_argument("--out", type=Path, default=ROOT / "work/corpus/wiki-names", help="出力先")
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("titles")
    p.add_argument("dump", type=Path)
    p.add_argument("--jobs", type=int, default=7)
    p = sub.add_parser("titles-part")
    p.add_argument("path", type=Path)
    p = sub.add_parser("adult")
    p.add_argument("dump", type=Path)
    p.add_argument("--jobs", type=int, default=7)
    p = sub.add_parser("adult-part")
    p.add_argument("path", type=Path)
    p = sub.add_parser("count")
    p.add_argument("--sentences", type=Path, default=ROOT / "work/corpus/wiki/sentences")
    p.add_argument("--jobs", type=int, default=1, help="並べて動かす数(1 つにつき、CPU 1.5 個ほど)")
    p.add_argument("--limit", type=int, default=0, help="この数の塊だけ動かす(測るとき)")
    p.add_argument("--words", type=Path, help="題の代わりに、この一覧(1 列目が表記)の語を数える(docs/dev/lexicon.md)")
    p = sub.add_parser("report")
    p.add_argument("--mozc", type=Path, default=ROOT / "work/sources/mozc")
    p.add_argument("--sudachi", type=Path, default=ROOT / "work/sources/sudachi")
    p.add_argument("--dictionaries", type=Path, default=ROOT / "build", help="今の辞書(.kmdic)と連接表のある所")
    p.add_argument("--dictool", type=Path, default=ROOT / "target/release/kinamoci-dictool")
    p.add_argument("--sources", type=Path, default=ROOT / "sources.toml")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    if args.command == "titles":
        titles(args)
    elif args.command == "titles-part":
        titles_part(args.path)
    elif args.command == "adult":
        adult(args)
    elif args.command == "adult-part":
        adult_part(args.path)
    elif args.command == "count":
        count(args)
    elif args.command == "report":
        report(args)


if __name__ == "__main__":
    main()

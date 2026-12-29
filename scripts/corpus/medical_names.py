#!/usr/bin/env python3
"""打ち間違いの直しで、別の名前に変えないように守る、薬と病名の一覧(data/medical/names.tsv)を作る。

使い方: python3 scripts/corpus/medical_names.py <元データのフォルダ> <Mozc> <Sudachi> <出力>

元データのフォルダ(取り方は scripts/fetch/medical.sh):
  ippan-*.xlsx     一般名処方マスタ(厚生労働省。公共データ利用規約 1.0)
  manbyo.csv       万病辞書(CC BY 4.0)。信頼度 A・B の語だけを使う(S は使わない)
  wikidata-*.tsv   Wikidata の、薬(drug)と病気(disease)の項目の日本語の名前(CC0 1.0)

よみは、次のどれかのときだけ使う: 名前がかなだけ、今の辞書(Mozc・Sudachi)にある、今の辞書の語を
つないだよみが 4 通りまで(万病辞書のよみと合うものがあれば、それ)。

出力の列: 種類(薬は d、病名は b)<TAB>よみをヘボン式で打つキー<TAB>表記(複数は | で区切る)
"""
import collections
import csv
import glob
import html
import os
import re
import sys
import zipfile

KANA = re.compile(r"^[ぁ-ゖー]+$")
JAPANESE = re.compile("[ぁ-んァ-ヴー一-鿿々]")
KATAKANA = re.compile("[ァ-ヴー]{3,}")
# 病名とみなす語の終わり(体の部位や、手術の名前を除く)
DISEASE = re.compile(
    "(病|症|炎|癌|がん|腫|腫瘍|症候群|瘤|梗塞|塞栓|血栓|狭窄|不全|麻痺|結核|感染|潰瘍|硬化|硬変|出血|貧血|血圧|血糖|血症|尿症"
    "|脈|熱|疹|疱|奇形|欠損|骨折|脱臼|ヘルニア|中毒|アレルギー|てんかん|喘息|肉腫|閉塞|結石|石|梅毒|インフルエンザ|障害|欠乏"
    "|亢進|低下|浮腫|水腫|気胸|血胸|胸水|腹水|黄疸|ポリープ|リンパ腫|難聴|失明|弱視|緑内障|白内障|卒中)$"
)
# 病名としては広すぎる語
GENERAL = set("宝石 石 障害 低下 動脈 静脈 山脈 熱 感染 出血 脈 発熱 平熱 中毒 亢進 炎 症 病 癌 がん".split())
ACID = "塩酸|硫酸|リン酸|臭化水素酸|メシル酸|フマル酸|マレイン酸|コハク酸|酒石酸|クエン酸|酢酸|硝酸|ベシル酸|トシル酸|安息香酸|パモ酸|プロピオン酸|吉草酸|酪酸|フランカルボン酸"
METAL = "ナトリウム|カルシウム|カリウム|マグネシウム"
# 塩・水和物など(`プラバスタチンナトリウム` の `ナトリウム`)
SALT_AFTER = re.compile(
    f"(?<=[ァ-ヴー])(?:(?:一|二|三)?(?:{METAL})|(?:一|二|三)?(?:{ACID})(?:エステル|水素)*塩?|(?:半|一|二|三|四|五|六|七)?水和物"
    "|(?:エタノール|酢酸)付加物|無水物|塩|エステル)+$"
)
SALT_BEFORE = re.compile(f"^(?:{ACID})(?=[ァ-ヴー])")

ROMAJI = {}
for row, keys in {
    "あいうえお": "a i u e o", "かきくけこ": "ka ki ku ke ko", "がぎぐげご": "ga gi gu ge go",
    "さしすせそ": "sa shi su se so", "ざじずぜぞ": "za ji zu ze zo", "たちつてと": "ta chi tsu te to",
    "だぢづでど": "da di du de do", "なにぬねの": "na ni nu ne no", "はひふへほ": "ha hi fu he ho",
    "ばびぶべぼ": "ba bi bu be bo", "ぱぴぷぺぽ": "pa pi pu pe po", "まみむめも": "ma mi mu me mo",
    "やゆよ": "ya yu yo", "らりるれろ": "ra ri ru re ro", "わゐゑを": "wa wi we wo", "ぁぃぅぇぉ": "la li lu le lo",
    "ゃゅょゎ": "lya lyu lyo lwa", "ーゔ": "- vu",
}.items():
    ROMAJI.update(zip(row, keys.split()))
for kana, key in {
    "き": "ky", "ぎ": "gy", "し": "sh", "じ": "j", "ち": "ch", "ぢ": "dy", "に": "ny", "ひ": "hy", "び": "by", "ぴ": "py", "み": "my", "り": "ry",
}.items():
    ROMAJI.update({kana + small: key + vowel for small, vowel in zip("ゃゅょ", "auo")})
ROMAJI.update({
    "しぇ": "she", "じぇ": "je", "ちぇ": "che", "ふぁ": "fa", "ふぃ": "fi", "ふぇ": "fe", "ふぉ": "fo", "ふゅ": "fyu",
    "てぃ": "thi", "でぃ": "dhi", "てゅ": "thu", "でゅ": "dhu", "とぅ": "twu", "どぅ": "dwu", "うぃ": "wi", "うぇ": "we", "うぉ": "who",
    "つぁ": "tsa", "つぃ": "tsi", "つぇ": "tse", "つぉ": "tso", "いぇ": "ye", "くぁ": "qa", "くぉ": "qo",
    "ゔぁ": "va", "ゔぃ": "vi", "ゔぇ": "ve", "ゔぉ": "vo",
})


def romaji(reading):
    """よみを、ヘボン式で打つキーにする。打てない字があれば None。"""
    out, i, double = "", 0, False
    while i < len(reading):
        if reading[i] == "っ":
            double, i = True, i + 1
            continue
        if reading[i] == "ん":
            after = reading[i + 1 : i + 2]
            key, step = ("n" if after and after not in "あいうえおなにぬねのやゆよん" else "nn"), 1
        else:
            step = 2 if reading[i : i + 2] in ROMAJI else 1
            key = ROMAJI.get(reading[i : i + step])
        if key is None:
            return None
        out += key[0] + key if double else key
        double, i = False, i + step
    return None if double else out


def hiragana(text):
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in text)


def fullwidth(text):
    return "".join(chr(ord(c) + 0xFEE0) if "!" <= c <= "~" else c for c in text)


def base_words(mozc, sudachi):
    """今の辞書の、表記 → よみの集まり。"""
    words = collections.defaultdict(set)
    for path in glob.glob(mozc + "/**/dictionary0*.txt", recursive=True):
        for line in open(path, encoding="utf-8"):
            c = line.rstrip("\n").split("\t")
            if len(c) >= 5:
                words[fullwidth(c[4])].add(c[0])
    for name in ("small_lex.csv", "core_lex.csv"):
        for c in csv.reader(open(os.path.join(sudachi, name), encoding="utf-8")):
            for surface in (c[0], c[4]):
                words[fullwidth(surface)].add(hiragana(c[11]))
    if len(words) < 500_000:
        sys.exit("Mozc か Sudachi の辞書が読めていません")
    return words


def sheet_rows(path):
    """xlsx の行(列の名前 → 値)。"""
    with zipfile.ZipFile(path) as z:
        text = re.sub(r"<rPh.*?</rPh>", "", z.read("xl/sharedStrings.xml").decode(), flags=re.S)
        strings = [html.unescape("".join(re.findall(r"<t[^>]*>(.*?)</t>", s, re.S))) for s in re.findall(r"<si>(.*?)</si>", text, re.S)]
        for name in sorted(z.namelist()):
            if not name.startswith("xl/worksheets/sheet"):
                continue
            for row in re.findall(r"<row[^>]*>(.*?)</row>", z.read(name).decode(), re.S):
                cells = {}
                for attrs, body in re.findall(r"<c ([^>]*?)(?:/>|>(.*?)</c>)", row, re.S):
                    value = re.search(r"<v>(.*?)</v>", body or "", re.S)
                    if value:
                        column = re.search(r'r="([A-Z]+)', attrs).group(1)
                        cells[column] = strings[int(value.group(1))] if 't="s"' in attrs else value.group(1)
                yield cells


def wikidata(folder, kind):
    names = set()
    for line in open(f"{folder}/wikidata-{kind}.tsv", encoding="utf-8"):
        found = re.search(r'"([^"]+)"@ja', line)
        if found:
            names.add(fullwidth(re.sub(r"\s*[(（].*?[)）]$", "", found.group(1).strip())))
    return names


def main():
    folder, mozc, sudachi, output = sys.argv[1:]
    base = base_words(mozc, sudachi)

    manbyo = {}
    with open(folder + "/manbyo.csv", encoding="utf-8-sig", errors="replace") as f:
        for i, row in enumerate(csv.reader(f)):
            if i and len(row) > 4 and row[4] in ("A", "B"):
                manbyo[fullwidth(row[0])] = hiragana(row[1])

    general = set()
    for path in glob.glob(folder + "/ippan-*.xlsx"):
        for row in sheet_rows(path):
            name = row.get("D", "")
            if row.get("A") is None or name in ("", "成分名"):
                continue
            general.update(fullwidth(part) for part in re.split("[・,，、]", re.sub("（.*?）|(配合剤|配合)$", "", name)) if len(part) > 1)
    if len(general) < 300 or len(manbyo) < 3000:
        sys.exit("一般名処方マスタか万病辞書が読めていません")

    drugs = general | wikidata(folder, "drug")
    drugs |= {SALT_AFTER.sub("", n) for n in drugs} | {SALT_BEFORE.sub("", n) for n in drugs}
    drugs |= {SALT_BEFORE.sub("", SALT_AFTER.sub("", n)) for n in drugs}
    diseases = set(manbyo) | wikidata(folder, "disease")
    diseases |= {n[:-1] for n in diseases if n.endswith("症") and n[:-1] in base}

    # 1 字では、よみがいくつもある字(病: やまい)なので、薬と病名での読み方に決める
    single = dict(zip(
        "症炎癌薬剤病腫群型性痛熱斑疹膜骨筋腱管腺節液圧値率核体部科師酸塩瘤脈０１２３４５６７８９",
        "しょう えん がん やく ざい びょう しゅ ぐん がた せい つう ねつ はん しん まく こつ きん けん かん せん せつ えき あつ ち りつ かく たい ぶ か し さん えん りゅう みゃく"
        " ぜろ いち に さん よん ご ろく なな はち きゅう".split(),
    ))

    def joined(name):
        """今の辞書の語をつないだよみ。かなの部分はそのまま。使う漢字の語が、一番少ないつなぎ方だけ。"""
        best = {0: (0, {""})}
        for at in range(len(name)):
            if at not in best:
                continue
            count, heads = best[at]
            for end in range(at + 1, len(name) + 1):
                word = name[at:end]
                kana = hiragana(word)
                if KANA.match(kana):
                    cost, tails = 0, [kana]
                elif word in single:
                    cost, tails = 1, [single[word]]
                elif len(word) >= 2 and not re.search("[０-９]", word):
                    cost, tails = 1, base.get(word, ())
                else:
                    continue
                if not tails:
                    continue
                found = {h + t for h in heads for t in tails}
                old = best.get(end)
                if old is None or count + cost < old[0]:
                    best[end] = (count + cost, found)
                elif count + cost == old[0]:
                    old[1].update(found)
        return best.get(len(name), (0, set()))[1]

    def readings(name):
        plain = re.sub("[・＝=]", "", name)
        if KANA.match(hiragana(plain)):
            return {hiragana(plain)}
        known = base.get(name) or base.get(plain) or set()
        found = known or joined(plain)
        if manbyo.get(name) in found:
            return {manbyo[name]}
        return found if known or len(found) <= 4 else set()

    rows = collections.defaultdict(lambda: [set(), set()])
    skipped = collections.Counter()
    for kind, names in (("d", drugs), ("b", diseases)):
        for name in names:
            if not JAPANESE.search(name) or re.search("[　 ,，;；/／|]", name) or not 2 <= len(name) <= 20 or name in GENERAL:
                continue
            if not (KATAKANA.search(name) if kind == "d" else DISEASE.search(name)):
                continue
            found = [y for y in readings(name) if KANA.match(y) and romaji(y) and len(y) >= (4 if kind == "d" else 2)]
            skipped[kind] += not found
            for y in found:
                rows[romaji(y)][0].add(kind)
                rows[romaji(y)][1].add(name)
    with open(output, "w", encoding="utf-8", newline="\n") as f:
        f.write("# 打ち間違いの直しで、黙って別の名前に変えない、薬と病名。scripts/corpus/medical_names.py が作る(手で直さない)\n")
        f.write("# 出典とライセンスは THIRD-PARTY-NOTICES.md。種類(d は薬、b は病名)、ヘボン式で打つキー、表記\n")
        for key, (kinds, names) in sorted(rows.items()):
            # 薬でもあるものは、薬として守る
            f.write("\t".join(["d" if "d" in kinds else "b", key, "|".join(sorted(names))]) + "\n")
    print("よみ", len(rows), collections.Counter("d" if "d" in k else "b" for k, _ in rows.values()), "よみが決まらず外した", dict(skipped))


if __name__ == "__main__":
    main()

//! 語彙の穴の測定(`--coverage`)。
//!
//! テストセットの正解(読み → 表記)を、辞書の語だけでつなげて作れるかを調べる。作れなければ、足りない部分
//! (「穴」)を取り出して、種類ごとに数える。**どの辞書パックを作ると効くか**を、作る前に知るためのもの。
//!
//! 1 問は、次の 3 つのどれかになる。
//! - **辞書だけで作れる:** 読みを区切って、それぞれを辞書の (読み, 表記) で置くと、正解になる
//! - **かな書きを使えば作れる:** 辞書にない部分が、読みそのままのひらがなだけ(送り仮名や助詞を、ひらがなのまま
//!   出す場合など)。変換の候補には、読みのひらがながいつも入るので、辞書になくても選べる。カタカナ語は、辞書に
//!   なければ 1 位には出せないので、かな書きとは数えず、穴にする
//! - **穴がある:** それ以外。辞書にない (読み, 表記) が必要
//!
//! 「辞書だけで作れる」のに 1 位が違う問題は、辞書の不足ではなく、並び順(コストや連接)の問題。穴がある問題は、
//! 辞書(パック)を足して直せる可能性がある。この 2 つを分けて見るのが目的。
//!
//! `--oov` では、コーパスの全体について測る。`kinamoci-corpus realign` が書く「辞書になかった語」の一覧(`oov-NN.tsv`)を、
//! 辞書の中身と照らして、種類(読み・表記・語そのものが足りない)と字種で数える。評価セットは「すべての語が辞書の語の文」
//! から選ぶなどの偏りがあって、穴が少なく見えるので、パックを選ぶときは、こちらの数字を使う。
//!
//! 穴の取り出し方: 読みと正解を、辞書の語・かな書き・「穴」の 3 種類の部品に区切る動的計画法で、穴の文字数が
//! 最も少なく、穴の数が最も少ない区切りを選ぶ。となり合う穴は 1 つにまとめる。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use kinamoci_dict::{Dictionary, kana};
use serde::Serialize;

/// 穴の 1 か所の最大の長さ(読み・正解のそれぞれの文字数)。これより長い穴は、いくつかに分けて数える
const MAX_GAP: usize = 16;

/// 1 問の分類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// 辞書だけで作れる
    Covered,
    /// かな書き(読みのひらがな・カタカナ)を使えば作れる
    Free,
    /// 穴がある
    Hole,
}

/// 穴の 1 か所(読みと、それに当たる正解の部分)。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Gap {
    pub reading: String,
    pub surface: String,
}

/// 1 問の分析結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    pub kind: Kind,
    /// 穴(`kind` が `Hole` のときだけ入る)
    pub gaps: Vec<Gap>,
    /// かな書きにした部分(辞書にない、読みそのままのひらがな。`Free` と、かな書きを含む `Hole` で入る)
    pub kana: Vec<String>,
}

/// 穴の種類(辞書に何があるか)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GapClass {
    /// 読みは辞書にあるが、その表記がない(例: 読み「きょう」に「凶」がない)
    KnownReading,
    /// 表記は辞書にあるが、その読みがない(読みの補強が効く)
    KnownSurface,
    /// 読みも表記もない(語そのものが足りない。パックで足す)
    Unknown,
}

impl GapClass {
    pub fn label(self) -> &'static str {
        match self {
            GapClass::KnownReading => "表記が足りない(読みは辞書にある)",
            GapClass::KnownSurface => "読みが足りない(表記は辞書にある)",
            GapClass::Unknown => "語そのものが足りない",
        }
    }
}

/// 穴の表記の字種。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Script {
    Kanji,
    Alnum,
    Katakana,
    Hiragana,
    Other,
}

impl Script {
    pub fn label(self) -> &'static str {
        match self {
            Script::Kanji => "漢字を含む",
            Script::Alnum => "英数字を含む(漢字なし)",
            Script::Katakana => "カタカナ",
            Script::Hiragana => "ひらがな",
            Script::Other => "その他",
        }
    }
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '々' | '〆' | 'ヶ')
}

/// 表記の字種を決める。
pub fn script_of(surface: &str) -> Script {
    if surface.chars().any(is_kanji) {
        Script::Kanji
    } else if surface
        .chars()
        .any(|c| c.is_ascii_alphanumeric() || ('Ａ'..='ｚ').contains(&c))
    {
        Script::Alnum
    } else if !surface.is_empty()
        && surface
            .chars()
            .all(|c| ('ァ'..='ヺ').contains(&c) || matches!(c, 'ー' | '・'))
    {
        Script::Katakana
    } else if !surface.is_empty()
        && surface
            .chars()
            .all(|c| ('ぁ'..='ゖ').contains(&c) || c == 'ー')
    {
        Script::Hiragana
    } else {
        Script::Other
    }
}

/// 辞書の中身を調べるための索引。
pub struct Index<'a> {
    dicts: &'a [Dictionary],
    /// 辞書にあるすべての表記(読みは問わない)
    surfaces: HashSet<&'a str>,
}

impl<'a> Index<'a> {
    pub fn new(dicts: &'a [Dictionary]) -> Index<'a> {
        let mut surfaces = HashSet::new();
        for dict in dicts {
            // グループ番号は、0 から順に、読みの種類の数だけある
            for group in 0..dict.group_count() as u32 {
                for entry in dict.entries(group) {
                    surfaces.insert(entry.surface);
                }
            }
        }
        Index { dicts, surfaces }
    }

    /// 読みにぴったり一致する語が、どれかの辞書にあるか。
    fn has_reading(&self, reading: &str) -> bool {
        self.dicts.iter().any(|d| !d.lookup(reading).is_empty())
    }

    fn has_surface(&self, surface: &str) -> bool {
        self.surfaces.contains(surface)
    }

    /// 穴の種類を決める。
    pub fn classify(&self, gap: &Gap) -> GapClass {
        if self.has_reading(&gap.reading) {
            GapClass::KnownReading
        } else if self.has_surface(&gap.surface) {
            GapClass::KnownSurface
        } else {
            GapClass::Unknown
        }
    }

    /// `reading` の各位置から始まる辞書の語。`result[i]` は、(読みの長さ(文字数), 表記)の一覧。
    fn pieces(&self, reading: &[char]) -> Vec<Vec<(usize, &'a str)>> {
        // トライの符号にできない文字(漢字など)は 0 にする。0 はどの語にも一致しない
        let codes: Vec<u8> = reading
            .iter()
            .map(|&c| kana::code_of(c).unwrap_or(0))
            .collect();
        (0..reading.len())
            .map(|i| {
                let mut found = Vec::new();
                if codes[i] == 0 {
                    return found;
                }
                for dict in self.dicts {
                    for (len, group) in dict.trie().common_prefix(&codes[i..]) {
                        for entry in dict.entries(group) {
                            found.push((len, entry.surface));
                        }
                    }
                }
                found
            })
            .collect()
    }
}

/// 部品の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Dict,
    Free,
    Gap,
}

/// (穴の文字数, 穴の数, かな書きの文字数)。小さいほどよい。
type Cost = (u32, u32, u32);

/// 動的計画法で、読みと正解を区切る。`allow_free`・`allow_gap` で、使える部品を決める。
/// 作れなければ `None`。作れたら、(部品の並び: (読みの長さ, 正解の長さ, 種類))。
fn solve(
    reading: &[char],
    expected: &[char],
    pieces: &[Vec<(usize, &str)>],
    allow_free: bool,
    allow_gap: bool,
) -> Option<Vec<(usize, usize, Part)>> {
    let (n, m) = (reading.len(), expected.len());
    // best[i][j]: 読みの i 文字目・正解の j 文字目まで進んだときの、最小のコストと、そこへ来た道
    type Cell = Option<(Cost, usize, usize, Part)>;
    let mut best: Vec<Vec<Cell>> = vec![vec![None; m + 1]; n + 1];
    best[0][0] = Some(((0, 0, 0), 0, 0, Part::Dict));
    let relax = |best: &mut Vec<Vec<Cell>>,
                 from: (usize, usize),
                 to: (usize, usize),
                 add: Cost,
                 part: Part| {
        let Some((base, ..)) = best[from.0][from.1] else {
            return;
        };
        let cost = (base.0 + add.0, base.1 + add.1, base.2 + add.2);
        let better = match best[to.0][to.1] {
            Some((old, ..)) => cost < old,
            None => true,
        };
        if better {
            best[to.0][to.1] = Some((cost, from.0, from.1, part));
        }
    };

    for i in 0..n {
        for j in 0..=m {
            if best[i][j].is_none() {
                continue;
            }
            // 辞書の語
            for &(len, surface) in &pieces[i] {
                let s: Vec<char> = surface.chars().collect();
                if j + s.len() <= m && expected[j..j + s.len()] == s[..] {
                    relax(
                        &mut best,
                        (i, j),
                        (i + len, j + s.len()),
                        (0, 0, 0),
                        Part::Dict,
                    );
                }
            }
            // かな書き(読みのままのひらがな)
            if allow_free {
                for k in 1..=(n - i).min(m - j) {
                    if expected[j..j + k] == reading[i..i + k] {
                        relax(
                            &mut best,
                            (i, j),
                            (i + k, j + k),
                            (0, 0, k as u32),
                            Part::Free,
                        );
                    }
                }
            }
            // 穴
            if allow_gap {
                for a in 1..=(n - i).min(MAX_GAP) {
                    for b in 1..=(m - j).min(MAX_GAP) {
                        relax(
                            &mut best,
                            (i, j),
                            (i + a, j + b),
                            (b as u32, 1, 0),
                            Part::Gap,
                        );
                    }
                }
            }
        }
    }

    best[n][m]?;
    // 道をたどって、部品の並びにする
    let mut parts = Vec::new();
    let (mut i, mut j) = (n, m);
    while (i, j) != (0, 0) {
        let (_, pi, pj, part) = best[i][j]?;
        parts.push((i - pi, j - pj, part));
        (i, j) = (pi, pj);
    }
    parts.reverse();
    Some(parts)
}

/// 1 問を分析する。
pub fn analyze(index: &Index<'_>, reading: &str, expected: &str) -> Analysis {
    let r: Vec<char> = reading.chars().collect();
    let e: Vec<char> = expected.chars().collect();
    if r.is_empty() || e.is_empty() {
        return Analysis {
            kind: Kind::Hole,
            gaps: vec![Gap {
                reading: reading.to_string(),
                surface: expected.to_string(),
            }],
            kana: Vec::new(),
        };
    }
    let pieces = index.pieces(&r);
    if solve(&r, &e, &pieces, false, false).is_some() {
        return Analysis {
            kind: Kind::Covered,
            gaps: Vec::new(),
            kana: Vec::new(),
        };
    }
    if let Some(parts) = solve(&r, &e, &pieces, true, false) {
        return Analysis {
            kind: Kind::Free,
            gaps: Vec::new(),
            kana: kana_parts(&parts, &e),
        };
    }
    let Some(parts) = solve(&r, &e, &pieces, true, true) else {
        // 長さの差が大きすぎて、区切れない(読みと正解が、まったく対応していない)。全体を 1 つの穴とする
        return Analysis {
            kind: Kind::Hole,
            gaps: vec![Gap {
                reading: reading.to_string(),
                surface: expected.to_string(),
            }],
            kana: Vec::new(),
        };
    };
    let parts_for_kana = parts.clone();
    // となり合う穴は、1 つにまとめる
    let mut gaps: Vec<Gap> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut previous_was_gap = false;
    for (rl, el, part) in parts {
        if part == Part::Gap {
            let reading_part: String = r[i..i + rl].iter().collect();
            let surface_part: String = e[j..j + el].iter().collect();
            match (previous_was_gap, gaps.last_mut()) {
                (true, Some(last)) => {
                    last.reading.push_str(&reading_part);
                    last.surface.push_str(&surface_part);
                }
                _ => gaps.push(Gap {
                    reading: reading_part,
                    surface: surface_part,
                }),
            }
        }
        previous_was_gap = part == Part::Gap;
        i += rl;
        j += el;
    }
    Analysis {
        kind: Kind::Hole,
        gaps,
        kana: kana_parts(&parts_for_kana, &e),
    }
}

/// 部品の並びから、かな書きにした部分(となり合うものはまとめる)を取り出す。
fn kana_parts(parts: &[(usize, usize, Part)], expected: &[char]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut j = 0;
    let mut previous_was_free = false;
    for &(_, el, part) in parts {
        if part == Part::Free {
            let piece: String = expected[j..j + el].iter().collect();
            match (previous_was_free, out.last_mut()) {
                (true, Some(last)) => last.push_str(&piece),
                _ => out.push(piece),
            }
        }
        previous_was_free = part == Part::Free;
        j += el;
    }
    out
}

/// ファイルごとの集計。
#[derive(Debug, Clone, Default, Serialize)]
pub struct FileCounts {
    pub cases: usize,
    /// 種類 → (問題の数, そのうち 1 位が正解の数)
    pub kinds: BTreeMap<Kind, (usize, usize)>,
}

/// 全体の集計。
#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub files: BTreeMap<String, FileCounts>,
    /// 穴の種類 × 字種 → 穴の数(のべ)
    pub gaps: BTreeMap<String, usize>,
    #[serde(skip)]
    pub top_gaps: HashMap<(Gap, GapClass), usize>,
    /// かな書きにした部分 → 回数(辞書にない、読みそのままのひらがな)
    #[serde(skip)]
    pub top_kana: HashMap<String, usize>,
    /// かな書きにした部分を含む問題の数
    pub kana_cases: usize,
}

/// 1 問分を足す。`file` は集計の単位の名前、`top1_ok` は 1 位が正解だったか。
pub fn add(
    summary: &mut Summary,
    index: &Index<'_>,
    file: &str,
    analysis: &Analysis,
    top1_ok: bool,
) {
    let counts = summary.files.entry(file.to_string()).or_default();
    counts.cases += 1;
    let slot = counts.kinds.entry(analysis.kind).or_default();
    slot.0 += 1;
    slot.1 += usize::from(top1_ok);
    if !analysis.kana.is_empty() {
        summary.kana_cases += 1;
    }
    for piece in &analysis.kana {
        *summary.top_kana.entry(piece.clone()).or_default() += 1;
    }
    for gap in &analysis.gaps {
        let class = index.classify(gap);
        let key = format!("{} / {}", class.label(), script_of(&gap.surface).label());
        *summary.gaps.entry(key).or_default() += 1;
        *summary.top_gaps.entry((gap.clone(), class)).or_default() += 1;
    }
}

fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        "   -  ".to_string()
    } else {
        format!("{:5.1}%", part as f64 * 100.0 / whole as f64)
    }
}

/// 表にして出す。`top` は、よく出る穴を何件出すか(0 なら出さない)。
pub fn render(summary: &Summary, top: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "語彙の穴の測定(1位は、その問題の 1 位が正解だった数)");
    let _ = writeln!(
        out,
        "{:<24} {:>6} | {:>14} | {:>16} | {:>14}",
        "ファイル", "問題数", "辞書だけで作れる", "かな書きで作れる", "穴がある"
    );
    let mut total = FileCounts::default();
    let mut rows: Vec<(&String, &FileCounts)> = summary.files.iter().collect();
    rows.sort_by(|a, b| a.0.cmp(b.0));
    let cell = |c: &FileCounts, kind: Kind| -> String {
        let (n, ok) = c.kinds.get(&kind).copied().unwrap_or((0, 0));
        format!("{n:>5} (1位 {})", percent(ok, n))
    };
    for (name, counts) in &rows {
        let _ = writeln!(
            out,
            "{:<24} {:>6} | {:>14} | {:>16} | {:>14}",
            name,
            counts.cases,
            cell(counts, Kind::Covered),
            cell(counts, Kind::Free),
            cell(counts, Kind::Hole)
        );
        total.cases += counts.cases;
        for (kind, (n, ok)) in &counts.kinds {
            let slot = total.kinds.entry(*kind).or_default();
            slot.0 += n;
            slot.1 += ok;
        }
    }
    let _ = writeln!(
        out,
        "{:<24} {:>6} | {:>14} | {:>16} | {:>14}",
        "全体",
        total.cases,
        cell(&total, Kind::Covered),
        cell(&total, Kind::Free),
        cell(&total, Kind::Hole)
    );

    // 1 位が不正解の問題のうち、穴がある(辞書を足して直せるかもしれない)ものの割合
    let wrong = |kind: Kind| {
        let (n, ok) = total.kinds.get(&kind).copied().unwrap_or((0, 0));
        n - ok
    };
    let wrong_total = wrong(Kind::Covered) + wrong(Kind::Free) + wrong(Kind::Hole);
    let _ = writeln!(
        out,
        "\n1位が違った {wrong_total} 問のうち: 穴がある {}({})、辞書だけで作れる {}({})、かな書きで作れる {}({})",
        wrong(Kind::Hole),
        percent(wrong(Kind::Hole), wrong_total).trim(),
        wrong(Kind::Covered),
        percent(wrong(Kind::Covered), wrong_total).trim(),
        wrong(Kind::Free),
        percent(wrong(Kind::Free), wrong_total).trim(),
    );
    let _ = writeln!(
        out,
        "  → 穴がある問題は、辞書(パック)を足して直せる可能性がある。辞書だけで作れるのに違う問題は、コストや連接の問題"
    );

    if !summary.gaps.is_empty() {
        let _ = writeln!(out, "\n穴の種類(のべ数。1 問に穴が複数あることもある)");
        let mut kinds: Vec<(&String, &usize)> = summary.gaps.iter().collect();
        kinds.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (key, count) in kinds {
            let _ = writeln!(out, "  {count:>6}  {key}");
        }
    }
    if top > 0 && !summary.top_gaps.is_empty() {
        let _ = writeln!(
            out,
            "\nよく出る穴(上位 {top} 件。自分のテストセットの文字が入るので、PR には貼らない)"
        );
        let mut list: Vec<(&(Gap, GapClass), &usize)> = summary.top_gaps.iter().collect();
        list.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for ((gap, class), count) in list.into_iter().take(top) {
            let _ = writeln!(
                out,
                "  {count:>4}  {} → {}  [{} / {}]",
                gap.reading,
                gap.surface,
                class.label(),
                script_of(&gap.surface).label()
            );
        }
    }
    let _ = writeln!(
        out,
        "
かな書き(辞書にない、読みそのままのひらがな)を使う問題: {} 問",
        summary.kana_cases
    );
    if top > 0 && !summary.top_kana.is_empty() {
        let mut list: Vec<(&String, &usize)> = summary.top_kana.iter().collect();
        list.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let _ = writeln!(out, "  よく出る、かな書きの部分(上位 {top} 件)");
        for (piece, count) in list.into_iter().take(top) {
            let _ = writeln!(out, "  {count:>4}  {piece}");
        }
    }
    out
}

/// 辞書になかった語の 1 行(`oov-NN.tsv`: 出現回数・読み・表記)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OovWord {
    pub count: u64,
    pub reading: String,
    pub surface: String,
}

/// `oov-NN.tsv` を読む。形の合わない行は、数えて捨てる(戻り値の 2 つ目)。
pub fn parse_oov(text: &str) -> (Vec<OovWord>, usize) {
    let mut words = Vec::new();
    let mut bad = 0;
    for line in text.lines() {
        let mut fields = line.trim_end_matches('\r').split('\t');
        match (fields.next(), fields.next(), fields.next()) {
            (Some(count), Some(reading), Some(surface))
                if !reading.is_empty() && !surface.is_empty() =>
            {
                match count.parse::<u64>() {
                    Ok(count) => words.push(OovWord {
                        count,
                        reading: reading.to_string(),
                        surface: surface.to_string(),
                    }),
                    Err(_) => bad += 1,
                }
            }
            _ => bad += 1,
        }
    }
    (words, bad)
}

/// 辞書にない語 1 つ分(読み, 表記, 回数)。
pub type OovExample = (String, String, u64);

/// 穴の種類と字種ごとの集計。
#[derive(Debug, Clone, Default, Serialize)]
pub struct OovGroup {
    /// 語の種類の数
    pub types: u64,
    /// のべ(出現回数の合計)
    pub tokens: u64,
    /// 出現回数の多い順に、上位 100・1000・1 万・10 万種類で、のべの何割が入るか(`tokens` に対する割合)
    pub top_share: [f64; 4],
    /// 出現回数の多い順の例(読み, 表記, 回数)
    #[serde(skip)]
    pub examples: Vec<OovExample>,
}

/// コーパス全体の測定の結果。
#[derive(Debug, Clone, Default, Serialize)]
pub struct OovReport {
    pub types: u64,
    pub tokens: u64,
    /// (種類 / 字種) → 集計
    pub groups: BTreeMap<String, OovGroup>,
}

/// 辞書になかった語を、辞書の中身と照らして集計する。同じ (読み, 表記) は、回数を足す。
pub fn analyze_oov(index: &Index<'_>, words: Vec<OovWord>, examples: usize) -> OovReport {
    let mut merged: HashMap<(String, String), u64> = HashMap::new();
    for word in words {
        *merged.entry((word.reading, word.surface)).or_default() += word.count;
    }
    // (種類, 字種) ごとに、回数の多い順に並べる
    let mut by_group: BTreeMap<(GapClass, Script), Vec<OovExample>> = BTreeMap::new();
    for ((reading, surface), count) in merged {
        let gap = Gap { reading, surface };
        let key = (index.classify(&gap), script_of(&gap.surface));
        by_group
            .entry(key)
            .or_default()
            .push((gap.reading, gap.surface, count));
    }
    let mut report = OovReport::default();
    for ((class, script), mut list) in by_group {
        list.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
        let tokens: u64 = list.iter().map(|w| w.2).sum();
        let mut top_share = [0.0; 4];
        for (slot, limit) in top_share.iter_mut().zip([100usize, 1000, 10_000, 100_000]) {
            let part: u64 = list.iter().take(limit).map(|w| w.2).sum();
            *slot = part as f64 / tokens.max(1) as f64;
        }
        report.types += list.len() as u64;
        report.tokens += tokens;
        report.groups.insert(
            format!("{} / {}", class.label(), script.label()),
            OovGroup {
                types: list.len() as u64,
                tokens,
                top_share,
                examples: list.into_iter().take(examples).collect(),
            },
        );
    }
    report
}

/// 表にして出す。`total_tokens` は、コーパス全体の語の数(わかれば、割合を出す)。
pub fn render_oov(report: &OovReport, total_tokens: Option<u64>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "コーパスの語彙の穴(辞書になかった語)");
    let _ = write!(out, "種類 {}、のべ {}", report.types, report.tokens);
    if let Some(total) = total_tokens.filter(|t| *t > 0) {
        let _ = write!(
            out,
            "(コーパス全体の語 {} に対して {:.2}%)",
            total,
            report.tokens as f64 * 100.0 / total as f64
        );
    }
    let _ = writeln!(out, "\n");
    let _ = writeln!(
        out,
        "{:<54} {:>9} {:>11} {:>7} | のべのうち、上位 100 / 1000 / 1 万 / 10 万種類が占める割合",
        "穴の種類 / 字種", "種類", "のべ", "割合"
    );
    let mut rows: Vec<(&String, &OovGroup)> = report.groups.iter().collect();
    rows.sort_by(|a, b| b.1.tokens.cmp(&a.1.tokens).then(a.0.cmp(b.0)));
    for (name, group) in &rows {
        let _ = writeln!(
            out,
            "{:<54} {:>9} {:>11} {:>6.1}% | {:>5.1}% {:>5.1}% {:>5.1}% {:>5.1}%",
            name,
            group.types,
            group.tokens,
            group.tokens as f64 * 100.0 / report.tokens.max(1) as f64,
            group.top_share[0] * 100.0,
            group.top_share[1] * 100.0,
            group.top_share[2] * 100.0,
            group.top_share[3] * 100.0,
        );
    }
    if rows.iter().any(|(_, g)| !g.examples.is_empty()) {
        let _ = writeln!(out, "\nよく出る語(のべの多い順)");
        for (name, group) in &rows {
            let _ = writeln!(out, "  [{name}]");
            for (reading, surface, count) in &group.examples {
                let _ = writeln!(out, "    {count:>9}  {reading} → {surface}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_dict::{DictionaryBuilder, Entry};

    fn dictionary(words: &[(&str, &str)]) -> Dictionary {
        let mut builder = DictionaryBuilder::new(0);
        for (reading, surface) in words {
            builder
                .add(reading, Entry::new(surface, 1, 1, 1000))
                .unwrap();
        }
        Dictionary::from_bytes(builder.build().unwrap()).unwrap()
    }

    #[test]
    fn a_sentence_made_only_of_dictionary_words_is_covered() {
        let dicts = [dictionary(&[
            ("きょう", "今日"),
            ("は", "は"),
            ("あめ", "雨"),
            ("あめ", "飴"),
        ])];
        let index = Index::new(&dicts);
        assert_eq!(
            analyze(&index, "きょうはあめ", "今日は雨").kind,
            Kind::Covered
        );
        assert_eq!(
            analyze(&index, "きょうはあめ", "今日は飴").kind,
            Kind::Covered
        );
    }

    #[test]
    fn kana_written_parts_are_free_when_the_dictionary_lacks_them() {
        let dicts = [dictionary(&[("きょう", "今日")])];
        let index = Index::new(&dicts);
        // 「は」が辞書になくても、ひらがなのまま出せる
        assert_eq!(analyze(&index, "きょうは", "今日は").kind, Kind::Free);
        assert_eq!(
            analyze(&index, "きょうは", "今日は").kana,
            vec!["は".to_string()]
        );
        // カタカナ語は、辞書になければ 1 位には出せないので、かな書きとは数えず、穴にする
        let a = analyze(&index, "きょうぱ", "今日パ");
        assert_eq!(a.kind, Kind::Hole);
        assert_eq!(a.gaps[0].surface, "パ");
        assert_eq!(script_of(&a.gaps[0].surface), Script::Katakana);
    }

    #[test]
    fn a_missing_word_is_a_gap_with_its_reading_and_surface() {
        let dicts = [dictionary(&[("きょう", "今日"), ("は", "は")])];
        let index = Index::new(&dicts);
        let analysis = analyze(&index, "きょうはぎっとはぶ", "今日はGitHub");
        assert_eq!(analysis.kind, Kind::Hole);
        assert_eq!(
            analysis.gaps,
            vec![Gap {
                reading: "ぎっとはぶ".into(),
                surface: "GitHub".into()
            }]
        );
        assert_eq!(index.classify(&analysis.gaps[0]), GapClass::Unknown);
    }

    #[test]
    fn gap_classes_tell_what_the_dictionary_already_knows() {
        let dicts = [dictionary(&[
            ("きょう", "今日"),
            ("かんじ", "漢字"),
            ("いし", "石"),
        ])];
        let index = Index::new(&dicts);
        // 読みはあるが、その表記がない
        let a = analyze(&index, "きょう", "凶");
        assert_eq!(index.classify(&a.gaps[0]), GapClass::KnownReading);
        // 表記はあるが、その読みがない
        let b = analyze(&index, "いしころ", "石");
        assert_eq!(b.kind, Kind::Hole);
        let c = analyze(&index, "かな", "漢字");
        assert_eq!(index.classify(&c.gaps[0]), GapClass::KnownSurface);
    }

    #[test]
    fn adjacent_gaps_are_merged_and_known_words_stay_out_of_the_gap() {
        let dicts = [dictionary(&[("の", "の"), ("にほん", "日本")])];
        let index = Index::new(&dicts);
        let analysis = analyze(&index, "ごじゅうおんのにほん", "五十音の日本");
        assert_eq!(analysis.kind, Kind::Hole);
        assert_eq!(
            analysis.gaps,
            vec![Gap {
                reading: "ごじゅうおん".into(),
                surface: "五十音".into()
            }]
        );
    }

    #[test]
    fn empty_and_unrelated_inputs_do_not_panic() {
        let dicts = [dictionary(&[("あ", "亜")])];
        let index = Index::new(&dicts);
        assert_eq!(analyze(&index, "", "亜").kind, Kind::Hole);
        assert_eq!(analyze(&index, "あ", "").kind, Kind::Hole);
        // 読みの長さと正解の長さが、極端に違う
        let long = "あ".repeat(60);
        assert_eq!(analyze(&index, "あ", &long).kind, Kind::Hole);
        // 読みに漢字が入っていても止まらない
        assert_eq!(analyze(&index, "今日", "今日").kind, Kind::Free);
        assert!(analyze(&index, "あ", "亜").kana.is_empty());
    }

    #[test]
    fn scripts_are_told_apart() {
        assert_eq!(script_of("今日"), Script::Kanji);
        assert_eq!(script_of("GitHub"), Script::Alnum);
        assert_eq!(script_of("iPhone15"), Script::Alnum);
        assert_eq!(script_of("コンピュータ"), Script::Katakana);
        assert_eq!(script_of("ひらがな"), Script::Hiragana);
        assert_eq!(script_of("、"), Script::Other);
        assert_eq!(script_of("Tシャツ"), Script::Alnum);
    }

    #[test]
    fn summary_counts_kinds_per_file_and_renders_a_table() {
        let dicts = [dictionary(&[("きょう", "今日")])];
        let index = Index::new(&dicts);
        let mut summary = Summary::default();
        let a = analyze(&index, "きょう", "今日");
        let b = analyze(&index, "ぎっとはぶ", "GitHub");
        add(&mut summary, &index, "dev.tsv", &a, true);
        add(&mut summary, &index, "dev.tsv", &b, false);
        add(&mut summary, &index, "my.tsv", &b, false);
        assert_eq!(summary.files["dev.tsv"].cases, 2);
        assert_eq!(summary.files["dev.tsv"].kinds[&Kind::Hole], (1, 0));
        assert_eq!(
            summary.gaps["語そのものが足りない / 英数字を含む(漢字なし)"],
            2
        );
        let text = render(&summary, 5);
        assert!(
            text.contains("dev.tsv") && text.contains("my.tsv") && text.contains("全体"),
            "{text}"
        );
        assert!(text.contains("ぎっとはぶ → GitHub"), "{text}");
        // 件数を 0 にすれば、文字の入る一覧は出ない
        assert!(!render(&summary, 0).contains("ぎっとはぶ"));
    }

    #[test]
    fn oov_lines_are_parsed_and_bad_lines_are_counted() {
        let (words, bad) =
            parse_oov("10\tきょう\t凶\nabc\tあ\t亜\n3\tあ\n\n7\tぎっとはぶ\tGitHub\r\n");
        assert_eq!(words.len(), 2);
        assert_eq!(bad, 3);
        assert_eq!(words[1].surface, "GitHub");
    }

    #[test]
    fn oov_words_are_merged_classified_and_ranked() {
        let dicts = [dictionary(&[("きょう", "今日"), ("かんじ", "漢字")])];
        let index = Index::new(&dicts);
        let word = |count: u64, reading: &str, surface: &str| OovWord {
            count,
            reading: reading.into(),
            surface: surface.into(),
        };
        let words = vec![
            word(5, "きょう", "凶"),
            word(4, "きょう", "凶"), // 別の分割分。足す
            word(20, "ぎっとはぶ", "GitHub"),
            word(1, "かな", "漢字"),
            word(2, "こんぴゅーた", "コンピュータ"),
        ];
        let report = analyze_oov(&index, words, 3);
        assert_eq!((report.types, report.tokens), (4, 32));
        let g = &report.groups["表記が足りない(読みは辞書にある) / 漢字を含む"];
        assert_eq!((g.types, g.tokens), (1, 9));
        assert_eq!(g.examples[0].2, 9);
        assert_eq!(
            report.groups["語そのものが足りない / 英数字を含む(漢字なし)"].tokens,
            20
        );
        assert_eq!(
            report.groups["読みが足りない(表記は辞書にある) / 漢字を含む"].tokens,
            1
        );
        assert_eq!(report.groups["語そのものが足りない / カタカナ"].tokens, 2);
        let text = render_oov(&report, Some(3200));
        assert!(
            text.contains("のべ 32")
                && text.contains("1.00%")
                && text.contains("ぎっとはぶ → GitHub"),
            "{text}"
        );
    }
}

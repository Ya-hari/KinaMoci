//! 1 位が外れた文を、種類ごとに数える(`--miss-kinds`)。**数だけを出し、読みや表記は出さない。**
//!
//! 1 位と、いちばん近い正解を文字で比べて、違う所の文字の種類(漢字・ひらがな・カタカナ・英字)から種類を決める。
//! 意味は見ない(目安)。1 つの文に違う所がいくつかあれば、それぞれの種類に 1 回ずつ数えるので、合計は文の数より多くなる。

use std::collections::BTreeMap;

use crate::metrics::edit_distance;

/// 全角の英数字を、半角にする。
fn half(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 英字のまとまり(続いた英字。小文字・半角にする)。
pub fn letter_runs(text: &str) -> Vec<String> {
    half(text)
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|run| !run.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// 半角か全角の英字があるか。
pub fn has_letter(text: &str) -> bool {
    half(text).chars().any(|c| c.is_ascii_alphabetic())
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}' | '々' | '〆' | 'ヶ')
}

fn is_hiragana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ')
}

fn is_katakana(c: char) -> bool {
    matches!(c, 'ァ'..='ヺ') && c != 'ヶ'
}

/// 違う所(1 位の側, 正解の側)を、前から順に返す。
fn differences(output: &[char], expected: &[char]) -> Vec<(String, String)> {
    // 後ろからの、いちばん長い共通の並びの長さ
    let (n, m) = (output.len(), expected.len());
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if output[i] == expected[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut part = (String::new(), String::new());
    while i < n || j < m {
        if i < n && j < m && output[i] == expected[j] {
            if part != Default::default() {
                out.push(std::mem::take(&mut part));
            }
            i += 1;
            j += 1;
        } else if j >= m || (i < n && lcs[i + 1][j] >= lcs[i][j + 1]) {
            part.0.push(output[i]);
            i += 1;
        } else {
            part.1.push(expected[j]);
            j += 1;
        }
    }
    if part != Default::default() {
        out.push(part);
    }
    out
}

/// 日本語の部分の、違う所 1 つの種類。
fn japanese_kind(output: &str, expected: &str) -> &'static str {
    let any = |text: &str, f: fn(char) -> bool| text.chars().any(f);
    let all = |text: &str, f: fn(char) -> bool| !text.is_empty() && text.chars().all(f);
    let digit = |c: char| c.is_ascii_digit() || "〇一二三四五六七八九十百千万".contains(c);
    if any(output, |c| c.is_ascii_digit()) || any(expected, |c| c.is_ascii_digit()) {
        return if output.chars().chain(expected.chars()).all(digit) {
            "数字の書き方(漢数字と算用数字)"
        } else {
            "数字のまわり"
        };
    }
    if all(output, is_kanji) && all(expected, is_kanji) {
        return if output.chars().count() == expected.chars().count() {
            "漢字の選び違い(同音の語)"
        } else {
            "区切り違い・別の語"
        };
    }
    if any(expected, is_katakana) && !any(output, is_katakana) {
        return "カタカナにするべき所が、ほかの字";
    }
    if any(output, is_katakana) && !any(expected, is_katakana) {
        return "カタカナにしすぎ";
    }
    if any(output, is_kanji) && !any(expected, is_kanji) {
        return "漢字にしすぎ(かなが正解)";
    }
    if any(expected, is_kanji) && !any(output, is_kanji) {
        return "漢字にするべき所が、かな";
    }
    if any(expected, is_kanji) || any(expected, is_katakana) {
        return "区切り違い・別の語";
    }
    if output.chars().chain(expected.chars()).all(is_hiragana) {
        return "送りがな・かなの違い";
    }
    "記号・そのほか"
}

/// 1 位 `output` が、正解のどれとも違うときの、外れの種類(重なりなし)。
pub fn kinds(output: &str, expected: &[String]) -> Vec<&'static str> {
    let Some(expected) = expected
        .iter()
        .min_by_key(|expected| edit_distance(output, expected))
    else {
        return Vec::new();
    };
    let (out_runs, want_runs) = (letter_runs(output), letter_runs(expected));
    if out_runs != want_runs {
        // 英字の部分から違うときは、日本語の部分は比べない(ずれていて、数えられない)
        return vec![if want_runs.is_empty() {
            "偽の英語(日本語が英字になった)"
        } else if out_runs.is_empty() {
            "英語にするべき所が、日本語"
        } else if want_runs
            .iter()
            .all(|want| out_runs.iter().any(|run| run.contains(want.as_str())))
        {
            "英単語が、前後のかなを取り込んだ"
        } else {
            "英単語が、かなと英字に分かれた"
        }];
    }
    let mut found = Vec::new();
    let mut add = |kind| {
        if !found.contains(&kind) {
            found.push(kind);
        }
    };
    let letters = |text: &str| -> String {
        text.chars()
            .filter(|c| {
                half(&c.to_string())
                    .chars()
                    .all(|h| h.is_ascii_alphabetic())
            })
            .collect()
    };
    if letters(output) != letters(expected) {
        add(if half(&letters(output)) == half(&letters(expected)) {
            "英字の全角・半角だけ違う"
        } else {
            "英字の大文字・小文字だけ違う"
        });
    }
    let plain = |text: &str| -> Vec<char> { half(text).to_lowercase().chars().collect() };
    for (output, expected) in differences(&plain(output), &plain(expected)) {
        add(japanese_kind(&output, &expected));
    }
    if found.is_empty() {
        found.push("記号・そのほか");
    }
    found
}

/// 種類ごとの数。
#[derive(Default)]
struct Count {
    cases: usize,
    /// N 位以内に正解があった
    ranked: usize,
}

/// 外れた文を集めて、種類ごとに数える。
#[derive(Default)]
pub struct Tally {
    total: usize,
    missed: usize,
    kinds: BTreeMap<&'static str, Count>,
    /// 順位を渡されたか(渡されなければ、表に出さない)
    has_rank: bool,
}

impl Tally {
    /// 1 問を足す。`in_n_best` は、N 位以内に正解があったか(わからなければ `None`)。
    pub fn add(&mut self, output: &str, expected: &[String], in_n_best: Option<bool>) {
        self.total += 1;
        self.has_rank |= in_n_best.is_some();
        if expected.iter().any(|e| e == output) {
            return;
        }
        self.missed += 1;
        for kind in kinds(output, expected) {
            let count = self.kinds.entry(kind).or_default();
            count.cases += 1;
            count.ranked += usize::from(in_n_best == Some(true));
        }
    }

    /// 多い順の表。
    pub fn render(&self) -> String {
        let mut rows: Vec<_> = self.kinds.iter().collect();
        rows.sort_by(|a, b| b.1.cases.cmp(&a.1.cases).then(a.0.cmp(b.0)));
        let mut out = format!(
            "外れの種類({} 問のうち、外れた {} 問。1 問を、いくつかの種類に数えることがある)\n",
            self.total, self.missed
        );
        for (kind, count) in rows {
            let share = count.cases as f64 * 100.0 / self.missed.max(1) as f64;
            out.push_str(&format!("  {:>4} 問 {share:>5.1}%", count.cases));
            if self.has_rank {
                out.push_str(&format!("(候補にはある {:>3})", count.ranked));
            }
            out.push_str(&format!("  {kind}\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds_of(output: &str, expected: &str) -> Vec<&'static str> {
        kinds(output, &[expected.to_string()])
    }

    #[test]
    fn japanese_misses_are_sorted_by_script() {
        for (output, expected, kind) in [
            ("記者で行く", "汽車で行く", "漢字の選び違い(同音の語)"),
            (
                "お願い致します",
                "お願いいたします",
                "漢字にしすぎ(かなが正解)",
            ),
            ("ほんを読む", "本を読む", "漢字にするべき所が、かな"),
            ("毛ーキ", "ケーキ", "カタカナにするべき所が、ほかの字"),
            ("ハナを見る", "花を見る", "カタカナにしすぎ"),
            ("三時に会う", "3時に会う", "数字の書き方(漢数字と算用数字)"),
            ("行なう", "行う", "送りがな・かなの違い"),
            ("待つ。", "待つ", "記号・そのほか"),
        ] {
            assert_eq!(kinds_of(output, expected), [kind], "{output}");
        }
    }

    #[test]
    fn english_misses_come_before_japanese_ones() {
        for (output, expected, kind) in [
            ("角煮please", "確認please", "漢字の選び違い(同音の語)"),
            ("githubで", "GitHubで", "英字の大文字・小文字だけ違う"),
            ("ｃｓｓで", "cssで", "英字の全角・半角だけ違う"),
            ("naで", "名で", "偽の英語(日本語が英字になった)"),
            ("与通部で", "YouTubeで", "英語にするべき所が、日本語"),
            (
                "linthaきびしい",
                "lintはきびしい",
                "英単語が、前後のかなを取り込んだ",
            ),
            ("ねtふぃx", "netflix", "英単語が、かなと英字に分かれた"),
        ] {
            assert_eq!(kinds_of(output, expected), [kind], "{output}");
        }
    }

    #[test]
    fn a_case_is_counted_once_for_each_kind() {
        let mut tally = Tally::default();
        let expected = ["私は木を見る".to_string()];
        tally.add("私は木を見る", &expected, Some(true));
        // 漢字の違いが 2 つと、かなにしすぎが 1 つ
        tally.add("渡しは気をみる", &expected, Some(false));
        assert_eq!((tally.total, tally.missed), (2, 1));
        assert!(tally.kinds.values().all(|c| c.cases == 1 && c.ranked == 0));
        assert!(tally.render().contains("外れた 1 問"));
        assert!(!tally.render().contains("木"));
    }
}

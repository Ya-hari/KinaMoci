//! 打ち間違いのテストセット(`--typos`)。0.4 の「打ち間違いの吸収」を測るための道具。形と集め方は `docs/dev/typo-eval.md`。
//!
//! 1 行 = 1 回の打ち間違い。**実際に打ったローマ字**(`typed`)と、**意図した読み**(`reading`)と、**正しい表記**(`expected`)を持つ。
//! 測るもの:
//! - 打ったまま変換したときの 1 位の正解率(いまの変換。吸収を入れる前の基準になる)
//! - 正しい読みで変換したときの 1 位の正解率(上限。打ち間違いがなければ、ここまで出る)
//! - 打ち間違いのせいで外れた問題の数(吸収で取り戻せる余地)
//! - 打ち間違いの種類ごと(自動の分類と、利用者が書いたタグ)
//!
//! 出すのは数だけで、打った文字や表記は出さない(自分のテストセットでも、中身が残らないように)。

use std::collections::BTreeMap;
use std::error::Error;
use std::sync::Arc;

use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};

use crate::metrics::{CaseResult, Summary, summarize};
use crate::testset::Case;

/// 打ち間違いの 1 問。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypoCase {
    pub line: usize,
    /// 実際に打ったローマ字(打ち間違いを含む)
    pub typed: String,
    /// 意図した読み(ひらがな)。なければ、「正しい読みで変換」と、種類の自動の分類は、できない
    pub reading: Option<String>,
    /// 正しい表記(1 つ以上)
    pub expected: Vec<String>,
    /// 利用者が付けたタグ(隣のキー `adjacent`・抜け `missing`・余計 `extra`・入れ替え `swap` など)
    pub tags: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Typed,
    Reading,
    Expected,
    Tags,
    Note,
}

const DEFAULT_COLUMNS: [Column; 5] = [
    Column::Typed,
    Column::Reading,
    Column::Expected,
    Column::Tags,
    Column::Note,
];

fn column_of(name: &str) -> Option<Column> {
    Some(match name {
        "typed" => Column::Typed,
        "reading" => Column::Reading,
        "expected" => Column::Expected,
        "tags" => Column::Tags,
        "note" => Column::Note,
        _ => return None,
    })
}

fn split_list(text: &str, separator: char) -> Vec<String> {
    text.split(separator)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// TSV の中身を読む。列は、`# typed<TAB>reading<TAB>expected<TAB>tags<TAB>note` の形の行で並べ替えられる(なければ、この並び)。
pub fn parse(text: &str, file: &str) -> Result<Vec<TypoCase>, Box<dyn Error>> {
    let mut columns = DEFAULT_COLUMNS.to_vec();
    let mut cases = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_no = index + 1;
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            let names: Vec<&str> = comment.trim_start().split('\t').collect();
            if names.contains(&"typed") {
                columns = names
                    .iter()
                    .map(|n| {
                        column_of(n.trim())
                            .ok_or(format!("{file}:{line_no}: 列名「{n}」がわかりません"))
                    })
                    .collect::<Result<_, _>>()?;
            }
            continue;
        }
        let mut case = TypoCase {
            line: line_no,
            typed: String::new(),
            reading: None,
            expected: Vec::new(),
            tags: Vec::new(),
        };
        for (column, value) in columns.iter().zip(line.split('\t')) {
            match column {
                Column::Typed => case.typed = value.trim().to_string(),
                Column::Reading => {
                    case.reading = Some(value.trim().to_string()).filter(|r| !r.is_empty())
                }
                Column::Expected => case.expected = split_list(value, '|'),
                Column::Tags => case.tags = split_list(value, ','),
                Column::Note => {}
            }
        }
        if case.typed.is_empty() {
            return Err(format!("{file}:{line_no}: 打ったローマ字(typed)が空です").into());
        }
        if case.expected.is_empty() {
            return Err(format!("{file}:{line_no}: 正解(expected)がありません").into());
        }
        cases.push(case);
    }
    Ok(cases)
}

/// 打ったローマ字から、いまの入力が作る読み(`Session` の、入力中の文字列。かなにならない英字は全角のまま)。
pub fn typed_reading(table: &Arc<RomajiTable>, typed: &str) -> String {
    let mut session = Session::new(Arc::clone(table));
    session.set_live(LiveOptions::default());
    session.set_prediction(false);
    let mut text = String::new();
    for c in typed.chars() {
        let out = session.send_key(&KeyEvent::new(Key::Char(c)), None);
        if let Some(preedit) = out.preedit {
            text = preedit.text;
        }
    }
    text
}

/// 打ち間違いの種類(読みの上での、1 か所の違い)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// 読みが同じ(打ち間違いが、読みを変えなかった)
    Same,
    /// 1 文字、別の文字になった
    Replaced,
    /// 1 文字、足りない
    Missing,
    /// 1 文字、余計
    Extra,
    /// 隣り合う 2 文字が入れ替わった
    Swapped,
    /// 2 か所以上の違い
    Several,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Same => "読みは同じ",
            Kind::Replaced => "1 文字が別の文字に",
            Kind::Missing => "1 文字抜け",
            Kind::Extra => "1 文字余計",
            Kind::Swapped => "隣り合う 2 文字の入れ替え",
            Kind::Several => "2 か所以上",
        }
    }
}

/// 打った読み `typed` と、意図した読み `intended` の違いの種類(文字単位)。
pub fn classify(typed: &str, intended: &str) -> Kind {
    let a: Vec<char> = typed.chars().collect();
    let b: Vec<char> = intended.chars().collect();
    if a == b {
        return Kind::Same;
    }
    // 前と後ろの同じ部分を除く
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    match (a.len(), b.len()) {
        (1, 1) => Kind::Replaced,
        (0, 1) => Kind::Missing,
        (1, 0) => Kind::Extra,
        (2, 2) if a[0] == b[1] && a[1] == b[0] => Kind::Swapped,
        _ => Kind::Several,
    }
}

fn percent(ratio: f64) -> String {
    format!("{:.1}%", ratio * 100.0)
}

/// 変換の候補の取り方(コストの小さい順。本番と同じ並べ替えを使うため、呼ぶ側が決める)。
pub type Candidates<'a> = &'a dyn Fn(&str) -> Vec<String>;

fn score(case: &TypoCase, reading: &str, candidates: Candidates) -> CaseResult {
    let as_case = Case {
        file: "typos".to_string(),
        line: case.line,
        reading: reading.to_string(),
        expected: case.expected.clone(),
        tags: case.tags.clone(),
        left_context: String::new(),
        unwanted: Vec::new(),
    };
    CaseResult::score(&as_case, &candidates(reading))
}

fn row(label: &str, s: &Summary) -> String {
    format!(
        "{label:<28} {:>5} {:>8} {:>8} {:>8}\n",
        s.cases,
        percent(s.top1),
        percent(s.top_n),
        percent(s.char_accuracy),
    )
}

/// 測って、表にする。
pub fn report(cases: &[TypoCase], candidates: Candidates, nbest: usize) -> String {
    let table = Arc::new(RomajiTable::builtin());
    let mut typed_results = Vec::new();
    let mut intended_results = Vec::new();
    let mut kinds: BTreeMap<Kind, (usize, usize, usize)> = BTreeMap::new();
    let (mut with_reading, mut lost, mut still_wrong, mut same_reading_wrong) = (0, 0, 0, 0);
    for case in cases {
        let typed = typed_reading(&table, &case.typed);
        let typed_result = score(case, &typed, candidates);
        if let Some(intended) = &case.reading {
            with_reading += 1;
            let intended_result = score(case, intended, candidates);
            let kind = classify(&typed, intended);
            let entry = kinds.entry(kind).or_default();
            entry.0 += 1;
            entry.1 += usize::from(typed_result.is_top1());
            entry.2 += usize::from(intended_result.is_top1());
            if intended_result.is_top1() && !typed_result.is_top1() {
                lost += 1;
            } else if !intended_result.is_top1() {
                still_wrong += 1;
            }
            if kind == Kind::Same && !typed_result.is_top1() {
                same_reading_wrong += 1;
            }
            intended_results.push(intended_result);
        }
        typed_results.push(typed_result);
    }
    let (typed_all, typed_tags) = summarize(&typed_results);
    let mut out = format!(
        "打ち間違いのテスト: {} 問(正しい読みがある問題 {with_reading} 問)\n\n",
        cases.len()
    );
    out.push_str(&format!(
        "{:<28} {:>5} {:>8} {:>8} {:>8}\n",
        "",
        "問題数",
        "1位",
        format!("{nbest}位以内"),
        "文字単位"
    ));
    out.push_str(&row("打ったまま変換(いま)", &typed_all));
    if !intended_results.is_empty() {
        let (intended_all, _) = summarize(&intended_results);
        out.push_str(&row("正しい読みで変換(上限)", &intended_all));
        let room = with_reading.max(1) as f64;
        out.push_str(&format!(
            "\n打ち間違いのせいで 1 位を外した(正しい読みなら 1 位): {lost} 問({})\n\
             正しい読みでも 1 位でない(変換の側の問題): {still_wrong} 問({})\n\
             読みが同じなのに 1 位でない(打ち間違いが原因ではない): {same_reading_wrong} 問\n",
            percent(lost as f64 / room),
            percent(still_wrong as f64 / room),
        ));
        out.push_str("\n打ち間違いの種類(自動の分類。読みの上での違い)\n");
        out.push_str(&format!(
            "{:<28} {:>5} {:>14} {:>14}\n",
            "", "問題数", "打ったまま 1位", "正しい読み 1位"
        ));
        for (kind, (count, typed_top1, intended_top1)) in &kinds {
            out.push_str(&format!(
                "{:<28} {:>5} {:>14} {:>14}\n",
                kind.name(),
                count,
                percent(*typed_top1 as f64 / *count as f64),
                percent(*intended_top1 as f64 / *count as f64),
            ));
        }
    }
    if typed_tags.keys().any(|t| t != "(なし)") {
        out.push_str("\nタグごと(打ったまま変換)\n");
        for (tag, summary) in &typed_tags {
            out.push_str(&row(tag, summary));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_read_with_or_without_a_header() {
        let text = "# typed\treading\texpected\ttags\tnote\n\
                    kyoihaii\tきょうはいい\t今日はいい\tmissing,adjacent\t\n\
                    \n\
                    ## comment\n\
                    tesuto\t\tテスト|てすと\t\tメモ\n";
        let cases = parse(text, "typos.tsv").unwrap();
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].reading.as_deref(), Some("きょうはいい"));
        assert_eq!(cases[0].tags, ["missing", "adjacent"]);
        assert_eq!(cases[1].reading, None);
        assert_eq!(cases[1].expected, ["テスト", "てすと"]);
        // 列の並びを変える
        let reordered = "# expected\ttyped\n今日\tkyoi\n";
        let c = parse(reordered, "t").unwrap();
        assert_eq!(
            (c[0].typed.as_str(), c[0].expected[0].as_str()),
            ("kyoi", "今日")
        );
        assert!(parse("a\tあ\t\n", "t").is_err());
        assert!(parse("# typed\tfoo\n", "t").is_err());
    }

    #[test]
    fn the_kind_is_found_from_the_readings() {
        assert_eq!(classify("きょう", "きょう"), Kind::Same);
        assert_eq!(classify("きょお", "きょう"), Kind::Replaced);
        assert_eq!(classify("きょ", "きょう"), Kind::Missing);
        assert_eq!(classify("きょうう", "きょう"), Kind::Extra);
        assert_eq!(classify("きうょ", "きょう"), Kind::Swapped);
        assert_eq!(classify("きおお", "きょう"), Kind::Several);
    }

    #[test]
    fn a_typed_reading_follows_the_session() {
        let table = Arc::new(RomajiTable::builtin());
        assert_eq!(typed_reading(&table, "kyou"), "きょう");
        // かなにならない英字は、全角のまま
        assert_eq!(typed_reading(&table, "kyoq"), "きょｑ");
    }

    #[test]
    fn the_report_counts_what_typing_lost() {
        // 「きょう」→ 今日 は出て、「きょお」→ 今日 は出ない(辞書だけの簡単な変換器)
        let converter = kinamoci_core::testutil::mini();
        let candidates = |reading: &str| -> Vec<String> {
            converter
                .nbest(reading, 5)
                .iter()
                .map(|c| c.text())
                .collect()
        };
        let cases = parse(
            "# typed\treading\texpected\ttags\n\
             kyou\tきょう\t今日\t\n\
             kyoo\tきょう\t今日\treplace\n",
            "t",
        )
        .unwrap();
        let out = report(&cases, &candidates, 5);
        assert!(out.contains("2 問"), "{out}");
        assert!(
            out.contains("打ち間違いのせいで 1 位を外した(正しい読みなら 1 位): 1 問"),
            "{out}"
        );
        assert!(out.contains("1 文字が別の文字に"), "{out}");
        assert!(out.contains("replace"), "{out}");
    }
}

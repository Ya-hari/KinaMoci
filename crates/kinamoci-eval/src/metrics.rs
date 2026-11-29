//! 1問ごとの採点と、集計。
//!
//! - **1位の正解率:** 1位の候補が正解のどれかと完全に一致した割合
//! - **N位以内の正解率:** 上位 N 件のどこかに正解がある割合
//! - **文字単位の正解率:** 1 − 編集距離 ÷ 正解の文字数(正解が複数あるときは一番近いもの)。0 未満は 0 にする
//! - **平均順位:** 正解が N 位以内に入った問題だけで計算
//! - **出てほしくない候補の数:** `unwanted` を書いた問題で、上位 N 件の候補のうち `unwanted` の文字列を含むものの数

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::testset::Case;

/// 1問の結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseResult {
    pub file: String,
    pub line: usize,
    pub reading: String,
    pub expected: Vec<String>,
    pub tags: Vec<String>,
    /// 1位の候補
    pub top1: String,
    /// 正解が何位に入ったか(1から)。N 位以内になければ None
    pub rank: Option<usize>,
    /// 1位の候補の、文字単位の正解率(0〜1)
    pub char_accuracy: f64,
    /// 出てほしくない文字列(テストセットの unwanted)
    // `#[serde(default)]` で、この項目がない古い結果の JSON も読めるようにする(空の Vec になる)
    #[serde(default)]
    pub unwanted: Vec<String>,
    /// 上位 N 件の候補のうち、unwanted の文字列を含んでいたもの(順位の順)
    #[serde(default)]
    pub unwanted_hits: Vec<String>,
}

impl CaseResult {
    /// 問題と、変換の候補(コストの小さい順)から採点する。
    pub fn score(case: &Case, candidates: &[String]) -> CaseResult {
        // `position` は、条件に合う最初の要素の添字を返す
        let rank = candidates
            .iter()
            .position(|c| case.expected.contains(c))
            .map(|index| index + 1);
        let top1 = candidates.first().cloned().unwrap_or_default();
        let char_accuracy = case
            .expected
            .iter()
            .map(|expected| char_accuracy(&top1, expected))
            // f64 は `max` で比べられない(NaN があるため)ので、`fold` で大きいほうを残す
            .fold(0.0, f64::max);
        let unwanted_hits = candidates
            .iter()
            // `any` は、どれか1つでも条件を満たせば true
            .filter(|c| case.unwanted.iter().any(|u| c.contains(u.as_str())))
            .cloned()
            .collect();
        CaseResult {
            file: case.file.clone(),
            line: case.line,
            reading: case.reading.clone(),
            expected: case.expected.clone(),
            tags: case.tags.clone(),
            top1,
            rank,
            char_accuracy,
            unwanted: case.unwanted.clone(),
            unwanted_hits,
        }
    }

    /// 1位が正解か。
    pub fn is_top1(&self) -> bool {
        self.rank == Some(1)
    }
}

/// 1 − 編集距離 ÷ 正解の文字数(0 未満は 0)。
pub fn char_accuracy(output: &str, expected: &str) -> f64 {
    let len = expected.chars().count();
    if len == 0 {
        return if output.is_empty() { 1.0 } else { 0.0 };
    }
    let distance = edit_distance(output, expected);
    (1.0 - distance as f64 / len as f64).max(0.0)
}

/// 文字単位の編集距離(1文字の挿入・削除・置き換えを1回と数えたときの、最少の回数)。
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    // 表の1行分だけを持って計算する。prev[j] は「a の先頭 i 文字」と「b の先頭 j 文字」の距離
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let replace = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            current[j] = replace.min(prev[j] + 1).min(current[j - 1] + 1);
        }
        prev = current;
    }
    prev[b.len()]
}

/// 問題の集まりの集計。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub cases: usize,
    /// 1位の正解率(0〜1)
    pub top1: f64,
    /// N 位以内の正解率(0〜1)
    pub top_n: f64,
    /// 文字単位の正解率の平均(0〜1)
    pub char_accuracy: f64,
    /// 正解が N 位以内に入った問題の平均順位。1問もなければ None
    pub mean_rank: Option<f64>,
    /// unwanted を書いた問題の数
    #[serde(default)]
    pub unwanted_cases: usize,
    /// 上位 N 件に出た、出てほしくない候補の数の合計
    #[serde(default)]
    pub unwanted_hits: usize,
}

impl Summary {
    pub fn of<'a>(results: impl IntoIterator<Item = &'a CaseResult>) -> Summary {
        let (mut cases, mut top1, mut found, mut rank_sum, mut chars) = (0, 0, 0, 0, 0.0);
        let (mut unwanted_cases, mut unwanted_hits) = (0, 0);
        for result in results {
            cases += 1;
            if !result.unwanted.is_empty() {
                unwanted_cases += 1;
            }
            unwanted_hits += result.unwanted_hits.len();
            if result.is_top1() {
                top1 += 1;
            }
            if let Some(rank) = result.rank {
                found += 1;
                rank_sum += rank;
            }
            chars += result.char_accuracy;
        }
        let ratio = |count: usize| {
            if cases == 0 {
                0.0
            } else {
                count as f64 / cases as f64
            }
        };
        Summary {
            cases,
            top1: ratio(top1),
            top_n: ratio(found),
            char_accuracy: if cases == 0 {
                0.0
            } else {
                chars / cases as f64
            },
            mean_rank: (found > 0).then(|| rank_sum as f64 / found as f64),
            unwanted_cases,
            unwanted_hits,
        }
    }
}

/// 全体とタグごとの集計。タグのない問題は「(なし)」にまとめる。
pub fn summarize(results: &[CaseResult]) -> (Summary, BTreeMap<String, Summary>) {
    let mut by_tag: BTreeMap<String, Vec<&CaseResult>> = BTreeMap::new();
    for result in results {
        if result.tags.is_empty() {
            by_tag.entry("(なし)".to_string()).or_default().push(result);
        }
        for tag in &result.tags {
            // `entry(..).or_default()` は、キーがなければ空の Vec を入れてから、その Vec を返す
            by_tag.entry(tag.clone()).or_default().push(result);
        }
    }
    let tags = by_tag
        .into_iter()
        .map(|(tag, list)| (tag, Summary::of(list)))
        .collect();
    (Summary::of(results), tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(expected: &[&str], tags: &[&str]) -> Case {
        Case {
            file: "a.tsv".to_string(),
            line: 1,
            reading: "よみ".to_string(),
            expected: expected.iter().map(|s| s.to_string()).collect(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            left_context: String::new(),
            unwanted: Vec::new(),
        }
    }

    #[test]
    fn counts_unwanted_candidates() {
        let mut c = case(&["生活習慣病"], &["symbol"]);
        c.unwanted = strings(&["′′", "アイ上お"]);
        let r = CaseResult::score(
            &c,
            &strings(&["生活習慣病", "生活習慣′′", "生活′′", "生活習慣秒"]),
        );
        assert_eq!(r.unwanted_hits, ["生活習慣′′", "生活′′"]);
        let other = CaseResult::score(&case(&["a"], &[]), &strings(&["′′"]));
        // unwanted を書いていない問題は数えない
        assert!(other.unwanted_hits.is_empty());
        let (all, tags) = summarize(&[r, other]);
        assert_eq!((all.unwanted_cases, all.unwanted_hits), (1, 2));
        assert_eq!(tags["symbol"].unwanted_hits, 2);
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn edit_distance_counts_chars() {
        assert_eq!(edit_distance("", ""), 0);
        assert_eq!(edit_distance("記者", ""), 2);
        assert_eq!(
            edit_distance("記者が記者で帰社した", "記者が汽車で帰社した"),
            2
        );
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn char_accuracy_is_clamped() {
        assert_eq!(char_accuracy("今日", "今日"), 1.0);
        assert_eq!(char_accuracy("京日", "今日"), 0.5);
        assert_eq!(char_accuracy("とても長い出力です", "今日"), 0.0);
    }

    #[test]
    fn scores_rank_and_best_expected() {
        let c = case(&["子供と遊ぶ", "子どもと遊ぶ"], &[]);
        let r = CaseResult::score(&c, &strings(&["子共と遊ぶ", "子どもと遊ぶ"]));
        assert_eq!(r.rank, Some(2));
        assert!(!r.is_top1());
        assert_eq!(r.top1, "子共と遊ぶ");
        assert!((r.char_accuracy - 0.8).abs() < 1e-9);

        let r = CaseResult::score(&c, &strings(&["x"]));
        assert_eq!(r.rank, None);
        let r = CaseResult::score(&c, &[]);
        assert_eq!(r.top1, "");
    }

    #[test]
    fn summarizes_by_tag() {
        let results = vec![
            CaseResult::score(&case(&["a"], &["x"]), &strings(&["a"])),
            CaseResult::score(&case(&["b"], &["x", "y"]), &strings(&["c", "b"])),
            CaseResult::score(&case(&["d"], &[]), &strings(&["e"])),
        ];
        let (all, tags) = summarize(&results);
        assert_eq!(all.cases, 3);
        assert!((all.top1 - 1.0 / 3.0).abs() < 1e-9);
        assert!((all.top_n - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(all.mean_rank, Some(1.5));
        assert_eq!(tags["x"].cases, 2);
        assert_eq!(tags["y"].mean_rank, Some(2.0));
        assert_eq!(tags["(なし)"].mean_rank, None);
        assert_eq!(Summary::of(&[]).cases, 0);
    }
}

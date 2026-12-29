//! 送る前の誤変換の知らせ(0.6)の土台: 変換の 1 位のうち、間違っていそうな文節(浮いている文節)を見つける。
//! 計画は `docs/plans/misconversion-notice-plan.md`。変換の結果は変えない(印を付けるだけ)。
//!
//! 手がかりは、いまは「1 位と、その文節だけが違う候補の、点の差」(差が小さいほど、迷っている)。
//! 点は、言語モデルで並べ替えるときの値(変換のコスト + 重み × 言語モデル)。言語モデルがなければ、変換のコスト。

use std::ops::Range;

use crate::bunsetsu;
use crate::converter::{Conversion, Converter};
use crate::rerank::{CANDIDATES, Rerank};

/// 見直した 1 つの文節。
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewClause {
    /// 読みの中の位置(文字の数)
    pub start: usize,
    pub end: usize,
    /// 1 位の表記
    pub surface: String,
    /// 1 位と、この文節が違う候補のうち、一番良いものとの点の差(小さいほど迷っている)。
    /// 違う候補がなければ `None`
    pub margin: Option<f64>,
    /// 差の一番小さい候補と比べた所の、(1 位の表記, その候補の表記)。区切りが違えば、文節より広い
    pub rival: Option<(String, String)>,
    /// `rival` で比べた所の、読みの中の位置と、1 位の表記の中の始まり(どちらも文字の数)
    pub rival_at: Option<RivalAt>,
}

/// 迷った相手の候補と比べた所。
#[derive(Debug, Clone, PartialEq)]
pub struct RivalAt {
    /// 読みの中の位置(文字の数)
    pub reading: Range<usize>,
    /// 1 位の表記(文節をつないだもの)の中の、始まり(文字の数)
    pub start: usize,
}

/// 印を付ける決まり。
#[derive(Debug, Clone, Copy)]
pub struct ReviewRule {
    /// 点の差がこれより小さい文節に、印を付ける
    pub margin: f64,
    /// 1 文に付ける印の数の上限(差の小さい順)
    pub max_flags: usize,
}

impl Default for ReviewRule {
    fn default() -> Self {
        // 自分のテストセットで、正しい文の印(誤報)が 1 割より少なく、付いた印の半分より多くが当たる所
        // (`kinamoci-eval --review`)
        ReviewRule {
            margin: 800.0,
            max_flags: 1,
        }
    }
}

/// 点を付けた候補(小さいほど上)。
fn scored(converter: &Converter, reading: &str) -> Vec<(Conversion, f64)> {
    match converter.language_model.get() {
        Some((model, weight)) => {
            let rerank = Rerank {
                model,
                weight: *weight,
                candidates: CANDIDATES,
            };
            converter
                .nbest_reranked(reading, CANDIDATES, &rerank)
                .into_iter()
                .map(|r| (r.conversion, r.score))
                .collect()
        }
        None => converter
            .nbest(reading, CANDIDATES)
            .into_iter()
            .map(|c| {
                let cost = c.cost as f64;
                (c, cost)
            })
            .collect(),
    }
}

/// 語ごとの、読みの中の位置(文字の数)。
fn spans(conversion: &Conversion) -> Vec<Range<usize>> {
    let mut at = 0;
    conversion
        .segments
        .iter()
        .map(|s| {
            let start = at;
            at += s.reading.chars().count();
            start..at
        })
        .collect()
}

/// `range` を、語の切れ目まで広げる(語の途中で切れないように)。
fn widen(spans: &[Range<usize>], range: &Range<usize>) -> Range<usize> {
    let mut out = range.clone();
    for span in spans {
        if span.end > range.start && span.start < range.end {
            out.start = out.start.min(span.start);
            out.end = out.end.max(span.end);
        }
    }
    out
}

/// 読みの `range` の部分の表記(`range` は語の切れ目にそろっている)。
fn surface_in(conversion: &Conversion, spans: &[Range<usize>], range: &Range<usize>) -> String {
    conversion
        .segments
        .iter()
        .zip(spans)
        .filter(|(_, span)| span.start >= range.start && span.end <= range.end)
        .map(|(segment, _)| segment.surface.as_str())
        .collect()
}

/// 1 位の文節 `range` と、ほかの候補を比べる。違えば、比べた所の(1 位の表記, ほかの候補の表記)。
/// 区切りが違えば、両方の語の切れ目がそろうまで広げて比べる。
/// 1 位がひらがなだけの所と、ほかの候補に漢字がない違い(ひらがなやカタカナで書いただけ)は、違いに数えない。
/// ひらがなのまま残っても、カタカナとの違いでも、誤変換として困ることは少ない(数えると、正しい文の印が増える)。
fn differs(
    best: (&Conversion, &[Range<usize>]),
    other: (&Conversion, &[Range<usize>]),
    range: &Range<usize>,
) -> Option<(Range<usize>, String, String)> {
    let mut range = range.clone();
    loop {
        let wider = widen(best.1, &widen(other.1, &range));
        if wider == range {
            break;
        }
        range = wider;
    }
    let mine = surface_in(best.0, best.1, &range);
    let theirs = surface_in(other.0, other.1, &range);
    (mine != theirs && !is_hiragana(&mine) && has_kanji(&theirs)).then_some((range, mine, theirs))
}

fn is_hiragana(text: &str) -> bool {
    text.chars()
        .all(|c| ('ぁ'..='ゖ').contains(&c) || c == 'ー')
}

fn has_kanji(text: &str) -> bool {
    text.chars().any(|c| {
        ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3400}'..='\u{4dbf}').contains(&c)
            || c == '々'
    })
}

/// 読み `reading` を変換した 1 位の文節ごとに、迷いの大きさを出す。
pub fn review(converter: &Converter, reading: &str) -> Vec<ReviewClause> {
    let list = scored(converter, reading);
    let Some((best, best_score)) = list.first() else {
        return Vec::new();
    };
    let best_spans = spans(best);
    let others: Vec<(Vec<Range<usize>>, &Conversion, f64)> =
        list[1..].iter().map(|(c, s)| (spans(c), c, *s)).collect();
    bunsetsu::group(converter.connection(), &best.segments)
        .into_iter()
        .filter(|r| !r.is_empty())
        .map(|r| {
            let range = best_spans[r.start].start..best_spans[r.end - 1].end;
            let surface: String = best.segments[r.clone()]
                .iter()
                .map(|s| s.surface.as_str())
                .collect();
            // 候補は点の順なので、最初に違うものが、差の一番小さいもの
            let rival = others.iter().find_map(|(spans, c, s)| {
                differs((best, &best_spans), (c, spans), &range).map(|pair| (pair, s - best_score))
            });
            let margin = rival.as_ref().map(|(_, m)| *m);
            let rival_at = rival.as_ref().map(|((at, _, _), _)| RivalAt {
                reading: at.clone(),
                start: best
                    .segments
                    .iter()
                    .zip(&best_spans)
                    .take_while(|(_, span)| span.end <= at.start)
                    .map(|(segment, _)| segment.surface.chars().count())
                    .sum(),
            });
            let rival = rival.map(|((_, mine, theirs), _)| (mine, theirs));
            ReviewClause {
                start: range.start,
                end: range.end,
                surface,
                margin,
                rival,
                rival_at,
            }
        })
        .collect()
}

/// 印を付ける文節(`clauses` の添え字)。英字を含む文節は、知らせない(英単語・打ったキーの語)。
pub fn flagged(clauses: &[ReviewClause], rule: ReviewRule) -> Vec<usize> {
    let mut list: Vec<(usize, f64)> = clauses
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.surface.chars().any(|ch| ch.is_ascii_alphabetic()))
        .filter_map(|(i, c)| c.margin.filter(|&m| m < rule.margin).map(|m| (i, m)))
        .collect();
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    list.truncate(rule.max_flags);
    let mut out: Vec<usize> = list.into_iter().map(|(i, _)| i).collect();
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::mini;

    #[test]
    fn clauses_cover_the_reading_in_order() {
        let converter = mini();
        let reading = "きょうはいいてんきですね";
        let clauses = review(&converter, reading);
        assert!(!clauses.is_empty());
        assert_eq!(clauses[0].start, 0);
        assert_eq!(clauses.last().unwrap().end, reading.chars().count());
        for pair in clauses.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        let text: String = clauses.iter().map(|c| c.surface.as_str()).collect();
        assert_eq!(text, converter.best(reading).text());
    }

    #[test]
    fn hiragana_clauses_and_kana_only_rivals_get_no_margin() {
        let converter = mini();
        for clause in review(&converter, "きょうはいいてんきですね") {
            if is_hiragana(&clause.surface) {
                assert_eq!(clause.margin, None, "{}", clause.surface);
            }
            if let Some((_, theirs)) = &clause.rival {
                assert!(has_kanji(theirs), "{theirs}");
            }
        }
    }

    #[test]
    fn only_small_margins_are_flagged_and_at_most_the_limit() {
        let clause = |surface: &str, margin: Option<f64>| ReviewClause {
            start: 0,
            end: 1,
            surface: surface.to_string(),
            margin,
            rival: None,
            rival_at: None,
        };
        let clauses = [
            clause("機能", Some(100.0)),
            clause("は", Some(5000.0)),
            clause("push", Some(10.0)),
            clause("晴れ", Some(300.0)),
            clause("た", None),
            clause("昨日", Some(200.0)),
        ];
        let rule = ReviewRule {
            margin: 1000.0,
            max_flags: 2,
        };
        // 英字の文節は除き、差の小さい 2 つ
        assert_eq!(flagged(&clauses, rule), vec![0, 5]);
    }
}

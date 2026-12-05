//! 入力ごとの変換時間の測定(`--timing`)。
//!
//! 1 スレッドで、テストセットの問題を 1 問ずつ変換して、時間を測る。最初の 1 周は暖機(ページの読み込みやメモリの
//! 確保が落ち着くまで)として集計から除き、そのあと `runs` 周を測る。
//!
//! 時間は、読み 1 つを渡して候補が返るまで(ラティスを作る・探索する・並べ替える)。節点の数は、時間を測る外で数える。
//!
//! **出力に、読みや候補の文字は入れない**(自分のテストセットを測っても、中身が残らないように)。問題は、ファイル名と
//! 行の番号で示し、あとは長さ・節点の数などの数字だけを出す。

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use kinamoci_core::Converter;
use kinamoci_core::rerank::Rerank;

use crate::metrics::CaseResult;
use crate::testset::Case;

/// どの方法で変換するか。
pub enum Method<'a> {
    /// 3-gram をラティス探索に組み込む(`--lm-search`)
    LmSearch {
        rerank: Rerank<'a>,
        max_expansions: usize,
        beam_width: usize,
    },
    /// N-best を作ってから、3-gram で並べ替える
    Rerank(Rerank<'a>),
    /// 言語モデルなしの N-best
    Plain,
}

/// 探索の中の数え上げ(ラティス探索のときだけ)。
#[derive(Debug, Clone, Copy, Default)]
struct SearchCounts {
    expansions: usize,
    beam_cut_positions: usize,
    beam_dropped: usize,
    hit_limit: bool,
    used_fallback: bool,
}

/// 1 問を変換して、候補の表記と、数え上げを返す。
fn convert(
    converter: &Converter,
    method: &Method<'_>,
    reading: &str,
    nbest: usize,
) -> (Vec<String>, Option<SearchCounts>) {
    match method {
        Method::LmSearch {
            rerank,
            max_expansions,
            beam_width,
        } => {
            let result = converter.nbest_lm_search(
                reading,
                nbest,
                rerank.model,
                rerank.weight,
                *max_expansions,
                *beam_width,
            );
            let counts = SearchCounts {
                expansions: result.expansions,
                beam_cut_positions: result.beam_cut_positions,
                beam_dropped: result.beam_dropped,
                hit_limit: result.hit_limit,
                used_fallback: result.used_fallback,
            };
            let texts = result
                .candidates
                .iter()
                .map(|c| c.conversion.text())
                .collect();
            (texts, Some(counts))
        }
        Method::Rerank(rerank) => (
            converter
                .nbest_reranked(reading, nbest, rerank)
                .iter()
                .map(|c| c.conversion.text())
                .collect(),
            None,
        ),
        Method::Plain => (
            converter
                .nbest(reading, nbest)
                .iter()
                .map(|c| c.text())
                .collect(),
            None,
        ),
    }
}

/// 1 問の測定結果。
struct Sample {
    /// ファイル名と行の番号
    place: String,
    /// 読みの文字の数
    length: usize,
    /// ラティスの節点の数
    nodes: usize,
    counts: Option<SearchCounts>,
    /// 周ごとの時間(ミリ秒)
    times: Vec<f64>,
}

impl Sample {
    fn median(&self) -> f64 {
        percentile(&sorted(&self.times), 0.5)
    }
}

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    v
}

/// 昇順に並んだ値の、`q`(0〜1)の位置の値(最近順位法: 小さい順で ceil(q × 個数) 番目)。空なら 0。
pub fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// 読みの長さの区切り(上限)と、その名前。
const LENGTH_BINS: [(usize, &str); 8] = [
    (10, "1〜10"),
    (20, "11〜20"),
    (30, "21〜30"),
    (40, "31〜40"),
    (60, "41〜60"),
    (100, "61〜100"),
    (200, "101〜200"),
    (usize::MAX, "201〜"),
];

fn length_bin(length: usize) -> usize {
    LENGTH_BINS
        .iter()
        .position(|&(max, _)| length <= max)
        .unwrap_or(LENGTH_BINS.len() - 1)
}

/// 測定の結果。
pub struct Measured {
    samples: Vec<Sample>,
    /// 暖機の周の、合計時間(ミリ秒)と最大
    warmup_total: f64,
    warmup_max: f64,
    /// 1 位が正解だった問題の数(測った経路が、評価と同じであることの確認用)
    top1: usize,
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// 暖機の 1 周のあと、`runs` 周を測る。
pub fn measure(
    converter: &Converter,
    method: &Method<'_>,
    cases: &[Case],
    nbest: usize,
    runs: usize,
) -> Measured {
    let mut samples: Vec<Sample> = cases
        .iter()
        .map(|case| {
            let file = Path::new(&case.file)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| case.file.clone());
            Sample {
                place: format!("{file}:{}", case.line),
                length: case.reading.chars().count(),
                nodes: converter.lattice(&case.reading).nodes().len(),
                counts: None,
                times: Vec::with_capacity(runs),
            }
        })
        .collect();

    // 暖機(集計に入れない)。正解の判定と、数え上げは、この周で取る
    let mut warmup_total = 0.0;
    let mut warmup_max = 0.0_f64;
    let mut top1 = 0;
    for (case, sample) in cases.iter().zip(&mut samples) {
        let start = Instant::now();
        let (texts, counts) = convert(converter, method, &case.reading, nbest);
        let time = millis(start.elapsed());
        warmup_total += time;
        warmup_max = warmup_max.max(time);
        sample.counts = counts;
        top1 += usize::from(CaseResult::score(case, &texts).rank == Some(1));
    }
    for _ in 0..runs {
        for (case, sample) in cases.iter().zip(&mut samples) {
            let start = Instant::now();
            let result = convert(converter, method, &case.reading, nbest);
            let time = millis(start.elapsed());
            // 結果を捨てる処理を、時間に入れない(最適化で変換ごと消されないようにもする)
            std::hint::black_box(&result);
            sample.times.push(time);
        }
    }
    Measured {
        samples,
        warmup_total,
        warmup_max,
        top1,
    }
}

/// 表にして出す。`slowest` は、遅い順に出す件数。
pub fn render(measured: &Measured, slowest: usize) -> String {
    let mut out = String::new();
    let samples = &measured.samples;
    let n = samples.len();
    let runs = samples.first().map_or(0, |s| s.times.len());
    let _ = writeln!(
        out,
        "問題 {n}、暖機 1 周 + 測定 {runs} 周(1 スレッド)。1 位が正解: {} 問({:.1}%)",
        measured.top1,
        measured.top1 as f64 * 100.0 / n.max(1) as f64
    );
    let _ = writeln!(
        out,
        "暖機の周: 合計 {:.1} ms、最大 {:.1} ms",
        measured.warmup_total, measured.warmup_max
    );

    let _ = writeln!(out, "\n周ごとの時間(ms。1 問あたり)");
    let _ = writeln!(
        out,
        "  周      合計      平均     p50     p90     p99     最大"
    );
    let mut per_run: Vec<[f64; 6]> = Vec::new();
    for run in 0..runs {
        let times = sorted(&samples.iter().map(|s| s.times[run]).collect::<Vec<_>>());
        let total: f64 = times.iter().sum();
        let row = [
            total,
            total / n.max(1) as f64,
            percentile(&times, 0.5),
            percentile(&times, 0.9),
            percentile(&times, 0.99),
            percentile(&times, 1.0),
        ];
        let _ = writeln!(
            out,
            "  {:<4} {:>9.1} {:>9.2} {:>7.2} {:>7.2} {:>7.2} {:>8.2}",
            run + 1,
            row[0],
            row[1],
            row[2],
            row[3],
            row[4],
            row[5]
        );
        per_run.push(row);
    }
    if runs > 1 {
        let _ = write!(out, "  ぶれ(最小〜最大):");
        for (i, name) in ["合計", "平均", "p50", "p90", "p99", "最大"]
            .iter()
            .enumerate()
        {
            let column = sorted(&per_run.iter().map(|r| r[i]).collect::<Vec<_>>());
            let _ = write!(
                out,
                " {name} {:.2}〜{:.2}",
                percentile(&column, 0.0),
                percentile(&column, 1.0)
            );
        }
        let _ = writeln!(out);
    }

    let medians = sorted(&samples.iter().map(Sample::median).collect::<Vec<_>>());
    let _ = writeln!(
        out,
        "\n問題ごとの中央値の分布(ms): p50 {:.2}、p90 {:.2}、p99 {:.2}、最大 {:.2}",
        percentile(&medians, 0.5),
        percentile(&medians, 0.9),
        percentile(&medians, 0.99),
        percentile(&medians, 1.0)
    );
    let counts: Vec<SearchCounts> = samples.iter().filter_map(|s| s.counts).collect();
    if !counts.is_empty() {
        let _ = writeln!(
            out,
            "ビームで切った問題 {}、展開の上限に達した問題 {}、N-best で補った問題 {}、展開数の最大 {}",
            counts.iter().filter(|c| c.beam_cut_positions > 0).count(),
            counts.iter().filter(|c| c.hit_limit).count(),
            counts.iter().filter(|c| c.used_fallback).count(),
            counts.iter().map(|c| c.expansions).max().unwrap_or(0)
        );
    }

    let _ = writeln!(out, "\n読みの長さ(文字数)ごと(時間は、問題ごとの中央値)");
    let _ = writeln!(
        out,
        "  長さ        問題  節点数(中央値)   p50 ms   p90 ms  最大 ms  ms/文字(中央値)  上限到達  N-best で補う"
    );
    for (bin, (_, name)) in LENGTH_BINS.iter().enumerate() {
        let group: Vec<&Sample> = samples
            .iter()
            .filter(|s| length_bin(s.length) == bin)
            .collect();
        if group.is_empty() {
            continue;
        }
        let times = sorted(&group.iter().map(|s| s.median()).collect::<Vec<_>>());
        let nodes = sorted(&group.iter().map(|s| s.nodes as f64).collect::<Vec<_>>());
        let per_char = sorted(
            &group
                .iter()
                .map(|s| s.median() / s.length.max(1) as f64)
                .collect::<Vec<_>>(),
        );
        let count =
            |f: fn(&SearchCounts) -> bool| group.iter().filter_map(|s| s.counts).filter(f).count();
        let _ = writeln!(
            out,
            "  {name:<10} {:>5} {:>14.0} {:>8.2} {:>8.2} {:>8.2} {:>16.3} {:>9} {:>13}",
            group.len(),
            percentile(&nodes, 0.5),
            percentile(&times, 0.5),
            percentile(&times, 0.9),
            percentile(&times, 1.0),
            percentile(&per_char, 0.5),
            count(|c| c.hit_limit),
            count(|c| c.used_fallback),
        );
    }

    if slowest > 0 {
        let mut order: Vec<&Sample> = samples.iter().collect();
        order.sort_by(|a, b| b.median().total_cmp(&a.median()));
        let _ = writeln!(
            out,
            "\n遅い順の上位 {slowest} 件(文字は出さない。時間は ms)"
        );
        let _ = writeln!(
            out,
            "  順位  場所(ファイル:行)      長さ  節点数    展開数  切った位置  切った経路  上限到達  補い   中央値  (最小〜最大)"
        );
        for (i, s) in order.iter().take(slowest).enumerate() {
            let times = sorted(&s.times);
            let (expansions, cuts, dropped, limit, fallback) = match s.counts {
                Some(c) => (
                    c.expansions.to_string(),
                    c.beam_cut_positions.to_string(),
                    c.beam_dropped.to_string(),
                    if c.hit_limit { "あり" } else { "-" },
                    if c.used_fallback { "あり" } else { "-" },
                ),
                None => ("-".into(), "-".into(), "-".into(), "-", "-"),
            };
            let _ = writeln!(
                out,
                "  {:>4}  {:<24} {:>4} {:>7} {:>9} {:>11} {:>11} {:>9} {:>5} {:>8.2}  ({:.2}〜{:.2})",
                i + 1,
                s.place,
                s.length,
                s.nodes,
                expansions,
                cuts,
                dropped,
                limit,
                fallback,
                s.median(),
                percentile(&times, 0.0),
                percentile(&times, 1.0)
            );
        }
    }
    out
}

/// このプロセスの、物理メモリの最大使用量(MiB)。分からない OS では `None`。
pub fn peak_memory_mib() -> Option<f64> {
    // Linux は /proc/self/status の VmHWM(kB)
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kib: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_the_nearest_rank() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&v, 0.5), 50.0);
        assert_eq!(percentile(&v, 0.9), 90.0);
        assert_eq!(percentile(&v, 0.99), 99.0);
        assert_eq!(percentile(&v, 1.0), 100.0);
        assert_eq!(percentile(&v, 0.0), 1.0);
        assert_eq!(percentile(&[7.0], 0.5), 7.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    #[test]
    fn lengths_fall_into_bins() {
        assert_eq!(length_bin(1), 0);
        assert_eq!(length_bin(10), 0);
        assert_eq!(length_bin(11), 1);
        assert_eq!(length_bin(60), 4);
        assert_eq!(length_bin(61), 5);
        assert_eq!(length_bin(5000), 7);
    }

    #[test]
    fn the_report_has_numbers_but_no_text() {
        let sample = |place: &str, length: usize, time: f64| Sample {
            place: place.into(),
            length,
            nodes: 123,
            counts: Some(SearchCounts {
                expansions: 40,
                beam_cut_positions: 2,
                beam_dropped: 9,
                hit_limit: false,
                used_fallback: true,
            }),
            times: vec![time, time * 2.0, time * 3.0],
        };
        let measured = Measured {
            samples: vec![sample("a.tsv:3", 12, 1.0), sample("a.tsv:9", 70, 5.0)],
            warmup_total: 10.0,
            warmup_max: 8.0,
            top1: 1,
        };
        let text = render(&measured, 10);
        // 遅い順(中央値の大きい順)
        let first = text.find("a.tsv:9").unwrap();
        let second = text.find("a.tsv:3").unwrap();
        assert!(first < second, "{text}");
        assert!(
            text.contains("61〜100") && text.contains("11〜20"),
            "{text}"
        );
        assert!(text.contains("N-best で補った問題 2"), "{text}");
        assert!(text.contains("1 位が正解: 1 問(50.0%)"), "{text}");
    }
}

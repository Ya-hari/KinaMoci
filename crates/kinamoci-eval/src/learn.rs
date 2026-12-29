//! `--learn`: 学習の効果と害を測る(`docs/dev/learning.md` の「評価」)。
//!
//! 1 問ずつ、利用者の動きをまねる。
//!
//! 1. 今の学習で、Space を押したときと同じ文節と候補を作り([`conversion_clauses`])、学習で並べ替える。
//!    1 位(文節ごとの先頭をつなげたもの)が正解かを数える
//! 2. 正解の文を、文節に割り付ける(文節の順に、候補にある表記で当たる文字数が一番多い分け方)
//! 3. 当たった文節は、それを選んで確定したことにして、学習させる(先頭でなければ「選んだ」)。
//!    当たらない文節(区切りが違う、候補にない)は、学習させずに数える。利用者が文節の長さを直す動きは、まねない
//!
//! 出すのは数字だけ(問題の読みや表記は出さない。自分のテストセットの中身を残さないため)。

use std::time::Instant;

use kinamoci_core::Converter;
use kinamoci_core::learning::{Committed, Learning, MAX_PAIRS, MAX_WORDS, Rule};
use kinamoci_core::session::{ConversionClause, conversion_clauses};

use crate::testset::Case;

/// 1 問を、学習によらない所まで作っておいたもの(学習は、候補の順を変えるだけなので、文節と候補は変わらない)。
struct Prepared {
    clauses: Vec<ConversionClause>,
    /// 文節ごとの正解の表記。決まらなければ `None`
    gold: Vec<Option<String>>,
    expected: Vec<String>,
}

/// 1 問を、ある学習の状態で解いた結果。
struct Solved {
    correct: bool,
    /// 文節ごとの、確定したもの(正解が候補で当たらなければ `None`)
    commits: Vec<Option<(String, String, bool)>>,
}

/// 集計。
#[derive(Default, Clone, Copy)]
struct Tally {
    correct: usize,
    total: usize,
    /// 候補を動かして選んだ文節
    chosen: usize,
    /// 正解が候補で当たらなかった文節
    unreachable: usize,
    clauses: usize,
}

impl Tally {
    fn rate(&self) -> f64 {
        self.correct as f64 * 100.0 / self.total.max(1) as f64
    }
}

/// 測るときの設定。
pub struct Options {
    /// 順に使うときの、並びを変える回数(元の並びのほかに)
    pub shuffles: usize,
    pub seed: u64,
}

pub fn run(converter: &Converter, cases: &[Case], options: &Options) {
    let start = Instant::now();
    let prepared: Vec<Prepared> = cases.iter().map(|c| prepare(converter, c)).collect();
    println!(
        "準備: {} 問、{:.1} 秒",
        prepared.len(),
        start.elapsed().as_secs_f64()
    );
    let clause_total: usize = prepared.iter().map(|p| p.clauses.len()).sum();
    let gold_missing: usize = prepared
        .iter()
        .flat_map(|p| &p.gold)
        .filter(|g| g.is_none())
        .count();
    println!("文節: {clause_total}、正解が候補で当たらなかった文節: {gold_missing}");

    // A. 学習が空
    let empty = Learning::new();
    let base: Vec<bool> = prepared.iter().map(|p| solve(p, &empty).correct).collect();
    let base_correct = base.iter().filter(|&&b| b).count();
    let whole_correct = cases
        .iter()
        .filter(|c| c.expected.contains(&converter.best(&c.reading).text()))
        .count();
    println!();
    println!("A. 学習が空");
    println!(
        "  1 位(Space の文節の先頭をつなげたもの): {}",
        fraction(base_correct, prepared.len())
    );
    println!(
        "  参考: 文全体の変換の 1 位: {}",
        fraction(whole_correct, cases.len())
    );

    let mut orders = vec![(0..prepared.len()).collect::<Vec<_>>()];
    let mut rng = XorShift(options.seed.max(1));
    for _ in 0..options.shuffles {
        let mut order = orders[0].clone();
        rng.shuffle(&mut order);
        orders.push(order);
    }
    let mut split: Vec<usize> = (0..prepared.len()).collect();
    rng.shuffle(&mut split);

    let rules = [
        ("全体の半分より多く", Rule::Majority),
        ("直近 3 回", Rule::Recent(3)),
        ("直近 4 回", Rule::Recent(4)),
        ("直近 5 回", Rule::Recent(5)),
        (
            "全体の半分より多く、または直近 3 回が同じ(既定)",
            Rule::default(),
        ),
    ];
    for (name, rule) in rules {
        println!();
        println!("=== 語で上げる決まり: {name}");
        // B. 順に使う
        let mut rates = Vec::new();
        for order in &orders {
            let mut learning = Learning::with_rule(rule);
            rates.push(sequential(&prepared, order, &mut learning, true).rate());
        }
        let mean = rates.iter().sum::<f64>() / rates.len() as f64;
        let min = rates.iter().copied().fold(f64::INFINITY, f64::min);
        println!(
            "B. 順に使う(各問は、それより前の問だけで学習した状態): 平均 {mean:.1}%、最小 {min:.1}%(学習なし {:.1}%)",
            percent(base_correct, prepared.len())
        );

        // C. 害の数
        let half = split.len() / 2;
        let (first, second) = split.split_at(half);
        let mut worse = 0;
        let mut better = 0;
        for (train, test) in [(first, second), (second, first)] {
            let mut learning = Learning::with_rule(rule);
            sequential(&prepared, train, &mut learning, false);
            for &i in test {
                let now = solve(&prepared[i], &learning).correct;
                match (base[i], now) {
                    (true, false) => worse += 1,
                    (false, true) => better += 1,
                    _ => {}
                }
            }
        }
        println!("C. 半分で学習して残りを測る: 正解 → 不正解 {worse}、不正解 → 正解 {better}");

        // D. 覚えたか
        let mut learning = Learning::with_rule(rule);
        sequential(&prepared, &orders[0], &mut learning, false);
        let again = prepared
            .iter()
            .filter(|p| solve(p, &learning).correct)
            .count();
        println!(
            "D. 全問で学習したあと、もう一度全問: {}",
            fraction(again, prepared.len())
        );

        // H. 好みが変わったとき
        let switches: Vec<String> = [1, 2, 3, 5, 10, 20]
            .iter()
            .map(|&before| format!("{before}→{}", switch_picks(rule, before)))
            .collect();
        println!(
            "H. 好みが変わったとき(それまで 1 位のまま N 回 → 新しい表記を何回選ぶと 1 位): {}",
            switches.join("、")
        );
    }
    // G は、既定の決まりの学習で測る
    let learning = {
        let mut l = Learning::new();
        sequential(&prepared, &orders[0], &mut l, false);
        l
    };

    // G. 速さ
    println!();
    println!("G. 速さ(上限近くまで覚えた学習で、候補を並べ替える時間。1 問ぶんの文節の合計)");
    let full = filled(&prepared, &learning);
    println!(
        "  覚えた語 {}、つながり {}",
        full.word_count(),
        full.pair_count()
    );
    let (p50, p99) = promote_time(&prepared, &full);
    println!("  中央値 {p50:.1} µs、p99 {p99:.1} µs");
}

/// 1 問の文節と、文節ごとの正解を作る。
fn prepare(converter: &Converter, case: &Case) -> Prepared {
    let clauses = conversion_clauses(converter, &case.reading);
    let first: String = clauses.iter().map(|c| c.candidates[0].as_str()).collect();
    // 学習なしの 1 位が正解なら、利用者はそれを打ちたかったことにする
    let gold_text = if case.expected.contains(&first) {
        first
    } else {
        case.expected[0].clone()
    };
    let gold = split_gold(&gold_text, &clauses);
    Prepared {
        clauses,
        gold,
        expected: case.expected.clone(),
    }
}

/// 正解の表記を、文節の順に分ける。文節ごとに 1 文字以上を当て、**候補にある表記で当たる文字数が一番多い分け方**を選ぶ。
/// 候補で当たらなかった文節は `None`(区切りが違う、候補にない)。
fn split_gold(gold: &str, clauses: &[ConversionClause]) -> Vec<Option<String>> {
    let gold: Vec<char> = gold.chars().collect();
    let len = gold.len();
    // best[i][j]: 前の i 文節で、正解の j 文字まで使ったときの (当たった文字数, 前の j, 候補で当たったか)
    let mut best: Vec<Vec<Option<(usize, usize, bool)>>> =
        vec![vec![None; len + 1]; clauses.len() + 1];
    best[0][0] = Some((0, 0, false));
    for (i, clause) in clauses.iter().enumerate() {
        let candidates: Vec<Vec<char>> = clause
            .candidates
            .iter()
            .map(|c| c.chars().collect())
            .collect();
        for j in 0..len {
            let Some((score, _, _)) = best[i][j] else {
                continue;
            };
            for k in j + 1..=len {
                let hit = candidates.iter().any(|c| c[..] == gold[j..k]);
                let next = score + if hit { k - j } else { 0 };
                let better = match best[i + 1][k] {
                    None => true,
                    Some((old, _, old_hit)) => next > old || (next == old && hit && !old_hit),
                };
                if better {
                    best[i + 1][k] = Some((next, j, hit));
                }
            }
        }
    }
    let mut parts = vec![None; clauses.len()];
    let mut j = len;
    for i in (0..clauses.len()).rev() {
        let Some((_, from, hit)) = best[i + 1][j] else {
            return vec![None; clauses.len()];
        };
        if hit {
            parts[i] = Some(gold[from..j].iter().collect());
        }
        j = from;
    }
    parts
}

/// ある学習の状態で、1 問を解く。
fn solve(p: &Prepared, learning: &Learning) -> Solved {
    let mut text = String::new();
    let mut commits = Vec::with_capacity(p.clauses.len());
    let mut prev: Option<(String, String)> = None;
    for (clause, gold) in p.clauses.iter().zip(&p.gold) {
        let mut candidates = clause.candidates.clone();
        learning.promote(
            prev.as_ref().map(|(s, r)| (s.as_str(), r.as_str())),
            &clause.reading,
            &mut candidates,
        );
        text.push_str(&candidates[0]);
        let commit = gold.as_ref().and_then(|g| {
            let index = candidates.iter().position(|c| c == g)?;
            Some((clause.reading.clone(), g.clone(), index != 0))
        });
        commits.push(commit);
        prev = Some((candidates[0].clone(), clause.reading.clone()));
    }
    Solved {
        correct: p.expected.contains(&text),
        commits,
    }
}

/// 解いた結果を、確定したことにして学習させる。正解が候補になかった文節の前後で、つながりを切る。
fn learn(learning: &mut Learning, solved: &Solved) {
    let mut run: Vec<Committed> = Vec::new();
    for commit in &solved.commits {
        match commit {
            Some((reading, surface, chosen)) => run.push(Committed {
                reading,
                surface,
                chosen: *chosen,
            }),
            None => {
                learning.record(None, &run, 1);
                run.clear();
            }
        }
    }
    learning.record(None, &run, 1);
}

/// `order` の順に、解いてから学習させる。
fn sequential(
    prepared: &[Prepared],
    order: &[usize],
    learning: &mut Learning,
    count: bool,
) -> Tally {
    let mut tally = Tally::default();
    for &i in order {
        let solved = solve(&prepared[i], learning);
        if count {
            tally.total += 1;
            tally.correct += usize::from(solved.correct);
            tally.clauses += solved.commits.len();
            for commit in &solved.commits {
                match commit {
                    Some((_, _, true)) => tally.chosen += 1,
                    Some(_) => {}
                    None => tally.unreachable += 1,
                }
            }
        }
        learn(learning, &solved);
    }
    tally
}

/// 上限近くまで覚えた学習。テストセットで覚えたものに、作った語を足す(作った語は、テストセットの読みと重ならない)。
fn filled(prepared: &[Prepared], learned: &Learning) -> Learning {
    let mut full = learned.clone();
    let mut i: u32 = 0;
    while full.word_count() < MAX_WORDS * 9 / 10 - 1 || full.pair_count() < MAX_PAIRS * 9 / 10 - 1 {
        let reading = synthetic_reading(i);
        let next = synthetic_reading(i + 1);
        full.record(
            None,
            &[
                Committed {
                    reading: &reading,
                    surface: "語",
                    chosen: true,
                },
                Committed {
                    reading: &next,
                    surface: "語",
                    chosen: true,
                },
            ],
            1,
        );
        i += 2;
    }
    // テストセットの文節を、もう一度覚えさせて、引いたときに当たるようにする
    for p in prepared {
        let solved = solve(p, &full);
        learn(&mut full, &solved);
    }
    full
}

/// 「ゔ」で始まる、作った読み(辞書の読みとほぼ重ならない)。
fn synthetic_reading(i: u32) -> String {
    let a = char::from_u32('ぁ' as u32 + i % 80).unwrap_or('あ');
    let b = char::from_u32('ぁ' as u32 + (i / 80) % 80).unwrap_or('あ');
    let c = char::from_u32('ぁ' as u32 + i / 6400).unwrap_or('あ');
    format!("ゔ{a}{b}{c}")
}

/// 1 問ぶんの文節を並べ替える時間(5 回の中央値)の、中央値と p99(µs)。
fn promote_time(prepared: &[Prepared], learning: &Learning) -> (f64, f64) {
    let mut times: Vec<f64> = prepared
        .iter()
        .map(|p| {
            let mut runs: Vec<f64> = (0..5)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(solve(p, learning));
                    start.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            runs.sort_by(f64::total_cmp);
            runs[2]
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    if times.is_empty() {
        return (0.0, 0.0);
    }
    (at(0.5), at(0.99))
}

fn percent(n: usize, total: usize) -> f64 {
    n as f64 * 100.0 / total.max(1) as f64
}

fn fraction(n: usize, total: usize) -> String {
    format!("{n}/{total}({:.1}%)", percent(n, total))
}

/// 並びを変えるための、小さな乱数(種が同じなら、毎回同じ並び)。
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}

/// ある読みで、前の表記を 1 位のまま `before` 回確定したあと、利用者が新しい表記を毎回選び続けたとき、
/// 何回目の選択のあとで、新しい表記が 1 位に出るか(100 回までに上がらなければ 100)。
fn switch_picks(rule: Rule, before: usize) -> usize {
    let mut learning = Learning::with_rule(rule);
    for _ in 0..before {
        learning.record(
            None,
            &[Committed {
                reading: "きしゃ",
                surface: "汽車",
                chosen: false,
            }],
            1,
        );
    }
    for picks in 1..=100 {
        learning.record(
            None,
            &[Committed {
                reading: "きしゃ",
                surface: "記者",
                chosen: true,
            }],
            1,
        );
        if learning.preferred(None, "きしゃ") == Some("記者") {
            return picks;
        }
    }
    100
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clause(candidates: &[&str]) -> ConversionClause {
        ConversionClause {
            reading: String::new(),
            candidates: candidates.iter().map(|c| c.to_string()).collect(),
        }
    }

    #[test]
    fn splits_gold_by_candidates() {
        let clauses = [clause(&["汽車は", "記者は"]), clause(&["帰った", "買った"])];
        assert_eq!(
            split_gold("記者は帰った", &clauses),
            vec![Some("記者は".to_string()), Some("帰った".to_string())]
        );
    }

    #[test]
    fn keeps_other_clauses_when_one_is_missing() {
        let clauses = [clause(&["父は"]), clause(&["鍵っ子"]), clause(&["だった"])];
        assert_eq!(
            split_gold("父はカギっ子だった", &clauses),
            vec![Some("父は".to_string()), None, Some("だった".to_string())]
        );
    }
}

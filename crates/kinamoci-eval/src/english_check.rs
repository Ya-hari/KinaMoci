//! 日本語と英語の自動の見分けを、`Session` に 1 文字ずつ打って測る(`--english-check`)。
//!
//! 読みをローマ字(ヘボン式。`--kunrei` なら訓令式)にして打ち(半角の英数字は、そのまま打つ)、Enter で確定した文字列を、正解と比べる。
//! 出すのは数だけで、読みや表記は出さない(`--failures` を付けたときだけ、外れた文を出す)。
//!
//! - 正解に英字がある問題(英語まじり): 正解どおりに確定した数
//! - 正解に英字がない問題(日本語だけ): 正解どおりに確定した数と、**偽の英語**(確定した文字列に英字が出た)の数

use std::collections::BTreeMap;
use std::sync::Arc;

use kinamoci_core::Converter;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};

use crate::misses::{Tally, has_letter, letter_runs};
use crate::testset::Case;
use crate::typed_keys::{Style, typed_keys};

#[derive(Default)]
struct Count {
    total: usize,
    matched: usize,
    /// 正解に英字がないのに、英字が出た
    false_english: usize,
    /// 英字のまとまりが、どの正解とも違う(英単語が、かなと英字に分かれた・前後のかなを取り込んだ)
    broken_words: usize,
}

/// 打って、確定した文字列を返す。
fn commit(
    converter: &Converter,
    table: &Arc<RomajiTable>,
    keys: &str,
    typo: bool,
    times: &mut Vec<f64>,
) -> String {
    let mut session = Session::new(Arc::clone(table));
    session.set_live(LiveOptions {
        enabled: true,
        ..LiveOptions::default()
    });
    session.set_prediction(false);
    session.set_typo_absorption(typo);
    for c in keys.chars() {
        let started = std::time::Instant::now();
        session.send_key(&KeyEvent::new(Key::Char(c)), Some(converter));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    session
        .send_key(&KeyEvent::new(Key::Enter), Some(converter))
        .committed
        .unwrap_or_default()
}

pub fn report(
    converter: &Converter,
    cases: &[Case],
    style: Style,
    failures: bool,
    miss_kinds: bool,
) -> String {
    let table = Arc::new(RomajiTable::builtin());
    let (mut english, mut japanese) = (Count::default(), Count::default());
    let mut skipped = 0;
    let mut times: Vec<f64> = Vec::new();
    // タグごとの(問題の数、正解どおりの数)
    let mut tags: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut misses = Tally::default();
    for case in cases {
        let Some(keys) = typed_keys(&case.reading, style) else {
            skipped += 1;
            continue;
        };
        let wants_english = case.expected.iter().any(|e| has_letter(e));
        let text = commit(converter, &table, &keys, true, &mut times);
        let count = if wants_english {
            &mut english
        } else {
            &mut japanese
        };
        count.total += 1;
        misses.add(&text, &case.expected, None);
        for tag in &case.tags {
            let tag = tags.entry(tag).or_default();
            tag.0 += 1;
            tag.1 += usize::from(case.expected.contains(&text));
        }
        if case.expected.contains(&text) {
            count.matched += 1;
        } else if failures {
            println!(
                "外れ: {} → {text}(正解 {})",
                case.reading,
                case.expected.join("|")
            );
        }
        if !wants_english && has_letter(&text) {
            count.false_english += 1;
        }
        if wants_english
            && !case
                .expected
                .iter()
                .any(|e| letter_runs(e) == letter_runs(&text))
        {
            count.broken_words += 1;
        }
    }
    let pct = |n: usize, d: usize| {
        if d == 0 {
            0.0
        } else {
            n as f64 * 100.0 / d as f64
        }
    };
    times.sort_by(f64::total_cmp);
    let at = |q: f64| {
        times
            .get(((times.len() as f64 * q) as usize).min(times.len().saturating_sub(1)))
            .copied()
            .unwrap_or(0.0)
    };
    let mut out = format!(
        "1 打鍵の時間(ms): {} 打鍵  p50 {:.2}  p99 {:.2}  最大 {:.2}(目安は 30 ms 以内)\n\
         打って確定した文字列(ライブ変換・打ち間違いの吸収はオン。ローマ字にできなかった {skipped} 問は除く)\n\
         日本語だけの問題   {:>5} 問  正解どおり {:>5.1}%  偽の英語 {} 問\n\
         英語まじりの問題   {:>5} 問  正解どおり {:>5.1}%  英単語が崩れた {} 問\n",
        times.len(),
        at(0.5),
        at(0.99),
        times.last().copied().unwrap_or(0.0),
        japanese.total,
        pct(japanese.matched, japanese.total),
        japanese.false_english,
        english.total,
        pct(english.matched, english.total),
        english.broken_words,
    );
    for (tag, (total, matched)) in tags {
        out.push_str(&format!(
            "  {tag}: {total} 問  正解どおり {:.1}%\n",
            pct(matched, total)
        ));
    }
    if miss_kinds {
        out.push_str(&misses.render());
    }
    out
}

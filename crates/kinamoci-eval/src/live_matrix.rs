//! ライブ変換と Zenz の補正の、オン・オフの 4 通りで、1 文字ずつ打って確定した文字列を比べる(`--live-matrix`)。
//!
//! 製品と同じ動きをなぞる(`docs/dev/zenz-correction-pr3.md`):
//! - ライブ変換がオン: 打って、そのまま Enter。Zenz もオンなら、手が止まった所で、途中の補正を頼んで当てはめる
//! - ライブ変換がオフ: 打って、Space で変換して、Enter。Zenz もオンなら、Space のあとの補正を当てはめる
//!
//! 手が止まる所で結果が変わるので、[`Pause`] で選ぶ。出すのは数だけ(`--failures` を付けたときだけ、外れた文を出す)。

use std::error::Error;
use std::sync::Arc;

use clap::ValueEnum;
use kinamoci_core::Converter;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};
use kinamoci_server::zenz::{LIVE_LIMIT, Zenz};

use crate::misses::has_letter;
use crate::testset::Case;
use crate::typed_keys::typed_keys;
use crate::zenz_check::{Options, shown, start, wait};

/// ライブ変換の途中で、手が止まる所。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Pause {
    /// 1 打鍵ごとに止まる
    Every,
    /// 1 か所だけ止まる。止まる所を、最初の打鍵から順に変えて、全部試す(1 つでも外れたら、外れ)
    Each,
}

/// 打って確定する。`pause` は、その打鍵のあとに手が止まるか。
fn commit(
    converter: &Converter,
    table: &Arc<RomajiTable>,
    keys: &str,
    live: bool,
    zenz: Option<&Zenz>,
    options: &Options,
    pause: impl Fn(usize) -> bool,
) -> String {
    let mut session = Session::new(Arc::clone(table));
    session.set_live(LiveOptions {
        enabled: live,
        ..LiveOptions::default()
    });
    session.set_prediction(false);
    session.set_typo_absorption(true);
    for (i, c) in keys.chars().enumerate() {
        session.send_key(&KeyEvent::new(Key::Char(c)), Some(converter));
        let Some(zenz) = zenz.filter(|_| live && pause(i)) else {
            continue;
        };
        if let Some(ticket) = session
            .live_correction_reading()
            .and_then(|r| zenz.request(&r, LIVE_LIMIT))
            && let Some(text) = wait(&ticket)
        {
            session.apply_correction(converter, &ticket.reading, &text);
        }
    }
    if !live {
        session.send_key(&KeyEvent::new(Key::Space), Some(converter));
        if let Some(zenz) = zenz
            && let Some(reading) = session.correction_reading().map(str::to_string)
            && let Some(ticket) = zenz.request(&reading, options.limit)
            && let Some(text) = wait(&ticket)
        {
            session.apply_correction(converter, &ticket.reading, &text);
        }
    }
    let last = shown(&session);
    session
        .send_key(&KeyEvent::new(Key::Enter), Some(converter))
        .committed
        .unwrap_or(last)
}

pub fn run(
    converter: &Converter,
    cases: &[Case],
    options: &Options,
    pause: Pause,
) -> Result<String, Box<dyn Error>> {
    let zenz = start(&options.exe, &options.model)?;
    let table = Arc::new(RomajiTable::builtin());
    let configs = [
        ("ライブ オン ・Zenz オン ", true, true),
        ("ライブ オン ・Zenz オフ", true, false),
        ("ライブ オフ・Zenz オン ", false, true),
        ("ライブ オフ・Zenz オフ", false, false),
    ];
    // 設定ごとの、正解どおりの数(全部、英語まじり、日本語だけ)
    let mut matched = [[0usize; 3]; 4];
    let mut totals = [0usize; 3];
    let mut skipped = 0;
    for case in cases.iter().step_by(options.every.max(1)) {
        let Some(keys) = typed_keys(&case.reading, options.style) else {
            skipped += 1;
            continue;
        };
        let group = if case.expected.iter().any(|e| has_letter(e)) {
            1
        } else {
            2
        };
        totals[0] += 1;
        totals[group] += 1;
        for (row, (name, live, on)) in matched.iter_mut().zip(configs) {
            let run = |pause: &dyn Fn(usize) -> bool| {
                let zenz = on.then_some(&zenz);
                commit(converter, &table, &keys, live, zenz, options, pause)
            };
            // (止まった打鍵の番号, 確定した文字列)
            let results: Vec<(Option<usize>, String)> = if live && on && pause == Pause::Each {
                (0..keys.chars().count())
                    .map(|at| (Some(at), run(&|i| i == at)))
                    .collect()
            } else {
                vec![(None, run(&|_| true))]
            };
            let wrong: Vec<_> = results
                .iter()
                .filter(|(_, text)| !case.expected.contains(text))
                .collect();
            if wrong.is_empty() {
                row[0] += 1;
                row[group] += 1;
            } else if options.failures {
                for (at, text) in wrong {
                    let at = at.map_or(String::new(), |at| {
                        let typed: String = keys.chars().take(at + 1).collect();
                        format!("({typed} で止まる)")
                    });
                    println!("外れ[{}]{at}: {} → {text}", name.trim_end(), case.reading);
                }
            }
        }
    }
    let mut out = format!(
        "1 文字ずつ打って確定した文字列({} 問。打てない文字があって飛ばした {skipped} 問)\n",
        totals[0]
    );
    for (row, (name, ..)) in matched.iter().zip(configs) {
        let pct = |i: usize| row[i] as f64 * 100.0 / totals[i].max(1) as f64;
        out.push_str(&format!(
            "  {name}: 正解どおり {:>5.1}%({}/{})  英語まじり {:>5.1}%  日本語だけ {:>5.1}%\n",
            pct(0),
            row[0],
            totals[0],
            pct(1),
            pct(2)
        ));
    }
    Ok(out)
}

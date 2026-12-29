//! 少し遅れて出る補正(zenz)を、製品と同じ部品(エンジン・Session・別のプロセス)を通して測る
//! (`docs/plans/zenz-correction-plan.md`)。**出すのは数だけ**(テストセットの文字は出さない)。
//!
//! ```text
//! cargo run --release -p kinamoci-server --example zenz_check -- <data のフォルダ> <kinamoci-zenz> <モデル.gguf> <テスト.tsv> [何問おき] [何打鍵ごとに手が止まるか]
//! ```
//!
//! 最後の引数を付けると、ライブ変換の途中の補正も当てはめる(付けなければ、Space のあとだけ)。
//!
//! テストセットの 1 列目は読み、2 列目は正解(`|` で区切って、いくつでも)。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};
use kinamoci_server::engine;
use kinamoci_server::zenz::{LIMIT, LIVE_LIMIT, Launch, Poll, Ticket, Zenz, ZenzState};

/// ひらがなの読みを、ローマ字のキーの並びにする(表の逆引き)。漢字など、打てない文字が混ざっていたら `None`。
fn romanize(table: &RomajiTable, reading: &str) -> Option<String> {
    let mut keys: HashMap<&str, &str> = HashMap::new();
    for (input, rule) in table.rules().filter(|(_, rule)| rule.rest.is_empty()) {
        let key = keys.entry(rule.output.as_str()).or_insert(input);
        if (input.len(), input) < (key.len(), *key) {
            *key = input;
        }
    }
    // 「ん」は、次の文字とつながらない打ち方にする
    keys.insert("ん", "nn");
    let mut out = String::new();
    let mut rest = reading;
    while !rest.is_empty() {
        let kana = [2, 1].into_iter().find_map(|n| {
            let end = rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i);
            keys.get(&rest[..end]).map(|key| (end, *key))
        });
        let c = rest.chars().next()?;
        let used = match kana {
            Some((end, key)) => {
                out.push_str(key);
                end
            }
            // 数字・記号は、そのキーを打つ(全角は、半角のキーにする)。英字は、ローマ字になってしまうので打たない
            None if c.is_ascii_graphic() && !c.is_ascii_alphabetic() => {
                out.push(c);
                c.len_utf8()
            }
            None if ('！'..='～').contains(&c) => {
                let half = char::from_u32(c as u32 - 0xFEE0).filter(|c| !c.is_alphabetic())?;
                out.push(half);
                c.len_utf8()
            }
            None => return None,
        };
        rest = &rest[used..];
    }
    Some(out)
}

/// 答えを待つ。時間の限りに間に合わなければ `None`。
fn wait(ticket: &Ticket) -> Option<String> {
    loop {
        match ticket.poll() {
            Poll::Waiting => std::thread::sleep(Duration::from_millis(1)),
            Poll::Done(text) => return Some(text),
            Poll::Nothing => return None,
        }
    }
}

fn percentiles(label: &str, mut v: Vec<f64>) {
    v.sort_by(f64::total_cmp);
    let at = |q: f64| {
        let i = ((v.len().max(1) - 1) as f64 * q).round() as usize;
        v.get(i).copied().unwrap_or(0.0)
    };
    println!(
        "{label}: n {} p50 {:.1} p90 {:.1} p99 {:.1} 最大 {:.1} ms",
        v.len(),
        at(0.5),
        at(0.9),
        at(0.99),
        at(1.0)
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(&args[0]);
    let every: usize = args.get(4).map_or(1, |a| a.parse().expect("何問おき"));
    let pause: Option<usize> = args.get(5).map(|a| a.parse().expect("何打鍵ごと"));
    let converter = engine::load(&dir, None).expect("engine").converter;
    engine::load_language_model(&dir, &converter).expect("language model");
    engine::warm_up(&converter);

    let zenz = Zenz::default();
    zenz.configure(vec![Launch::new(
        PathBuf::from(&args[1]),
        Path::new(&args[2]),
    )]);
    let started = Instant::now();
    zenz.set_enabled(true);
    while zenz.state() == ZenzState::Starting {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(zenz.state(), ZenzState::Ready);
    println!(
        "使えるまで: {:.0} ms",
        started.elapsed().as_secs_f64() * 1e3
    );

    let text = std::fs::read_to_string(&args[3]).expect("テストセット");
    let cases: Vec<(&str, Vec<&str>)> = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut columns = l.split('\t');
            Some((columns.next()?, columns.next()?.split('|').collect()))
        })
        .step_by(every.max(1))
        .collect();

    let table = Arc::new(RomajiTable::builtin());
    let (mut first_ms, mut answer_ms, mut apply_ms) = (Vec::new(), Vec::new(), Vec::new());
    let (mut before, mut after, mut fixed, mut broken) = (0, 0, 0, 0);
    let (mut skipped, mut late, mut changed) = (0, 0, 0);
    let mut untyped = 0;
    // 途中の補正: 打鍵の時間、頼んだ数、間に合わなかった数、変えた数、Enter で確定したときの正しさ
    let (mut key_ms, mut live_ms) = (Vec::new(), Vec::new());
    let (mut asked_live, mut late_live, mut changed_live) = (0, 0, 0);
    let (mut enter_before, mut enter_after, mut enter_fixed, mut enter_broken) = (0, 0, 0, 0);
    for (reading, expected) in &cases {
        let Some(keys) = romanize(&table, reading) else {
            untyped += 1;
            continue;
        };
        // 設定は、製品の既定に合わせる(予測は、変換に関わらないので使わない)
        let session = || {
            let mut s = Session::new(Arc::clone(&table));
            s.set_live(LiveOptions {
                enabled: true,
                ..LiveOptions::default()
            });
            s.set_typo_absorption(true);
            s
        };
        let shown = |s: &Session| s.preedit().map(|p| p.text).unwrap_or_default();
        let good = |t: &str| expected.contains(&t);
        let mut s = session();
        let last = keys.chars().count();
        for (i, c) in keys.chars().enumerate() {
            let start = Instant::now();
            s.send_key(&KeyEvent::new(Key::Char(c)), Some(&converter));
            let reading = pause.and_then(|_| s.live_correction_reading());
            key_ms.push(start.elapsed().as_secs_f64() * 1e3);
            if !pause.is_some_and(|n| (i + 1) % n == 0 || i + 1 == last) {
                continue;
            }
            if let Some(ticket) = reading.and_then(|r| zenz.request(&r, LIVE_LIMIT)) {
                asked_live += 1;
                match wait(&ticket) {
                    Some(text) => {
                        let start = Instant::now();
                        let out = s.apply_correction(&converter, &ticket.reading, &text);
                        live_ms.push(start.elapsed().as_secs_f64() * 1e3);
                        changed_live += usize::from(out.is_some());
                    }
                    None => late_live += 1,
                }
            }
        }
        if pause.is_some() {
            let mut plain = session();
            for c in keys.chars() {
                plain.send_key(&KeyEvent::new(Key::Char(c)), Some(&converter));
            }
            let (b, a) = (good(&shown(&plain)), good(&shown(&s)));
            enter_before += usize::from(b);
            enter_after += usize::from(a);
            enter_fixed += usize::from(!b && a);
            enter_broken += usize::from(b && !a);
        }
        let start = Instant::now();
        s.send_key(&KeyEvent::new(Key::Space), Some(&converter));
        first_ms.push(start.elapsed().as_secs_f64() * 1e3);
        let base = shown(&s);

        let asked = s.correction_reading().map(str::to_string);
        match asked.and_then(|r| zenz.request(&r, LIMIT)) {
            None => skipped += 1,
            Some(ticket) => {
                let start = Instant::now();
                let answer = wait(&ticket);
                let took = start.elapsed();
                if took > LIMIT {
                    late += 1;
                } else {
                    answer_ms.push(took.as_secs_f64() * 1e3);
                }
                if let Some(text) = answer {
                    let start = Instant::now();
                    let out = s.apply_correction(&converter, &ticket.reading, &text);
                    apply_ms.push(start.elapsed().as_secs_f64() * 1e3);
                    changed += usize::from(out.is_some());
                }
            }
        }
        let (b, a) = (good(&base), good(&shown(&s)));
        before += usize::from(b);
        after += usize::from(a);
        fixed += usize::from(!b && a);
        broken += usize::from(b && !a);
    }
    let n = cases.len() - untyped;
    println!("打てない文字があって飛ばした {untyped}");
    let pct = |v: usize| v as f64 * 100.0 / n.max(1) as f64;
    println!(
        "1 位: 前 {:.1}% ({before}) 後 {:.1}% ({after}) / {n} 問。変えた {changed} 直した {fixed} 壊した {broken}",
        pct(before),
        pct(after)
    );
    if let Some(n) = pause {
        println!(
            "途中の補正({n} 打鍵ごと)、Enter の 1 位: なし {:.1}% ({enter_before}) あり {:.1}% ({enter_after})。直した {enter_fixed} 壊した {enter_broken}",
            pct(enter_before),
            pct(enter_after)
        );
        println!("途中: 頼んだ {asked_live} 間に合わなかった {late_live} 変えた {changed_live}");
        percentiles("途中の補正を当てはめる手間", live_ms);
    }
    percentiles("1 打鍵", key_ms);
    println!("頼まなかった {skipped}、300 ms に間に合わなかった {late}");
    percentiles("先に出す変換", first_ms);
    percentiles("間に合った答えまで", answer_ms);
    percentiles("当てはめる手間", apply_ms);
}

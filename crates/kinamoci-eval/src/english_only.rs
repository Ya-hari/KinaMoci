//! 英語だけの文を、日本語入力のまま打ったとき、英語のまま出るかを測る(`--english-only`)。
//!
//! 文を、本物と同じキー(大文字・記号・空白)で `Session` に打ち、最後に Enter で確定する。英語の語とみなした語は、Space で
//! 打ったとおりに確定して、半角の空白が入る(`--typed-lang`)。みなさなかった語は「変換」になり、次の語の 1 文字目で確定して、
//! 空白は残らない。語ごとの数は、空白を見ない。文ごとに、空白まで全部同じかも数える。
//!
//! 語ごとに、2 つの見方で数える。
//! - 英字のまま: 英字の並びが同じ(大文字・小文字と、記号・数字の違いは見ない)
//! - 全部同じ: 記号(`'` `.` など)と、大文字・小文字まで同じ

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use kinamoci_core::Converter;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};

use crate::misses::{has_letter, letter_runs};
use crate::testset::Case;

/// 語ごとに、確定した文字列(両端の空白を除く)と、つなげた全体を返す。
fn type_words(
    converter: &Converter,
    table: &Arc<RomajiTable>,
    words: &[&str],
    times: &mut Vec<f64>,
) -> (Vec<String>, String) {
    let mut session = Session::new(Arc::clone(table));
    session.set_live(LiveOptions {
        enabled: true,
        ..LiveOptions::default()
    });
    session.set_prediction(false);
    session.set_typo_absorption(true);
    let mut out = vec![String::new(); words.len()];
    let mut whole = String::new();
    let mut press = |key: Key, plain: Option<char>| {
        let started = std::time::Instant::now();
        let result = session.send_key(&KeyEvent::new(key), Some(converter));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        let mut text = result.committed.unwrap_or_default();
        if !result.consumed {
            text.extend(plain);
        }
        text
    };
    for (i, word) in words.iter().enumerate() {
        for (at, c) in word.chars().enumerate() {
            let text = press(Key::Char(c), Some(c));
            whole.push_str(&text);
            // 語の 1 文字目で出るのは、前の語の変換を確定した文字
            out[if at == 0 { i.saturating_sub(1) } else { i }].push_str(&text);
        }
        let last = i + 1 == words.len();
        let text = if last {
            press(Key::Enter, None)
        } else {
            press(Key::Space, Some(' '))
        };
        whole.push_str(&text);
        // 空白は、語ではない
        out[i].push_str(text.trim_matches([' ', '\u{3000}']));
    }
    (out, whole)
}

#[derive(Default, Clone, Copy)]
struct Count {
    total: usize,
    letters: usize,
    exact: usize,
}

impl Count {
    fn add(&mut self, letters: bool, exact: bool) {
        self.total += 1;
        self.letters += usize::from(letters);
        self.exact += usize::from(exact);
    }

    fn line(&self, name: &str) -> String {
        let pct = |n: usize| n as f64 * 100.0 / self.total.max(1) as f64;
        format!(
            "  {:>6}  英字のまま {:>5.1}%  全部同じ {:>5.1}%  {name}\n",
            self.total,
            pct(self.letters),
            pct(self.exact)
        )
    }
}

/// 語の特徴(表の並びの番号つき)。
fn features(word: &str) -> Vec<&'static str> {
    let letters = word.chars().filter(char::is_ascii_alphabetic).count();
    let mut out = Vec::new();
    let plain = word.trim_end_matches(['.', ',', '?', '!']);
    if !plain.is_empty() && plain.chars().all(|c| c.is_ascii_lowercase()) {
        out.push(match letters {
            1 => "小文字だけの語、1 字",
            2 => "小文字だけの語、2 字",
            3 => "小文字だけの語、3 字",
            4 => "小文字だけの語、4 字",
            5 | 6 => "小文字だけの語、5〜6 字",
            _ => "小文字だけの語、7 字以上",
        });
    }
    if word.starts_with(|c: char| c.is_ascii_uppercase()) {
        out.push("大文字で始まる語");
    }
    if word.contains('\'') {
        out.push("アポストロフィ(')がある");
    }
    if word.ends_with('.') {
        out.push("ピリオド(.)で終わる");
    }
    if word.ends_with(',') {
        out.push("コンマ(,)で終わる");
    }
    if word.ends_with(['?', '!']) {
        out.push("? か ! で終わる");
    }
    if word.contains(|c: char| c.is_ascii_digit()) {
        out.push("数字がある");
    }
    if word.contains('-') {
        out.push("ハイフン(-)がある");
    }
    if word.contains('"') {
        out.push("引用符(\")がある");
    }
    out
}

/// 外れた語の種類(重なりあり)。
fn miss_kinds(out: &str, word: &str) -> Vec<&'static str> {
    if letter_runs(out) != letter_runs(word) {
        let japanese = |c: char| matches!(c, 'ぁ'..='ヿ' | '々' | '\u{3400}'..='\u{9FFF}');
        return vec![if !has_letter(out) {
            "全部が日本語になった"
        } else if out.chars().any(japanese) {
            "英字と日本語が混ざった"
        } else {
            "別の英字の並びになった"
        }];
    }
    let mut kinds = Vec::new();
    let letters =
        |text: &str| -> String { text.chars().filter(char::is_ascii_alphabetic).collect() };
    if letters(out) != letters(word) {
        kinds.push("大文字・小文字か、全角・半角だけ違う");
    }
    let digits = |text: &str| text.chars().filter(char::is_ascii_digit).count();
    if digits(out) != digits(word) {
        kinds.push("数字が消えたか、全角になった");
    }
    for (mark, wide, kind) in [
        ('.', '。', "「.」が「。」になった"),
        (',', '、', "「,」が「、」になった"),
        ('?', '？', "「?」が全角になった"),
        ('!', '！', "「!」が全角になった"),
        ('-', 'ー', "「-」が「ー」になった"),
        ('\'', '’', "「'」が全角になった"),
    ] {
        if word.contains(mark) && out.contains(wide) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        kinds.push("そのほかの記号の違い");
    }
    kinds
}

#[derive(Default)]
struct Totals {
    sentences: BTreeMap<String, Count>,
    /// 空白まで全部同じだった文の数と、全部の文の数
    whole: (usize, usize),
    words: BTreeMap<&'static str, Count>,
    kinds: BTreeMap<&'static str, usize>,
    /// 英字のままにならなかった語(小文字)→ (数, 出た文字列ごとの数)
    lost: BTreeMap<String, (usize, BTreeMap<String, usize>)>,
    times: Vec<f64>,
}

impl Totals {
    fn add(&mut self, case: &Case, words: &[&str], out: &[String], whole: &str) {
        self.whole.0 += usize::from(whole == words.join(" "));
        self.whole.1 += 1;
        let (mut all_letters, mut all_exact) = (true, true);
        for (word, out) in words.iter().zip(out) {
            let (letters, exact) = (letter_runs(out) == letter_runs(word), out == word);
            all_letters &= letters;
            all_exact &= exact;
            for name in std::iter::once("全部の語").chain(features(word)) {
                self.words.entry(name).or_default().add(letters, exact);
            }
            if !exact {
                for kind in miss_kinds(out, word) {
                    *self.kinds.entry(kind).or_default() += 1;
                }
            }
            if !letters {
                let key = word
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .to_ascii_lowercase();
                let lost = self.lost.entry(key).or_default();
                lost.0 += 1;
                let shown = out.trim_end_matches(['。', '、', '？', '！']);
                *lost.1.entry(shown.to_owned()).or_default() += 1;
            }
        }
        for tag in &case.tags {
            let count = self.sentences.entry(tag.clone()).or_default();
            count.add(all_letters, all_exact);
        }
    }

    fn merge(&mut self, other: Totals) {
        let join = |a: &mut Count, b: Count| {
            a.total += b.total;
            a.letters += b.letters;
            a.exact += b.exact;
        };
        self.whole.0 += other.whole.0;
        self.whole.1 += other.whole.1;
        for (k, v) in other.sentences {
            join(self.sentences.entry(k).or_default(), v);
        }
        for (k, v) in other.words {
            join(self.words.entry(k).or_default(), v);
        }
        for (k, v) in other.kinds {
            *self.kinds.entry(k).or_default() += v;
        }
        for (k, v) in other.lost {
            let lost = self.lost.entry(k).or_default();
            lost.0 += v.0;
            for (text, n) in v.1 {
                *lost.1.entry(text).or_default() += n;
            }
        }
        self.times.extend(other.times);
    }

    fn render(&mut self) -> String {
        let mut out = String::from("文ごと(空白は数えない。全部の語がそうなった文)\n");
        for (name, count) in &self.sentences {
            out.push_str(&count.line(name));
        }
        out.push_str(&format!(
            "  空白まで全部同じ文: {} / {}({:.1}%)\n",
            self.whole.0,
            self.whole.1,
            self.whole.0 as f64 * 100.0 / self.whole.1.max(1) as f64
        ));
        out.push_str("語ごと\n");
        for (name, count) in &self.words {
            out.push_str(&count.line(name));
        }
        let missed: usize = self.words.get("全部の語").map_or(0, |c| c.total - c.exact);
        out.push_str(&format!(
            "外れの種類(外れた語 {missed}。1 語を、いくつかの種類に数えることがある)\n"
        ));
        let mut kinds: Vec<_> = self.kinds.iter().collect();
        kinds.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (kind, n) in kinds {
            let share = *n as f64 * 100.0 / missed.max(1) as f64;
            out.push_str(&format!("  {n:>6} {share:>5.1}%  {kind}\n"));
        }
        let mut lost: Vec<_> = self.lost.iter().collect();
        lost.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
        out.push_str(&format!(
            "英字のままにならなかった語({} 種類)の、多い順 30\n",
            lost.len()
        ));
        for (word, (n, shown)) in lost.into_iter().take(30) {
            // いちばん多く出た文字列。同じ数なら、並びの前のもの
            let example = shown
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                .map_or("", |(text, _)| text);
            out.push_str(&format!("  {n:>6}  {word} → {example}\n"));
        }
        self.times.sort_by(f64::total_cmp);
        let at = |q: f64| {
            let i = (self.times.len() as f64 * q) as usize;
            self.times
                .get(i)
                .or(self.times.last())
                .copied()
                .unwrap_or(0.0)
        };
        out.push_str(&format!(
            "1 打鍵の時間(ms。並列なので目安): p50 {:.2}  p99 {:.2}  最大 {:.2}\n",
            at(0.5),
            at(0.99),
            at(1.0)
        ));
        out
    }
}

/// 測る。`lowercase` なら、文を全部小文字にして打つ(チャットの打ち方)。
pub fn report(converter: &Converter, cases: &[Case], lowercase: bool, threads: usize) -> String {
    let table = Arc::new(RomajiTable::builtin());
    let next = AtomicUsize::new(0);
    let mut totals = Totals::default();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut totals = Totals::default();
                    while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let text = if lowercase {
                            case.reading.to_ascii_lowercase()
                        } else {
                            case.reading.clone()
                        };
                        let words: Vec<&str> = text.split_whitespace().collect();
                        let (out, whole) = type_words(converter, &table, &words, &mut totals.times);
                        totals.add(case, &words, &out, &whole);
                    }
                    totals
                })
            })
            .collect();
        for worker in workers {
            totals.merge(worker.join().expect("測るスレッドが落ちた"));
        }
    });
    totals.render()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misses_are_sorted_by_what_happened() {
        assert_eq!(miss_kinds("戸", "to"), ["全部が日本語になった"]);
        assert_eq!(miss_kinds("はヴぇn", "haven"), ["英字と日本語が混ざった"]);
        assert_eq!(miss_kinds("sleep。", "sleep."), ["「.」が「。」になった"]);
        assert_eq!(
            miss_kinds("github？", "GitHub?"),
            [
                "大文字・小文字か、全角・半角だけ違う",
                "「?」が全角になった"
            ]
        );
    }

    #[test]
    fn a_word_can_have_several_features() {
        assert_eq!(
            features("Don't."),
            [
                "大文字で始まる語",
                "アポストロフィ(')がある",
                "ピリオド(.)で終わる"
            ]
        );
        assert_eq!(
            features("me,"),
            ["小文字だけの語、2 字", "コンマ(,)で終わる"]
        );
    }
}

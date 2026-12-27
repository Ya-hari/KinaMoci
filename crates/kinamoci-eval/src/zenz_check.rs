//! Zenz の補正の、前と後の 1 位を測る(`--zenz`)。
//!
//! 製品と同じ部品を通す: 読みをローマ字にして `Session` に打ち、Space で変換し(ここまでが「前」)、
//! `kinamoci-zenz` のプロセスに補正を頼み、文節に当てはめる(ここまでが「後」)。答えを待つ時間の上限も、製品と同じ。
//! 英字の入った読みは、製品が補正を頼まないので、「頼まない」に数える(前と後は、同じになる)。
//!
//! 直前の文(`left_context`)は、読み込むだけで、まだ Zenz に渡さない。
//! 出すのは数だけ(`--failures` を付けたときだけ、直した文と壊した文を出す。公開のテストセットで調べるとき用)。

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kinamoci_core::Converter;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};
use kinamoci_server::zenz::{Launch, Poll, Ticket, Zenz, ZenzState};

use crate::misses::{Tally, has_letter};
use crate::testset::Case;
use crate::typed_keys::{Style, typed_keys};

/// モデルを読み終わるのを待つ時間の上限。
const START_LIMIT: Duration = Duration::from_secs(30);

pub struct Options {
    pub exe: PathBuf,
    pub model: PathBuf,
    pub limit: Duration,
    /// 何問おきに測るか
    pub every: usize,
    pub style: Style,
    pub failures: bool,
    pub miss_kinds: bool,
}

/// 補正を頼んだ結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// 製品が頼まない読み(英字が入っている、長すぎる)
    No,
    /// 時間の上限を過ぎたか、答えが作れなかった
    NoAnswer,
    Answered,
}

#[derive(Default)]
struct Count {
    total: usize,
    not_asked: usize,
    no_answer: usize,
    /// 補正で、画面の文字が変わった
    changed: usize,
    before: usize,
    after: usize,
    fixed: usize,
    broken: usize,
}

impl Count {
    fn add(&mut self, asked: Asked, changed: bool, before: bool, after: bool) {
        self.total += 1;
        self.not_asked += usize::from(asked == Asked::No);
        self.no_answer += usize::from(asked == Asked::NoAnswer);
        self.changed += usize::from(changed);
        self.before += usize::from(before);
        self.after += usize::from(after);
        self.fixed += usize::from(!before && after);
        self.broken += usize::from(before && !after);
    }

    fn row(&self, name: &str) -> String {
        let pct = |n: usize| n as f64 * 100.0 / self.total.max(1) as f64;
        format!(
            "{name}: {} 問  1 位 前 {:.1}% → 後 {:.1}%  補正が出た {}(直した {}、壊した {})  頼まない {}、答えなし {}\n",
            self.total,
            pct(self.before),
            pct(self.after),
            self.changed,
            self.fixed,
            self.broken,
            self.not_asked,
            self.no_answer
        )
    }
}

/// 答えを待つ。時間の上限に間に合わなければ `None`。
pub fn wait(ticket: &Ticket) -> Option<String> {
    loop {
        match ticket.poll() {
            Poll::Waiting => std::thread::sleep(Duration::from_millis(1)),
            Poll::Done(text) => return Some(text),
            Poll::Nothing => return None,
        }
    }
}

pub fn start(exe: &Path, model: &Path) -> Result<Zenz, Box<dyn Error>> {
    let zenz = Zenz::default();
    zenz.configure(vec![Launch::new(exe.to_path_buf(), model)]);
    zenz.set_enabled(true);
    let started = Instant::now();
    while zenz.state() == ZenzState::Starting && started.elapsed() < START_LIMIT {
        std::thread::sleep(Duration::from_millis(5));
    }
    match zenz.state() {
        ZenzState::Ready => Ok(zenz),
        ZenzState::NotInstalled => Err(format!(
            "{} か {}(と、隣の .meta.json)がありません",
            exe.display(),
            model.display()
        )
        .into()),
        state => Err(format!("Zenz を動かせません({state:?})").into()),
    }
}

/// いま画面に出ている文字。
pub fn shown(session: &Session) -> String {
    session.preedit().map(|p| p.text).unwrap_or_default()
}

pub fn run(
    converter: &Converter,
    cases: &[Case],
    options: &Options,
) -> Result<String, Box<dyn Error>> {
    let zenz = start(&options.exe, &options.model)?;
    let table = Arc::new(RomajiTable::builtin());
    let (mut all, mut english, mut japanese) =
        (Count::default(), Count::default(), Count::default());
    let mut tags: BTreeMap<&str, Count> = BTreeMap::new();
    let (mut misses_before, mut misses_after) = (Tally::default(), Tally::default());
    let (mut skipped, mut with_context) = (0, 0);
    let mut answer_ms: Vec<f64> = Vec::new();
    for case in cases.iter().step_by(options.every.max(1)) {
        let Some(keys) = typed_keys(&case.reading, options.style) else {
            skipped += 1;
            continue;
        };
        with_context += usize::from(!case.left_context.is_empty());
        // 設定は、製品の既定に合わせる(予測は、変換に関わらないので使わない)
        let mut session = Session::new(Arc::clone(&table));
        session.set_live(LiveOptions {
            enabled: true,
            ..LiveOptions::default()
        });
        session.set_prediction(false);
        session.set_typo_absorption(true);
        for key in keys.chars().map(Key::Char).chain([Key::Space]) {
            session.send_key(&KeyEvent::new(key), Some(converter));
        }
        let before = shown(&session);

        let reading = session.correction_reading().map(str::to_string);
        let ticket = reading.and_then(|r| zenz.request(&r, options.limit));
        let asked = match &ticket {
            None => Asked::No,
            Some(ticket) => {
                let started = Instant::now();
                match wait(ticket) {
                    None => Asked::NoAnswer,
                    Some(text) => {
                        answer_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                        session.apply_correction(converter, &ticket.reading, &text);
                        Asked::Answered
                    }
                }
            }
        };
        let after = shown(&session);
        let good = |text: &String| case.expected.contains(text);
        let (was, is) = (good(&before), good(&after));
        let wants_english = case.expected.iter().any(|e| has_letter(e));
        let by_language = if wants_english {
            &mut english
        } else {
            &mut japanese
        };
        for count in [&mut all, by_language] {
            count.add(asked, before != after, was, is);
        }
        for tag in &case.tags {
            tags.entry(tag)
                .or_default()
                .add(asked, before != after, was, is);
        }
        misses_before.add(&before, &case.expected, None);
        misses_after.add(&after, &case.expected, None);
        if options.failures && was != is {
            println!(
                "{}: {} → {}(正解 {})",
                if is { "直した" } else { "壊した" },
                before,
                after,
                case.expected.join("|")
            );
        }
    }
    if zenz.state() != ZenzState::Ready {
        return Err(format!("Zenz が途中で止まりました({:?})", zenz.state()).into());
    }

    let mut out = format!(
        "Zenz の補正(Space のあと、{} ms まで待つ。打てない文字があって飛ばした {skipped} 問、\
         直前の文がある {with_context} 問。直前の文は、まだ渡していない)\n",
        options.limit.as_millis()
    );
    out.push_str(&all.row("全体"));
    out.push_str(&japanese.row("日本語だけ"));
    out.push_str(&english.row("英語まじり"));
    for (tag, count) in &tags {
        out.push_str(&count.row(&format!("  {tag}")));
    }
    answer_ms.sort_by(f64::total_cmp);
    let at = |q: f64| {
        let last = answer_ms.len().saturating_sub(1);
        answer_ms
            .get((last as f64 * q).round() as usize)
            .copied()
            .unwrap_or(0.0)
    };
    out.push_str(&format!(
        "答えまでの時間(ms): p50 {:.0}  p90 {:.0}  最大 {:.0}\n",
        at(0.5),
        at(0.9),
        at(1.0)
    ));
    if options.miss_kinds {
        out.push_str(&format!("補正の前の{}", misses_before.render()));
        out.push_str(&format!("補正の後の{}", misses_after.render()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_fixed_and_broken_cases() {
        let mut count = Count::default();
        count.add(Asked::Answered, true, false, true);
        count.add(Asked::Answered, true, true, false);
        count.add(Asked::Answered, false, true, true);
        count.add(Asked::NoAnswer, false, false, false);
        count.add(Asked::No, false, true, true);
        assert_eq!((count.before, count.after), (3, 3));
        assert_eq!((count.changed, count.fixed, count.broken), (2, 1, 1));
        assert_eq!((count.not_asked, count.no_answer), (1, 1));
        assert!(count.row("全体").contains("前 60.0% → 後 60.0%"));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let none = Path::new("no-such-file");
        assert!(start(none, none).is_err());
    }
}

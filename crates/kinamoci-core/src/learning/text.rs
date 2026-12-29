//! 学習のテキストの形(`docs/dev/learning.md` の「形」)。UTF-8、タブ区切り。ファイルの読み書きはここではしない。
//!
//! ```text
//! # kinamoci-learning 1
//! w ⇥ きしゃ ⇥ 記者 ⇥ 3 ⇥ 20430 ⇥ 1
//! p ⇥ 新聞 ⇥ しんぶん ⇥ きしゃ ⇥ 記者 ⇥ 2 ⇥ 20430 ⇥ 1
//! r ⇥ きしゃ ⇥ 汽車 ⇥ 記者 ⇥ 記者
//! ```
//!
//! - `w`(語): 読み、表記、回数、最後に使った日、選んだ印(1 か 0)
//! - `p`(つながり): 前の文節の表記、前の文節の読み、読み、表記、回数、最後に使った日、選んだ印
//! - `r`(直近): 読み、直近の確定の表記(古い順)

use super::{Learned, Learning, MAX_RECENT, Rule, learnable};

/// 1 行目が、この形の印でない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownFormat;

const HEADER: &str = "# kinamoci-learning 1";

impl Learning {
    /// テキストにする。使った順(古いものが先)に書くので、読み込むと、同じ順で忘れていく。
    pub fn to_text(&self) -> String {
        let mut out = String::with_capacity(64 * (self.word_count + self.pair_count) + 64);
        out.push_str(HEADER);
        out.push('\n');

        let mut words: Vec<(&str, &Learned)> = self
            .words
            .iter()
            .flat_map(|(reading, list)| list.iter().map(move |l| (reading.as_str(), l)))
            .collect();
        words.sort_by_key(|(_, l)| l.seq);
        for (reading, l) in words {
            out.push_str(&format!(
                "w\t{reading}\t{}\t{}\t{}\t{}\n",
                l.surface,
                l.count,
                l.day,
                u8::from(l.chosen)
            ));
        }

        let mut pairs: Vec<(&(String, String, String), &Learned)> = self
            .pairs
            .iter()
            .flat_map(|(key, list)| list.iter().map(move |l| (key, l)))
            .collect();
        pairs.sort_by_key(|(_, l)| l.seq);
        for ((prev_surface, prev_reading, reading), l) in pairs {
            out.push_str(&format!(
                "p\t{prev_surface}\t{prev_reading}\t{reading}\t{}\t{}\t{}\t{}\n",
                l.surface,
                l.count,
                l.day,
                u8::from(l.chosen)
            ));
        }

        let mut recents: Vec<_> = self.recent.iter().collect();
        recents.sort_by(|a, b| a.0.cmp(b.0));
        for (reading, items) in recents {
            out.push_str(&format!("r\t{reading}"));
            for item in items {
                out.push('\t');
                out.push_str(item);
            }
            out.push('\n');
        }
        out
    }

    /// テキストから読む。読めない行は飛ばして、その数を返す。1 行目が違えば `Err`(ファイルの全体を使わない)。
    pub fn from_text(text: &str, rule: Rule) -> Result<(Learning, usize), UnknownFormat> {
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some(HEADER) {
            return Err(UnknownFormat);
        }
        let mut learning = Learning::with_rule(rule);
        let mut skipped = 0;
        for line in lines {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            if !learning.read_line(&fields) {
                skipped += 1;
            }
        }
        learning.trim();
        Ok((learning, skipped))
    }

    /// 1 行を足す。読めなければ `false`。
    fn read_line(&mut self, fields: &[&str]) -> bool {
        match fields {
            ["w", reading, surface, count, day, chosen] => {
                let Some(entry) = self.entry(surface, count, day, chosen) else {
                    return false;
                };
                if !learnable(reading, surface) {
                    return false;
                }
                let list = self.words.entry((*reading).to_string()).or_default();
                if list.iter().any(|l| l.surface == *surface) {
                    return false;
                }
                list.push(entry);
                self.word_count += 1;
                true
            }
            [
                "p",
                prev_surface,
                prev_reading,
                reading,
                surface,
                count,
                day,
                chosen,
            ] => {
                let Some(entry) = self.entry(surface, count, day, chosen) else {
                    return false;
                };
                if !learnable(reading, surface) || !learnable(prev_reading, prev_surface) {
                    return false;
                }
                let key = (
                    (*prev_surface).to_string(),
                    (*prev_reading).to_string(),
                    (*reading).to_string(),
                );
                let list = self.pairs.entry(key).or_default();
                if list.iter().any(|l| l.surface == *surface) {
                    return false;
                }
                list.push(entry);
                self.pair_count += 1;
                true
            }
            ["r", reading, items @ ..] if !items.is_empty() => {
                if !self.words.contains_key(*reading) {
                    return false;
                }
                let skip = items.len().saturating_sub(MAX_RECENT);
                self.recent.insert(
                    (*reading).to_string(),
                    items[skip..].iter().map(|s| (*s).to_string()).collect(),
                );
                true
            }
            _ => false,
        }
    }

    fn entry(&mut self, surface: &str, count: &str, day: &str, chosen: &str) -> Option<Learned> {
        let chosen = match chosen {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        Some(Learned {
            surface: surface.to_string(),
            count: count.parse().ok().filter(|&c| c > 0)?,
            day: day.parse().ok()?,
            chosen,
            seq: self.take_seq(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::Committed;
    use super::*;

    fn c<'a>(reading: &'a str, surface: &'a str, chosen: bool) -> Committed<'a> {
        Committed {
            reading,
            surface,
            chosen,
        }
    }

    fn sample() -> Learning {
        let mut learning = Learning::new();
        learning.record(
            None,
            &[c("しんぶん", "新聞", false), c("きしゃ", "記者", true)],
            100,
        );
        learning.record(None, &[c("きしゃ", "記者", true)], 101);
        learning.record(None, &[c("きしゃ", "汽車", false)], 102);
        learning
    }

    #[test]
    fn round_trips() {
        let learning = sample();
        let text = learning.to_text();
        assert!(text.starts_with("# kinamoci-learning 1\n"));
        let (loaded, skipped) = Learning::from_text(&text, Rule::default()).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(loaded.word_count(), learning.word_count());
        assert_eq!(loaded.pair_count(), learning.pair_count());
        assert_eq!(
            loaded.preferred(Some(("新聞", "しんぶん")), "きしゃ"),
            Some("記者")
        );
        // 書き直しても同じ
        assert_eq!(loaded.to_text(), text);
    }

    #[test]
    fn the_recent_window_survives_a_restart() {
        let mut learning = Learning::new();
        for _ in 0..10 {
            learning.record(None, &[c("きしゃ", "汽車", false)], 1);
        }
        for _ in 0..3 {
            learning.record(None, &[c("きしゃ", "記者", true)], 2);
        }
        assert_eq!(learning.preferred(None, "きしゃ"), Some("記者"));
        let (loaded, _) = Learning::from_text(&learning.to_text(), Rule::default()).unwrap();
        assert_eq!(loaded.preferred(None, "きしゃ"), Some("記者"));
    }

    #[test]
    fn skips_bad_lines_and_rejects_other_formats() {
        let text = "# kinamoci-learning 1\n\
                    w\tきしゃ\t記者\t2\t10\t1\n\
                    w\tきしゃ\t記者\t2\t10\t1\n\
                    w\tは\t葉\t1\t10\t0\n\
                    w\tきしゃ\t汽車\tx\t10\t0\n\
                    z\tなぞ\n\
                    # コメント\n\
                    \n";
        let (loaded, skipped) = Learning::from_text(text, Rule::default()).unwrap();
        assert_eq!(loaded.word_count(), 1);
        assert_eq!(skipped, 4);
        assert_eq!(
            Learning::from_text("# other 1\n", Rule::default()).err(),
            Some(UnknownFormat)
        );
        assert_eq!(
            Learning::from_text("", Rule::default()).err(),
            Some(UnknownFormat)
        );
    }

    #[test]
    fn loading_enforces_the_limits() {
        let mut text = String::from("# kinamoci-learning 1\n");
        for i in 0..(super::super::MAX_WORDS + 50) {
            // 重ならない、数字を含まない読み
            let a = char::from_u32('あ' as u32 + (i / 80) as u32).unwrap();
            let b = char::from_u32('あ' as u32 + (i % 80) as u32).unwrap();
            text.push_str(&format!("w\t{a}{b}ー\t語\t1\t10\t0\n"));
        }
        let (loaded, _) = Learning::from_text(&text, Rule::default()).unwrap();
        assert!(loaded.word_count() <= super::super::MAX_WORDS);
    }
}

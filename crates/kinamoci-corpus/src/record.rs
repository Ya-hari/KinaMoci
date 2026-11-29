//! 区切り直した文の書き方(1文が1行)。
//!
//! ```text
//! 記事の ID<TAB>train か held<TAB>読み<TAB>表記<TAB>語1 語2 …
//! ```
//!
//! 各語は `読みの文字の数,表記の文字の数,左ID,右ID,辞書の語なら1・そうでなければ0`。
//! 語の読みと表記は、文の読みと表記を、文字の数で先頭から切り分けると取り出せる。
//!
//! 例: `12\ttrain\tきょうはいいてんき\t今日はいい天気\t3,2,1913,1913,1 1,1,283,283,1 5,4,2459,2459,1`

use std::fmt::Write as _;

use kinamoci_core::align::Alignment;

/// 1語の長さと品詞。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordSpan {
    pub reading_len: usize,
    pub surface_len: usize,
    pub left_id: u16,
    pub right_id: u16,
    pub known: bool,
}

/// 区切り直した1文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub page_id: u64,
    pub held: bool,
    pub reading: String,
    pub surface: String,
    pub words: Vec<WordSpan>,
}

impl Record {
    pub fn from_alignment(page_id: u64, held: bool, alignment: &Alignment) -> Record {
        Record {
            page_id,
            held,
            reading: alignment.words.iter().map(|w| w.reading.as_str()).collect(),
            surface: alignment.words.iter().map(|w| w.surface.as_str()).collect(),
            words: alignment
                .words
                .iter()
                .map(|w| WordSpan {
                    reading_len: w.reading.chars().count(),
                    surface_len: w.surface.chars().count(),
                    left_id: w.left_id,
                    right_id: w.right_id,
                    known: w.known,
                })
                .collect(),
        }
    }

    /// 1行の文字列にする(改行は含まない)。
    pub fn to_line(&self) -> String {
        let mut line = format!(
            "{}\t{}\t{}\t{}\t",
            self.page_id,
            if self.held { "held" } else { "train" },
            self.reading,
            self.surface
        );
        for (i, w) in self.words.iter().enumerate() {
            if i > 0 {
                line.push(' ');
            }
            // `write!` で String に書き足す(`use std::fmt::Write` が必要)
            let _ = write!(
                line,
                "{},{},{},{},{}",
                w.reading_len,
                w.surface_len,
                w.left_id,
                w.right_id,
                u8::from(w.known)
            );
        }
        line
    }

    /// 1行を読む。形が違えば `None`。
    pub fn parse(line: &str) -> Option<Record> {
        let mut fields = line.split('\t');
        let page_id = fields.next()?.parse().ok()?;
        let held = match fields.next()? {
            "held" => true,
            "train" => false,
            _ => return None,
        };
        let reading = fields.next()?.to_string();
        let surface = fields.next()?.to_string();
        let mut words = Vec::new();
        for word in fields.next()?.split(' ') {
            let mut parts = word.split(',');
            words.push(WordSpan {
                reading_len: parts.next()?.parse().ok()?,
                surface_len: parts.next()?.parse().ok()?,
                left_id: parts.next()?.parse().ok()?,
                right_id: parts.next()?.parse().ok()?,
                known: parts.next()? == "1",
            });
        }
        Some(Record {
            page_id,
            held,
            reading,
            surface,
            words,
        })
    }

    /// 語ごとの (読み, 表記) を取り出す。
    // n-gram を数えるとき(語のつながりの統計)と、連接コストを数え直すときに使う
    #[allow(dead_code)]
    pub fn word_strings(&self) -> Vec<(String, String)> {
        let reading: Vec<char> = self.reading.chars().collect();
        let surface: Vec<char> = self.surface.chars().collect();
        let (mut r, mut s) = (0, 0);
        let mut list = Vec::new();
        for w in &self.words {
            let rw: String = reading
                .get(r..r + w.reading_len)
                .unwrap_or(&[])
                .iter()
                .collect();
            let sw: String = surface
                .get(s..s + w.surface_len)
                .unwrap_or(&[])
                .iter()
                .collect();
            list.push((rw, sw));
            r += w.reading_len;
            s += w.surface_len;
        }
        list
    }

    /// すべての語が辞書の語か。
    pub fn all_known(&self) -> bool {
        self.words.iter().all(|w| w.known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let line = "12\ttrain\tきょうはいいてんき\t今日はいい天気\t3,2,1913,1913,1 1,1,283,283,1 5,4,2459,2459,0";
        let record = Record::parse(line).unwrap();
        assert_eq!(record.to_line(), line);
        assert_eq!(
            record.word_strings(),
            [
                ("きょう".to_string(), "今日".to_string()),
                ("は".to_string(), "は".to_string()),
                ("いいてんき".to_string(), "いい天気".to_string()),
            ]
        );
        assert!(!record.all_known());
        assert!(Record::parse("x\ttrain\ta\tb\t1,1,1,1,1").is_none());
        assert!(Record::parse("1\tother\ta\tb\t1,1,1,1,1").is_none());
    }
}

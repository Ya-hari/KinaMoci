//! ユーザー辞書のテキストの形(`docs/dev/learning.md` の「保存先と形」)。UTF-8、タブ区切り。ファイルの読み書きはここではしない。
//!
//! ```text
//! # kinamoci-user-dictionary 1
//! きなもち ⇥ KinaMoci ⇥ 名詞 ⇥ メモ ⇥ 20430
//! ```
//!
//! 読み、表記、品詞(`名詞`・`人名`・…、または `id:左:右`)、メモ(空でよい)、登録した日。登録の古い順。

use super::{Pos, UserDictionary, UserWord};

const HEADER: &str = "# kinamoci-user-dictionary 1";

/// 知らない形式(先頭行が違う)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownFormat;

/// メモのタブと改行は、空白にする(1 行 1 語を保つため)。
fn clean_memo(memo: &str) -> String {
    memo.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl UserDictionary {
    /// ファイルに書く文字列。
    pub fn to_text(&self) -> String {
        let mut text = String::from(HEADER);
        text.push('\n');
        for w in self.words() {
            text.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                w.reading,
                w.surface,
                w.pos.name(),
                clean_memo(&w.memo),
                w.day
            ));
        }
        text
    }

    /// ファイルから読む。読めない行は飛ばして、その数を返す。先頭行が違えば、`UnknownFormat`。
    pub fn from_text(text: &str) -> Result<(UserDictionary, usize), UnknownFormat> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some(HEADER) {
            return Err(UnknownFormat);
        }
        let mut dictionary = UserDictionary::new();
        let mut skipped = 0;
        for line in lines {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if !parse_line(line).is_some_and(|word| dictionary.add(word)) {
                skipped += 1;
            }
        }
        Ok((dictionary, skipped))
    }
}

fn parse_line(line: &str) -> Option<UserWord> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 3 {
        return None;
    }
    Some(UserWord {
        reading: f[0].to_string(),
        surface: f[1].to_string(),
        pos: Pos::from_name(f[2])?,
        memo: f.get(3).map(|m| m.to_string()).unwrap_or_default(),
        day: f.get(4).and_then(|d| d.parse().ok()).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::word;
    use super::*;

    #[test]
    fn round_trips() {
        let mut d = UserDictionary::new();
        d.add(word("きなもち", "KinaMoci"));
        let mut w = word("たなか", "田中");
        w.pos = Pos::Person;
        w.memo = "メモ\tです".into();
        d.add(w);
        let mut ids = word("ぎょうむ", "業務");
        ids.pos = Pos::Ids {
            left: 12,
            right: 34,
        };
        d.add(ids);
        let (back, skipped) = UserDictionary::from_text(&d.to_text()).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(back.len(), 3);
        assert_eq!(back.lookup("たなか").next().unwrap().memo, "メモ です");
        assert_eq!(
            back.lookup("ぎょうむ").next().unwrap().pos,
            Pos::Ids {
                left: 12,
                right: 34
            }
        );
    }

    #[test]
    fn skips_bad_lines_and_rejects_other_formats() {
        let text = "# kinamoci-user-dictionary 1\nあ\t亜\t名詞\t\t1\nだめ\n\nabc\tx\t名詞\n";
        let (d, skipped) = UserDictionary::from_text(text).unwrap();
        assert_eq!((d.len(), skipped), (1, 2));
        assert!(UserDictionary::from_text("hello\n").is_err());
        assert!(UserDictionary::from_text("").is_err());
    }
}

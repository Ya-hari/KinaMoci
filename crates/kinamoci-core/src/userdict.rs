//! ユーザー辞書(利用者が自分で登録した語)。形と考え方は `docs/dev/learning.md` の「ユーザー辞書」。
//!
//! - 登録した語は、文節の読みが同じなら必ず 1 位([`UserDictionary::promote`])。自動では消えない
//! - ラティスにも、とても選ばれやすいコストで入る(`Converter` が、変換のたびに [`UserDictionary::words_at`] で引く)
//! - 同じ読みに何語かあれば、あとから登録した(直した)ものが上
//! - ファイルの読み書きはここではしない(`text`)。取り込みは `import`

mod import;
mod text;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

pub use import::{
    ImportResult, decode_text, from_atok, from_kinamoci, from_microsoft_ime, from_mozc, read_export,
};
pub use text::UnknownFormat;

/// 登録できる語の数の上限(取り込みの目安)。
pub const MAX_WORDS: usize = 100_000;

/// 品詞(利用者が選ぶ種類)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pos {
    Noun,
    Person,
    Place,
    Org,
    /// 短縮よみ
    Short,
    Emoticon,
    Other,
    /// 連接表の番号をそのまま使う(候補から登録したとき)
    Ids {
        left: u16,
        right: u16,
    },
}

impl Pos {
    /// 画面とファイルでの名前。
    pub fn name(self) -> String {
        match self {
            Pos::Noun => "名詞".into(),
            Pos::Person => "人名".into(),
            Pos::Place => "地名".into(),
            Pos::Org => "組織".into(),
            Pos::Short => "短縮よみ".into(),
            Pos::Emoticon => "顔文字".into(),
            Pos::Other => "そのほか".into(),
            Pos::Ids { left, right } => format!("id:{left}:{right}"),
        }
    }

    /// 名前から。知らない名前は `None`。
    pub fn from_name(name: &str) -> Option<Pos> {
        Some(match name {
            "名詞" => Pos::Noun,
            "人名" => Pos::Person,
            "地名" => Pos::Place,
            "組織" => Pos::Org,
            "短縮よみ" => Pos::Short,
            "顔文字" => Pos::Emoticon,
            "そのほか" => Pos::Other,
            _ => {
                let rest = name.strip_prefix("id:")?;
                let (left, right) = rest.split_once(':')?;
                Pos::Ids {
                    left: left.parse().ok()?,
                    right: right.parse().ok()?,
                }
            }
        })
    }
}

/// 登録した語 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserWord {
    pub reading: String,
    pub surface: String,
    pub pos: Pos,
    pub memo: String,
    /// 登録した日(1970-01-01 からの日数)
    pub day: u32,
}

/// 登録できる読みか(ひらがなと長音符だけ。空は不可)。
pub fn valid_reading(reading: &str) -> bool {
    !reading.is_empty()
        && reading
            .chars()
            .all(|c| ('\u{3041}'..='\u{3096}').contains(&c) || c == 'ー')
}

fn valid_surface(surface: &str) -> bool {
    !surface.is_empty() && !surface.chars().any(|c| c.is_control())
}

/// ユーザー辞書。登録の古い順に持つ(あとのものが新しい)。
#[derive(Debug, Default, Clone)]
pub struct UserDictionary {
    words: Vec<UserWord>,
    /// 読み → `words` の添字(古い順)
    index: HashMap<String, Vec<usize>>,
    max_reading_chars: usize,
    generation: u64,
}

/// 全部の Session と変換器で共有する形。
pub type SharedUserDictionary = Arc<RwLock<UserDictionary>>;

impl UserDictionary {
    pub fn new() -> UserDictionary {
        UserDictionary::default()
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// 変わるたびに増える数(保存の見張り用)。
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// 登録の古い順。
    pub fn words(&self) -> &[UserWord] {
        &self.words
    }

    fn reindex(&mut self) {
        self.index.clear();
        self.max_reading_chars = 0;
        for (i, w) in self.words.iter().enumerate() {
            self.index.entry(w.reading.clone()).or_default().push(i);
            self.max_reading_chars = self.max_reading_chars.max(w.reading.chars().count());
        }
        self.generation += 1;
    }

    /// 登録する。読み・表記が正しくなければ `false`。同じ読みと表記がすでにあれば、品詞とメモを直して、いちばん新しい扱いにする。
    /// 上限を超えるときも `false`。
    pub fn add(&mut self, word: UserWord) -> bool {
        if !valid_reading(&word.reading) || !valid_surface(&word.surface) {
            return false;
        }
        let existing = self
            .words
            .iter()
            .position(|w| w.reading == word.reading && w.surface == word.surface);
        match existing {
            Some(i) => {
                self.words.remove(i);
            }
            None if self.words.len() >= MAX_WORDS => return false,
            None => {}
        }
        self.words.push(word);
        self.reindex();
        true
    }

    /// 同じ読みと表記を、別の内容に直す(読みや表記を変えてもよい)。元がなければ `false`。
    pub fn update(&mut self, reading: &str, surface: &str, new: UserWord) -> bool {
        if !valid_reading(&new.reading) || !valid_surface(&new.surface) {
            return false;
        }
        let Some(i) = self
            .words
            .iter()
            .position(|w| w.reading == reading && w.surface == surface)
        else {
            return false;
        };
        self.words.remove(i);
        self.words
            .retain(|w| !(w.reading == new.reading && w.surface == new.surface));
        self.words.push(new);
        self.reindex();
        true
    }

    /// 消す。あれば `true`。
    pub fn remove(&mut self, reading: &str, surface: &str) -> bool {
        let before = self.words.len();
        self.words
            .retain(|w| !(w.reading == reading && w.surface == surface));
        let removed = self.words.len() != before;
        if removed {
            self.reindex();
        }
        removed
    }

    /// 全部消す。
    pub fn clear(&mut self) {
        self.words.clear();
        self.reindex();
    }

    /// 読みがちょうど `reading` の語。新しいものが先。
    pub fn lookup(&self, reading: &str) -> impl Iterator<Item = &UserWord> {
        self.index
            .get(reading)
            .into_iter()
            .flat_map(|ids| ids.iter().rev())
            .map(|&i| &self.words[i])
    }

    /// `chars[start..]` の頭に合う語(読みの長さごと)を、`(読みの長さ, 語)` で返す。ラティスに置くため。
    pub fn words_at(&self, chars: &[char], start: usize) -> Vec<(usize, &UserWord)> {
        let mut found = Vec::new();
        if self.is_empty() {
            return found;
        }
        let longest = self.max_reading_chars.min(chars.len() - start);
        for len in 1..=longest {
            let reading: String = chars[start..start + len].iter().collect();
            for w in self.lookup(&reading) {
                found.push((len, w));
            }
        }
        found
    }

    /// 文節の読みが登録した語と同じなら、その表記を候補の先頭に出す(新しい登録が先頭)。
    /// 候補になかった表記も足す。先頭に出したら `true`。
    pub fn promote(&self, reading: &str, candidates: &mut Vec<String>) -> bool {
        let surfaces: Vec<&str> = self.lookup(reading).map(|w| w.surface.as_str()).collect();
        if surfaces.is_empty() {
            return false;
        }
        candidates.retain(|c| !surfaces.contains(&c.as_str()));
        for (n, surface) in surfaces.iter().enumerate() {
            candidates.insert(n, (*surface).to_string());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn word(reading: &str, surface: &str) -> UserWord {
        UserWord {
            reading: reading.into(),
            surface: surface.into(),
            pos: Pos::Noun,
            memo: String::new(),
            day: 20430,
        }
    }

    #[test]
    fn registered_words_come_first_newest_first() {
        let mut d = UserDictionary::new();
        assert!(d.add(word("きなもち", "KinaMoci")));
        assert!(d.add(word("きなもち", "きなもち君")));
        let mut candidates = vec!["黄な餅".to_string(), "KinaMoci".to_string()];
        assert!(d.promote("きなもち", &mut candidates));
        assert_eq!(candidates, ["きなもち君", "KinaMoci", "黄な餅"]);
        assert!(!d.promote("ほか", &mut candidates));
    }

    #[test]
    fn adding_the_same_word_again_makes_it_newest() {
        let mut d = UserDictionary::new();
        d.add(word("あ", "亜"));
        d.add(word("あ", "阿"));
        d.add(word("あ", "亜"));
        assert_eq!(d.len(), 2);
        assert_eq!(d.lookup("あ").next().unwrap().surface, "亜");
    }

    #[test]
    fn bad_words_are_rejected() {
        let mut d = UserDictionary::new();
        assert!(!d.add(word("", "x")));
        assert!(!d.add(word("abc", "x")));
        assert!(!d.add(word("あ", "")));
        assert!(!d.add(word("あ", "a\tb")));
        assert!(d.is_empty());
    }

    #[test]
    fn update_and_remove() {
        let mut d = UserDictionary::new();
        d.add(word("あ", "亜"));
        assert!(d.update("あ", "亜", word("い", "伊")));
        assert_eq!(d.lookup("あ").count(), 0);
        assert_eq!(d.lookup("い").count(), 1);
        assert!(!d.update("あ", "亜", word("う", "宇")));
        assert!(d.remove("い", "伊"));
        assert!(!d.remove("い", "伊"));
        assert!(d.is_empty());
    }

    #[test]
    fn words_at_finds_every_length() {
        let mut d = UserDictionary::new();
        d.add(word("きな", "KINA"));
        d.add(word("きなもち", "KinaMoci"));
        let chars: Vec<char> = "きなもちです".chars().collect();
        let found = d.words_at(&chars, 0);
        assert_eq!(found.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [2, 4]);
        assert!(d.words_at(&chars, 1).is_empty());
    }

    #[test]
    fn generation_changes_only_on_change() {
        let mut d = UserDictionary::new();
        let g = d.generation();
        assert!(!d.remove("あ", "亜"));
        assert_eq!(d.generation(), g);
        d.add(word("あ", "亜"));
        assert_ne!(d.generation(), g);
    }
}

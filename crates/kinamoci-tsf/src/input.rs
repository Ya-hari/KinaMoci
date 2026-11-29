//! キー入力から、入力中の文字列(プリエディット)の変化を決める部分。
//!
//! TSF(Windows の API)には依存しないので、どの OS でもテストできる。
//! ここで決めるのは「このキーを IME が受け取るか」と「入力中の文字列をどう変えるか」だけで、
//! 実際にアプリの画面に反映する処理は `text_service.rs` が行う。
//!
//! いまは変換の前の段階で、ローマ字をひらがなにして出すだけ。
//! Space と Enter は、ひらがなのまま確定する(変換は、エンジンをつなぐ PR で足す)。
//! IME のオン・オフの切り替えもまだない(Win+Space で KinaMoci を選んでいる間は、いつも日本語入力)。

use std::sync::Arc;

use kinamoci_core::romaji::{Composer, RomajiTable};

/// 押されたキーの種類(Windows の仮想キーコードを、この形に直してから渡す)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// 文字が出るキー(Shift や CapsLock のあとの文字。キーボードの配列に従った結果)
    Char(char),
    Backspace,
    Enter,
    Space,
    Escape,
    /// Shift・Ctrl・Alt・CapsLock など、それだけでは何も入力しないキー
    Modifier,
    /// 矢印・Tab・Home・End・ファンクションキーなど
    Other,
}

/// キーを受け取ったときの、IME の動き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// IME は何もしない。キーはそのままアプリに渡る
    Pass,
    /// 1文字入力する(入力中の文字列に足す)。キーは IME が受け取る
    Append(char),
    /// 入力中の文字列の最後の1文字を消す。キーは IME が受け取る
    Backspace,
    /// 入力中の文字列をひらがなのまま確定する。キーは IME が受け取る(アプリには渡さない)
    Commit,
    /// 入力中の文字列を捨てる。キーは IME が受け取る
    Cancel,
}

impl Decision {
    /// このキーを IME が受け取るか(true ならアプリには渡らない)。
    pub fn is_eaten(self) -> bool {
        self != Decision::Pass
    }
}

/// 入力中でないとき、このキーから入力を始めるか。
/// 英字と、ローマ字の表で記号になるもの(`,` `.` `-` `[` `]` `/` `?` `!` `~`)。数字や空白は、そのままアプリに渡す。
fn starts_input(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, ',' | '.' | '-' | '[' | ']' | '/' | '?' | '!' | '~')
}

/// キーを受け取ったときの動きを決める。
///
/// `composing` は、入力中の文字列があるか。`ctrl_or_alt` は、Ctrl か Alt が押されているか。
///
/// 入力中に、文字でも編集でもないキー(矢印・Tab・Ctrl+C など)が来たら、入力中の文字列を確定して、そのキーは捨てる。
/// TSF では、キーを受け取らないと答えたあとで確定できないので、「確定してからアプリに渡す」ことはできない。
/// 確定するだけにしておけば、入力中の文字列が、アプリの操作(カーソルの移動など)に巻き込まれない。
pub fn decide(composing: bool, key: Key, ctrl_or_alt: bool) -> Decision {
    if key == Key::Modifier {
        return Decision::Pass;
    }
    if ctrl_or_alt {
        return if composing {
            Decision::Commit
        } else {
            Decision::Pass
        };
    }
    match key {
        Key::Char(c) if composing && !c.is_control() => Decision::Append(c),
        Key::Char(c) if starts_input(c) => Decision::Append(c),
        Key::Backspace if composing => Decision::Backspace,
        Key::Enter | Key::Space if composing => Decision::Commit,
        Key::Escape if composing => Decision::Cancel,
        Key::Char(_) | Key::Other if composing => Decision::Commit,
        _ => Decision::Pass,
    }
}

/// 入力中の文字列。
pub struct Preedit {
    table: Arc<RomajiTable>,
    /// 打ったローマ字(Backspace で1文字戻すため、かなにしたあとも持っておく)
    raw: Vec<char>,
    composer: Composer,
}

impl Preedit {
    pub fn new(table: Arc<RomajiTable>) -> Preedit {
        let composer = Composer::new(Arc::clone(&table));
        Preedit {
            table,
            raw: Vec::new(),
            composer,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    /// 1文字入力する。
    pub fn push(&mut self, c: char) {
        self.raw.push(c);
        self.composer.push(c);
    }

    /// 最後に打った1文字を取り消す。
    pub fn backspace(&mut self) {
        if self.raw.pop().is_none() {
            return;
        }
        self.composer = Composer::new(Arc::clone(&self.table));
        for &c in &self.raw {
            self.composer.push(c);
        }
    }

    pub fn clear(&mut self) {
        self.raw.clear();
        self.composer.clear();
    }

    /// 画面に出す文字列。かなのあとに、まだかなにならないローマ字が続く(例: `きょうh`)。
    pub fn text(&self) -> String {
        self.composer.preedit()
    }

    /// 確定する文字列。保留中のローマ字も確定させる(`n` は `ん` になる)。
    pub fn commit_text(&self) -> String {
        let mut composer = Composer::new(Arc::clone(&self.table));
        for &c in &self.raw {
            composer.push(c);
        }
        composer.flush();
        composer.kana()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preedit() -> Preedit {
        Preedit::new(Arc::new(RomajiTable::builtin()))
    }

    fn type_str(p: &mut Preedit, s: &str) {
        for c in s.chars() {
            p.push(c);
        }
    }

    #[test]
    fn romaji_becomes_hiragana() {
        let mut p = preedit();
        type_str(&mut p, "kyouh");
        // かなになった部分のあとに、保留中のローマ字が続く
        assert_eq!(p.text(), "きょうh");
        type_str(&mut p, "a");
        assert_eq!(p.text(), "きょうは");
        assert_eq!(p.commit_text(), "きょうは");
    }

    #[test]
    fn pending_n_becomes_n_when_committed() {
        let mut p = preedit();
        type_str(&mut p, "nihon");
        assert_eq!(p.text(), "にほn");
        assert_eq!(p.commit_text(), "にほん");
    }

    #[test]
    fn backspace_undoes_one_typed_character() {
        let mut p = preedit();
        type_str(&mut p, "kyou");
        p.backspace();
        // 「きょう」は ky・o・u の3回で、最後の u を消すと「きょ」
        assert_eq!(p.text(), "きょ");
        p.backspace();
        p.backspace();
        assert_eq!(p.text(), "k");
        p.backspace();
        assert!(p.is_empty());
        // 空のときの Backspace は何もしない
        p.backspace();
        assert!(p.is_empty());
    }

    #[test]
    fn clear_empties_the_preedit() {
        let mut p = preedit();
        type_str(&mut p, "abc");
        p.clear();
        assert!(p.is_empty());
        assert_eq!(p.text(), "");
    }

    #[test]
    fn letters_start_input_but_digits_and_space_pass() {
        assert_eq!(decide(false, Key::Char('k'), false), Decision::Append('k'));
        assert_eq!(decide(false, Key::Char('-'), false), Decision::Append('-'));
        assert_eq!(decide(false, Key::Char('1'), false), Decision::Pass);
        assert_eq!(decide(false, Key::Space, false), Decision::Pass);
        assert_eq!(decide(false, Key::Enter, false), Decision::Pass);
        assert_eq!(decide(false, Key::Backspace, false), Decision::Pass);
        assert_eq!(decide(false, Key::Escape, false), Decision::Pass);
        assert_eq!(decide(false, Key::Other, false), Decision::Pass);
    }

    #[test]
    fn while_composing_keys_are_taken() {
        assert_eq!(decide(true, Key::Char('a'), false), Decision::Append('a'));
        // 入力中は、数字もそのまま入力中の文字列に入る
        assert_eq!(decide(true, Key::Char('1'), false), Decision::Append('1'));
        assert_eq!(decide(true, Key::Backspace, false), Decision::Backspace);
        assert_eq!(decide(true, Key::Enter, false), Decision::Commit);
        assert_eq!(decide(true, Key::Space, false), Decision::Commit);
        assert_eq!(decide(true, Key::Escape, false), Decision::Cancel);
        // 矢印キーなどは、確定するだけで、アプリには渡さない(入力中の文字列を、アプリの操作に巻き込まない)
        assert_eq!(decide(true, Key::Other, false), Decision::Commit);
        assert!(Decision::Commit.is_eaten());
        assert!(!Decision::Pass.is_eaten());
    }

    #[test]
    fn modifier_keys_never_change_the_state() {
        assert_eq!(decide(true, Key::Modifier, false), Decision::Pass);
        assert_eq!(decide(false, Key::Modifier, true), Decision::Pass);
    }

    #[test]
    fn shortcuts_are_not_taken() {
        // Ctrl+C など。入力中でなければ触らない。入力中なら、確定するだけ
        assert_eq!(decide(false, Key::Char('c'), true), Decision::Pass);
        assert_eq!(decide(true, Key::Char('c'), true), Decision::Commit);
    }
}

//! 入力中の状態(Session)。キーを受け取って、入力中の文字列と、確定する文字列を決める。形と動きは `docs/ime.md`。
//!
//! 状態は 3 つ: **直接**(入力中でない)、**入力**(読みを打っている)、**変換**(候補を選んでいる)。
//! 画面やパイプには依存しない(キー → 結果の、純粋な状態機械)ので、どの OS でも、単体でテストできる。
//! 変換には、変換器(`Converter`)を、呼び出しごとに渡す(サーバーが、読み込み終わった変換器を渡す。まだなら `None`)。
//!
//! 変換は、文全体を 1 つの単位として行う(文節に分けるのは、あとの PR)。

use std::sync::Arc;

use kinamoci_dict::kana;

use crate::Converter;
use crate::romaji::{Composer, RomajiTable};

/// 変換の候補として、変換器に求める件数(N-best)。
pub const NBEST: usize = 10;

/// 押されたキー。Windows の仮想キーコードには依存しない(DLL が、この形に直して送る)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// 文字が出るキー(キーボード配列と、Shift・CapsLock が反映された結果の 1 文字)
    Char(char),
    Space,
    Enter,
    Backspace,
    Delete,
    Escape,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// 上のどれでもない、文字の出ないキー(ファンクションキーなど)。入力中なら、読みのまま確定して捨てる
    Other,
}

/// 修飾キー。`Char` の Shift は、文字に反映済みなので、`shift` が意味を持つのは、Shift+Space などだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// キー 1 回の入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyEvent {
    /// 修飾キーなしのキー。
    pub fn new(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            modifiers: Modifiers::default(),
        }
    }

    /// 修飾キーつきのキー。
    pub fn with(key: Key, modifiers: Modifiers) -> KeyEvent {
        KeyEvent { key, modifiers }
    }

    /// 文字のキー。
    pub fn char(c: char) -> KeyEvent {
        KeyEvent::new(Key::Char(c))
    }

    fn ctrl_or_alt(&self) -> bool {
        self.modifiers.ctrl || self.modifiers.alt
    }
}

/// 入力中の文字列の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreeditState {
    /// 読みを入力している(点線の下線)
    Input,
    /// 変換後の候補を選んでいる(実線の下線)
    Converting,
}

/// 画面に出す、入力中(下線つき)の文字列。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    /// `text` の中の位置(文字の数。Unicode のコードポイント単位)。いまは、いつも末尾
    pub cursor: usize,
    pub state: PreeditState,
}

/// キーの結果に添える、知らせたいこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// 変換器が、まだ使えない(読み込み中・読み込みの失敗)。読みのまま確定した
    EngineNotReady,
}

/// キーを処理した結果。DLL が、画面に反映する内容。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    /// このキーを、IME が受け取ったか(`false` なら、アプリに渡す)
    pub consumed: bool,
    /// 確定した文字列(アプリに挿入する)
    pub committed: Option<String>,
    /// 入力中の文字列。`None` なら、入力中ではない(あれば消す)
    pub preedit: Option<Preedit>,
    pub notice: Option<Notice>,
}

impl Output {
    fn passed() -> Output {
        Output::default()
    }
}

/// 入力中の読み。打ったローマ字を持っておき(Backspace で 1 文字戻すため)、かなにして見せる。
///
/// Mozc(Google 日本語入力)の動きに揃えてある:
/// - かなにならない英字は、全角で残る(`abc` → `あｂｃ`)
/// - 大文字を打つと、そこから先は、ローマ字にせず、半角の英字のまま(`Abc` → `Abc`、`Rust` → `Rust`)
struct InputBuffer {
    table: Arc<RomajiTable>,
    raw: Vec<char>,
    /// 大文字を打った位置(`raw` の添え字)。そこから先は、英字のまま
    literal_from: Option<usize>,
}

/// 半角の英字(ASCII の英字)を、全角にする。ほかの文字は、そのまま。
fn fullwidth_letters(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphabetic() {
                // 全角の英字は、半角の英字から 0xFEE0 離れている
                char::from_u32(c as u32 + 0xFEE0).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

impl InputBuffer {
    fn new(table: Arc<RomajiTable>) -> InputBuffer {
        InputBuffer {
            table,
            raw: Vec::new(),
            literal_from: None,
        }
    }

    /// 読み(ひらがななど)から作る。変換から、入力に戻るときに使う。
    fn from_reading(table: Arc<RomajiTable>, reading: &str) -> InputBuffer {
        let mut buffer = InputBuffer::new(table);
        for c in reading.chars() {
            buffer.push(c);
        }
        buffer
    }

    fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    fn push(&mut self, c: char) {
        if self.literal_from.is_none() && c.is_ascii_uppercase() {
            self.literal_from = Some(self.raw.len());
        }
        self.raw.push(c);
    }

    fn backspace(&mut self) {
        if self.raw.pop().is_none() {
            return;
        }
        if self.literal_from.is_some_and(|from| from >= self.raw.len()) {
            self.literal_from = None;
        }
    }

    /// ローマ字にする部分と、英字のままの部分に分ける。
    fn split(&self) -> (&[char], &[char]) {
        let at = self.literal_from.unwrap_or(self.raw.len());
        self.raw.split_at(at)
    }

    fn composer(&self, romaji: &[char]) -> Composer {
        let mut composer = Composer::new(Arc::clone(&self.table));
        for &c in romaji {
            composer.push(c);
        }
        composer
    }

    /// 画面に出す文字列(かなのあとに、まだかなにならないローマ字が続く。例: `きょうｈ`)。
    fn text(&self) -> String {
        let (romaji, literal) = self.split();
        let mut text = fullwidth_letters(&self.composer(romaji).preedit());
        text.extend(literal);
        text
    }

    /// 確定する読み。保留中のローマ字も確定させる(`n` は `ん` になる。かなにならない英字は全角)。
    fn reading(&self) -> String {
        let (romaji, literal) = self.split();
        let mut composer = self.composer(romaji);
        composer.flush();
        let mut reading = fullwidth_letters(&composer.kana());
        reading.extend(literal);
        reading
    }
}

/// 入力中でないとき、このキーから入力を始めるか。英字と、ローマ字の表で記号になるもの。数字や空白は、アプリに渡す。
fn starts_input(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, ',' | '.' | '-' | '[' | ']' | '/' | '?' | '!' | '~')
}

/// 変換の候補の一覧: 変換器の N-best(同じ表記は 1 つ)→ 読みのひらがな → カタカナ(まだ入っていないもの)。
pub fn candidate_list(converter: &Converter, reading: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    let mut push = |text: String| {
        if !text.is_empty() && !list.contains(&text) {
            list.push(text);
        }
    };
    for conversion in converter.nbest(reading, NBEST) {
        push(conversion.text());
    }
    push(reading.to_string());
    push(kana::hiragana_to_katakana(reading));
    list
}

enum State {
    Direct,
    Input(InputBuffer),
    Converting {
        /// 変換した読み(入力に戻るとき、これに戻す)
        reading: String,
        candidates: Vec<String>,
        selected: usize,
    },
}

/// キーに対する、IME の動き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// 何もしない(アプリに渡す)
    Pass,
    /// 文字を読みに足す(直接からは、入力を始める)
    Append(char),
    Backspace,
    Convert,
    CommitInput,
    Cancel,
    /// 読みのまま確定して、そのキーは捨てる
    CommitInputSwallow,
    NextCandidate,
    PrevCandidate,
    CommitSelected,
    BackToInput,
    /// 選んでいる候補で確定して、その文字から、新しい入力を始める
    CommitSelectedThenAppend(char),
    /// 選んでいる候補で確定して、そのキーは捨てる
    CommitSelectedSwallow,
}

/// 入力中の状態。1 つの入力の窓口(スレッド)につき 1 つ。
pub struct Session {
    table: Arc<RomajiTable>,
    state: State,
}

impl Session {
    pub fn new(table: Arc<RomajiTable>) -> Session {
        Session {
            table,
            state: State::Direct,
        }
    }

    /// 入力中(入力か変換)か。
    pub fn is_composing(&self) -> bool {
        !matches!(self.state, State::Direct)
    }

    /// 変換中の、候補の一覧と、選んでいる番号(候補ウィンドウ用)。変換中でなければ `None`。
    pub fn candidates(&self) -> Option<(&[String], usize)> {
        match &self.state {
            State::Converting {
                candidates,
                selected,
                ..
            } => Some((candidates, *selected)),
            _ => None,
        }
    }

    /// いま画面に出す、入力中の文字列。
    pub fn preedit(&self) -> Option<Preedit> {
        match &self.state {
            State::Direct => None,
            State::Input(buffer) => {
                let text = buffer.text();
                Some(Preedit {
                    cursor: text.chars().count(),
                    text,
                    state: PreeditState::Input,
                })
            }
            State::Converting {
                candidates,
                selected,
                ..
            } => {
                let text = candidates[*selected].clone();
                Some(Preedit {
                    cursor: text.chars().count(),
                    text,
                    state: PreeditState::Converting,
                })
            }
        }
    }

    fn action(&self, event: &KeyEvent) -> Action {
        let shift = event.modifiers.shift;
        match &self.state {
            State::Direct => match event.key {
                Key::Char(c) if !event.ctrl_or_alt() && starts_input(c) => Action::Append(c),
                _ => Action::Pass,
            },
            State::Input(_) => {
                if event.ctrl_or_alt() {
                    return Action::CommitInputSwallow;
                }
                match event.key {
                    Key::Char(c) if !c.is_control() => Action::Append(c),
                    Key::Backspace => Action::Backspace,
                    Key::Space => Action::Convert,
                    Key::Enter => Action::CommitInput,
                    Key::Escape => Action::Cancel,
                    // 矢印・Tab・Home・End など: 読みのまま確定して、アプリの操作に巻き込まない
                    _ => Action::CommitInputSwallow,
                }
            }
            State::Converting { .. } => {
                if event.ctrl_or_alt() {
                    return Action::CommitSelectedSwallow;
                }
                match event.key {
                    Key::Space | Key::Tab if shift => Action::PrevCandidate,
                    Key::Space | Key::Tab | Key::Down => Action::NextCandidate,
                    Key::Up => Action::PrevCandidate,
                    Key::Enter => Action::CommitSelected,
                    Key::Escape | Key::Backspace => Action::BackToInput,
                    Key::Char(c) if !c.is_control() => Action::CommitSelectedThenAppend(c),
                    _ => Action::CommitSelectedSwallow,
                }
            }
        }
    }

    /// このキーを、IME が受け取るか(アプリに渡さないか)。**状態は変えない。**
    pub fn test_key(&self, event: &KeyEvent) -> bool {
        self.action(event) != Action::Pass
    }

    /// キーを処理する。`engine` は、変換に使う変換器(まだ使えなければ `None`)。
    pub fn send_key(&mut self, event: &KeyEvent, engine: Option<&Converter>) -> Output {
        let action = self.action(event);
        match action {
            Action::Pass => Output::passed(),
            Action::Append(c) => {
                match &mut self.state {
                    State::Input(buffer) => buffer.push(c),
                    _ => {
                        let mut buffer = InputBuffer::new(Arc::clone(&self.table));
                        buffer.push(c);
                        self.state = State::Input(buffer);
                    }
                }
                self.shown()
            }
            Action::Backspace => {
                if let State::Input(buffer) = &mut self.state {
                    buffer.backspace();
                    if buffer.is_empty() {
                        self.state = State::Direct;
                    }
                }
                self.shown()
            }
            Action::Convert => self.convert(engine),
            Action::CommitInput | Action::CommitInputSwallow => self.commit_now(),
            Action::Cancel => {
                self.state = State::Direct;
                self.shown()
            }
            Action::NextCandidate | Action::PrevCandidate => {
                if let State::Converting {
                    candidates,
                    selected,
                    ..
                } = &mut self.state
                {
                    let n = candidates.len();
                    *selected = if action == Action::NextCandidate {
                        (*selected + 1) % n
                    } else {
                        (*selected + n - 1) % n
                    };
                }
                self.shown()
            }
            Action::CommitSelected | Action::CommitSelectedSwallow => self.commit_now(),
            Action::BackToInput => {
                if let State::Converting { reading, .. } = &self.state {
                    let buffer = InputBuffer::from_reading(Arc::clone(&self.table), reading);
                    self.state = State::Input(buffer);
                }
                self.shown()
            }
            Action::CommitSelectedThenAppend(c) => {
                let committed = self.take_committed();
                let mut buffer = InputBuffer::new(Arc::clone(&self.table));
                buffer.push(c);
                self.state = State::Input(buffer);
                let mut output = self.shown();
                output.committed = committed;
                output
            }
        }
    }

    /// 入力中の読みを変換して、変換に入る。変換器がまだなら、読みのまま確定する。
    fn convert(&mut self, engine: Option<&Converter>) -> Output {
        let State::Input(buffer) = &self.state else {
            return self.shown();
        };
        let reading = buffer.reading();
        match engine {
            Some(converter) => {
                let candidates = candidate_list(converter, &reading);
                self.state = State::Converting {
                    reading,
                    candidates,
                    selected: 0,
                };
                self.shown()
            }
            None => {
                self.state = State::Direct;
                Output {
                    consumed: true,
                    committed: Some(reading),
                    preedit: None,
                    notice: Some(Notice::EngineNotReady),
                }
            }
        }
    }

    /// いまの内容(入力なら読み、変換なら選んでいる候補)を取り出して、直接に戻る。
    fn take_committed(&mut self) -> Option<String> {
        let committed = match &self.state {
            State::Direct => None,
            State::Input(buffer) => Some(buffer.reading()),
            State::Converting {
                candidates,
                selected,
                ..
            } => Some(candidates[*selected].clone()),
        };
        self.state = State::Direct;
        committed
    }

    fn commit_now(&mut self) -> Output {
        let committed = self.take_committed();
        Output {
            consumed: true,
            committed,
            preedit: None,
            notice: None,
        }
    }

    /// 状態をそのまま、画面に出す形にする。
    fn shown(&self) -> Output {
        Output {
            consumed: true,
            committed: None,
            preedit: self.preedit(),
            notice: None,
        }
    }

    /// 確定せずに、状態を捨てる(アプリの側が、入力中の文字列を終わらせたとき)。
    pub fn reset(&mut self) {
        self.state = State::Direct;
    }

    /// いま画面に出ている内容で確定する(フォーカスの移動などで、DLL が確定させたいとき)。
    pub fn commit(&mut self) -> Output {
        self.commit_now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::mini;

    fn session() -> Session {
        Session::new(Arc::new(RomajiTable::builtin()))
    }

    /// ローマ字を 1 文字ずつ送る。
    fn type_str(s: &mut Session, text: &str, engine: Option<&Converter>) -> Output {
        let mut last = Output::default();
        for c in text.chars() {
            last = s.send_key(&KeyEvent::char(c), engine);
        }
        last
    }

    fn key(s: &mut Session, key: Key, engine: Option<&Converter>) -> Output {
        s.send_key(&KeyEvent::new(key), engine)
    }

    fn preedit_text(output: &Output) -> String {
        output
            .preedit
            .as_ref()
            .map(|p| p.text.clone())
            .unwrap_or_default()
    }

    #[test]
    fn direct_state_takes_only_input_starting_keys() {
        let s = session();
        assert!(s.test_key(&KeyEvent::char('k')));
        assert!(s.test_key(&KeyEvent::char('-')));
        for passed in [
            KeyEvent::char('1'),
            KeyEvent::new(Key::Space),
            KeyEvent::new(Key::Enter),
            KeyEvent::new(Key::Backspace),
            KeyEvent::new(Key::Escape),
            KeyEvent::new(Key::Left),
            KeyEvent::with(
                Key::Char('c'),
                Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            ),
        ] {
            assert!(!s.test_key(&passed), "{passed:?}");
        }
        let mut s = session();
        let out = key(&mut s, Key::Space, None);
        assert_eq!(out, Output::default());
        assert!(!s.is_composing());
    }

    #[test]
    fn typing_romaji_builds_the_reading() {
        let mut s = session();
        let out = type_str(&mut s, "kyouh", None);
        assert!(out.consumed);
        assert_eq!(preedit_text(&out), "きょうｈ");
        let p = out.preedit.unwrap();
        assert_eq!((p.state, p.cursor), (PreeditState::Input, 4));
        let out = type_str(&mut s, "a", None);
        assert_eq!(preedit_text(&out), "きょうは");
        // 状態を変えない TestKey
        let before = s.preedit();
        assert!(s.test_key(&KeyEvent::char('x')));
        assert_eq!(s.preedit(), before);
    }

    #[test]
    fn backspace_removes_one_typed_character_and_ends_when_empty() {
        let mut s = session();
        type_str(&mut s, "kyou", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "きょ");
        key(&mut s, Key::Backspace, None);
        let out = key(&mut s, Key::Backspace, None);
        assert_eq!(preedit_text(&out), "ｋ");
        let out = key(&mut s, Key::Backspace, None);
        assert!(out.consumed && out.preedit.is_none() && out.committed.is_none());
        assert!(!s.is_composing());
    }

    #[test]
    fn enter_commits_the_reading_and_escape_cancels() {
        let mut s = session();
        type_str(&mut s, "nihon", None);
        let out = key(&mut s, Key::Enter, None);
        // 最後の n も「ん」になる
        assert_eq!(out.committed.as_deref(), Some("にほん"));
        assert!(out.preedit.is_none() && out.consumed);
        assert!(!s.is_composing());

        type_str(&mut s, "abc", None);
        let out = key(&mut s, Key::Escape, None);
        assert!(out.consumed && out.committed.is_none() && out.preedit.is_none());
        assert!(!s.is_composing());
    }

    #[test]
    fn navigation_keys_and_shortcuts_commit_the_reading_and_are_swallowed() {
        for event in [
            KeyEvent::new(Key::Left),
            KeyEvent::new(Key::Tab),
            KeyEvent::new(Key::Home),
            KeyEvent::new(Key::Delete),
            KeyEvent::with(
                Key::Char('c'),
                Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            ),
        ] {
            let mut s = session();
            type_str(&mut s, "ki", None);
            let out = s.send_key(&event, None);
            assert!(out.consumed, "{event:?}");
            assert_eq!(out.committed.as_deref(), Some("き"), "{event:?}");
            assert!(out.preedit.is_none() && !s.is_composing());
        }
    }

    #[test]
    fn space_without_an_engine_commits_the_reading_with_a_notice() {
        let mut s = session();
        type_str(&mut s, "kyouha", None);
        let out = key(&mut s, Key::Space, None);
        assert!(out.consumed);
        assert_eq!(out.committed.as_deref(), Some("きょうは"));
        assert_eq!(out.notice, Some(Notice::EngineNotReady));
        assert!(out.preedit.is_none() && !s.is_composing());
    }

    #[test]
    fn space_converts_and_cycles_through_the_candidates() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyouha", Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        let p = out.preedit.unwrap();
        assert_eq!(p.state, PreeditState::Converting);
        assert_eq!(p.text, "今日は");
        let (list, selected) = s.candidates().unwrap();
        assert_eq!(selected, 0);
        // N-best のあとに、読みのひらがなと、カタカナが続く
        assert_eq!(&list[list.len() - 2..], ["きょうは", "キョウハ"]);
        let total = list.len();

        // Space で次、一周して最初に戻る
        assert_ne!(
            preedit_text(&key(&mut s, Key::Space, Some(&engine))),
            "今日は"
        );
        for _ in 1..total {
            key(&mut s, Key::Space, Some(&engine));
        }
        assert_eq!(s.candidates().unwrap().1, 0, "最後の次は、最初");
        // 前の候補(Shift+Space)は、最後
        let out = s.send_key(
            &KeyEvent::with(
                Key::Space,
                Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            ),
            Some(&engine),
        );
        assert_eq!(preedit_text(&out), "キョウハ");
        // ↑ でさらに前、↓ で次
        key(&mut s, Key::Up, Some(&engine));
        assert_eq!(s.candidates().unwrap().1, total - 2);
        key(&mut s, Key::Down, Some(&engine));
        assert_eq!(s.candidates().unwrap().1, total - 1);
    }

    #[test]
    fn enter_commits_the_selected_candidate() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Space, Some(&engine)); // 2 番目の候補
        let (list, selected) = s.candidates().unwrap();
        let expected = list[selected].clone();
        let out = key(&mut s, Key::Enter, Some(&engine));
        assert_eq!(out.committed, Some(expected));
        assert!(out.preedit.is_none() && !s.is_composing());
    }

    #[test]
    fn escape_and_backspace_return_to_the_reading() {
        let engine = mini();
        for back in [Key::Escape, Key::Backspace] {
            let mut s = session();
            type_str(&mut s, "kyouha", Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            let out = key(&mut s, back, Some(&engine));
            let p = out.preedit.unwrap();
            assert_eq!(
                (p.state, p.text.as_str()),
                (PreeditState::Input, "きょうは"),
                "{back:?}"
            );
            assert!(out.committed.is_none());
            // 入力に戻ったので、また変換できる
            let out = key(&mut s, Key::Space, Some(&engine));
            assert_eq!(out.preedit.unwrap().text, "今日は");
        }
    }

    #[test]
    fn typing_while_converting_commits_and_starts_a_new_input() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyouha", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        let out = s.send_key(&KeyEvent::char('t'), Some(&engine));
        assert!(out.consumed);
        assert_eq!(out.committed.as_deref(), Some("今日は"));
        let p = out.preedit.unwrap();
        assert_eq!((p.state, p.text.as_str()), (PreeditState::Input, "ｔ"));
    }

    #[test]
    fn navigation_keys_while_converting_commit_the_selection_and_are_swallowed() {
        let engine = mini();
        for event in [
            KeyEvent::new(Key::Left),
            KeyEvent::new(Key::End),
            KeyEvent::with(
                Key::Char('v'),
                Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            ),
        ] {
            let mut s = session();
            type_str(&mut s, "kyouha", Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            let out = s.send_key(&event, Some(&engine));
            assert!(out.consumed, "{event:?}");
            assert_eq!(out.committed.as_deref(), Some("今日は"), "{event:?}");
            assert!(out.preedit.is_none() && !s.is_composing());
        }
    }

    #[test]
    fn candidate_list_has_no_duplicates_and_ends_with_kana_forms() {
        let engine = mini();
        let list = candidate_list(&engine, "きょう");
        assert_eq!(list[0], "今日");
        let mut sorted = list.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), list.len());
        assert_eq!(&list[list.len() - 2..], ["きょう", "キョウ"]);
        // 読みが、候補(N-best)にすでにあるときは、重ならない(「いい」は、辞書に「いい」がある)
        let list = candidate_list(&engine, "いい");
        assert_eq!(list.iter().filter(|c| c.as_str() == "いい").count(), 1);
    }

    #[test]
    fn reset_drops_the_state_without_committing_and_commit_finishes_it() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyou", Some(&engine));
        s.reset();
        assert!(!s.is_composing() && s.preedit().is_none());

        // Commit: 入力中は読み、変換中は選んでいる候補
        type_str(&mut s, "kyou", Some(&engine));
        assert_eq!(s.commit().committed.as_deref(), Some("きょう"));
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        assert_eq!(s.commit().committed.as_deref(), Some("今日"));
        // 何もないときの Commit は、何も確定しない
        assert_eq!(s.commit().committed, None);
    }

    #[test]
    fn symbols_follow_the_romaji_table() {
        let mut s = session();
        assert_eq!(preedit_text(&type_str(&mut s, "ka,", None)), "か、");
    }

    /// Mozc(Google 日本語入力)で確かめた動き。Enter で確定した結果。
    fn typed_and_committed(text: &str) -> (String, String) {
        let mut s = session();
        let shown = preedit_text(&type_str(&mut s, text, None));
        let committed = key(&mut s, Key::Enter, None).committed.unwrap();
        (shown, committed)
    }

    #[test]
    fn letters_that_cannot_become_kana_stay_fullwidth_like_mozc() {
        assert_eq!(
            typed_and_committed("abc"),
            ("あｂｃ".into(), "あｂｃ".into())
        );
        // 打っている途中の、保留中のローマ字も全角
        let mut s = session();
        assert_eq!(preedit_text(&type_str(&mut s, "kyouh", None)), "きょうｈ");
        assert_eq!(
            typed_and_committed("kyouha"),
            ("きょうは".into(), "きょうは".into())
        );
    }

    #[test]
    fn starting_with_an_uppercase_letter_keeps_halfwidth_alphabet_like_mozc() {
        assert_eq!(typed_and_committed("Abc"), ("Abc".into(), "Abc".into()));
        assert_eq!(typed_and_committed("Rust"), ("Rust".into(), "Rust".into()));
        // 大文字のあとは、ローマ字にしない(小文字の `ka` も、そのまま)
        assert_eq!(typed_and_committed("Ska"), ("Ska".into(), "Ska".into()));
    }

    #[test]
    fn an_uppercase_letter_in_the_middle_makes_the_rest_alphabet() {
        assert_eq!(
            typed_and_committed("kyouHa"),
            ("きょうHa".into(), "きょうHa".into())
        );
    }

    #[test]
    fn backspace_through_the_alphabet_part_returns_to_romaji() {
        let mut s = session();
        type_str(&mut s, "kaRu", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "かR");
        // 大文字を消したら、また、ローマ字になる
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "か");
        assert_eq!(preedit_text(&type_str(&mut s, "ta", None)), "かた");
    }

    #[test]
    fn unconvertible_reading_is_a_candidate_as_typed() {
        // 変換器がないとき、読みのまま確定する(全角の英字も、そのまま)
        let mut s = session();
        type_str(&mut s, "abc", None);
        let out = key(&mut s, Key::Space, None);
        assert_eq!(out.committed.as_deref(), Some("あｂｃ"));
    }
}

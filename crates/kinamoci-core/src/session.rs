//! 入力中の状態(Session)。キーを受け取って、入力中の文字列と、確定する文字列を決める。形と動きは `docs/dev/ime.md`。
//!
//! 状態は 3 つ: **直接**(入力中でない)、**入力**(読みを打っている)、**変換**(候補を選んでいる)。
//! 画面やパイプには依存しない(キー → 結果の、純粋な状態機械)ので、どの OS でも、単体でテストできる。
//! 変換には、変換器(`Converter`)を、呼び出しごとに渡す(サーバーが、読み込み終わった変換器を渡す。まだなら `None`)。
//!
//! 変換は、文節ごとに行う。文全体の 1 位の並び方を、文節(自立語 + 付属語。[`crate::bunsetsu`])に分け、
//! 文節ごとに候補を出す。←→・Home・End で文節を移り、Shift+←→ で、いまの文節の長さを変える。

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kinamoci_dict::kana;

use crate::alnum;
use crate::bunsetsu;
use crate::learning::{self, Committed, Learning, SharedLearning};
use crate::live::{self, LiveClause, LiveConversion};
use crate::more_candidates;
use crate::predict;
use crate::ranked::prediction_key;
use crate::review::{self, ReviewRule};
use crate::romaji::{Composer, RomajiTable};
use crate::romaji_word;
use crate::typed_lang;
use crate::typo::guard;
use crate::typo::{Held, TypoCorrector};
use crate::typo_event::{self, TypoEvent, TypoEventKind};
use crate::{Conversion, Converter};

mod correction;
mod punctuation;

pub use punctuation::Punctuation;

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
    /// 入力モードの切り替え(半角/全角キー)。どのモードでも、どの状態でも、IME が受け取る
    ToggleMode,
    /// 変換キー。入力中は Space と同じ。入力中でなければ、割り当て([`KeyBindings::henkan`])に従う
    Henkan,
    /// 無変換キー。入力中は、カタカナとひらがなの行き来。入力中でなければ、割り当て([`KeyBindings::muhenkan`])に従う
    Muhenkan,
    /// F7(Ctrl+F7 は、ユーザー辞書への登録。Ctrl なしは、`Other` と同じ)
    F7,
    /// 上のどれでもない、文字の出ないキー(ファンクションキーなど)。入力中なら、読みのまま確定して捨てる
    Other,
}

/// 入力モード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// 直接入力。IME は、何もしない(すべてのキーを、アプリに渡す。切り替えのキーだけ、受け取る)
    Direct,
    /// ひらがな入力(ローマ字をひらがなにして、Space で変換する)
    #[default]
    Hiragana,
}

/// 修飾キー。`Char` の Shift は、文字に反映済みなので、`shift` が意味を持つのは、Shift+Space などだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// テンキーの数字・記号。入力中でなければ、アプリに渡す(入力を始めない)
    pub keypad: bool,
    /// Ctrl+Shift・Ctrl+Alt と一緒に押した、文字・数字・F1〜F12 のキーの番号。音声入力を呼び出すキーを見分けるためで、
    /// `Session` は使わない
    pub vk: Option<u8>,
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

    /// 割り当てを変えられるキーか(変換・無変換・Ctrl+Space。ほかの修飾キーつきは、含めない)。
    /// 割り当てはサーバーの設定にあるので、DLL は、このキーなら、入力中でなくてもサーバーに聞く。
    pub fn is_assignable(&self) -> bool {
        let Modifiers {
            ctrl, alt, shift, ..
        } = self.modifiers;
        match self.key {
            Key::Henkan | Key::Muhenkan => !ctrl && !alt && !shift,
            Key::Space => ctrl && !alt && !shift,
            _ => false,
        }
    }

    fn ctrl_or_alt(&self) -> bool {
        self.modifiers.ctrl || self.modifiers.alt
    }
}

/// ライブ変換中の Space で、最初に選ぶ文節。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SpaceClause {
    #[default]
    Last,
    First,
}

/// 入力していないとき(入力中でも変換中でもないとき)の Space の幅。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SpaceWidth {
    /// 入力モードに従う。ひらがなは全角、直接入力は半角。Shift+Space で逆になる
    #[default]
    FollowMode,
    /// いつも半角(アプリに渡す)
    Half,
}

/// 割り当てを変えられるキーで、入力モードをどうするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAssign {
    /// 日本語(ひらがな)にする。すでに日本語なら、受け取って、何もしない
    ImeOn,
    /// 英語(直接入力)にする。すでに英語なら、受け取って、何もしない
    ImeOff,
    /// 切り替える([`Key::ToggleMode`] と同じ)
    Toggle,
    /// 何もしない(アプリに渡す)
    None,
}

/// キーの割り当て(設定の `keys`)。変換・無変換は、入力中でないときだけの割り当て(入力中の動きは、決まっている)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBindings {
    pub henkan: KeyAssign,
    pub muhenkan: KeyAssign,
    /// Ctrl+Space。`None` でなければ、入力中でも効く(画面に出ているとおりに確定してから)
    pub ctrl_space: KeyAssign,
}

impl Default for KeyBindings {
    fn default() -> KeyBindings {
        KeyBindings {
            henkan: KeyAssign::ImeOn,
            muhenkan: KeyAssign::ImeOff,
            ctrl_space: KeyAssign::None,
        }
    }
}

/// 全角スペース。
const FULL_WIDTH_SPACE: &str = "\u{3000}";

/// ライブ変換の設定。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveOptions {
    /// 打っている途中の読みを、変換して見せる
    pub enabled: bool,
    pub space: SpaceClause,
}

/// 入力中の文字列の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreeditState {
    /// 読みを入力している(点線の下線)
    Input,
    /// 変換後の候補を選んでいる(実線の下線)
    Converting,
}

/// 送る前の誤変換の知らせの、1 つの印([`Session::review_notices`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewMark {
    /// 印を付ける所(`preedit` の `text` の中の、始まりと長さ。文字の数)
    pub start: usize,
    pub len: usize,
    /// 「もしかして」: 迷った相手の候補(なければ `None`)
    pub suggestion: Option<ReviewSuggestion>,
}

/// 「もしかして」に出す、迷った相手の候補。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSuggestion {
    /// 置き換える所(`preedit` の `text` の中の、始まりと長さ。文字の数)。区切り方が違えば、印より広い
    pub start: usize,
    pub len: usize,
    /// 置き換える表記(「感想を」の印なら「乾燥を」)
    pub text: String,
}

/// 画面に出す、入力中(下線つき)の文字列。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    /// `text` の中の位置(文字の数。Unicode のコードポイント単位)。読みの入力中は、←→・Home・End で動く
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
    /// キーを処理したあとの、入力モード。`Session` は、いつも入れる。`None` は、「分からない」(古いサーバー)
    pub mode: Option<Mode>,
}

impl Output {
    fn passed() -> Output {
        Output::default()
    }
}

/// 打ち間違いを直した語 1 つ分。`raw` の `start..end` を、`kana` に置き換えて読みにする。
/// 画面に出す文字(打ったとおり)は変えない。変わるのは、変換に使う読みだけ。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fix {
    start: usize,
    end: usize,
    kana: Vec<char>,
}

/// 打ち間違いを直すとき、末尾の何打を見るか。
const TYPO_WINDOW: usize = 30;

/// 入力中の読み。打ったローマ字を持っておき(Backspace で 1 文字戻すため)、かなにして見せる。
///
/// Mozc(Google 日本語入力)の動きに揃えてある:
/// - かなにならない英字は、全角で残る(`abc` → `あｂｃ`)
/// - 大文字を打つと、そこから先は、ローマ字にせず、半角の英字のまま(`Abc` → `Abc`、`Rust` → `Rust`)
struct InputBuffer {
    table: Arc<RomajiTable>,
    raw: Vec<char>,
    /// 打ち間違いを直した語(前から順)。なければ、読みは打ったとおり
    fix: Vec<Fix>,
    /// 薬や病名に変わるので、直すのを止めた所(前から順。範囲は `raw` の添え字)。変換せずに、かなのまま見せる
    held: Vec<Held>,
    /// `fix` を調べた時点の、保留中のローマ字を除いた長さ(同じなら、調べ直さない)
    fix_settled: usize,
    /// 大文字を打った位置(`raw` の添え字)。そこから先は、英字のまま
    literal_from: Option<usize>,
    /// 大文字を含む語のうち、すぐあとに日本語が続いているもの(`IME|の`)の、`raw` の範囲。`raw` では全角の英字に
    /// してあり、ローマ字にならない。続きを打つたびに、半角に戻して調べ直す([`InputBuffer::judge_names`])
    names: Vec<std::ops::Range<usize>>,
    /// カーソルより右の文字(画面に出ているとおりの文字。もう、ローマ字にはしない)。
    /// `raw` は、カーソルより左だけ。
    after: Vec<char>,
    /// ローマ字を切る位置(`raw` の添え字。その文字の前で、保留中のローマ字を確定させる)。
    /// 英単語のすぐあとに日本語を打ったとき、英単語の最後の英字と、続くかなのローマ字をつなげない(`discord|de`)
    breaks: Vec<usize>,
    /// 日本語にたまたま入っていた短い英単語とみなして、切らなかった位置(`shit|iinda`)。
    /// 母音の打ち忘れ(`shite`)かもしれないので、その近くは、打ち間違いを調べる
    doubted: Vec<usize>,
    /// 切れ目の調べの、覚えておく結果
    break_cache: Box<BreakCache>,
    /// 英語の文の続きとして、打ったとおりの英字で見せているか(`literal_from` は先頭になる)
    english: bool,
    /// Space で、打ったとおりの英字と半角の空白を確定するか(英語の語とみなしたか)
    english_space: bool,
}

/// 切れ目を調べた結果(打鍵ごとに、変換し直したり、引き直したりしないため)。
#[derive(Debug, Clone, Default)]
struct BreakCache {
    /// 比べた読みの組(切らない読み, 切った読み)と、切ったほうが良かったか、短い英単語なので切らなかったか(打鍵ごとに変換し直さないため)
    scores: std::collections::HashMap<(String, String), (bool, bool)>,
    /// 引いた(読み, 打ったキー, 続くキーとつながると拗音になるか)が、英単語で終わるか
    ends: std::collections::HashMap<(String, String, bool), bool>,
}

/// 英単語の切れ目を調べ直す、末尾の打鍵の数。
const BREAK_WINDOW: usize = 8;

/// 切れ目の良し悪しを比べる読みに含める、切れ目よりあとの打鍵の数。
const BREAK_AFTER: usize = 6;

/// 切れ目の良し悪しを比べる読みに含める、切れ目より前の打鍵の数(英単語の長さの目安)。
const BREAK_CONTEXT: usize = 10;

/// 短い英単語で切るときに、切らない読みより、これだけ点が良くなければ、切らない。
/// 短い英単語は、日本語のローマ字にも、たまたま入っている(`gotta` の `got`、`goshitsumon` の `gosh`)。
/// 自作の技術用語の一覧の語(`git`)と、よく使う IT の語([`COMMON_IT_WORDS`])は、短くても、この差を求めない。
/// 値は評価で決めた(`docs/dev/accuracy-baseline.md` の英語まじりと、Tatoeba の日本語だけの文)。
const SHORT_WORD_MARGIN: f64 = 3000.0;

/// 中の切れ目をまたぐ英単語や、続くかなの前の英単語を探すときの、打った字の長さの上限。
const LONG_WORD: usize = 16;

/// 前の切れ目をやめて長い英単語にするのに要る、点の差(前の切れ目のあとが、かなだけで読めるとき)。
const LONG_WORD_MARGIN: f64 = 5000.0;

/// よく使う IT の英単語(`root` `set`)の一覧。英単語の辞書に、もとからある語。
const COMMON_IT_WORDS: &str = include_str!("../../../data/english/common-it.txt");

/// 打ったキーが、よく使う IT の英単語で終わるか。
fn ends_with_common_it_word(keys: &str) -> bool {
    COMMON_IT_WORDS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .any(|word| keys.ends_with(word))
}

/// 入れ替わりを調べる、末尾の打鍵のまとまりの数。守る英単語の長さの上限でもある。
const SWAP_WINDOW: usize = 8;

/// 入れ替わりの良し悪しを比べる読みに含める、入れ替わりより前の打鍵の数。
const SWAP_CONTEXT: usize = 12;

/// 入れ替わりとみなさない英単語の、最小の長さ(`is` `us` は、日本語の入れ替わりでもできる)。
const MIN_SWAP_WORD: usize = 3;

/// 入れ替えた読みが、これだけ点が良くなければ、直さない。
const SWAP_MARGIN: f64 = 6000.0;

/// 末尾の `s`(です・ます・わたし)のときの差。ほかの子音もこの値にすると、「〜があr」(ある)の途中で、
/// 「がらr」と見えることが増える。
const SWAP_LAST_S_MARGIN: f64 = 3000.0;

/// `chars` をローマ字にする。`breaks`(`chars` の先頭を `offset` とした添え字)の前で、保留中のローマ字を確定させる。
fn compose(table: &Arc<RomajiTable>, chars: &[char], breaks: &[usize], offset: usize) -> Composer {
    let mut composer = Composer::new(Arc::clone(table));
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && breaks.contains(&(offset + i)) {
            composer.flush();
        }
        composer.push(c);
    }
    composer
}

/// 半角の英字(ASCII の英字)を、全角にする。ほかの文字は、そのまま。
fn fullwidth_letters(text: &str) -> String {
    text.chars().map(fullwidth_letter).collect()
}

/// [`fullwidth_letters`] の 1 文字(全角の英字は、半角の英字から 0xFEE0 離れている)。
fn fullwidth_letter(c: char) -> char {
    if c.is_ascii_alphabetic() {
        char::from_u32(c as u32 + 0xFEE0).unwrap_or(c)
    } else {
        c
    }
}

/// 全角の英字を、半角にする。ほかの文字は、そのまま。
fn halfwidth_letter(c: char) -> char {
    if matches!(c, 'Ａ'..='Ｚ' | 'ａ'..='ｚ') {
        char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)
    } else {
        c
    }
}

impl InputBuffer {
    fn new(table: Arc<RomajiTable>) -> InputBuffer {
        InputBuffer {
            table,
            raw: Vec::new(),
            fix: Vec::new(),
            held: Vec::new(),
            fix_settled: 0,
            literal_from: None,
            names: Vec::new(),
            after: Vec::new(),
            breaks: Vec::new(),
            doubted: Vec::new(),
            break_cache: Box::default(),
            english: false,
            english_space: false,
        }
    }

    /// 打ったとおりの英字で見せるか決める。
    fn set_english(&mut self, english: bool) {
        if english {
            self.literal_from = Some(0);
            self.clear_fix();
            self.breaks.clear();
            self.doubted.clear();
        } else if self.english {
            self.literal_from = self.raw.iter().position(char::is_ascii_uppercase);
        }
        self.english = english;
    }

    /// 打ったキーが英語の語か、見分け直す。`before` は、すぐ前に続いている英語の語の数。
    fn judge_english(&mut self, converter: Option<&Converter>, before: usize) {
        if let Some(converter) = converter {
            self.judge_names(converter);
        }
        if !self.after.is_empty() {
            // カーソルを動かしたあとは、見せ方を変えない
            self.english_space = self.english;
            return;
        }
        let is_english = converter.is_some_and(|converter| {
            // 英字が残らず、全部かなとして読めるか
            let kana = before == 0 && {
                let mut composer = compose(&self.table, &self.raw, &[], 0);
                composer.flush();
                !composer.kana().contains(|c: char| c.is_ascii_alphabetic())
            };
            typed_lang::is_english(converter, &self.raw, before, kana)
        });
        self.set_english(is_english && before > 0);
        self.english_space = is_english;
    }

    /// 大文字を含む語([`InputBuffer::names`])を、打ったとおりの半角に戻す。
    fn restore_names(&mut self) {
        let Some(first) = self.names.first().map(|n| n.start) else {
            return;
        };
        for range in std::mem::take(&mut self.names) {
            for c in &mut self.raw[range] {
                *c = halfwidth_letter(*c);
            }
        }
        if self.literal_from.is_none_or(|from| from > first) {
            self.literal_from = Some(first);
        }
        self.clear_fix();
    }

    /// 読みを作り直したあとの、大文字を含む語の場所を探し直す(全角の英字の並び)。
    fn find_names(&mut self) {
        if self.names.is_empty() {
            return;
        }
        self.names.clear();
        for (i, &c) in self.raw.iter().enumerate() {
            if halfwidth_letter(c) == c {
                continue;
            }
            match self.names.last_mut() {
                Some(last) if last.end == i => last.end = i + 1,
                _ => self.names.push(i..i + 1),
            }
        }
    }

    /// 大文字から始まる英字のままの部分に、日本語が続いているか調べ直す。続いていれば、語の部分だけを英字のままにして、
    /// 続きはローマ字にする(`IMEnogakushuu` は `IMEのがくしゅう`)。
    fn judge_names(&mut self, converter: &Converter) {
        if self.english || !self.after.is_empty() {
            return;
        }
        // `iPhone` の `i` は、「い」にしない
        if let Some(from) = self.literal_from
            && from > 0
            && self.raw[from - 1] == 'i'
            && typed_lang::starts_with_small_i(converter, &self.table, &self.raw[from - 1..])
        {
            self.literal_from = Some(from - 1);
        }
        while let Some(from) = self.literal_from {
            let Some(head) =
                typed_lang::name_before_japanese(converter, &self.table, &self.raw[from..])
            else {
                return;
            };
            let range = from..from + head;
            for c in &mut self.raw[range.clone()] {
                *c = fullwidth_letter(*c);
            }
            self.names.push(range.clone());
            self.literal_from = self.raw[range.end..]
                .iter()
                .position(char::is_ascii_uppercase)
                .map(|i| range.end + i);
        }
    }

    fn clear_fix(&mut self) {
        self.fix.clear();
        self.held.clear();
        self.fix_settled = 0;
    }

    /// 打ったローマ字の、直した語を置き換えたもの(読みに使う)。
    fn effective(&self) -> Vec<char> {
        let mut out = Vec::with_capacity(self.raw.len());
        let mut at = 0;
        for f in &self.fix {
            out.extend(&self.raw[at..f.start]);
            out.extend(&f.kana);
            at = f.end;
        }
        out.extend(&self.raw[at..]);
        out
    }

    /// 読みに使う、ローマ字にする部分と、英字のままの部分(直した語があれば、置き換えたあと)。
    fn split_reading(&self) -> (Vec<char>, &[char]) {
        if self.fix.is_empty() {
            let (romaji, literal) = self.split();
            (romaji.to_vec(), literal)
        } else {
            (self.effective(), &[])
        }
    }

    /// 打ち間違いを直す: 末尾の `TYPO_WINDOW` 打ほどを見て、直した語を調べ直す。
    /// 前の部分で直した語は、そのまま残す。カーソルが末尾でないときや、英字のままの部分があるときは、直さない。
    fn apply_fix(&mut self, corrector: &TypoCorrector, converter: &Converter) {
        // 英単語の切れ目があるときと、英単語を打っている途中は、直さない(英単語を、打ち間違いとして直さない)
        if !self.after.is_empty() || self.literal_from.is_some() || !self.breaks.is_empty() {
            self.clear_fix();
            return;
        }
        let saved = std::mem::take(&mut self.fix);
        let typing_english = self.typed_tail(converter).is_some();
        self.fix = saved;
        if typing_english {
            self.clear_fix();
            // 英単語の頭に見えても、入れ替わりかもしれない(`watais|no` の `sno` は `snow` の頭)
            self.fix_swap(converter);
            return;
        }
        // clean[i]: 打った i 字までで、保留中のローマ字がない
        let mut composer = Composer::new(Arc::clone(&self.table));
        let mut clean = vec![true];
        for &c in &self.raw {
            composer.push(c);
            clean.push(composer.pending().is_empty());
        }
        let settled = clean.iter().rposition(|&c| c).unwrap_or(0);
        if settled == self.fix_settled {
            // 直した語のすぐあとに子音が残ったときも、入れ替わりかもしれない(`deu` を「です」に直したあとの `s`)
            if self.fix.last().is_none_or(|f| f.end == settled) && self.held.is_empty() {
                self.fix_swap(converter);
            }
            return;
        }
        self.fix_settled = settled;
        // 打ち間違いを調べる変換にも、打ったキーを渡す(打ったキーで引く英単語を、怪しい語にしない)
        self.publish_keys();
        // 見るのは、かなになっていない(ASCII の)末尾の部分。区切りは、保留のない位置
        let run_start = self.raw[..settled]
            .iter()
            .rposition(|c| !c.is_ascii())
            .map_or(0, |i| i + 1);
        let from = run_start.max(settled.saturating_sub(TYPO_WINDOW));
        let Some(start) = (from..=settled).find(|&i| clean[i]) else {
            return;
        };
        // 直すのを止めた所の途中からは、見ない(名前の後ろの半分だけを見ると、名前と分からない)
        let start = match self
            .held
            .iter()
            .find(|h| h.range.start < start && start < h.range.end)
        {
            Some(h) => (run_start..=h.range.start)
                .rev()
                .find(|&i| clean[i])
                .unwrap_or(start),
            None => start,
        };
        let mut fix: Vec<Fix> = self
            .fix
            .iter()
            .filter(|f| f.end <= start)
            .cloned()
            .collect();
        let mut held: Vec<Held> = self.held.clone();
        held.retain(|h| h.range.end <= start);
        let typed: String = self.raw[start..settled].iter().collect();
        let doubted: Vec<usize> = self
            .doubted
            .iter()
            .filter(|&&p| (start..settled).contains(&p))
            .map(|p| p - start)
            .collect();
        if typed.len() >= 2
            && let Some(correction) = corrector.correct(converter, &typed, &doubted)
        {
            fix.extend(correction.spans.into_iter().map(|span| Fix {
                start: start + span.start,
                end: start + span.end,
                kana: span.reading.chars().collect(),
            }));
            for h in correction.held {
                guard::add(
                    &mut held,
                    Held {
                        range: self.chunk_range(start + h.range.start..start + h.range.end),
                        ..h
                    },
                );
            }
        }
        self.fix = fix;
        self.held = held;
        if self.fix.is_empty() && self.held.is_empty() {
            self.fix_swap(converter);
        }
    }

    /// 母音と子音の入れ替わり([`InputBuffer::swapped_pair`])があれば、直す。
    fn fix_swap(&mut self, converter: &Converter) {
        if let Some(fix) = self.swapped_pair(converter) {
            // 薬や病名に変わるなら、直さない
            let held = self.swapped_names(converter, &fix);
            if held.is_empty() {
                self.fix.retain(|f| f.end <= fix.start);
                self.fix.push(fix);
            } else {
                let from = held[0].range.start;
                self.fix.retain(|f| f.end <= from);
                self.held.retain(|h| h.range.end <= from);
                self.held.extend(held);
            }
            // 続きを打つと、英単語になるかもしれない。次の打鍵で、必ず調べ直す
            self.fix_settled = 0;
        }
    }

    /// 母音と子音の入れ替わりのせいで、かなにならずに残った子音(`watais` の `is`、`soudeus` の `us`)。
    ///
    /// [`TypoCorrector`] が見ない所だけを見る: 残った子音からあとが英単語の頭に見えるとき(`sno` は `snow`)と、
    /// 残った子音が末尾で、まだ保留中のとき。入れ替えると全部かなになり、変換の点がはっきり良くなるときだけ直す。
    fn swapped_pair(&self, converter: &Converter) -> Option<Fix> {
        let len = self.raw.len();
        let composer = compose(&self.table, &self.raw, &[], 0);
        // 打鍵のまとまりの(始まり, 打った字の数, かな)。末尾の保留中のローマ字も、1 つと数える
        let mut chunks: Vec<(usize, usize, &str)> = Vec::new();
        let mut at = 0;
        for chunk in composer.chunks() {
            let count = chunk.romaji.chars().count();
            chunks.push((at, count, &chunk.kana));
            at += count;
        }
        let pending = composer.pending().chars().count();
        if at + pending != len {
            return None;
        }
        if pending > 0 {
            chunks.push((at, pending, ""));
        }
        let is_word = |range: std::ops::Range<usize>| {
            let mut word = compose(&self.table, &self.raw[range], &[], 0);
            word.flush();
            converter.is_english_word(&fullwidth_letters(&word.kana()))
        };
        let mut best: Option<(f64, Fix)> = None;
        for pair in chunks.windows(2).rev().take(SWAP_WINDOW) {
            let ((vowel, 1, _), (consonant, 1, kana)) = (pair[0], pair[1]) else {
                continue;
            };
            let last = kana.is_empty();
            let key = self.raw[consonant];
            // 前にも打っているときだけ。末尾の `n` は、「ん」でもある
            if vowel == 0
                || !matches!(self.raw[vowel], 'a' | 'i' | 'u' | 'e' | 'o')
                || !key.is_ascii_lowercase()
                || matches!(key, 'a' | 'i' | 'u' | 'e' | 'o')
                || (last && key == 'n')
                || !kana.chars().all(|c| c.is_ascii_alphabetic())
            {
                continue;
            }
            // もう英単語ができている(`snow`、`air` `team`)
            let starts = chunks.iter().map(|c| c.0);
            if (consonant + MIN_SWAP_WORD..=len).any(|end| is_word(consonant..end))
                || starts
                    .clone()
                    .filter(|&s| s <= vowel && s + SWAP_WINDOW > consonant)
                    .any(|s| consonant + 1 - s >= MIN_SWAP_WORD && is_word(s..consonant + 1))
            {
                continue;
            }
            let mut raw = self.raw.clone();
            raw.swap(vowel, consonant);
            let start = starts
                .clone()
                .find(|&s| s + SWAP_CONTEXT >= consonant)
                .unwrap_or(0)
                .min(vowel);
            let swapped = compose(&self.table, &raw[start..], &[], 0).kana();
            if swapped.chars().any(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let plain = compose(&self.table, &self.raw[start..], &[], 0).kana();
            self.publish_keys();
            let margin = if last && key == 's' {
                SWAP_LAST_S_MARGIN
            } else {
                SWAP_MARGIN
            };
            let before = crate::typo::reading_score(converter, &fullwidth_letters(&plain));
            let after = crate::typo::reading_score(converter, &swapped) + margin;
            if after < before && best.as_ref().is_none_or(|(score, _)| after < *score) {
                let kana = compose(&self.table, &raw[vowel..=consonant], &[], 0).kana();
                let fix = Fix {
                    start: vowel,
                    end: consonant + 1,
                    kana: kana.chars().collect(),
                };
                best = Some((after, fix));
            }
        }
        best.map(|(_, fix)| fix)
    }

    /// 入れ替わりを直す(`fix`)と、薬や病名に変わる所。
    fn swapped_names(&self, converter: &Converter, fix: &Fix) -> Vec<Held> {
        // 入れ替えたキー。打った字の数は変わらないので、位置も同じ
        let mut raw = self.raw.clone();
        raw.swap(fix.start, fix.end - 1);
        // 末尾に続く、打った字(ASCII)の部分だけを見る
        let from = raw.iter().rposition(|c| !c.is_ascii()).map_or(0, |i| i + 1);
        let mut composer = compose(&self.table, &raw[from..], &[], 0);
        composer.flush();
        // かなの文字ごとの、打った字の終わりの位置
        let mut ends = Vec::new();
        let mut at = 0;
        for chunk in composer.chunks() {
            at += chunk.romaji.chars().count();
            ends.extend(std::iter::repeat_n(at, chunk.kana.chars().count()));
        }
        let segments = converter
            .best(&fullwidth_letters(&composer.kana()))
            .segments;
        let (mut chars, mut start) = (0, 0);
        let words: Vec<guard::Word> = segments
            .iter()
            .map(|s| {
                chars += s.reading.chars().count();
                let end = ends.get(chars.wrapping_sub(1)).copied().unwrap_or(at);
                let range = start..end;
                start = end;
                guard::Word {
                    surface: &s.surface,
                    edited: range.start + from < fix.end && fix.start < range.end + from,
                    range,
                }
            })
            .collect();
        let typed: String = self.raw[from..].iter().collect();
        guard::held(&typed, &words)
            .into_iter()
            .map(|h| Held {
                range: self.chunk_range(h.range.start + from..h.range.end + from),
                ..h
            })
            .collect()
    }

    /// 打った字の範囲を、かなの切れ目まで広げる。
    fn chunk_range(&self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        let composer = compose(&self.table, &self.raw, &[], 0);
        let mut edges = vec![0];
        let mut at = 0;
        for chunk in composer.chunks() {
            at += chunk.romaji.chars().count();
            edges.push(at);
        }
        edges.push(self.raw.len());
        let start = edges.iter().rev().find(|&&e| e <= range.start);
        let end = edges.iter().find(|&&e| e >= range.end);
        start.copied().unwrap_or(0)..end.copied().unwrap_or(self.raw.len())
    }

    /// 直すのを止めた所の、読み `reading`(直した語を置き換えたもの)の中のバイトの範囲。
    fn held_in(&self, reading: &str) -> Vec<std::ops::Range<usize>> {
        if self.held.is_empty() {
            return Vec::new();
        }
        let byte = |raw_at: usize| {
            let mut head = Vec::new();
            let mut at = 0;
            for f in self.fix.iter().filter(|f| f.end <= raw_at) {
                head.extend(&self.raw[at..f.start]);
                head.extend(&f.kana);
                at = f.end;
            }
            head.extend(&self.raw[at..raw_at]);
            let mut composer = compose(&self.table, &head, &[], 0);
            composer.flush();
            let chars = composer.kana().chars().count();
            reading
                .char_indices()
                .nth(chars)
                .map_or(reading.len(), |(i, _)| i)
        };
        self.held
            .iter()
            .map(|h| byte(h.range.start)..byte(h.range.end))
            .filter(|r| !r.is_empty())
            .collect()
    }

    /// 打ったとおりの読み(直した語を使わない)の、保留中のローマ字を除いた文字数。
    fn typed_settled_count(&self) -> usize {
        let (romaji, _) = self.split();
        fullwidth_letters(&self.composer(romaji).kana())
            .chars()
            .count()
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
        self.raw.is_empty() && self.after.is_empty()
    }

    /// カーソルより左の、画面に出す文字列。
    fn head_text(&self) -> String {
        let (romaji, literal) = self.split();
        let mut text = fullwidth_letters(&self.composer(romaji).preedit());
        for name in &self.names {
            // 打ったとおりの半角で見せる(文字の数は変わらない)
            let wide: String = self.raw[name.clone()].iter().collect();
            let half: String = wide.chars().map(halfwidth_letter).collect();
            text = text.replacen(&wide, &half, 1);
        }
        text.extend(literal);
        text
    }

    /// カーソルの位置(画面に出す文字列の中の、文字の数)。
    fn cursor(&self) -> usize {
        self.head_text().chars().count()
    }

    /// カーソルより左を、画面に出ているとおりの文字にして返す。保留中の `n` だけは、`ん` にする。
    fn settled_head(&self) -> Vec<char> {
        let (romaji, literal) = self.split();
        if literal.is_empty() && self.composer(romaji).pending() == "n" {
            self.head_reading().chars().collect()
        } else {
            self.head_text().chars().collect()
        }
    }

    /// カーソルより左を、`chars` で作り直す。
    fn set_head(&mut self, chars: &[char]) {
        self.clear_fix();
        self.breaks.clear();
        self.names.clear();
        self.doubted.clear();
        self.raw.clear();
        self.literal_from = self.english.then_some(0);
        for &c in chars {
            self.push(c);
        }
        self.english_space = self.english;
    }

    /// カーソルの右の 1 文字を消す(末尾では何もしない)。
    fn delete_forward(&mut self) {
        self.clear_fix();
        if !self.after.is_empty() {
            self.after.remove(0);
        }
    }

    /// カーソルを、1 文字左へ。
    fn move_left(&mut self) {
        let mut head = self.settled_head();
        if let Some(c) = head.pop() {
            self.after.insert(0, c);
            self.set_head(&head);
        }
    }

    /// カーソルを、1 文字右へ。
    fn move_right(&mut self) {
        if self.after.is_empty() {
            return;
        }
        let mut head = self.settled_head();
        head.push(self.after.remove(0));
        self.set_head(&head);
    }

    /// カーソルを、先頭へ。
    fn move_home(&mut self) {
        let mut all = self.settled_head();
        all.append(&mut self.after);
        self.after = all;
        self.set_head(&[]);
    }

    /// カーソルを、末尾へ。
    fn move_end(&mut self) {
        let mut all = self.settled_head();
        all.append(&mut self.after);
        self.set_head(&all);
    }

    fn push(&mut self, c: char) {
        self.restore_names();
        if self.literal_from.is_none() && c.is_ascii_uppercase() {
            self.literal_from = Some(self.raw.len());
            self.clear_fix();
        }
        self.raw.push(c);
    }

    /// 画面に見えている最後の 1 文字を消す。
    ///
    /// - 英字のままの部分と、まだかなにならないローマ字は、打った 1 文字を戻す(`ｋｙ` → `ｋ`)
    /// - かなになった文字は、かな 1 文字を消す(`きょ` → `き`、`きゃ` も 1 回で `き`)。
    ///   かなの部分は、消したあとの、かなの並びで作り直す(`kya` の `ky` には戻さない)
    fn backspace(&mut self) {
        if self.raw.is_empty() {
            return;
        }
        // 日本語の部分を全部消したら、語を打ったところに戻す
        if self.names.last().is_some_and(|n| n.end == self.raw.len()) {
            self.restore_names();
        }
        let (romaji, literal) = self.split();
        if literal.is_empty() {
            let composer = self.composer(romaji);
            let kana = composer.kana();
            // 保留中のローマ字がなく、かなだけのとき。英字が混ざるときは、打った 1 文字ずつ戻す
            if composer.pending().is_empty() && !kana.chars().any(|c| c.is_ascii_alphabetic()) {
                let mut rest: Vec<char> = kana.chars().collect();
                rest.pop();
                self.raw = rest;
                self.find_names();
                self.clear_fix();
                return;
            }
        }
        self.raw.pop();
        // 保留中のローマ字を戻しただけなら、直した語は、そのまま
        let len = self.raw.len();
        self.breaks.retain(|&b| b < len);
        self.doubted.retain(|&b| b < len);
        self.fix.retain(|f| f.end <= len);
        self.held.retain(|h| h.range.end <= len);
        if self.fix_settled > len {
            self.fix_settled = 0;
        }
        if !self.english && self.literal_from.is_some_and(|from| from >= self.raw.len()) {
            self.literal_from = None;
        }
    }

    /// ローマ字にする部分と、英字のままの部分に分ける。
    fn split(&self) -> (&[char], &[char]) {
        let at = self.literal_from.unwrap_or(self.raw.len());
        self.raw.split_at(at)
    }

    /// ローマ字にする。打ち間違いを直した語がないときは、英単語の切れ目(`breaks`)で切る。
    fn composer(&self, romaji: &[char]) -> Composer {
        let breaks: &[usize] = if self.fix.is_empty() {
            &self.breaks
        } else {
            &[]
        };
        compose(&self.table, romaji, breaks, 0)
    }

    /// 英単語の切れ目を調べ直す: 末尾の [`BREAK_WINDOW`] 打の中で、そこまでが英単語の辞書の語で終わり、
    /// 保留中のローマ字が、続くキーとつながる位置(`discord` の `d` と `de`、`lint` の `t` と `ha`、`review` の `w` と `o`)。
    /// そこで切った読みと、切らない読みを変換して、良いほうにする(`nothing` は切らない)。
    fn apply_breaks(&mut self, converter: &Converter) {
        if !self.after.is_empty() || self.literal_from.is_some() {
            self.breaks.clear();
            self.doubted.clear();
            return;
        }
        let before = self.breaks.clone();
        let len = self.raw.len();
        let from = len.saturating_sub(BREAK_WINDOW).max(1);
        self.breaks.retain(|&b| b < from);
        self.doubted.retain(|&b| b < from);
        // pending[i]: 打った i 字までで、保留中のローマ字があるか(切れ目を足したら、作り直す)
        let pending_of = |this: &InputBuffer| {
            let mut composer = Composer::new(Arc::clone(&this.table));
            let mut out = vec![false];
            for (i, &c) in this.raw.iter().enumerate() {
                if i > 0 && this.breaks.contains(&i) {
                    composer.flush();
                }
                composer.push(c);
                out.push(!composer.pending().is_empty());
            }
            out
        };
        let mut pending = pending_of(self);
        let mut scored = false;
        // 英単語を打っている途中なら、その中では切らない(`test|in` と切ると、`testing` にならない)
        let typing = self.typed_tail(converter).map(|(start, _)| start);
        // その部分が、できている英単語の中から始まるなら、その語の終わりまでは切ってよい(`advanced|dayo`)
        let inside = typing.and_then(|start| self.starts_inside_word(converter, start));
        for p in from..len {
            if !pending[p]
                || !self.raw[p - 1].is_ascii_lowercase()
                || !self.raw[p].is_ascii_lowercase()
            {
                continue;
            }
            // 比べる読みは、切れ目の少し前の、保留のない位置から
            let start = (0..=p.saturating_sub(BREAK_CONTEXT))
                .rev()
                .find(|&s| !pending[s])
                .unwrap_or(0);
            let reading = {
                let mut c = compose(&self.table, &self.raw[start..p], &self.breaks, start);
                c.flush();
                fullwidth_letters(&c.kana())
            };
            let keys: String = self.raw[p.saturating_sub(BREAK_CONTEXT)..p]
                .iter()
                .collect();
            // `tya` `rya` などは、日本語の拗音のローマ字でもある
            let youon = self.raw[p] == 'y';
            let word = (reading, keys, youon);
            let ends = match self.break_cache.ends.get(&word) {
                Some(&ends) => ends,
                None => {
                    let ends = converter.english_word_ends(&word.0, &word.1, youon);
                    self.break_cache.ends.insert(word.clone(), ends);
                    ends
                }
            };
            let long = self.word_over_breaks(converter, &pending, p);
            if !ends && long.is_none() {
                continue;
            }
            if let Some(start) = typing.filter(|_| long.is_none() && inside.is_none_or(|e| p > e)) {
                let at = compose(&self.table, &self.raw[..p], &self.breaks, 0)
                    .kana()
                    .chars()
                    .count();
                if start < at && !self.word_from_before(converter, &pending, start, p) {
                    continue;
                }
            }
            // 長い英単語の途中から比べない(`inaugurated` を `naugurated` にしない)。前の切れ目で終わる語も同じ
            let word_end = self
                .breaks
                .iter()
                .copied()
                .find(|&b| start < b && b < p)
                .unwrap_or(p);
            let start = (p.saturating_sub(LONG_WORD)..start)
                .filter(|&s| s == 0 || !pending[s] || self.breaks.contains(&s))
                .find(|&s| self.is_typed_word(converter, s..word_end))
                .unwrap_or(start);
            // 比べる読みは、ローマ字の途中で終わらせない。途中だと、末尾に残る英字のせいで、英単語に切るほうが
            // 良く見える(`ごちゃごt` より `gotやごt`)
            let Some(end) = (p + 1..=len.min(p + BREAK_AFTER))
                .rev()
                .find(|&e| !pending[e])
            else {
                continue;
            };
            // 切ったあとに英字が残るなら、英単語の途中(`disc|ord`)。切らない(末尾の保留中のローマ字は数えない)
            let after = compose(&self.table, &self.raw[p..end], &[], 0).kana();
            if after.is_empty() || after.chars().any(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let mut with = self.breaks.clone();
            // 前の切れ目のあとが、かなだけで読めるなら、短い英単語のほうかもしれない(`difficult|やる`)
            let mut long_margin = 0.0;
            if let Some(s) = long {
                let inner = with.iter().copied().find(|&b| s < b && b < p);
                if inner.is_some_and(|b| self.reads_as_kana(b, end)) {
                    long_margin = LONG_WORD_MARGIN;
                }
                with.retain(|&b| b <= s || b > p);
            }
            with.push(p);
            with.sort_unstable();
            let tail = |breaks: &[usize]| {
                let mut c = compose(&self.table, &self.raw[start..end], breaks, start);
                c.flush();
                fullwidth_letters(&c.kana())
            };
            let (plain, split) = (tail(&self.breaks), tail(&with));
            if plain == split {
                continue;
            }
            let score = |this: &mut InputBuffer, breaks: Vec<usize>, reading: &str| {
                let saved = std::mem::replace(&mut this.breaks, breaks);
                this.publish_keys();
                let score = crate::typo::reading_score(converter, reading);
                this.breaks = saved;
                score
            };
            let key = (plain.clone(), split.clone());
            let (better, doubted) = match self.break_cache.scores.get(&key) {
                Some(&found) => found,
                None => {
                    scored = true;
                    let plain_score = score(self, self.breaks.clone(), &plain);
                    let split_score = score(self, with.clone(), &split);
                    // 重なり(`team|mo` の `mm`)は、日本語の「っ」にはまずならないので、疑わない。ただし、濁音の重なりは
                    // 話し言葉にある(`nag|ge` は「っげ」)。助詞の「が」「だ」「で」になる `tag|ga` などは、疑わない
                    let sokuon_like = match (self.raw[p - 1] == self.raw[p], self.raw[p]) {
                        (false, _) | (_, 'k' | 's' | 't' | 'p' | 'c' | 'h' | 'z' | 'b') => true,
                        (_, 'g') => self.raw.get(p + 1) != Some(&'a'),
                        (_, 'd') => !matches!(self.raw.get(p + 1), Some('a' | 'e')),
                        _ => false,
                    };
                    // 日本語と見分けのつきにくい短い語か(拗音のときと同じ決まりで見る)
                    let doubtful = sokuon_like
                        && !converter.english_word_ends(&word.0, &word.1, true)
                        && !converter.technical_term_ends(&word.0)
                        && !ends_with_common_it_word(&word.1);
                    let margin = if doubtful {
                        SHORT_WORD_MARGIN
                    } else {
                        long_margin
                    };
                    let better = split_score + margin < plain_score;
                    let found = (better, !better && split_score < plain_score);
                    self.break_cache.scores.insert(key, found);
                    found
                }
            };
            if doubted {
                self.doubted.push(p);
            }
            if better {
                self.breaks = with;
                pending = pending_of(self);
            }
        }
        if self.breaks != before {
            // 切れ目が変わったら、打ち間違いは調べ直す
            self.clear_fix();
        }
        if scored || self.breaks != before {
            self.publish_keys();
        }
    }

    /// 打った `from..end` が、英字を残さずに、かなだけで読めるか。
    fn reads_as_kana(&self, from: usize, end: usize) -> bool {
        let mut rest = compose(&self.table, &self.raw[from..end], &[], 0);
        rest.flush();
        let kana = rest.kana();
        !kana.is_empty() && !kana.chars().any(|c| c.is_ascii_alphabetic())
    }

    /// 打った `range` が、小文字だけの英単語か(中の切れ目は使わない)。
    fn is_typed_word(&self, converter: &Converter, range: std::ops::Range<usize>) -> bool {
        let keys = &self.raw[range];
        keys.iter().all(char::is_ascii_lowercase) && {
            let mut word = compose(&self.table, keys, &[], 0);
            word.flush();
            converter.is_english_word(&fullwidth_letters(&word.kana()))
        }
    }

    /// 打った `start` 字目からが、どれかの英単語の辞書の語の頭か(`squarespa` は `squarespace` の頭)。
    fn may_become_word(&self, converter: &Converter, start: usize) -> bool {
        let word = compose(&self.table, &self.raw[start..], &[], 0);
        let typed = format!("{}{}", word.kana(), word.pending());
        converter.english_prefix_of_any(&fullwidth_letters(&typed))
    }

    /// 打った `end` 字までで終わり、もう入れた切れ目をまたぐ英単語があれば、その始まり(`play|ed`)。
    fn word_over_breaks(
        &self,
        converter: &Converter,
        pending: &[bool],
        end: usize,
    ) -> Option<usize> {
        let first = *self
            .breaks
            .iter()
            .find(|&&b| b < end && end - b < LONG_WORD)?;
        let long = (end.saturating_sub(LONG_WORD)..end.saturating_sub(3))
            .filter(|&s| s == 0 || !pending[s] || self.breaks.contains(&s))
            .filter(|&s| s < first || self.breaks.iter().any(|&b| s < b && b < end))
            .find(|&s| self.is_typed_word(converter, s..end))?;
        // 切れ目の前の英単語の、途中から始まる語は使わない(`advocates|ham` の `sham`)
        let inner = *self.breaks.iter().find(|&&b| long < b)?;
        let middle = (inner.saturating_sub(LONG_WORD)..long)
            .any(|s| self.is_typed_word(converter, s..inner));
        (!middle).then_some(long)
    }

    /// 末尾の部分(かなの `start` 文字目から)が、それより前から始まる英単語の途中から始まり、その語のあとが、
    /// かなだけで読めるなら、その語の終わり(打った字の位置)。続くかなが別の英単語の頭に見えても、
    /// 打っている途中の英単語とはみなさない。
    fn starts_inside_word(&self, converter: &Converter, start: usize) -> Option<usize> {
        let len = self.raw.len();
        // 打った i 字までの、かなの文字数と、保留中のローマ字があるか
        let mut composer = Composer::new(Arc::clone(&self.table));
        let mut at = vec![(0, false)];
        let mut count = 0;
        for (i, &c) in self.raw.iter().enumerate() {
            if i > 0 && self.breaks.contains(&i) {
                composer.flush();
            }
            composer.push(c);
            let pending = !composer.pending().is_empty();
            if !pending {
                count = composer.kana().chars().count();
            }
            at.push((count, pending));
        }
        (len.saturating_sub(LONG_WORD)..len)
            .filter(|&e| e >= 3 && at[e].0 >= start)
            .filter(|&e| {
                // 末尾の保留中のローマ字は、数えない
                let rest = compose(&self.table, &self.raw[e..], &[], 0).kana();
                !rest.is_empty() && !rest.chars().any(|c| c.is_ascii_alphabetic())
            })
            .find(|&e| {
                (e.saturating_sub(LONG_WORD)..=e - 3)
                    .filter(|&s| at[s].0 < start)
                    .any(|s| {
                        self.is_typed_word(converter, s..e) && !self.may_become_word(converter, s)
                    })
            })
    }

    /// 打った `end` 字までの末尾が、かなの `start` 文字目より前から始まる英単語か。
    ///
    /// `preventha` の `enth` は `enthusiasm` の頭に見えるが、`prevent` の中から始まるので、`prevent|ha` と切ってよい。
    fn word_from_before(
        &self,
        converter: &Converter,
        pending: &[bool],
        start: usize,
        end: usize,
    ) -> bool {
        (end.saturating_sub(BREAK_CONTEXT)..end)
            .filter(|&s| !pending[s])
            .take_while(|&s| {
                let before = compose(&self.table, &self.raw[..s], &self.breaks, 0);
                before.kana().chars().count() < start
            })
            .any(|s| {
                let mut word = compose(&self.table, &self.raw[s..end], &self.breaks, s);
                word.flush();
                converter.is_english_word(&fullwidth_letters(&word.kana()))
            })
    }

    /// 打っている途中の英単語: 読みの末尾のうち、かなにならずに残った(確定した)英字を含み、保留中のローマ字まで
    /// 足すと、英単語の頭として辞書にある、一番長い部分(`testi` の `てｓち`、`askin` の `あｓきん`)。
    /// 保留中のローマ字を除いた読みの中の、始まりの文字の位置と、その部分の打ったキーを返す。
    /// 日本語だけの入力では、確定した英字は残らないので、見つからない。
    fn english_tail(&self, converter: &Converter) -> Option<(usize, String)> {
        let (start, keys) = self.typed_tail(converter)?;
        // 末尾の部分だけで英単語になっている(`tais` のあとの `snow`)なら、そちらを使う
        let composer = self.composer(&self.raw);
        let kana: String = composer.kana().chars().skip(start).collect();
        let whole = fullwidth_letters(&format!("{kana}{}", composer.pending()));
        (converter.is_english_word(&whole) || self.starts_inside_word(converter, start).is_none())
            .then_some((start, keys))
    }

    /// [`InputBuffer::english_tail`] の、できている英単語の途中から始まるかを見ない版。
    fn typed_tail(&self, converter: &Converter) -> Option<(usize, String)> {
        if !self.after.is_empty() || self.literal_from.is_some() || !self.fix.is_empty() {
            return None;
        }
        let composer = self.composer(&self.raw);
        let chunks = composer.chunks();
        let pending = fullwidth_letters(composer.pending());
        let mut best = None;
        let mut tail = String::new();
        let mut letter = false;
        let mut chars = composer.kana().chars().count();
        for chunk in chunks.iter().rev().take(BREAK_CONTEXT) {
            let kana = fullwidth_letters(&chunk.kana);
            chars -= chunk.kana.chars().count();
            letter |= chunk.kana.chars().all(|c| c.is_ascii_alphabetic());
            tail.insert_str(0, &kana);
            if !chunk.romaji.chars().all(|c| c.is_ascii_lowercase()) {
                break;
            }
            // 保留中の `n` は、`ん` にもなる(`testin` は `てｓちん` で、`testing` の頭)
            if letter
                && (converter.english_prefix(&format!("{tail}{pending}"))
                    || (pending == "ｎ" && converter.english_prefix(&format!("{tail}ん"))))
            {
                best = Some(chars);
            }
        }
        let start = best?;
        // その部分の打ったキー(保留中のローマ字は除く)
        let mut at = 0;
        let mut keys = String::new();
        for chunk in chunks {
            if at >= start {
                keys.push_str(&chunk.romaji);
            }
            at += chunk.kana.chars().count();
        }
        Some((start, keys))
    }

    /// 画面に出す文字列(かなのあとに、まだかなにならないローマ字が続く。例: `きょうｈ`)。
    fn text(&self) -> String {
        let mut text = self.head_text();
        text.extend(&self.after);
        alnum::ascii_in_context(&text)
    }

    /// 打ったキーと読みの対応を、このあとの変換に渡す([`romaji_word`])。読みを作るたびに呼ぶ。
    fn publish_keys(&self) {
        let (romaji, _) = self.split();
        let mut composer = self.composer(romaji);
        composer.flush();
        let reading = self.reading_typed_unpublished();
        let chunks: Vec<(String, String)> = composer
            .chunks()
            .iter()
            .map(|c| (c.romaji.clone(), c.kana.clone()))
            .collect();
        romaji_word::set_current(romaji_word::from_chunks(
            chunks.iter().map(|(r, k)| (r.as_str(), k.as_str())),
            &reading,
        ));
    }

    /// 保留中のローマ字を除いた読み(ライブ変換で変換する部分)。カーソルが末尾のときに使う。
    fn settled_reading(&self) -> String {
        self.publish_keys();
        let (romaji, literal) = self.split_reading();
        if !literal.is_empty() {
            return self.reading();
        }
        alnum::ascii_in_context(&fullwidth_letters(&self.composer(&romaji).kana()))
    }

    /// 保留中のローマ字があるか(かなにならずに残っている英字)。
    fn has_pending(&self) -> bool {
        let (romaji, literal) = self.split();
        literal.is_empty() && !self.composer(romaji).pending().is_empty()
    }

    /// カーソルより左の読み。保留中のローマ字も確定させる。
    fn head_reading(&self) -> String {
        let (romaji, literal) = self.split_reading();
        self.head_reading_of(&romaji, literal)
    }

    fn head_reading_of(&self, romaji: &[char], literal: &[char]) -> String {
        let mut composer = self.composer(romaji);
        composer.flush();
        let mut reading = fullwidth_letters(&composer.kana());
        reading.extend(literal);
        reading
    }

    /// 確定する読み。保留中のローマ字も確定させる(`n` は `ん` になる。かなにならない英字は全角)。
    /// 打ち間違いを直した語があれば、直した読み。
    fn reading(&self) -> String {
        self.publish_keys();
        let mut reading = self.head_reading();
        reading.extend(&self.after);
        alnum::ascii_in_context(&reading)
    }

    /// [`InputBuffer::reading`] の、打ったとおりの読み(直した語を使わない)。
    fn reading_typed(&self) -> String {
        self.publish_keys();
        self.reading_typed_unpublished()
    }

    fn reading_typed_unpublished(&self) -> String {
        let (romaji, literal) = self.split();
        let mut reading = self.head_reading_of(romaji, literal);
        reading.extend(&self.after);
        alnum::ascii_in_context(&reading)
    }
}

/// 入力中でないとき、このキーから入力を始めるか。英字・数字・記号。空白は、アプリに渡す。
fn starts_input(c: char) -> bool {
    c.is_ascii_graphic()
}

/// 変換の候補の一覧: 変換器の N-best(同じ表記は 1 つ)→ 読みのひらがな → カタカナ(まだ入っていないもの)。
pub fn candidate_list(converter: &Converter, reading: &str) -> Vec<String> {
    with_kana(converter.nbest(reading, NBEST), reading)
}

/// 変換の結果の表記(同じ表記は 1 つ)のあとに、読みのひらがなとカタカナを足す。
fn with_kana(conversions: Vec<Conversion>, reading: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    let mut push = |text: String| {
        if !text.is_empty() && !list.contains(&text) {
            list.push(text);
        }
    };
    for conversion in conversions {
        push(conversion.text());
    }
    push(reading.to_string());
    push(kana::hiragana_to_katakana(reading));
    list
}

/// 候補を一度に出す数の、上限であり、既定。数字キー(1〜9)で選べるのは、いまのページの候補(候補ウィンドウと共通)。
/// 設定で、5 に減らせる(`Session::set_page_size`)。
pub const PAGE_SIZE: usize = 9;

/// `selected` と同じページ(1 ページ `page_size` 件)の、`position` 番目(0 から)の候補の番号。
/// そこに候補がなければ、ページの外なら、`None`。
fn candidate_on_page(
    selected: usize,
    position: usize,
    count: usize,
    page_size: usize,
) -> Option<usize> {
    if position >= page_size {
        return None;
    }
    let index = selected / page_size * page_size + position;
    (index < count).then_some(index)
}

/// 変換に入ったときの、1 つの文節の読みと候補(先頭が 1 位)。評価(学習の測り方)のために、`Session` と同じ候補を出す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionClause {
    pub reading: String,
    pub candidates: Vec<String>,
}

/// 読みの全体を変換に入れたときの文節(Space を押したときと同じ区切りと候補)。
pub fn conversion_clauses(converter: &Converter, reading: &str) -> Vec<ConversionClause> {
    split_clauses(converter, reading, true, None)
        .into_iter()
        .map(|clause| ConversionClause {
            reading: clause.reading,
            candidates: clause.candidates,
        })
        .collect()
}

/// 変換中の、1 つの文節。
struct Clause {
    /// この文節の読み
    reading: String,
    candidates: Vec<String>,
    selected: usize,
    /// 学習で順位が上がって、先頭にした表記(なければ `None`。ユーザー辞書の語は含めない)
    learned: Option<String>,
    /// 候補の中の、記号・絵文字・顔文字・英語のつづり(選んでも、学習で覚えない)
    marks: HashSet<String>,
    /// zenz の補正で先頭にした表記(なければ `None`。そのまま確定しても、学習で覚えない)
    correction: Option<String>,
    /// `correction` があるときの、元の変換
    uncorrected: Option<String>,
}

impl Clause {
    fn surface(&self) -> &str {
        &self.candidates[self.selected]
    }
}

/// 読みを、文節に分ける。文節ごとの候補は、変換器が選んだ表記が先頭、そのあとに、
/// その文節だけを変換した候補の一覧([`candidate_list`])が続く。
///
/// 言語モデルがあれば、1 位は並べ替えた 1 位([`Converter::best`])。`whole_input`(読みが入力の全体)で
/// 文節が 1 つだけなら、候補の一覧も並べ替えた順にする(文の一部だけを見るときは、文脈が足りないので、辞書の順)。
///
/// `learning` があれば、文節ごとに、覚えた表記を先頭にする(区切りは変えない)。
fn split_clauses(
    converter: &Converter,
    reading: &str,
    whole_input: bool,
    learning: Option<&Learning>,
) -> Vec<Clause> {
    let segments = converter.best(reading).segments;
    let segments = bunsetsu::split_adjective_noun(converter, segments);
    let segments = converter.place_first(segments, learning);
    let groups = bunsetsu::group(converter.connection(), &segments);
    let ranked_list = whole_input && groups.len() == 1;
    let mut clauses: Vec<Clause> = Vec::new();
    for range in groups {
        let words = &segments[range];
        let clause_reading: String = words.iter().map(|w| w.reading.as_str()).collect();
        let best: String = words.iter().map(|w| w.surface.as_str()).collect();
        let mut clause = clause_with_first(converter, clause_reading, best, ranked_list);
        if let Some(learning) = learning {
            let prev = clauses.last().map(|c| (c.surface(), c.reading.as_str()));
            promote_learned(converter, learning, prev, &mut clause, ranked_list);
        }
        // 登録した語は、学習より上
        converter.promote_user(&clause.reading, &mut clause.candidates);
        clauses.push(clause);
    }
    clauses
}

/// 覚えた表記を、候補の先頭にする。変換の 2 位以下に決めた語(長い決まり文句など)は、文節が入力の全体(`whole`)の
/// ときだけ。文の途中では出さない。
fn promote_learned(
    converter: &Converter,
    learning: &Learning,
    prev: Option<(&str, &str)>,
    clause: &mut Clause,
    whole: bool,
) {
    let held = |surface| converter.only_when_chosen(&clause.reading, surface);
    if !whole && learning.preferred(prev, &clause.reading).is_some_and(held) {
        return;
    }
    if learning.promote(prev, &clause.reading, &mut clause.candidates) {
        mark_learned(converter, clause);
    }
}

/// いま先頭にある表記を、「学習で順位が上がった」と印を付ける(ユーザー辞書の語なら、付けない)。
fn mark_learned(converter: &Converter, clause: &mut Clause) {
    let first = &clause.candidates[0];
    if !converter.is_user_word(&clause.reading, first) {
        clause.learned = Some(first.clone());
    }
}

/// ライブ変換で見せている文節を、そのまま変換中の文節にする(見せている表記が、候補の先頭)。
fn clauses_from_live(
    converter: &Converter,
    shown: Vec<LiveClause>,
    learning: Option<&Learning>,
) -> Vec<Clause> {
    let ranked_list = shown.len() == 1;
    let mut clauses: Vec<Clause> = Vec::new();
    for c in shown {
        // 覚えた表記を見せていて、覚えていなければ別の表記が先頭だったなら、学習で上がったもの
        let preferred = learning.is_some_and(|learning| {
            let prev = clauses.last().map(|p| (p.surface(), p.reading.as_str()));
            learning.preferred(prev, &c.reading) == Some(c.surface.as_str())
        });
        let moved = preferred && candidate_list(converter, &c.reading).first() != Some(&c.surface);
        let mut clause = clause_with_first(converter, c.reading, c.surface, ranked_list);
        if moved {
            mark_learned(converter, &mut clause);
        }
        clauses.push(clause);
    }
    clauses
}

/// `first` を候補の先頭にした文節。`ranked_list` なら、残りの候補を、並べ替えた順にする。
fn clause_with_first(
    converter: &Converter,
    reading: String,
    first: String,
    ranked_list: bool,
) -> Clause {
    let mut candidates = vec![first];
    let others = if ranked_list {
        with_kana(converter.ranked(&reading, NBEST), &reading)
    } else {
        candidate_list(converter, &reading)
    };
    for candidate in others {
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    let mut candidates = alnum::arrange(&reading, candidates);
    let marks = more_candidates::append(converter, &reading, &mut candidates);
    converter.apply_ranks(&reading, &mut candidates);
    Clause {
        candidates,
        reading,
        selected: 0,
        learned: None,
        marks,
        correction: None,
        uncorrected: None,
    }
}

/// 薬や病名への直しを止めた文節の候補を、打ったかな、近い名前、ほかの候補の順にする。
/// 打ったキーのとおりの名前があれば、それを先頭にする。`at` は、`held` ごとの、読みの中のバイトの範囲。
fn offer_names(clauses: &mut [Clause], held: &[Held], at: &[std::ops::Range<usize>]) {
    let mut start = 0;
    for clause in clauses {
        let found = at.iter().position(|r| r.start == start);
        start += clause.reading.len();
        let Some(i) = found.filter(|&i| at[i].len() <= clause.reading.len() && i < held.len())
        else {
            continue;
        };
        // 続く助詞(`を`)は、どの名前にも付ける
        let kana = clause.reading[..at[i].len()].to_string();
        let first = clause.candidates[0].clone();
        let Some(suffix) = first.strip_prefix(&kana) else {
            continue;
        };
        let mut front: Vec<String> = held[i]
            .names
            .iter()
            .map(|name| format!("{name}{suffix}"))
            .collect();
        front.insert(held[i].exact, first.clone());
        clause.candidates.retain(|c| !front.contains(c));
        clause.candidates.splice(0..0, front);
        clause.selected = 0;
        clause.learned = None;
    }
}

/// 見直した文節ごとの、表記の中の始まり(文字の数)。
fn surface_starts(clauses: &[review::ReviewClause]) -> Vec<usize> {
    clauses
        .iter()
        .scan(0, |at, c| {
            let start = *at;
            *at += c.surface.chars().count();
            Some(start)
        })
        .collect()
}

/// 表示中の文節(`shown`)の表記のあとに、`rest` の残り(`shown` の読みより後ろ)をつなぐ。
fn with_shown(shown: &[LiveClause], rest: &str) -> String {
    let converted: usize = shown.iter().map(|c| c.reading.chars().count()).sum();
    let mut text: String = shown.iter().map(|c| c.surface.as_str()).collect();
    text.extend(rest.chars().skip(converted));
    text
}

/// 入力中の画面の文字列。ライブ変換で見せている文節のあとに、打ったままの残りをつなぐ。
/// 打ち間違いを直した読みを変換しているときは、残りの位置を、打ったとおりの読みで数える。
fn with_shown_buffer(shown: &[LiveClause], buffer: &InputBuffer) -> String {
    let converted: usize = shown.iter().map(|c| c.reading.chars().count()).sum();
    let mut text =
        if !buffer.fix.is_empty() && converted == buffer.settled_reading().chars().count() {
            let mut text: String = shown.iter().map(|c| c.surface.as_str()).collect();
            // 末尾の保留中のローマ字まで直したときは(`watais` の `is`)、残りはない
            if buffer.fix.last().is_none_or(|f| f.end < buffer.raw.len()) {
                text.extend(buffer.text().chars().skip(buffer.typed_settled_count()));
            }
            text
        } else {
            with_shown(shown, &buffer.text())
        };
    // 英単語の途中(半角の英字のあと)の、保留中の英字は、半角で見せる
    let tail = shown
        .iter()
        .map(|c| c.surface.chars().count())
        .sum::<usize>();
    let before = text.chars().take(tail).last();
    if before.is_some_and(|c| c.is_ascii_alphanumeric()) {
        let rest: String = text.chars().skip(tail).collect();
        if rest.chars().all(|c| matches!(c, 'ａ'..='ｚ')) && !rest.is_empty() {
            text = text.chars().take(tail).collect::<String>() + &alnum::halfwidth(&rest);
        }
    }
    text
}

/// 長さを決めた 1 つの文節(その読みだけを変換した候補)。
fn single_clause(converter: &Converter, reading: &str, learning: Option<&Learning>) -> Clause {
    let mut candidates = alnum::arrange(reading, candidate_list(converter, reading));
    let marks = more_candidates::append(converter, reading, &mut candidates);
    if let Some(placed) = converter.placed_text(reading, learning) {
        candidates.retain(|c| *c != placed);
        candidates.insert(0, placed);
    }
    converter.apply_ranks(reading, &mut candidates);
    let mut clause = Clause {
        reading: reading.to_string(),
        candidates,
        selected: 0,
        learned: None,
        marks,
        correction: None,
        uncorrected: None,
    };
    if let Some(learning) = learning {
        promote_learned(converter, learning, None, &mut clause, false);
    }
    converter.promote_user(reading, &mut clause.candidates);
    clause
}

enum State {
    Direct,
    Input(InputBuffer),
    Converting {
        /// 文節。読みの全体を、順に区切ったもの(入力に戻るとき、つなげた読みに戻す)
        clauses: Vec<Clause>,
        /// いま選んでいる文節
        focus: usize,
    },
}

/// キーに対する、IME の動き。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// 何もしない(アプリに渡す)
    Pass,
    /// 入力していないときの Space を、全角スペースにして確定する
    FullWidthSpace,
    /// 選んでいる候補の学習を忘れる(Ctrl+Delete)
    ForgetSelected,
    /// 選んでいる文節を、ユーザー辞書に登録する頼みを出す(変換中の Ctrl+F7)
    RegisterSelected,
    /// 読みを持って、登録の窓を開く頼みを出す(入力中の Ctrl+F7)
    RegisterWindow,
    /// 文字を読みに足す(直接からは、入力を始める)
    Append(char),
    Backspace,
    /// カーソルの右を 1 文字消す
    Delete,
    /// 読みの中で、カーソルを動かす
    MoveLeft,
    MoveRight,
    MoveHome,
    MoveEnd,
    Convert,
    /// 英語の語を、打ったとおりに確定して、半角の空白を入れる
    CommitEnglish,
    CommitInput,
    Cancel,
    /// 読みのまま確定して、そのキーは捨てる
    CommitInputSwallow,
    /// 何も変えずに、そのキーは捨てる
    Swallow,
    /// 次・前の予測を選ぶ
    NextPrediction,
    PrevPrediction,
    /// 予測を選ぶのをやめる
    UnselectPrediction,
    NextCandidate,
    PrevCandidate,
    /// いまのページの、何番目(0 から)かの候補を選ぶ
    SelectOnPage(usize),
    /// 前・次の文節へ移る
    PrevClause,
    NextClause,
    /// 最初・最後の文節へ移る
    FirstClause,
    LastClause,
    /// いまの文節を、1 文字短く・長くする
    ShrinkClause,
    ExtendClause,
    CommitSelected,
    BackToInput,
    /// 選んでいる候補で確定して、その文字から、新しい入力を始める
    CommitSelectedThenAppend(char),
    /// 選んでいる候補で確定して、その文字も確定する(テンキー)
    CommitSelectedWith(char),
    /// 選んでいる候補で確定して、そのキーは捨てる
    CommitSelectedSwallow,
    /// 入力モードを切り替える(入力中なら、画面に出ているとおりに確定してから)
    ToggleMode,
    /// 選んでいる文節(読みを打っている途中なら、読み全体)を、カタカナにする。カタカナなら、ひらがなにする
    ToggleKatakana,
}

/// ライブ変換の、入力中の状態。
#[derive(Default)]
struct Live {
    options: LiveOptions,
    conversion: LiveConversion,
    /// 変換して見せている文節。読みの先頭からの部分で、そのあとは、かなのまま出す。空なら、全部かな
    shown: Vec<LiveClause>,
    /// `shown` を作ったときの、かなのまま見せる所
    shown_held: Vec<Held>,
    /// 補正した文節(`shown` にあるものだけ)
    pins: Vec<correction::Pin>,
    /// 補正の答えをもらった、最後の文節より前の部分(同じなら、もう頼まない)
    asked: Vec<LiveClause>,
}

impl Live {
    /// 全部かなに戻して、固定も外す。
    fn clear(&mut self) {
        self.conversion.clear();
        self.shown.clear();
        self.pins.clear();
        self.asked.clear();
        self.shown_held.clear();
    }

    fn shown_reading(&self) -> String {
        self.shown.iter().map(|c| c.reading.as_str()).collect()
    }

    /// 打ったあと: かなが変わっていたら、変換し直す(ローマ字が保留になっただけなら、そのまま)。
    fn after_typing(&mut self, buffer: &InputBuffer, engine: Option<&Converter>) {
        let Some(converter) = engine.filter(|_| self.options.enabled && buffer.after.is_empty())
        else {
            self.clear();
            return;
        };
        let reading = buffer.settled_reading();
        self.conversion.set_held(buffer.held_in(&reading));
        if live::too_short(&reading) {
            self.clear();
        } else if let Some((start, keys)) = buffer.english_tail(converter) {
            // 打っている途中の英単語は、打ったキーのまま見せる(`testi` を `て措置` にしない)
            let head: String = reading.chars().take(start).collect();
            let tail: String = reading.chars().skip(start).collect();
            let mut shown = if head.is_empty() {
                self.conversion.update(converter, "")
            } else {
                self.conversion.update(converter, &head)
            };
            shown.push(LiveClause {
                reading: tail,
                surface: keys,
            });
            self.shown = shown;
        } else if self.shown_reading() != reading || self.shown_held != buffer.held {
            self.shown = self.conversion.update(converter, &reading);
        }
        self.shown_held.clone_from(&buffer.held);
        self.prune_pins();
    }

    /// 消したあと: 固定していない部分は、かなで見せる(何を消しているかが分かる)。
    fn after_backspace(&mut self, buffer: &InputBuffer) {
        let reading = buffer.settled_reading();
        // 保留中のローマ字を消しただけなら、そのまま
        if self.shown_reading() != reading {
            self.conversion.release_unmatched(&reading);
            self.shown = self.conversion.fixed().to_vec();
            self.prune_pins();
        }
    }

    /// 確定の直前: 保留中のローマ字があれば、それを含めて変換し直す(`n` は `ん` になる。
    /// 英単語の最後の英字も、語のまとまりに入る)。
    fn before_commit(&mut self, buffer: &InputBuffer, engine: Option<&Converter>) {
        if let Some(converter) = engine
            && !self.shown.is_empty()
            && buffer.has_pending()
            && self.shown_reading() == buffer.settled_reading()
        {
            let reading = buffer.reading();
            self.conversion.set_held(buffer.held_in(&reading));
            self.shown = self.conversion.update(converter, &reading);
            self.prune_pins();
        }
    }
}

/// 入力中の窓に出す、変換候補と予測の数の上限(それぞれ)。
const SUGGESTIONS: usize = 3;

/// 入力中の窓の内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestions {
    /// 変換候補のあとに、予測(予測は、置き換える部分の語だけ)
    pub items: Vec<String>,
    /// `items` の何番目から予測か
    pub prediction_start: usize,
    /// 選んでいる予測の、`items` の中の番号
    pub selected: Option<usize>,
    /// 予測が置き換える末尾の部分の、`preedit.text` の中の始まりと長さ(文字の数)
    pub start: usize,
    pub len: usize,
}

struct Predicted {
    /// 置き換える部分の語
    word: String,
    /// 確定する全体
    text: String,
    /// `text` の中の、`word` の前の文字の数
    head: usize,
    /// 読みの中の、置き換える部分の前の文字の数
    head_reading: usize,
}

/// 予測変換の、入力中の状態。
#[derive(Default)]
struct Suggest {
    enabled: bool,
    /// ライブ変換がオフのときに、長い読みの前の部分を固定する(打鍵ごとの時間を抑えるため)
    conversion: LiveConversion,
    /// 予測を引いた読み(保留中のローマ字を除く)
    reading: String,
    /// 変換候補(ライブ変換がオンなら、空)
    conversions: Vec<String>,
    predictions: Vec<Predicted>,
    /// 予測に出ている、順位を決めた語の読み(選んだ予測を覚えるため)
    ranked: Vec<String>,
    /// 選んでいる予測
    selected: Option<usize>,
}

/// `shown` の文節のうち、読みの先頭から `bytes` バイトまでの表記。そこが文節の切れ目でなければ `None`。
fn surfaces_until(shown: &[LiveClause], bytes: usize) -> Option<String> {
    let mut length = 0;
    let mut text = String::new();
    for clause in shown {
        if length >= bytes {
            break;
        }
        length += clause.reading.len();
        text.push_str(&clause.surface);
    }
    (length == bytes).then_some(text)
}

impl Suggest {
    fn clear(&mut self) {
        self.conversion.clear();
        self.reading.clear();
        self.conversions.clear();
        self.predictions.clear();
        self.ranked.clear();
        self.selected = None;
    }

    /// 打った・消したあとに、内容を作り直す。
    ///
    /// `history` は、1 文字の予測に出す、覚えた語(学習しない場所では `None`)。
    fn update(
        &mut self,
        buffer: &InputBuffer,
        engine: Option<&Converter>,
        live: &Live,
        history: Option<&SharedLearning>,
    ) {
        let Some(converter) = engine.filter(|_| self.enabled && buffer.after.is_empty()) else {
            self.clear();
            return;
        };
        let reading = buffer.settled_reading();
        if reading.is_empty() {
            self.clear();
            return;
        }
        if self.reading == reading || !converter.prediction_ready() {
            return;
        }
        // 長い読みは、固定した文節より後ろだけを見る
        let fixed = if live.options.enabled {
            live.conversion.fixed()
        } else {
            self.conversion.update(converter, &reading);
            self.conversion.fixed()
        };
        let done: usize = fixed.iter().map(|c| c.reading.len()).sum();
        let done = if reading.is_char_boundary(done) && done <= reading.len() {
            done
        } else {
            0
        };
        // 予測の順位を決めた語が、固定した文節の途中から始まっているなら、そこから見る(打ち進めても、出し続ける)
        let mut starts: Vec<usize> = Vec::new();
        let mut at = 0;
        for clause in fixed {
            starts.push(at);
            at += clause.reading.len();
        }
        let kept = if done == 0 {
            0
        } else {
            let ranked = converter.predicted_ranks(&reading, &starts);
            ranked.iter().map(|(i, _)| *i).min().unwrap_or(fixed.len())
        };
        let done = starts.get(kept).map_or(done, |&start| start.min(done));
        let fixed_text: String = fixed[..kept].iter().map(|c| c.surface.as_str()).collect();
        let tail = &reading[done..];
        // 打ち始めの 1 文字は、覚えた語とよく使う語。途中の 1 文字からは、出さない
        let learned = history.map(learning::read);
        let found = if reading.chars().count() == 1 {
            predict::predict_first(
                converter,
                tail,
                learned.as_deref(),
                SUGGESTIONS,
                predict::CHAIN,
            )
        } else {
            predict::predict_with(
                converter,
                tail,
                learned.as_deref(),
                SUGGESTIONS,
                predict::CHAIN,
            )
        };
        let ranked = converter
            .ranked_words()
            .iter()
            .filter(|w| w.predict.is_some() && found.iter().any(|p| p.word == w.surface))
            .map(|w| w.reading.clone())
            .collect();
        let predictions: Vec<Predicted> = found
            .into_iter()
            .map(|p| {
                let start = done + p.start;
                // ライブ変換で見せている前の部分は、そのままにする
                let head = surfaces_until(&live.shown, start)
                    .unwrap_or_else(|| format!("{fixed_text}{}", p.head));
                Predicted {
                    head: head.chars().count(),
                    head_reading: reading[..start].chars().count(),
                    text: format!("{head}{}", p.word),
                    word: p.word,
                }
            })
            .collect();
        let mut conversions: Vec<String> = Vec::new();
        if !live.options.enabled && !predictions.is_empty() {
            for conversion in converter.ranked(tail, NBEST) {
                let segments = converter.place_first(conversion.segments, learned.as_deref());
                let text: String = segments.iter().map(|s| s.surface.as_str()).collect();
                if !conversions.contains(&text) {
                    conversions.push(text);
                }
                if conversions.len() == SUGGESTIONS {
                    break;
                }
            }
            converter.apply_ranks(tail, &mut conversions);
            conversions.truncate(SUGGESTIONS);
            for text in &mut conversions {
                text.insert_str(0, &fixed_text);
            }
        }
        self.reading = reading;
        self.conversions = conversions;
        self.predictions = predictions;
        self.ranked = ranked;
        self.selected = None;
    }

    /// 前の部分の表記が、補正で変わった: 予測に付ける前の部分を、見せている表記に合わせる。
    /// 文節の切れ目が変わって合わせられなければ `false`(呼ぶ側が、作り直す)。
    fn follow(&mut self, live: &Live) -> bool {
        let reading = &self.reading;
        self.predictions.iter_mut().all(|p| {
            let start = reading
                .char_indices()
                .nth(p.head_reading)
                .map_or(reading.len(), |(i, _)| i);
            let Some(head) = surfaces_until(&live.shown, start) else {
                return false;
            };
            p.head = head.chars().count();
            p.text = format!("{head}{}", p.word);
            true
        })
    }

    /// 次(`forward`)・前の予測を選ぶ。端の先は、選ばない状態。
    fn step(&mut self, forward: bool) {
        let last = self.predictions.len().checked_sub(1);
        self.selected = match (self.selected, forward) {
            (None, true) => last.map(|_| 0),
            (None, false) => last,
            (Some(i), true) => (Some(i) < last).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
    }

    /// 選んだ予測を覚えるときの、読みと表記(順位を決めた語が出ていたときだけ)。
    fn picked(&self) -> impl Iterator<Item = (String, String, bool)> {
        let word = self.selected.map(|i| &self.predictions[i].word);
        word.into_iter().flat_map(|word| {
            let keys = self.ranked.iter().map(|reading| prediction_key(reading));
            keys.map(|key| (key, word.clone(), true))
        })
    }

    fn selected_text(&self) -> Option<&str> {
        self.selected.map(|i| self.predictions[i].text.as_str())
    }
}

/// 入力中の状態。1 つの入力の窓口(スレッド)につき 1 つ。
pub struct Session {
    table: Arc<RomajiTable>,
    state: State,
    mode: Mode,
    live: Live,
    suggest: Suggest,
    space_width: SpaceWidth,
    punctuation: Punctuation,
    keys: KeyBindings,
    /// 候補を一度に出す数(1〜`PAGE_SIZE`)
    page_size: usize,
    /// 覚えたもの(なければ、学習しない)
    learning: Option<SharedLearning>,
    /// このあとの確定を、覚えない(パスワードの欄など)。キーごとに、DLL が伝える
    no_learning: bool,
    /// Ctrl+F7 で出た、ユーザー辞書への登録の頼み。サーバーが `take_register` で受け取る
    register: Option<RegisterRequest>,
    /// 打ち間違いを直して変換するか(設定の `conversion.typo_absorption`)
    typo_absorption: bool,
    /// 打ち間違いを直す部品(使うときに作る)
    typo: Option<TypoCorrector>,
    /// いまの変換は、打ち間違いを直した読みから作ったか(そうなら、覚えない)
    corrected: bool,
    /// 直した読みで変換に入ったときの、打ったとおりの読み(入力に戻るときに使う)
    typed_reading: Option<String>,
    /// 直した読みで変換に入ったときの、打ったローマ字(打ち間違いの記録に使う)
    typed_raw: Option<String>,
    /// 変換中の読みの、打ったキー(文節の長さを変えたときの、英数字の候補に使う)
    typed_keys: Option<romaji_word::TypedKeys>,
    /// 打ち間違いを記録するか(設定の `typo_record.enabled`)
    typo_record: bool,
    /// 溜めた記録。サーバーが、キーごとに `take_typo_events` で取り出す
    typo_events: Vec<TypoEvent>,
    /// 打ち間違いを直して確定した直後の、記録の元(次のキーが Backspace なら、記録する。どのキーでも、なくなる)
    after_fix: Option<TypoEvent>,
    /// 変換した直後の読み(補正を頼める間だけ。どのキーでも、なくなる)
    correctable: Option<String>,
    /// 英語の文の途中: 続けて確定した英語の語の数と、最後に確定した時刻
    english_run: Option<(usize, Instant)>,
}

/// 英語の語を確定してから、これだけ何も打たなければ、英語の文は終わったとみなす。
/// 入力中でないときの Enter やカーソルのキーは届かないので、文が終わったことが分からないため。
const ENGLISH_RUN_LIMIT: Duration = Duration::from_secs(60);

/// ユーザー辞書への登録の頼み(Ctrl+F7)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterRequest {
    /// 読み
    pub reading: String,
    /// 変換中に選んでいる候補の表記。入力中(候補がない)は `None` で、登録の窓を開く
    pub surface: Option<String>,
}

impl Session {
    pub fn new(table: Arc<RomajiTable>) -> Session {
        Session {
            table,
            state: State::Direct,
            mode: Mode::default(),
            live: Live::default(),
            suggest: Suggest::default(),
            space_width: SpaceWidth::default(),
            punctuation: Punctuation::default(),
            keys: KeyBindings::default(),
            page_size: PAGE_SIZE,
            learning: None,
            no_learning: false,
            register: None,
            typo_absorption: false,
            typo: None,
            corrected: false,
            typed_reading: None,
            typed_raw: None,
            typed_keys: None,
            typo_record: false,
            typo_events: Vec::new(),
            after_fix: None,
            correctable: None,
            english_run: None,
        }
    }

    /// すぐ前に続いている、英語の語の数(英語の文の途中でなければ 0)。
    fn english_before(&self) -> usize {
        self.english_run
            .filter(|(_, at)| at.elapsed() < ENGLISH_RUN_LIMIT)
            .map_or(0, |(words, _)| words)
    }

    /// 打ったキーが英語の語か、見分け直す。
    fn judge_english(&mut self, engine: Option<&Converter>) {
        let before = self.english_before();
        if let State::Input(buffer) = &mut self.state {
            buffer.judge_english(engine, before);
        }
    }

    /// 英語の語を、打ったとおりに確定して、半角の空白を入れる。英語の文が続く。学習はしない。
    fn commit_english(&mut self) -> Output {
        let State::Input(buffer) = &self.state else {
            return self.shown();
        };
        let mut text: String = buffer.raw.iter().chain(&buffer.after).collect();
        text.push(' ');
        let words = self.english_before() + 1;
        self.reset();
        self.english_run = Some((words, Instant::now()));
        Output {
            consumed: true,
            committed: Some(text),
            preedit: None,
            notice: None,
            mode: None,
        }
    }

    /// 打ち間違いの記録を溜めるか(既定はオフ)。オフにすると、溜めたものも捨てる。
    pub fn set_typo_record(&mut self, enabled: bool) {
        self.typo_record = enabled;
        if !enabled {
            self.typo_events.clear();
            self.after_fix = None;
        }
    }

    /// 打ち間違いを直して確定した直後で、次のキーが Backspace なら記録するか。
    /// そうなら、サーバーは、DLL に「次の Backspace を知らせて」と伝える(それ以外のときは、伝えない)。
    pub fn watching_backspace(&self) -> bool {
        self.after_fix.is_some() && matches!(self.state, State::Direct)
    }

    /// 溜めた記録を受け取る(受け取ると、なくなる)。
    pub fn take_typo_events(&mut self) -> Vec<TypoEvent> {
        std::mem::take(&mut self.typo_events)
    }

    /// 記録を 1 件溜める。オフのとき、覚えない場所(パスワードの欄など)のとき、記録してはいけない入力のときは、何もしない。
    fn record_typo_event(
        &mut self,
        kind: TypoEventKind,
        typed: &str,
        reading: &str,
        surface: &str,
    ) -> Option<TypoEvent> {
        if !self.typo_record
            || self.no_learning
            || self.typo_events.len() >= typo_event::MAX_PENDING
            || !typo_event::recordable(typed, reading, surface)
        {
            return None;
        }
        let event = TypoEvent {
            kind,
            typed: typed.to_string(),
            reading: reading.to_string(),
            surface: surface.to_string(),
        };
        self.typo_events.push(event.clone());
        Some(event)
    }

    /// 打ち間違いを直して変換するか。
    pub fn set_typo_absorption(&mut self, enabled: bool) {
        self.typo_absorption = enabled;
        if !enabled && let State::Input(buffer) = &mut self.state {
            buffer.clear_fix();
        }
    }

    /// 打ったあとの、ライブ変換と予測を作り直す。英語の文の続きとして、打ったとおりに見せている間は、どちらも出さない。
    fn show_typed(&mut self, engine: Option<&Converter>) {
        let State::Input(buffer) = &self.state else {
            return;
        };
        if buffer.english {
            self.live.clear();
            self.suggest.clear();
            return;
        }
        self.live.after_typing(buffer, engine);
        let history = self.learning.as_ref().filter(|_| !self.no_learning);
        self.suggest.update(buffer, engine, &self.live, history);
    }

    /// 英単語のすぐあとの、ローマ字の切れ目を探す(変換器があるときだけ)。
    fn find_breaks(&mut self, engine: Option<&Converter>) {
        if let (Some(converter), State::Input(buffer)) = (engine, &mut self.state) {
            buffer.apply_breaks(converter);
        }
    }

    /// 入力中の読みの打ち間違いを、直す(使う設定で、変換器があるときだけ)。
    fn fix_typos(&mut self, engine: Option<&Converter>) {
        let (Some(converter), true, State::Input(buffer)) =
            (engine, self.typo_absorption, &mut self.state)
        else {
            return;
        };
        let table = &self.table;
        let corrector = self
            .typo
            .get_or_insert_with(|| TypoCorrector::new(Arc::clone(table)));
        buffer.apply_fix(corrector, converter);
    }

    /// 候補を一度に出す数(設定の `appearance.candidate_window.page_size`)。1〜9 に収める。
    /// 数字キーで選べるのは、この数のうちの、いまのページの候補。
    pub fn set_page_size(&mut self, page_size: usize) {
        self.page_size = page_size.clamp(1, PAGE_SIZE);
    }

    /// 入力していないときの Space の幅。
    pub fn set_space_width(&mut self, width: SpaceWidth) {
        self.space_width = width;
    }

    /// 変換・無変換・Ctrl+Space の割り当て。
    pub fn set_key_bindings(&mut self, keys: KeyBindings) {
        self.keys = keys;
    }

    /// Ctrl+F7 の登録の頼みを受け取る(受け取ると、なくなる)。
    pub fn take_register(&mut self) -> Option<RegisterRequest> {
        self.register.take()
    }

    /// 覚えたものを使う。`None` なら、学習しない(順も変えない)。
    pub fn set_learning(&mut self, learning: Option<SharedLearning>) {
        self.live.conversion.set_learning(learning.clone());
        self.learning = learning;
    }

    /// このあとの確定を、覚えないか(パスワードの欄、プライベートの窓)。覚えたものの順は、使う。
    pub fn set_no_learning(&mut self, no_learning: bool) {
        self.no_learning = no_learning;
    }

    /// 予測変換を使うか。
    pub fn set_prediction(&mut self, enabled: bool) {
        self.suggest.enabled = enabled;
        if !enabled {
            self.suggest.clear();
        }
    }

    /// 入力中の窓の内容(予測がなければ `None`)。
    pub fn suggestions(&self) -> Option<Suggestions> {
        let State::Input(_) = &self.state else {
            return None;
        };
        let first = self.suggest.predictions.first()?;
        let prediction_start = self.suggest.conversions.len();
        let mut items = self.suggest.conversions.clone();
        items.extend(self.suggest.predictions.iter().map(|p| p.word.clone()));
        for item in &mut items {
            if let Cow::Owned(shown) = self.show_suggestion(item) {
                *item = shown;
            }
        }
        let length = self.preedit()?.text.chars().count();
        let start = match self.suggest.selected {
            Some(i) => self.suggest.predictions[i].head,
            None if self.live.shown.is_empty() => first.head_reading,
            None => first.head,
        }
        .min(length);
        Some(Suggestions {
            items,
            prediction_start,
            selected: self.suggest.selected.map(|i| prediction_start + i),
            start,
            len: length - start,
        })
    }

    /// ライブ変換の設定を決める。オフにしたら、入力中の表示は、かなに戻る。
    pub fn set_live(&mut self, options: LiveOptions) {
        self.live.options = options;
        if !options.enabled {
            self.live.clear();
        }
    }

    /// いまの入力モード。
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// 入力モードを決める(アプリごとの最初のモード、つなぎ直したときの合わせ直し)。入力中の状態は、そのまま。
    /// 入力中に変えるときは、先に `commit` か `reset` を呼ぶこと。
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// 入力中(入力か変換)か。
    pub fn is_composing(&self) -> bool {
        !matches!(self.state, State::Direct)
    }

    /// 変換中の、候補の一覧と、選んでいる番号(候補ウィンドウ用)。変換中でなければ `None`。
    pub fn candidates(&self) -> Option<(Cow<'_, [String]>, usize)> {
        match &self.state {
            State::Converting { clauses, focus } => {
                let clause = &clauses[*focus];
                let shown = self.show_candidates(&clause.reading, &clause.candidates);
                Some((shown, clause.selected))
            }
            _ => None,
        }
    }

    /// いま画面に出す、入力中の文字列。
    pub fn preedit(&self) -> Option<Preedit> {
        let mut preedit = self.plain_preedit()?;
        preedit.text = self.show_text(preedit.text);
        Some(preedit)
    }

    /// 句読点の形を変える前の、入力中の文字列。
    fn plain_preedit(&self) -> Option<Preedit> {
        match &self.state {
            State::Direct => None,
            State::Input(buffer) => {
                let selected = self.suggest.selected_text();
                let text = match selected {
                    Some(text) => text.to_string(),
                    None => with_shown_buffer(&self.live.shown, buffer),
                };
                // 変換や予測を見せている間は、カーソルは末尾(←→ を押すと、かなに戻る)
                let cursor = if selected.is_none() && self.live.shown.is_empty() {
                    buffer.cursor()
                } else {
                    text.chars().count()
                };
                Some(Preedit {
                    cursor,
                    text,
                    state: PreeditState::Input,
                })
            }
            State::Converting { clauses, focus } => Some(Preedit {
                text: clauses.iter().map(Clause::surface).collect(),
                // 選んでいる文節の終わり
                cursor: clauses[..=*focus]
                    .iter()
                    .map(|clause| clause.surface().chars().count())
                    .sum(),
                state: PreeditState::Converting,
            }),
        }
    }

    /// 変換中に選んでいる候補が、学習で順位が上がったものか(「学習を消す」を出すかを決める)。
    pub fn selected_is_learned(&self) -> bool {
        match &self.state {
            State::Converting { clauses, focus } => {
                let clause = &clauses[*focus];
                clause.learned.as_deref() == Some(clause.surface())
            }
            _ => false,
        }
    }

    /// 変換中の、選んでいる文節の読み(候補ウィンドウの、候補の横に出す)。変換中でなければ `None`。
    pub fn clause_reading(&self) -> Option<Cow<'_, str>> {
        match &self.state {
            State::Converting { clauses, focus } => {
                Some(self.show_reading(&clauses[*focus].reading))
            }
            _ => None,
        }
    }

    /// 変換中の、文節ごとの長さ(文字の数。並べると `preedit` の `text` になる)と、選んでいる文節の番号
    /// (画面で、どの文節を選んでいるかを見せるため)。変換中でなければ `None`。
    pub fn clauses(&self) -> Option<(Vec<usize>, usize)> {
        match &self.state {
            State::Converting { clauses, focus } => {
                let lengths = clauses
                    .iter()
                    .map(|clause| clause.surface().chars().count())
                    .collect();
                Some((lengths, *focus))
            }
            _ => None,
        }
    }

    /// 送る前の誤変換の知らせ(`docs/plans/misconversion-notice-plan.md`): 入力中の文字列のうち、間違っていそうな文節の
    /// 位置(`preedit` の `text` の中の、始まりと長さ。文字の数)。迷った相手の候補も要るときは [`Session::review_notices`]。
    pub fn review_marks(&self, converter: &Converter, rule: ReviewRule) -> Vec<(usize, usize)> {
        self.review_notices(converter, rule)
            .into_iter()
            .map(|m| (m.start, m.len))
            .collect()
    }

    /// 送る前の誤変換の知らせの印と、印ごとの「もしかして」(迷った相手の候補)。
    ///
    /// 見せている文字列が、読み全体の 1 位の変換と同じときだけ出す(途中がかなのまま、英単語や打ち間違いを直した所、
    /// 予測や、選び直した候補を見せているときは、出さない)。変換の結果は変えない。
    pub fn review_notices(&self, converter: &Converter, rule: ReviewRule) -> Vec<ReviewMark> {
        let Some((_, clauses)) = self.reviewed(converter) else {
            return Vec::new();
        };
        let starts = surface_starts(&clauses);
        review::flagged(&clauses, rule)
            .into_iter()
            .map(|i| {
                let clause = &clauses[i];
                let suggestion = match (&clause.rival, &clause.rival_at) {
                    (Some((mine, theirs)), Some(at)) => Some(ReviewSuggestion {
                        start: at.start,
                        len: mine.chars().count(),
                        text: theirs.clone(),
                    }),
                    _ => None,
                };
                ReviewMark {
                    start: starts[i],
                    len: clause.surface.chars().count(),
                    suggestion,
                }
            })
            .collect()
    }

    /// 「もしかして」を選んだ: その所を含む文節を変換中にして、迷った相手の候補を選んだ状態にする
    /// (ほかの文節は、見せていた表記のまま)。Enter で確定すれば、候補から選んだのと同じように覚える。
    ///
    /// `start` と `text` は、[`Session::review_notices`] が返した [`ReviewSuggestion`] のもの。入力が変わって、
    /// もう同じ候補が出ないときは、何も変えない。
    pub fn accept_suggestion(&mut self, converter: &Converter, start: usize, text: &str) -> Output {
        let corrected =
            self.corrected || matches!(&self.state, State::Input(b) if !b.fix.is_empty());
        let found = (!corrected)
            .then(|| self.reviewed(converter))
            .flatten()
            .and_then(|(reading, clauses)| {
                let at = clauses.iter().find_map(|c| match (&c.rival, &c.rival_at) {
                    (Some((mine, theirs)), Some(at)) if at.start == start && theirs == text => {
                        Some((at.reading.clone(), mine.chars().count()))
                    }
                    _ => None,
                })?;
                Some((reading, clauses, at))
            });
        let Some((reading, clauses, (range, mine_len))) = found else {
            return self.shown();
        };
        let chars: Vec<char> = reading.chars().collect();
        let part = |c: &review::ReviewClause| -> String { chars[c.start..c.end].iter().collect() };
        // 置き換える所にかかる文節を、1 つにまとめる
        let (Some(first), Some(last)) = (
            clauses.iter().position(|c| c.end > range.start),
            clauses.iter().rposition(|c| c.start < range.end),
        ) else {
            return self.shown();
        };
        let starts = surface_starts(&clauses);
        let shown_corrections = self.shown_corrections();
        let single = first == 0 && last + 1 == clauses.len();
        let mut converting = Vec::new();
        for (i, c) in clauses.iter().enumerate() {
            if i < first || i > last {
                let mut clause = clause_with_first(converter, part(c), c.surface.clone(), false);
                if let Some(fix) = shown_corrections
                    .iter()
                    .find(|fix| fix.reading == (c.start..c.end))
                {
                    correction::put_first(&mut clause, &fix.surface, &fix.original);
                    converter.apply_ranks(&clause.reading, &mut clause.candidates);
                }
                converting.push(clause);
            } else if i == first {
                let merged = &clauses[first..=last];
                let merged_reading: String = chars[merged[0].start..merged[merged.len() - 1].end]
                    .iter()
                    .collect();
                let shown: String = merged.iter().map(|c| c.surface.as_str()).collect();
                let offset = start - starts[first];
                let shown_chars: Vec<char> = shown.chars().collect();
                let suggested: String = shown_chars[..offset]
                    .iter()
                    .chain(text.chars().collect::<Vec<_>>().iter())
                    .chain(shown_chars[offset + mine_len..].iter())
                    .collect();
                // 先頭は、見せていた表記のまま(選んだ候補は 2 番目より後ろ。確定すれば「選んだ」と覚える)
                let mut clause = clause_with_first(converter, merged_reading, shown, single);
                let selected = match clause.candidates.iter().position(|t| *t == suggested) {
                    Some(at) => at,
                    None => {
                        clause.candidates.insert(1, suggested);
                        1
                    }
                };
                clause.selected = selected;
                converting.push(clause);
            }
        }
        self.corrected = false;
        self.correctable = None;
        self.typed_reading = None;
        self.typed_raw = None;
        self.typed_keys = None;
        self.live.clear();
        self.suggest.clear();
        self.state = State::Converting {
            clauses: converting,
            focus: first,
        };
        let mut out = self.shown();
        out.mode = Some(self.mode);
        out
    }

    /// 見せている文字列を見直した結果(読みと、文節ごとの迷い)。見せている文字列が、読み全体の 1 位の変換と
    /// 違えば `None`。補正で変えた文節は、元の変換に戻して比べる(補正した文節には、迷いを付けない)。
    fn reviewed(&self, converter: &Converter) -> Option<(String, Vec<review::ReviewClause>)> {
        let preedit = self.plain_preedit()?;
        let reading: String = match &self.state {
            State::Input(_) if !self.live.shown.is_empty() => {
                self.live.shown.iter().map(|c| c.reading.as_str()).collect()
            }
            State::Converting { clauses, .. } => {
                clauses.iter().map(|c| c.reading.as_str()).collect()
            }
            _ => return None,
        };
        let clauses = review::review(converter, &reading);
        let clauses = correction::with_corrections(clauses, &self.shown_corrections())?;
        let text: String = clauses.iter().map(|c| c.surface.as_str()).collect();
        (text == preedit.text).then_some((reading, clauses))
    }

    /// 割り当てに従う動き。いまのモードのままでよければ、受け取って、何もしない。
    fn assigned(&self, assign: KeyAssign) -> Action {
        match assign {
            KeyAssign::ImeOn if self.mode == Mode::Hiragana => Action::Swallow,
            KeyAssign::ImeOff if self.mode == Mode::Direct => Action::Swallow,
            KeyAssign::ImeOn | KeyAssign::ImeOff | KeyAssign::Toggle => Action::ToggleMode,
            KeyAssign::None => Action::Pass,
        }
    }

    fn action(&self, event: &KeyEvent) -> Action {
        let idle = matches!(self.state, State::Direct);
        match event.key {
            Key::Space if event.is_assignable() && self.keys.ctrl_space != KeyAssign::None => {
                return self.assigned(self.keys.ctrl_space);
            }
            Key::Henkan | Key::Muhenkan if idle => {
                return match event.key {
                    _ if !event.is_assignable() => Action::Pass,
                    Key::Henkan => self.assigned(self.keys.henkan),
                    _ => self.assigned(self.keys.muhenkan),
                };
            }
            // Ctrl・Alt つきの変換・無変換には、まだ動きがない。入力中の文字は、そのまま
            Key::Henkan | Key::Muhenkan if event.ctrl_or_alt() => return Action::Swallow,
            Key::Muhenkan => return Action::ToggleKatakana,
            // 入力中の変換キーは、Space と同じ(Shift つきも)
            Key::Henkan => {
                return match self.action(&KeyEvent::with(Key::Space, event.modifiers)) {
                    Action::CommitEnglish => Action::Convert,
                    action => action,
                };
            }
            _ => {}
        }
        let shift = event.modifiers.shift;
        // 切り替えのキーは、どのモード・どの状態でも受け取る
        if event.key == Key::ToggleMode {
            return Action::ToggleMode;
        }
        // 入力していないときの Space: ひらがなは全角、直接入力は半角。Shift で逆
        if event.key == Key::Space
            && !event.ctrl_or_alt()
            && matches!(self.state, State::Direct)
            && self.space_width == SpaceWidth::FollowMode
        {
            // 英語の文の途中は、いつも半角
            let full = (self.mode == Mode::Hiragana) != shift && self.english_before() == 0;
            return if full {
                Action::FullWidthSpace
            } else {
                Action::Pass
            };
        }
        // 直接入力では、IME は何もしない(入力中の状態は、ない)
        if self.mode == Mode::Direct {
            return Action::Pass;
        }
        match &self.state {
            State::Direct => match event.key {
                Key::Char(c)
                    if !event.ctrl_or_alt() && !event.modifiers.keypad && starts_input(c) =>
                {
                    Action::Append(c)
                }
                _ => Action::Pass,
            },
            State::Input(buffer) => {
                if event.key == Key::F7 && event.modifiers.ctrl && !event.modifiers.alt {
                    return Action::RegisterWindow;
                }
                if event.ctrl_or_alt() {
                    return Action::CommitInputSwallow;
                }
                if self.suggest.selected.is_some() {
                    return match event.key {
                        Key::Tab | Key::Space if shift => Action::PrevPrediction,
                        Key::Tab | Key::Space | Key::Down => Action::NextPrediction,
                        Key::Up => Action::PrevPrediction,
                        Key::Enter => Action::CommitInput,
                        Key::Escape | Key::Backspace => Action::UnselectPrediction,
                        Key::Char(c) if event.modifiers.keypad && !c.is_control() => {
                            Action::CommitSelectedWith(c)
                        }
                        Key::Char(c) if !c.is_control() => Action::CommitSelectedThenAppend(c),
                        _ => Action::CommitInputSwallow,
                    };
                }
                match event.key {
                    Key::Tab if !shift && !self.suggest.predictions.is_empty() => {
                        Action::NextPrediction
                    }
                    Key::Char(c) if !c.is_control() => Action::Append(c),
                    Key::Backspace => Action::Backspace,
                    Key::Delete => Action::Delete,
                    // 読みの中の範囲の選択は、まだない。確定もせず、何もしない
                    Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
                        if shift =>
                    {
                        Action::Swallow
                    }
                    Key::Left => Action::MoveLeft,
                    Key::Right => Action::MoveRight,
                    Key::Home => Action::MoveHome,
                    Key::End => Action::MoveEnd,
                    // 変換キーと Shift+Space は、英語の語でも、いつもどおり変換する
                    Key::Space if buffer.english_space && !shift => Action::CommitEnglish,
                    Key::Space => Action::Convert,
                    Key::Enter => Action::CommitInput,
                    Key::Escape => Action::Cancel,
                    // 矢印・Tab・Home・End など: 読みのまま確定して、アプリの操作に巻き込まない
                    _ => Action::CommitInputSwallow,
                }
            }
            State::Converting { .. } => {
                // Ctrl+Delete: 選んでいる候補の学習を忘れる(確定しない)
                if event.key == Key::Delete && event.modifiers.ctrl && !event.modifiers.alt {
                    return Action::ForgetSelected;
                }
                if event.key == Key::F7 && event.modifiers.ctrl && !event.modifiers.alt {
                    return Action::RegisterSelected;
                }
                if event.ctrl_or_alt() {
                    return Action::CommitSelectedSwallow;
                }
                match event.key {
                    Key::Left if shift => Action::ShrinkClause,
                    Key::Right if shift => Action::ExtendClause,
                    Key::Left => Action::PrevClause,
                    Key::Right => Action::NextClause,
                    Key::Home if !shift => Action::FirstClause,
                    Key::End if !shift => Action::LastClause,
                    Key::Space | Key::Tab if shift => Action::PrevCandidate,
                    Key::Space | Key::Tab | Key::Down => Action::NextCandidate,
                    Key::Up => Action::PrevCandidate,
                    Key::Enter => Action::CommitSelected,
                    Key::Escape | Key::Backspace => Action::BackToInput,
                    Key::Char(c @ '1'..='9') => Action::SelectOnPage(c as usize - '1' as usize),
                    Key::Char(c) if event.modifiers.keypad && !c.is_control() => {
                        Action::CommitSelectedWith(c)
                    }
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
        // 変換のあいだだけ、打ったキーと読みの対応を渡す(終わったら消す。ほかの入力の変換に残さない)
        let mut out = romaji_word::with_keys(None, || self.process_key(event, engine));
        out.mode = Some(self.mode);
        out
    }

    fn process_key(&mut self, event: &KeyEvent, engine: Option<&Converter>) -> Output {
        self.correctable = None;
        // 打ち間違いを直して確定した直後の Backspace を、記録する(入力中でないときだけ。どのキーでも、元はなくなる)
        if let Some(fixed) = self.after_fix.take()
            && event.key == Key::Backspace
            && !event.modifiers.ctrl
            && !event.modifiers.alt
            && matches!(self.state, State::Direct)
        {
            self.record_typo_event(
                TypoEventKind::Backspaced,
                &fixed.typed,
                &fixed.reading,
                &fixed.surface,
            );
        }
        let action = self.action(event);
        match action {
            Action::ToggleMode => {
                // 入力中なら、画面に出ているとおりに確定する。そのあと、モードを切り替える
                self.settle_live(engine);
                let out = self.commit_now();
                self.mode = match self.mode {
                    Mode::Direct => Mode::Hiragana,
                    Mode::Hiragana => Mode::Direct,
                };
                out
            }
            Action::ToggleKatakana => {
                self.toggle_katakana(engine);
                self.shown()
            }
            Action::Pass => Output::passed(),
            Action::Swallow => self.shown(),
            Action::FullWidthSpace => {
                let mut out = self.shown();
                out.committed = Some(FULL_WIDTH_SPACE.to_string());
                out
            }
            Action::ForgetSelected => {
                if let (Some(shared), State::Converting { clauses, focus }) =
                    (&self.learning, &mut self.state)
                {
                    let clause = &mut clauses[*focus];
                    learning::write(shared).forget(&clause.reading, clause.surface());
                    if clause.learned.as_deref() == Some(clause.surface()) {
                        clause.learned = None;
                    }
                }
                self.shown()
            }
            Action::RegisterSelected => {
                if let State::Converting { clauses, focus } = &self.state {
                    let clause = &clauses[*focus];
                    self.register = Some(RegisterRequest {
                        reading: clause.reading.clone(),
                        surface: Some(clause.surface().to_string()),
                    });
                }
                self.shown()
            }
            Action::RegisterWindow => {
                if let State::Input(buffer) = &self.state {
                    self.register = Some(RegisterRequest {
                        reading: buffer.reading(),
                        surface: None,
                    });
                }
                self.shown()
            }
            Action::NextPrediction | Action::PrevPrediction => {
                self.suggest.step(action == Action::NextPrediction);
                self.shown()
            }
            Action::UnselectPrediction => {
                self.suggest.selected = None;
                self.shown()
            }
            Action::Append(c) => {
                match &mut self.state {
                    State::Input(buffer) => buffer.push(c),
                    _ => {
                        let mut buffer = InputBuffer::new(Arc::clone(&self.table));
                        buffer.push(c);
                        self.state = State::Input(buffer);
                    }
                }
                self.judge_english(engine);
                self.find_breaks(engine);
                self.fix_typos(engine);
                self.show_typed(engine);
                self.shown()
            }
            Action::Backspace => {
                if let State::Input(buffer) = &mut self.state {
                    let english = buffer.english;
                    buffer.backspace();
                    if buffer.is_empty() {
                        self.state = State::Direct;
                        self.live.clear();
                        self.suggest.clear();
                    } else if english {
                        self.judge_english(engine);
                        self.show_typed(engine);
                    } else {
                        buffer.english_space = false;
                        self.live.after_backspace(buffer);
                        let history = self.learning.as_ref().filter(|_| !self.no_learning);
                        self.suggest.update(buffer, engine, &self.live, history);
                    }
                }
                self.shown()
            }
            Action::Delete => {
                // 末尾の Delete は何も消さないので、表示も変えない
                if let State::Input(buffer) = &mut self.state
                    && !buffer.after.is_empty()
                {
                    buffer.delete_forward();
                    self.live.clear();
                    self.suggest.clear();
                    if buffer.is_empty() {
                        self.state = State::Direct;
                    }
                }
                self.shown()
            }
            Action::MoveLeft | Action::MoveRight | Action::MoveHome | Action::MoveEnd => {
                // カーソルを動かすときは、全部かなに戻す
                self.live.clear();
                self.suggest.clear();
                if let State::Input(buffer) = &mut self.state {
                    match action {
                        Action::MoveLeft => buffer.move_left(),
                        Action::MoveRight => buffer.move_right(),
                        Action::MoveHome => buffer.move_home(),
                        _ => buffer.move_end(),
                    }
                }
                self.shown()
            }
            Action::Convert => self.convert(engine),
            Action::CommitEnglish => self.commit_english(),
            Action::CommitInput | Action::CommitInputSwallow => {
                self.settle_live(engine);
                self.commit_now()
            }
            Action::Cancel => {
                // 変換して見せていたら、まず、かなに戻す
                if self.live.shown.is_empty() {
                    self.state = State::Direct;
                } else {
                    self.live.clear();
                }
                self.suggest.clear();
                self.shown()
            }
            Action::NextCandidate | Action::PrevCandidate => {
                if let State::Converting { clauses, focus } = &mut self.state {
                    let clause = &mut clauses[*focus];
                    let n = clause.candidates.len();
                    clause.selected = if action == Action::NextCandidate {
                        (clause.selected + 1) % n
                    } else {
                        (clause.selected + n - 1) % n
                    };
                }
                self.shown()
            }
            Action::SelectOnPage(position) => {
                if let State::Converting { clauses, focus } = &mut self.state {
                    let clause = &mut clauses[*focus];
                    // その番号の候補がなければ、何も変えない(確定もしない)
                    if let Some(index) = candidate_on_page(
                        clause.selected,
                        position,
                        clause.candidates.len(),
                        self.page_size,
                    ) {
                        clause.selected = index;
                    }
                }
                self.shown()
            }
            Action::PrevClause | Action::NextClause | Action::FirstClause | Action::LastClause => {
                if let State::Converting { clauses, focus } = &mut self.state {
                    let last = clauses.len() - 1;
                    *focus = match action {
                        Action::PrevClause => focus.saturating_sub(1),
                        Action::NextClause => (*focus + 1).min(last),
                        Action::FirstClause => 0,
                        _ => last,
                    };
                }
                self.shown()
            }
            Action::ShrinkClause | Action::ExtendClause => {
                self.resize_clause(action == Action::ExtendClause, engine);
                self.shown()
            }
            Action::CommitSelected | Action::CommitSelectedSwallow => self.commit_now(),
            Action::BackToInput => {
                if let State::Converting { clauses, .. } = &self.state {
                    // 直した変換を、打ったとおりに戻した: 記録する(直しが外れだった印)
                    if self.corrected {
                        let typed = self.typed_raw.clone().unwrap_or_default();
                        let reading: String = clauses.iter().map(|c| c.reading.as_str()).collect();
                        let surface: String = clauses.iter().map(Clause::surface).collect();
                        self.record_typo_event(TypoEventKind::Reverted, &typed, &reading, &surface);
                    }
                    let State::Converting { clauses, .. } = &self.state else {
                        unreachable!("上で確かめた")
                    };
                    // 打ち間違いを直して変換していたら、打ったとおりの読みに戻る(選び直せる)
                    let reading: String = match self.typed_reading.take() {
                        Some(typed) => typed,
                        None => clauses.iter().map(|c| c.reading.as_str()).collect(),
                    };
                    self.corrected = false;
                    self.typed_raw = None;
                    self.typed_keys = None;
                    let buffer = InputBuffer::from_reading(Arc::clone(&self.table), &reading);
                    self.state = State::Input(buffer);
                }
                self.shown()
            }
            Action::CommitSelectedWith(c) => {
                let mut output = self.commit_now();
                output.committed.get_or_insert_with(String::new).push(c);
                output
            }
            Action::CommitSelectedThenAppend(c) => {
                let committed = self.take_committed();
                let mut buffer = InputBuffer::new(Arc::clone(&self.table));
                buffer.push(c);
                self.live.after_typing(&buffer, engine);
                let history = self.learning.as_ref().filter(|_| !self.no_learning);
                self.suggest.update(&buffer, engine, &self.live, history);
                self.state = State::Input(buffer);
                let mut output = self.shown();
                output.committed = committed;
                output
            }
        }
    }

    /// 入力中の読みを変換して、変換に入る。変換器がまだなら、読みのまま確定する。
    fn convert(&mut self, engine: Option<&Converter>) -> Output {
        let State::Input(buffer) = &mut self.state else {
            return self.shown();
        };
        // 英字のまま見せていた語も、変換するときは、かなとして読む
        buffer.set_english(false);
        let buffer = &*buffer;
        let reading = buffer.reading();
        // 打ち間違いを直した読みで変換するとき: 打ったとおりの読み
        let typed = (!buffer.fix.is_empty()).then(|| buffer.reading_typed());
        let held = buffer.held.clone();
        let held_at = buffer.held_in(&reading);
        let typed_raw: Option<String> = typed
            .is_some()
            .then(|| buffer.raw.iter().collect::<String>());
        match engine {
            Some(converter) => {
                let (mut clauses, mut focus) = if self.live.options.enabled {
                    // 固定した文節は、そのまま。ほかは、保留中のローマ字も確定させて、変換し直す
                    self.live.conversion.set_held(held_at.clone());
                    let shown = self.live.conversion.update(converter, &reading);
                    let guard = self.learning.as_ref().map(learning::read);
                    let mut clauses = clauses_from_live(converter, shown, guard.as_deref());
                    drop(guard);
                    // 途中で補正した文節は、元の変換を 2 番目に残す
                    self.live.mark_pins(&mut clauses);
                    for clause in &mut clauses {
                        converter.apply_ranks(&clause.reading, &mut clause.candidates);
                    }
                    let focus = match self.live.options.space {
                        SpaceClause::Last => clauses.len().saturating_sub(1),
                        SpaceClause::First => 0,
                    };
                    (clauses, focus)
                } else {
                    let shared = self.learning.clone();
                    let guard = shared.as_ref().map(learning::read);
                    let clauses = if held_at.is_empty() {
                        split_clauses(converter, &reading, true, guard.as_deref())
                    } else {
                        let mut conversion = LiveConversion::default();
                        conversion.set_learning(shared.clone());
                        conversion.set_held(held_at.clone());
                        let shown = conversion.update(converter, &reading);
                        clauses_from_live(converter, shown, guard.as_deref())
                    };
                    (clauses, 0)
                };
                // 打ったとおりの変換も、選び直せるように、候補に残す(文節が 1 つのとき)
                if let (Some(typed), [clause]) = (&typed, clauses.as_mut_slice()) {
                    for text in [converter.best(typed).text(), typed.clone()] {
                        if !clause.candidates.contains(&text) {
                            clause.candidates.push(text);
                        }
                    }
                }
                offer_names(&mut clauses, &held, &held_at);
                if held.is_empty() && clauses.len() > 1 && converter.is_ranked_whole(&reading) {
                    let first = clauses.iter().map(Clause::surface).collect();
                    clauses = vec![clause_with_first(converter, reading.clone(), first, true)];
                    focus = 0;
                }
                // 順位を決めた語を選んだことがあれば、入力の全体のときは、先頭にする(ライブ変換では見せていない語)
                if let ([clause], Some(shared)) = (clauses.as_mut_slice(), &self.learning) {
                    let learned = learning::read(shared);
                    let chosen = learned.preferred(None, &clause.reading);
                    if chosen.is_some_and(|s| converter.only_when_chosen(&clause.reading, s)) {
                        promote_learned(converter, &learned, None, clause, true);
                        converter.promote_user(&clause.reading, &mut clause.candidates);
                    }
                }
                // 近い名前から選んだものは、覚えない(次に同じ打ち間違いをしたとき、黙って変えない)
                self.corrected = typed.is_some() || !held.is_empty();
                self.typed_reading = typed;
                self.typed_raw = typed_raw;
                self.typed_keys = romaji_word::current();
                self.live.clear();
                self.suggest.clear();
                self.state = State::Converting { clauses, focus };
                self.offer_correction();
                self.shown()
            }
            None => {
                self.live.clear();
                self.suggest.clear();
                self.state = State::Direct;
                Output {
                    consumed: true,
                    committed: Some(self.show_reading(&typed.unwrap_or(reading)).into_owned()),
                    preedit: None,
                    notice: Some(Notice::EngineNotReady),
                    mode: None,
                }
            }
        }
    }

    /// 無変換キー: 変換中なら、選んでいる文節を、カタカナにする(カタカナなら、ひらがなにする)。
    /// 読みを打っている途中なら、打ったとおりの読み全体を 1 つの文節にして、カタカナにする。変換器がなくても動く。
    fn toggle_katakana(&mut self, engine: Option<&Converter>) {
        if let State::Input(buffer) = &mut self.state {
            buffer.set_english(false);
            let reading = buffer.reading_typed();
            let clause = match engine {
                Some(converter) => {
                    let guard = self.learning.as_ref().map(learning::read);
                    single_clause(converter, &reading, guard.as_deref())
                }
                None => Clause {
                    candidates: vec![reading.clone()],
                    reading,
                    selected: 0,
                    learned: None,
                    marks: HashSet::new(),
                    correction: None,
                    uncorrected: None,
                },
            };
            self.corrected = false;
            self.typed_reading = None;
            self.typed_raw = None;
            self.live.clear();
            self.suggest.clear();
            self.state = State::Converting {
                clauses: vec![clause],
                focus: 0,
            };
            // 先頭の候補が、もうカタカナのこともある(外来語など)。打っている途中からは、いつもカタカナから始める
            self.select_kana(true);
            return;
        }
        if let State::Converting { clauses, focus } = &self.state {
            let clause = &clauses[*focus];
            let katakana = clause.surface() == kana::hiragana_to_katakana(&clause.reading);
            self.select_kana(!katakana);
        }
    }

    /// 選んでいる文節の候補を、読みのカタカナ(`katakana`)かひらがなにする。一覧になければ、足す。
    fn select_kana(&mut self, katakana: bool) {
        let State::Converting { clauses, focus } = &mut self.state else {
            return;
        };
        let clause = &mut clauses[*focus];
        let text = if katakana {
            kana::hiragana_to_katakana(&clause.reading)
        } else {
            clause.reading.clone()
        };
        clause.selected = clause
            .candidates
            .iter()
            .position(|c| *c == text)
            .unwrap_or_else(|| {
                clause.candidates.push(text);
                clause.candidates.len() - 1
            });
    }

    /// いまの文節を、1 文字長く(`extend`)・短くする。長くするときは、あとの文節から文字を取る。
    /// 変えた文節の候補を選び直し、そのあとの読みは、文節に分け直す。長さは、1 文字より短くならない。
    fn resize_clause(&mut self, extend: bool, engine: Option<&Converter>) {
        let shared = self.learning.clone();
        let (Some(converter), State::Converting { clauses, focus }) = (engine, &mut self.state)
        else {
            return;
        };
        let mut own: Vec<char> = clauses[*focus].reading.chars().collect();
        let mut rest: Vec<char> = clauses[*focus + 1..]
            .iter()
            .flat_map(|c| c.reading.chars())
            .collect();
        if extend {
            if rest.is_empty() {
                return;
            }
            own.push(rest.remove(0));
        } else {
            if own.len() <= 1 {
                return;
            }
            // 縮めた文字は、あとの読みの先頭に戻す
            rest.insert(0, own.pop().expect("1 文字より長い"));
        }
        clauses.truncate(*focus + 1);
        let guard = shared.as_ref().map(learning::read);
        let learned = guard.as_deref();
        romaji_word::with_candidate_keys(self.typed_keys.clone(), || {
            clauses[*focus] = single_clause(converter, &own.iter().collect::<String>(), learned);
            if !rest.is_empty() {
                let rest: String = rest.iter().collect();
                clauses.extend(split_clauses(converter, &rest, false, learned));
            }
        });
    }

    /// 確定の直前に、ライブ変換の表示を仕上げる。
    fn settle_live(&mut self, engine: Option<&Converter>) {
        if let State::Input(buffer) = &self.state {
            self.live.before_commit(buffer, engine);
        }
    }

    /// いまの内容(入力なら読みかライブ変換の表示、変換なら選んでいる候補)を取り出して、直接に戻る。
    fn take_committed(&mut self) -> Option<String> {
        self.correctable = None;
        self.english_run = None;
        // 覚えるもの(読み、表記、候補を動かして選んだか)。ライブ変換の表示のまま確定したものは、回数だけ数える
        let records: Vec<(String, String, bool)> = match &self.state {
            State::Converting { clauses, .. } => clauses
                .iter()
                .map(|c| {
                    // 覚えない候補は、表記を空にする(`learnable` が飛ばし、前後のつながりも切る)
                    let surface = match c.surface() {
                        mark if c.marks.contains(mark) => "",
                        // 補正のまま確定した。覚えるのは、人が選んだものと、辞書の変換だけ
                        text if c.selected == 0 && c.correction.as_deref() == Some(text) => "",
                        surface => surface,
                    };
                    (c.reading.clone(), surface.to_string(), c.selected != 0)
                })
                .collect(),
            State::Input(_) if self.suggest.selected_text().is_none() => self
                .live
                .shown
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    // 途中の補正のまま確定した文節も、覚えない
                    let surface = match self.live.pin_at(i) {
                        Some(_) => String::new(),
                        None => c.surface.clone(),
                    };
                    (c.reading.clone(), surface, false)
                })
                .collect(),
            _ => Vec::new(),
        };
        // 順位を決めた語が出ている予測から選んだ: その語とは別の読みで覚える(次から、選んだ予測を上にする)
        let picked: Vec<(String, String, bool)> = match &self.state {
            State::Input(_) => self.suggest.picked().collect(),
            _ => Vec::new(),
        };
        // 打ち間違いを直した読みの変換は、覚えない(間違った読みや、間違った直しを残さない)
        let records = if self.corrected
            || matches!(&self.state, State::Input(buffer) if !buffer.fix.is_empty() || !buffer.held.is_empty())
        {
            Vec::new()
        } else {
            records
        };
        let committed = match &self.state {
            State::Direct => None,
            State::Input(buffer) => Some(match self.suggest.selected_text() {
                Some(text) => text.to_string(),
                // 変換を見せていないときは、読みのまま(打ったとおり)確定する
                None if self.live.shown.is_empty() => buffer.reading_typed(),
                None => with_shown(&self.live.shown, &buffer.reading()),
            }),
            State::Converting { clauses, .. } => {
                Some(clauses.iter().map(Clause::surface).collect())
            }
        };
        // 打ち間違いを直した読みで確定した: 記録する(打ったとおりの読みのまま確定したときは、直しを使っていない)
        self.after_fix = None;
        if let Some(text) = &committed {
            let fixed = match &self.state {
                State::Converting { clauses, .. } if self.corrected && self.typed_raw.is_some() => {
                    Some((
                        self.typed_raw.clone().unwrap_or_default(),
                        clauses
                            .iter()
                            .map(|c| c.reading.as_str())
                            .collect::<String>(),
                    ))
                }
                State::Input(buffer)
                    if !buffer.fix.is_empty()
                        && self.suggest.selected_text().is_none()
                        && !self.live.shown.is_empty() =>
                {
                    Some((buffer.raw.iter().collect(), buffer.reading()))
                }
                _ => None,
            };
            if let Some((typed, reading)) = fixed {
                // 打ったとおりのかなを選んで確定したなら、直しは外れ(直さなかったのと同じ)
                if self.typed_reading.as_deref() != Some(text.as_str()) {
                    self.after_fix =
                        self.record_typo_event(TypoEventKind::Fixed, &typed, &reading, text);
                }
            }
        }
        // 学習と記録には「、」「。」のまま渡して、アプリに渡すものだけ、句読点の形を変える
        let committed = committed.map(|text| self.show_text(text));
        self.state = State::Direct;
        self.corrected = false;
        self.typed_reading = None;
        self.typed_raw = None;
        self.typed_keys = None;
        self.live.clear();
        self.suggest.clear();
        self.record_learning(&records);
        for pick in picked {
            self.record_learning(&[pick]);
        }
        committed
    }

    /// 確定した文節を、覚える(学習が使えて、覚えない場所でないときだけ)。
    fn record_learning(&self, records: &[(String, String, bool)]) {
        let Some(shared) = self.learning.as_ref().filter(|_| !self.no_learning) else {
            return;
        };
        if records.is_empty() {
            return;
        }
        let committed: Vec<Committed> = records
            .iter()
            .map(|(reading, surface, chosen)| Committed {
                reading,
                surface,
                chosen: *chosen,
            })
            .collect();
        learning::write(shared).record(None, &committed, learning::today());
    }

    fn commit_now(&mut self) -> Output {
        let committed = self.take_committed();
        Output {
            consumed: true,
            committed,
            preedit: None,
            notice: None,
            mode: None,
        }
    }

    /// 状態をそのまま、画面に出す形にする。
    fn shown(&self) -> Output {
        Output {
            consumed: true,
            committed: None,
            preedit: self.preedit(),
            notice: None,
            mode: None,
        }
    }

    /// 確定せずに、状態を捨てる(アプリの側が、入力中の文字列を終わらせたとき)。
    pub fn reset(&mut self) {
        self.after_fix = None;
        self.correctable = None;
        self.english_run = None;
        self.state = State::Direct;
        self.corrected = false;
        self.typed_reading = None;
        self.typed_raw = None;
        self.typed_keys = None;
        self.live.clear();
        self.suggest.clear();
    }

    /// いま画面に出ている内容で確定する(フォーカスの移動などで、DLL が確定させたいとき)。
    pub fn commit(&mut self) -> Output {
        let mut out = self.commit_now();
        out.mode = Some(self.mode);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{mini, mini_with};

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

    /// 英語の見分けの表を付けた変換器。
    fn english_engine() -> Converter {
        let engine = mini();
        engine.attach_typed_lang(typed_lang::tests::table());
        engine
    }

    /// 空白は Space、`\n` は Enter として打ち、アプリに入る文字列を返す。
    fn typed_text(s: &mut Session, keys: &str, engine: &Converter) -> String {
        let mut text = String::new();
        for c in keys.chars() {
            let event = match c {
                ' ' => KeyEvent::new(Key::Space),
                '\n' => KeyEvent::new(Key::Enter),
                c => KeyEvent::char(c),
            };
            let eaten = s.test_key(&event);
            let out = s.send_key(&event, Some(engine));
            assert_eq!(eaten, out.consumed, "{c:?}");
            text.push_str(&out.committed.unwrap_or_default());
            if !out.consumed {
                text.push(c);
            }
        }
        text
    }

    #[test]
    fn an_english_sentence_stays_as_typed_with_half_width_spaces_and_marks() {
        let engine = english_engine();
        let mut s = live_session(SpaceClause::default());
        let sentence = "Hello, do you like to go there? Yes - it is 3 pm!";
        assert_eq!(
            typed_text(&mut s, &format!("{sentence}\n"), &engine),
            sentence
        );
        // Enter で終わる: 次は、いつもの日本語
        assert_eq!(s.english_before(), 0);
        assert_eq!(
            type_str(&mut s, "to,", Some(&engine)).preedit.unwrap().text,
            "と、"
        );
    }

    #[test]
    fn the_word_after_english_is_shown_as_typed_and_backspace_removes_one_letter() {
        let engine = english_engine();
        let mut s = live_session(SpaceClause::default());
        typed_text(&mut s, "Hello and ", &engine);
        assert_eq!(
            type_str(&mut s, "to", Some(&engine)).preedit.unwrap().text,
            "to"
        );
        let out = s.send_key(&KeyEvent::new(Key::Backspace), Some(&engine));
        assert_eq!(out.preedit.unwrap().text.chars().count(), 1);
        type_str(&mut s, "o", Some(&engine));
        // カーソルを動かしても、英字のまま
        let out = s.send_key(&KeyEvent::new(Key::Left), Some(&engine));
        let preedit = out.preedit.unwrap();
        assert_eq!((preedit.text.as_str(), preedit.cursor), ("to", 1));
        assert_eq!(typed_text(&mut s, " ", &engine), "to ");
    }

    #[test]
    fn japanese_after_english_ends_the_sentence() {
        let engine = english_engine();
        let mut s = live_session(SpaceClause::default());
        assert_eq!(typed_text(&mut s, "Hello ", &engine), "Hello ");
        assert_eq!(typed_text(&mut s, "kyouha ", &engine), "");
        assert!(matches!(s.state, State::Converting { .. }));
        typed_text(&mut s, "\n", &engine);
        assert_eq!(s.english_before(), 0);
        // 入力していないときの Space は、全角に戻る
        assert_eq!(typed_text(&mut s, " ", &engine), "\u{3000}");
    }

    #[test]
    fn a_first_word_that_reads_as_kana_is_converted_as_before() {
        let engine = english_engine();
        let mut s = live_session(SpaceClause::default());
        assert_eq!(typed_text(&mut s, "time ", &engine), "");
        assert!(matches!(s.state, State::Converting { .. }));
    }

    #[test]
    fn henkan_and_shift_space_convert_an_english_word() {
        let engine = english_engine();
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        for event in [
            KeyEvent::new(Key::Henkan),
            KeyEvent::with(Key::Space, shift),
        ] {
            let mut s = live_session(SpaceClause::default());
            typed_text(&mut s, "Hello and ", &engine);
            type_str(&mut s, "to", Some(&engine));
            s.send_key(&event, Some(&engine));
            assert_eq!(s.clause_reading().as_deref(), Some("と"));
        }
    }

    #[test]
    fn english_sentences_are_not_detected_without_the_table_or_when_turned_off() {
        let off = english_engine();
        off.set_english_enabled(false);
        for engine in [mini(), off] {
            let mut s = live_session(SpaceClause::default());
            assert_eq!(typed_text(&mut s, "Hello ", &engine), "");
            assert!(matches!(s.state, State::Converting { .. }));
        }
    }

    #[test]
    fn an_old_english_run_and_a_mode_change_end_the_sentence() {
        let engine = english_engine();
        let mut s = live_session(SpaceClause::default());
        typed_text(&mut s, "Hello ", &engine);
        assert_eq!(s.english_before(), 1);
        s.english_run = Instant::now()
            .checked_sub(ENGLISH_RUN_LIMIT)
            .map(|at| (1, at));
        assert_eq!(s.english_before(), 0);
        typed_text(&mut s, "Hello ", &engine);
        s.send_key(&KeyEvent::new(Key::ToggleMode), Some(&engine));
        assert_eq!(s.english_before(), 0);
    }

    #[test]
    fn review_marks_point_at_a_close_homophone_in_the_shown_text() {
        // 天気と転機が、ほとんど同じ点
        let engine = mini_with(&[("てんき", 1, 1, 3600, "転機")]);
        let rule = ReviewRule {
            margin: 800.0,
            max_flags: 1,
        };
        let marked = |s: &Session| -> Vec<String> {
            let text: Vec<char> = s.preedit().unwrap().text.chars().collect();
            s.review_marks(&engine, rule)
                .into_iter()
                .map(|(start, len)| text[start..start + len].iter().collect())
                .collect()
        };
        let mut s = live_session(SpaceClause::default());
        type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        let live = marked(&s);
        assert_eq!(live.len(), 1, "{live:?}");
        assert!(live[0].contains("天気"), "{live:?}");
        // Space で変換しても、同じ所
        s.send_key(&KeyEvent::new(Key::Space), Some(&engine));
        assert_eq!(marked(&s), live);
        // しきい値が 0 なら、印はない
        assert!(
            s.review_marks(
                &engine,
                ReviewRule {
                    margin: 0.0,
                    max_flags: 1
                }
            )
            .is_empty()
        );
        // 打ち始め(かなのまま)は、出さない
        let mut s = live_session(SpaceClause::default());
        type_str(&mut s, "te", Some(&engine));
        assert!(s.review_marks(&engine, rule).is_empty());
    }

    #[test]
    fn a_suggestion_names_the_close_homophone_and_choosing_it_is_learned_as_a_pick() {
        // 天気と転機が、ほとんど同じ点
        let engine = mini_with(&[("てんき", 1, 1, 3600, "転機")]);
        let rule = ReviewRule {
            margin: 800.0,
            max_flags: 1,
        };
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        s.set_live(LiveOptions {
            enabled: true,
            space: SpaceClause::default(),
        });
        type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        let before = s.preedit().unwrap().text;
        let marks = s.review_notices(&engine, rule);
        assert_eq!(marks.len(), 1, "{marks:?}");
        let suggestion = marks[0].suggestion.clone().unwrap();
        assert!(suggestion.text.contains("転機"), "{suggestion:?}");
        let shown: String = before
            .chars()
            .skip(suggestion.start)
            .take(suggestion.len)
            .collect();
        assert!(shown.contains("天気"), "{shown}");
        // 古い候補では、何も変わらない
        s.accept_suggestion(&engine, suggestion.start, "違う");
        assert!(s.candidates().is_none());
        assert_eq!(s.preedit().unwrap().text, before);
        // 選ぶと、その文節を変換中にして、相手の候補を選ぶ。ほかは見せていたまま
        let out = s.accept_suggestion(&engine, suggestion.start, &suggestion.text);
        let expected: String = before
            .chars()
            .take(suggestion.start)
            .chain(suggestion.text.chars())
            .chain(before.chars().skip(suggestion.start + suggestion.len))
            .collect();
        assert_eq!(out.preedit.unwrap().text, expected);
        let (candidates, selected) = s.candidates().unwrap();
        assert!(selected > 0);
        assert!(candidates[selected].contains("転機"));
        let committed = key(&mut s, Key::Enter, Some(&engine)).committed.unwrap();
        assert_eq!(committed, expected);
        // 候補から選んだのと同じに覚えたので、次は、はじめから転機
        type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        assert!(s.preedit().unwrap().text.contains("転機"));
    }

    #[test]
    fn a_suggestion_can_be_chosen_after_space_and_is_not_learned_in_a_no_learning_field() {
        let engine = mini_with(&[("てんき", 1, 1, 3600, "転機")]);
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        s.set_no_learning(true);
        s.set_live(LiveOptions {
            enabled: true,
            space: SpaceClause::default(),
        });
        type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        // Space で変換したあとからでも選べる
        key(&mut s, Key::Space, Some(&engine));
        let marks = s.review_notices(&engine, ReviewRule::default());
        let suggestion = marks[0].suggestion.clone().unwrap();
        s.accept_suggestion(&engine, suggestion.start, &suggestion.text);
        let (candidates, selected) = s.candidates().unwrap();
        assert!(candidates[selected].contains("転機"));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(learning::read(&shared).is_empty());
    }

    #[test]
    fn an_english_word_typed_in_romaji_stays_english_and_can_be_switched_off() {
        use crate::testutil::mini_with_english;
        let engine = mini_with_english(
            "english",
            &[("ｂぉｗぁｍｐ", "blowlamp"), ("ｓたつｓ", "status")],
        );
        let typed = |live: bool, text: &str, keys: &[Key]| {
            let mut s = session();
            s.set_live(LiveOptions {
                enabled: live,
                ..LiveOptions::default()
            });
            type_str(&mut s, text, Some(&engine));
            let mut out = Output::default();
            for k in keys {
                out = key(&mut s, *k, Some(&engine));
            }
            out.committed.unwrap_or_default()
        };
        // ライブ変換なら Enter で、そうでなければ Space の 1 位で、英語のまま(最後の英字も半角)
        assert_eq!(typed(true, "blowlamp", &[Key::Enter]), "blowlamp");
        assert_eq!(
            typed(false, "blowlamp", &[Key::Space, Key::Enter]),
            "blowlamp"
        );
        // 日本語の中でも
        assert!(typed(true, "blowlamphaiitenki", &[Key::Enter]).starts_with("blowlamp"));
        // 変換して英語を見せているとき、Esc で、かなの読み(打ったとおり)に戻る
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, "blowlamp", Some(&engine));
        let shown = preedit_text(&key(&mut s, Key::Space, Some(&engine)));
        assert_eq!(shown, "blowlamp");
        let back = preedit_text(&key(&mut s, Key::Escape, Some(&engine)));
        assert!(back.contains('ぉ'), "{back}");
        // Backspace は、打った英字を 1 つ消して、消している所が分かるように、かなで見せる
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, "blowlamp", Some(&engine));
        let erased = preedit_text(&key(&mut s, Key::Backspace, Some(&engine)));
        assert!(
            erased.contains('ぉ') && !erased.contains(['p', 'ｐ']),
            "{erased}"
        );
        // 設定でオフにすると、英単語の辞書を使わない
        engine.set_english_enabled(false);
        assert_ne!(typed(true, "blowlamp", &[Key::Enter]), "blowlamp");
        engine.set_english_enabled(true);
    }

    #[test]
    fn an_unknown_english_word_is_not_split_into_kana_and_letters() {
        use crate::testutil::mini_with_english;
        let engine = mini_with_english("english", &[("ぷｓｈ", "push")]);
        let typed = |text: &str| {
            let mut s = live_session(SpaceClause::Last);
            type_str(&mut s, text, Some(&engine));
            key(&mut s, Key::Enter, Some(&engine))
                .committed
                .unwrap_or_default()
        };
        // 辞書にない語(読みは `ねｔふぃｘ`)は、かなと英字に分かれず、打ったとおりの半角の英字になる
        assert_eq!(typed("netflix"), "netflix");
        assert_eq!(typed("shift"), "shift");
        // 辞書の英単語のあとのかなは、取り込まない(`pushshita` にしない)
        let push = typed("pushshita");
        assert!(push.starts_with("push") && !push.contains("shi"), "{push}");
        // かなにならない英字が残らない入力(日本語だけ)には、英字が出ない
        let japanese = typed("kyouhaiitenkidesune");
        assert!(!japanese.chars().any(|c| c.is_ascii()), "{japanese}");
    }

    #[test]
    fn an_english_word_is_cut_where_its_last_letter_would_join_the_next_kana() {
        use crate::testutil::mini_with_english;
        // `discord` の読みは `ぢｓこｒｄ`。`discordde` は、ふつうは `dd` が `っ` になる
        let engine = mini_with_english("english", &[("ぢｓこｒｄ", "discord")]);
        let typed = |text: &str| {
            let mut s = live_session(SpaceClause::Last);
            type_str(&mut s, text, Some(&engine));
            key(&mut s, Key::Enter, Some(&engine))
                .committed
                .unwrap_or_default()
        };
        let text = typed("discordde");
        assert!(
            text.starts_with("discord") && !text.contains('っ'),
            "{text}"
        );
        // 英単語の辞書を使わない設定では、切らない
        engine.set_english_enabled(false);
        let text = typed("discordde");
        assert!(!text.starts_with("discord"), "{text}");
        engine.set_english_enabled(true);
    }

    /// 打ち終わった英単語の途中から始まる、別の英単語の頭(`latestha` の `stha`)があっても、切る。
    #[test]
    fn a_word_starting_inside_a_finished_word_does_not_stop_the_cut() {
        use crate::testutil::mini_with_english;
        let engine = mini_with_english(
            "english",
            &[("ぁてｓｔ", "latest"), ("ｓてゃぁｔ", "sthalat")],
        );
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, "latestha", Some(&engine));
        let text = key(&mut s, Key::Enter, Some(&engine)).committed.unwrap();
        assert_eq!(text, "latestは");
    }

    /// `live_session` で `text` を打って、Enter の前に見えている文字と、確定した文字。
    fn shown_and_committed(engine: &Converter, text: &str) -> (String, String) {
        let mut s = live_session(SpaceClause::Last);
        let shown = preedit_text(&type_str(&mut s, text, Some(engine)));
        let out = key(&mut s, Key::Enter, Some(engine));
        (shown, out.committed.unwrap_or_default())
    }

    /// 英単語のあとのかなが、別の英単語の頭に見えても(`set|no` の `tno`)、打っている途中の英単語とはみなさない。
    #[test]
    fn kana_after_a_finished_word_is_not_taken_for_the_start_of_another_word() {
        use crate::testutil::mini_with_english;
        let words = [("せｔ", "set"), ("ｔのｚ", "tnoz")];
        let engine = mini_with_english("english", &words);
        let (shown, committed) = shown_and_committed(&engine, "setno");
        assert_eq!((shown.as_str(), committed.as_str()), ("setの", "setの"));
        // できている英単語がなければ、これまでどおり、打ったキーのまま見せる
        let engine = mini_with_english("english", &words[1..]);
        assert!(shown_and_committed(&engine, "setno").0.ends_with("tno"));
        // 末尾の部分だけで英単語になれば、そちら
        let engine = mini_with_english("english", &[words[0], words[1], ("ｔの", "tno")]);
        assert!(shown_and_committed(&engine, "setno").0.ends_with("tno"));
    }

    /// 短い英単語(`play`)で先に切れていても、続きが長い英単語(`played`)になれば、切り直す。
    #[test]
    fn a_longer_word_replaces_the_cut_after_a_shorter_one() {
        use crate::testutil::mini_with_words_and_packs;
        // `play` + 「えっで」と読むほうが、切る前より良いので、先に `play` で切れる
        let engine = mini_with_words_and_packs(
            &[("えっで", 1, 1, 20000, "えっで")],
            &[
                ("english", &[("ｐぁｙ", "play")]),
                ("english-wiki", &[("ｐぁいぇｄ", "played")]),
            ],
        );
        for (keys, text) in [("playedde", "playedで"), ("playde", "playで")] {
            assert_eq!(shown_and_committed(&engine, keys).1, text, "{keys}");
        }
    }

    /// 長い英単語(`squares`)の中の短い語は出にくくするが、次の英単語へ続く分け方(`square` + `space`)は残す。
    #[test]
    fn two_words_side_by_side_win_over_a_longer_word_and_kana() {
        use crate::testutil::mini_with_english;
        let engine = mini_with_english(
            "english",
            &[
                ("ｓくあれ", "square"),
                ("ｓぱせ", "space"),
                ("ｓくあれｓ", "squares"),
            ],
        );
        let (_, committed) = shown_and_committed(&engine, "squarespaceno");
        assert!(committed.starts_with("squarespace"), "{committed}");
        let (_, committed) = shown_and_committed(&engine, "squaresno");
        assert!(committed.starts_with("squares"), "{committed}");
    }

    #[test]
    fn kana_with_a_small_ya_is_not_cut_into_an_english_word() {
        use crate::testutil::mini_with_english;
        let engine = mini_with_english(
            "english",
            &[
                ("ごｔ", "got"),
                ("しｒ", "sir"),
                ("てｓｔ", "test"),
                ("こっみｔ", "commit"),
            ],
        );
        let typed = |live: bool, text: &str| {
            let mut s = session();
            s.set_live(LiveOptions {
                enabled: live,
                ..LiveOptions::default()
            });
            type_str(&mut s, text, Some(&engine));
            key(&mut s, Key::Enter, Some(&engine))
                .committed
                .unwrap_or_default()
        };
        // `tya` `rya` は「ちゃ」「りゃ」。`got|ya` `sir|ya` と切らない
        assert_eq!(typed(false, "gotyagotya"), "ごちゃごちゃ");
        assert_eq!(typed(false, "sirya"), "しりゃ");
        for text in ["gotyagotya", "gotya", "sirya"] {
            let out = typed(true, text);
            assert!(!out.chars().any(|c| c.is_ascii()), "{text}: {out}");
        }
        // 途中にも英字が残る語(`てｓｔ`)と長い語(`こっみｔ`)は、これまでどおり、切った読みと比べる
        assert!(engine.english_word_ends("てｓｔ", "test", true));
        assert!(engine.english_word_ends("こっみｔ", "commit", true));
        assert!(!engine.english_word_ends("ごｔ", "got", true));
        // 拗音にならないつながり(`got|de`)も、これまでどおり
        assert!(engine.english_word_ends("ごｔ", "got", false));
    }

    #[test]
    fn a_short_english_word_must_be_clearly_better_to_cut_japanese() {
        use crate::testutil::mini_with_words_and_packs;
        // 切った読み(`got` + た、`tag` + が)のほうが、少しだけ(3000 より小さい差で)良い
        let engine = mini_with_words_and_packs(
            &[
                ("ごった", 1, 1, 10500, "ごった"),
                ("せった", 1, 1, 10500, "せった"),
                ("た", 1, 1, 4000, "た"),
                ("たっが", 1, 1, 10500, "たっが"),
                ("が", 1, 1, 4000, "が"),
            ],
            &[(
                "english",
                &[("ごｔ", "got"), ("せｔ", "set"), ("たｇ", "tag")],
            )],
        );
        let typed = |text: &str| {
            let mut s = live_session(SpaceClause::Last);
            type_str(&mut s, text, Some(&engine));
            key(&mut s, Key::Enter, Some(&engine))
                .committed
                .unwrap_or_default()
        };
        assert_eq!(typed("gotta"), "ごった");
        // 「っが」は日本語にまずないので、これまでどおり切る
        assert_eq!(typed("tagga"), "tagが");
        // よく使う IT の語は、短くても疑わない
        assert_eq!(typed("setta"), "setた");
    }

    #[test]
    fn a_keyed_word_is_found_by_the_typed_keys_not_by_the_reading() {
        use crate::testutil::mini_with_english;
        // 全部かなとして読める綴りは、打ったキー(全角の英字)を見出しにする
        let engine = mini_with_english("english", &[("ｈｕｌｕ", "Hulu")]);
        let typed = |text: &str| {
            let mut s = live_session(SpaceClause::Last);
            type_str(&mut s, text, Some(&engine));
            key(&mut s, Key::Enter, Some(&engine))
                .committed
                .unwrap_or_default()
        };
        // (1 拍だけの読みは、ライブ変換しないので、後ろにかなを続ける)
        let text = typed("huluno");
        assert!(text.starts_with("Hulu"), "{text}");
        // 同じ読みでも、ほかの打ち方(`hulu` 以外)では出ない
        let text = typed("fuxuno");
        assert!(!text.contains("Hulu"), "{text}");
    }

    #[test]
    fn an_english_word_being_typed_is_shown_as_typed() {
        use crate::testutil::mini_with_english;
        // `testing` の読みは `てｓちんｇ`。途中の `てｓち` は、英単語の頭
        let engine = mini_with_english("english", &[("てｓちんｇ", "testing")]);
        let mut s = live_session(SpaceClause::Last);
        let mut shown = Vec::new();
        for c in "testing".chars() {
            shown.push(preedit_text(&s.send_key(&KeyEvent::char(c), Some(&engine))));
        }
        assert_eq!(shown[4], "testi", "{shown:?}");
        assert_eq!(shown[5], "testin", "{shown:?}");
        let text = key(&mut s, Key::Enter, Some(&engine))
            .committed
            .unwrap_or_default();
        assert_eq!(text, "testing");
    }

    #[test]
    fn letters_after_backspace_turned_the_keys_into_kana_do_not_panic() {
        use crate::testutil::mini_with_english;
        // かなを Backspace で消すと、打ったキーの記録が、かなになる(`kyou` → `きょ`)。続けて `dd` と打っても、落ちない
        let engine = mini_with_english("english", &[("ぢｓこｒｄ", "discord")]);
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Backspace, Some(&engine));
        type_str(&mut s, "dd", Some(&engine));
        let text = key(&mut s, Key::Enter, Some(&engine))
            .committed
            .unwrap_or_default();
        assert!(!text.is_empty());
    }

    #[test]
    fn letters_after_kana_from_a_conversion_do_not_panic() {
        use crate::testutil::mini_with_english;
        // 変換から読みに戻すと、打ったキーの中に、かなが入る。そのあとに英字を打っても、落ちない
        let engine = mini_with_english("english", &[("ぢｓこｒｄ", "discord")]);
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, "kyouhaiitenki", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Escape, Some(&engine));
        type_str(&mut s, "discordde", Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        // 矢印・Backspace・変換を混ぜても、落ちない
        let keys = [
            Key::Left,
            Key::Right,
            Key::Backspace,
            Key::Space,
            Key::Escape,
        ];
        for (i, text) in [
            "testinghadiscorddesu",
            "netflixwomiru",
            "pushshitakara",
            "review-onegai",
        ]
        .iter()
        .enumerate()
        {
            for k in keys {
                let mut s = live_session(SpaceClause::Last);
                type_str(&mut s, text, Some(&engine));
                key(&mut s, k, Some(&engine));
                key(&mut s, keys[i % keys.len()], Some(&engine));
                type_str(&mut s, "discordde", Some(&engine));
                key(&mut s, Key::Enter, Some(&engine));
            }
        }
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
            keypad('1'),
            keypad('-'),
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
        let out = key(&mut s, Key::Enter, None);
        assert_eq!(
            out,
            Output {
                mode: Some(Mode::Hiragana),
                ..Output::default()
            }
        );
        assert!(!s.is_composing());
    }

    fn shift_space() -> KeyEvent {
        KeyEvent::with(
            Key::Space,
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        )
    }

    /// 入力していないときの Space を打って、確定した文字を返す(アプリに渡すなら `None`)。
    fn idle_space(s: &mut Session, event: &KeyEvent) -> Option<String> {
        let eaten = s.test_key(event);
        let out = s.send_key(event, None);
        assert_eq!(eaten, out.consumed, "TestKey と SendKey が合っている");
        out.committed
    }

    #[test]
    fn idle_space_is_full_width_in_hiragana_and_half_in_direct() {
        let full = Some("\u{3000}".to_string());
        let mut s = session();
        s.set_mode(Mode::Hiragana);
        assert_eq!(idle_space(&mut s, &KeyEvent::new(Key::Space)), full);
        // Shift で逆(半角は、アプリに渡す)
        assert_eq!(idle_space(&mut s, &shift_space()), None);

        s.set_mode(Mode::Direct);
        assert_eq!(idle_space(&mut s, &KeyEvent::new(Key::Space)), None);
        assert_eq!(idle_space(&mut s, &shift_space()), full);
    }

    #[test]
    fn half_width_setting_always_passes_space() {
        let mut s = session();
        s.set_space_width(SpaceWidth::Half);
        for mode in [Mode::Hiragana, Mode::Direct] {
            s.set_mode(mode);
            assert_eq!(idle_space(&mut s, &KeyEvent::new(Key::Space)), None);
            assert_eq!(idle_space(&mut s, &shift_space()), None);
        }
    }

    #[test]
    fn full_width_space_does_not_start_input_or_touch_other_states() {
        let mut s = session();
        s.set_mode(Mode::Hiragana);
        let out = s.send_key(&KeyEvent::new(Key::Space), None);
        assert!(out.consumed && out.preedit.is_none());
        assert!(!s.is_composing());
        // Ctrl+Space は渡す
        let ctrl_space = KeyEvent::with(
            Key::Space,
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        );
        assert!(!s.test_key(&ctrl_space));
        // 入力中の Space は、今までどおり変換
        type_str(&mut s, "ka", None);
        let out = s.send_key(&KeyEvent::new(Key::Space), None);
        assert!(out.committed.is_some_and(|c| c != "\u{3000}"));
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
    fn backspace_removes_one_kana_at_a_time_and_ends_when_empty() {
        let mut s = session();
        type_str(&mut s, "kyou", None);
        // かなになった文字は、かな 1 文字ずつ(「きょ」は、1 回で「き」)
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "きょ");
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "き");
        let out = key(&mut s, Key::Backspace, None);
        assert!(out.consumed && out.preedit.is_none() && out.committed.is_none());
        assert!(!s.is_composing());
    }

    #[test]
    fn backspace_on_pending_romaji_removes_one_typed_letter() {
        let mut s = session();
        type_str(&mut s, "kiky", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "きｋ");
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "き");
        // 「ん」になる前の n も、1 文字
        type_str(&mut s, "n", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "き");
        type_str(&mut s, "nn", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "き");
    }

    #[test]
    fn backspace_after_a_kana_rebuilds_the_rest_and_typing_continues() {
        let mut s = session();
        // 「きゃ」(kya)から「や」を消すと「き」。`ky` には戻らない
        type_str(&mut s, "kya", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "き");
        assert_eq!(preedit_text(&type_str(&mut s, "ta", None)), "きた");
        // 小さい「っ」も 1 文字
        let mut s = session();
        type_str(&mut s, "kitte", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "きっ");
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "き");
        // 消したあとも、読みは、かなのまま
        let out = key(&mut s, Key::Enter, None);
        assert_eq!(out.committed.as_deref(), Some("き"));
    }

    #[test]
    fn arrow_keys_move_the_cursor_inside_the_reading() {
        let mut s = session();
        type_str(&mut s, "kyouha", None);
        let out = key(&mut s, Key::Left, None);
        let p = out.preedit.unwrap();
        assert_eq!((p.text.as_str(), p.cursor), ("きょうは", 3));
        assert!(out.committed.is_none());
        key(&mut s, Key::Left, None);
        assert_eq!(s.preedit().unwrap().cursor, 2);
        assert_eq!(s.preedit().unwrap().state, PreeditState::Input);
        key(&mut s, Key::Right, None);
        assert_eq!(s.preedit().unwrap().cursor, 3);
        // Home・End
        assert_eq!(key(&mut s, Key::Home, None).preedit.unwrap().cursor, 0);
        // 端では、動かない(確定もしない)
        let out = key(&mut s, Key::Left, None);
        assert_eq!(out.preedit.unwrap().cursor, 0);
        assert_eq!(key(&mut s, Key::End, None).preedit.unwrap().cursor, 4);
        let out = key(&mut s, Key::Right, None);
        assert_eq!(out.preedit.unwrap().cursor, 4);
        assert!(s.is_composing());
    }

    #[test]
    fn typing_and_backspace_work_at_the_cursor() {
        let mut s = session();
        type_str(&mut s, "kyouha", None);
        key(&mut s, Key::Left, None);
        key(&mut s, Key::Left, None); // きょ|うは
        let out = type_str(&mut s, "ka", None);
        let p = out.preedit.unwrap();
        assert_eq!((p.text.as_str(), p.cursor), ("きょかうは", 3));
        let out = key(&mut s, Key::Backspace, None);
        let p = out.preedit.unwrap();
        assert_eq!((p.text.as_str(), p.cursor), ("きょうは", 2));
        // 先頭での Backspace は、何も消さない
        key(&mut s, Key::Home, None);
        let out = key(&mut s, Key::Backspace, None);
        assert_eq!(out.preedit.unwrap().text, "きょうは");
        // 先頭に打つ
        let out = type_str(&mut s, "a", None);
        assert_eq!(out.preedit.unwrap().text, "あきょうは");
        // 確定は、全体
        assert_eq!(
            key(&mut s, Key::Enter, None).committed.as_deref(),
            Some("あきょうは")
        );
    }

    #[test]
    fn backspace_to_empty_after_the_cursor_text_keeps_the_input() {
        let mut s = session();
        type_str(&mut s, "ka", None);
        key(&mut s, Key::Left, None); // |か
        // 左に何もない。か は、残る
        assert!(s.is_composing());
        type_str(&mut s, "ki", None);
        key(&mut s, Key::Backspace, None);
        key(&mut s, Key::Backspace, None);
        let out = key(&mut s, Key::Backspace, None);
        assert_eq!(out.preedit.unwrap().text, "か");
        assert!(s.is_composing());
    }

    #[test]
    fn moving_the_cursor_settles_a_pending_n_and_keeps_the_rest() {
        let mut s = session();
        type_str(&mut s, "kan", None);
        let out = key(&mut s, Key::Left, None);
        assert_eq!(out.preedit.unwrap().text, "かん");
        assert_eq!(
            key(&mut s, Key::Enter, None).committed.as_deref(),
            Some("かん")
        );
        // 英字のままの部分も、動かせる
        type_str(&mut s, "Abc", None);
        key(&mut s, Key::Left, None);
        let out = type_str(&mut s, "x", None);
        assert_eq!(out.preedit.unwrap().text, "Abxc");
    }

    #[test]
    fn convert_uses_the_whole_reading_wherever_the_cursor_is() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyouha", Some(&engine));
        key(&mut s, Key::Left, Some(&engine));
        key(&mut s, Key::Left, Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_eq!(out.preedit.unwrap().text, "今日は");
        // 読みに戻ると、カーソルは末尾
        let out = key(&mut s, Key::Escape, Some(&engine));
        let p = out.preedit.unwrap();
        assert_eq!((p.text.as_str(), p.cursor), ("きょうは", 4));
    }

    #[test]
    fn shift_arrows_home_and_end_in_the_reading_do_nothing() {
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        for k in [
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
        ] {
            // 末尾に保留中のローマ字がある場合と、カーソルが読みの中にある場合
            for (typed, lefts) in [("kan", 0), ("kyouha", 2)] {
                let mut s = session();
                type_str(&mut s, typed, None);
                for _ in 0..lefts {
                    key(&mut s, Key::Left, None);
                }
                let before = s.preedit().unwrap();
                let event = KeyEvent::with(k, shift);
                assert!(s.test_key(&event), "{k:?}");
                let out = s.send_key(&event, None);
                assert!(out.consumed && out.committed.is_none(), "{k:?}");
                assert!(out.notice.is_none());
                // 読み・カーソル・状態は、そのまま
                assert_eq!(out.preedit.as_ref(), Some(&before), "{k:?} {typed}");
                assert_eq!(s.preedit(), Some(before), "{k:?} {typed}");
                assert!(s.is_composing());
            }
            // 保留中のローマ字は、そのまま続きを打てる
            let mut s = session();
            type_str(&mut s, "kik", None);
            s.send_key(&KeyEvent::with(k, shift), None);
            assert_eq!(preedit_text(&type_str(&mut s, "a", None)), "きか", "{k:?}");
        }
    }

    #[test]
    fn ctrl_arrows_in_the_reading_still_commit_and_are_swallowed() {
        for modifiers in [
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
            Modifiers {
                ctrl: true,
                shift: true,
                ..Modifiers::default()
            },
        ] {
            let mut s = session();
            type_str(&mut s, "ki", None);
            let out = s.send_key(&KeyEvent::with(Key::Right, modifiers), None);
            assert!(out.consumed);
            assert_eq!(out.committed.as_deref(), Some("き"), "{modifiers:?}");
            assert!(!s.is_composing());
        }
    }

    #[test]
    fn delete_removes_one_character_right_of_the_cursor() {
        let mut s = session();
        type_str(&mut s, "kyouha", None);
        // 末尾では、何もしない(確定もしない)
        let out = key(&mut s, Key::Delete, None);
        assert!(out.consumed && out.committed.is_none());
        assert_eq!(out.preedit.unwrap().text, "きょうは");
        key(&mut s, Key::Home, None);
        // かな 1 文字ずつ(「きょ」は、「き」→「ょ」の順)
        let p = key(&mut s, Key::Delete, None).preedit.unwrap();
        assert_eq!((p.text.as_str(), p.cursor), ("ょうは", 0));
        key(&mut s, Key::Right, None);
        let p = key(&mut s, Key::Delete, None).preedit.unwrap();
        assert_eq!((p.text.as_str(), p.cursor), ("ょは", 1));
        // 全部消したら、直接へ
        key(&mut s, Key::End, None);
        key(&mut s, Key::Home, None);
        key(&mut s, Key::Delete, None);
        let out = key(&mut s, Key::Delete, None);
        assert!(out.consumed && out.preedit.is_none() && out.committed.is_none());
        assert!(!s.is_composing());
    }

    #[test]
    fn delete_with_pending_romaji_at_the_end_does_nothing_and_ctrl_delete_commits() {
        let mut s = session();
        type_str(&mut s, "kik", None);
        assert_eq!(preedit_text(&key(&mut s, Key::Delete, None)), "きｋ");
        let out = s.send_key(
            &KeyEvent::with(
                Key::Delete,
                Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            ),
            None,
        );
        assert_eq!(out.committed.as_deref(), Some("きｋ"));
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
            KeyEvent::new(Key::Up),
            KeyEvent::new(Key::Tab),
            KeyEvent::new(Key::PageDown),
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
        // N-best のあとに、読みのひらがなと、カタカナが続く。そのあとに、足した文字の形(半角カタカナ・英数字)
        let kana = list.iter().position(|c| c == "きょうは").unwrap();
        assert_eq!(list[kana + 1], "キョウハ");
        assert_eq!(list.last().map(String::as_str), Some("ＫＹＯＵＨＡ"));
        assert!(list.contains(&"ｷｮｳﾊ".to_string()));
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
        assert_eq!(preedit_text(&out), "ＫＹＯＵＨＡ");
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

    fn shared_learning() -> SharedLearning {
        Arc::new(std::sync::RwLock::new(Learning::new()))
    }

    fn learning_session(shared: &SharedLearning) -> Session {
        let mut s = session();
        s.set_learning(Some(Arc::clone(shared)));
        s
    }

    /// `kyou` を打って Space で変換して、`moves` 回だけ次の候補へ進めて確定する。確定した文字を返す。
    fn convert_kyou(s: &mut Session, engine: &Converter, moves: usize) -> String {
        type_str(s, "kyou", Some(engine));
        key(s, Key::Space, Some(engine));
        for _ in 0..moves {
            key(s, Key::Space, Some(engine));
        }
        key(s, Key::Enter, Some(engine)).committed.unwrap()
    }

    fn ctrl(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        }
    }

    #[test]
    fn ctrl_f7_asks_to_register_the_selected_candidate_or_open_the_window() {
        let engine = mini();
        let mut s = session();
        // 何もないとき: アプリに渡す
        assert!(!s.test_key(&ctrl(Key::F7)));
        // 入力中: 登録の窓(読みだけ)
        type_str(&mut s, "kyou", Some(&engine));
        assert!(s.test_key(&ctrl(Key::F7)));
        let out = s.send_key(&ctrl(Key::F7), Some(&engine));
        assert!(out.consumed);
        assert_eq!(
            s.take_register(),
            Some(RegisterRequest {
                reading: "きょう".into(),
                surface: None
            })
        );
        assert_eq!(s.take_register(), None);
        // 変換中: 選んでいる候補(変換のまま)
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        let before = s.preedit();
        s.send_key(&ctrl(Key::F7), Some(&engine));
        let request = s.take_register().unwrap();
        assert_eq!(request.reading, "きょう");
        assert_eq!(
            request.surface.as_deref(),
            Some(before.unwrap().text.as_str())
        );
        assert!(s.candidates().is_some());
        // Ctrl なしの F7 は、これまでどおり(読みのまま確定して捨てる)
        let plain = key(&mut s, Key::F7, Some(&engine));
        assert!(plain.committed.is_some());
        assert_eq!(s.take_register(), None);
    }

    #[test]
    fn only_a_candidate_raised_by_learning_is_marked() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        // 覚える前は、どの候補にも印がない
        let first = convert_kyou(&mut session(), &engine, 0);
        let picked = convert_kyou(&mut s, &engine, 1);
        assert_ne!(first, picked);
        // 次は、覚えた候補が先頭で、印がある。ほかの候補に移ると、ない
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        assert!(s.selected_is_learned());
        key(&mut s, Key::Space, Some(&engine));
        assert!(!s.selected_is_learned());
        // 戻って学習を消すと、印も消える
        key(&mut s, Key::Up, Some(&engine));
        assert!(s.selected_is_learned());
        s.send_key(
            &KeyEvent::with(
                Key::Delete,
                Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            ),
            Some(&engine),
        );
        assert!(!s.selected_is_learned());
    }

    #[test]
    fn a_registered_word_is_first_even_over_learning() {
        use crate::userdict::{Pos, UserDictionary, UserWord};
        let engine = mini();
        let mut dictionary = UserDictionary::new();
        dictionary.add(UserWord {
            reading: "きょう".into(),
            surface: "KYO".into(),
            pos: Pos::Noun,
            memo: String::new(),
            day: 0,
        });
        engine.set_user_dictionary(Arc::new(std::sync::RwLock::new(dictionary)));
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        // 学習で「京」を選んでも、登録した語が上
        for _ in 0..3 {
            type_str(&mut s, "kyou", Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            key(&mut s, Key::Enter, Some(&engine));
        }
        assert_eq!(convert_kyou(&mut s, &engine, 0), "KYO");
        // 登録した語には、学習の印を付けない
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        assert!(!s.selected_is_learned());
    }

    #[test]
    fn a_candidate_picked_by_the_user_comes_first_next_time() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        // 学習を使わないときの 1 位。その読みで初めて確定するときに選んだものは、次からすぐ 1 位
        let first = convert_kyou(&mut session(), &engine, 0);
        let picked = convert_kyou(&mut s, &engine, 1);
        assert_ne!(first, picked);
        // 次は、選んだものが 1 位
        assert_eq!(convert_kyou(&mut s, &engine, 0), picked);
        // 別の Session(別のアプリ)にも効く
        let mut other = learning_session(&shared);
        assert_eq!(convert_kyou(&mut other, &engine, 0), picked);
        // 学習を使わない Session は、今までどおり
        let mut plain = session();
        assert_eq!(convert_kyou(&mut plain, &engine, 0), first);
    }

    #[test]
    fn committing_the_first_candidate_only_counts() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        let first = convert_kyou(&mut s, &engine, 0);
        assert!(learning::read(&shared).word_count() > 0);
        assert_eq!(convert_kyou(&mut s, &engine, 0), first);
        assert_eq!(learning::read(&shared).preferred(None, "きょう"), None);
    }

    #[test]
    fn the_typed_letters_follow_a_resized_clause() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyouhahasi", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        let has = |s: &Session, form: &str| s.candidates().unwrap().0.iter().any(|c| c == form);
        assert!(has(&s, "kyouha"));
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        // 1 文字短くしても、その部分の打ったローマ字が出る
        s.send_key(&KeyEvent::with(Key::Left, shift), Some(&engine));
        assert!(has(&s, "Kyou") && has(&s, "ＫＹＯＵ") && !has(&s, "kyouha"));
    }

    #[test]
    fn a_chosen_symbol_is_committed_but_not_learned() {
        let engine = crate::testutil::mini_with(&[
            ("やじるし", 1, 1, 100, "矢印"),
            ("ねこ", 1, 1, 100, "猫"),
            ("にこにこ", 1, 1, 100, "ニコニコ"),
            ("さーばー", 1, 1, 100, "サーバー"),
        ]);
        engine.use_candidate_data();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        for (typed, mark) in [
            ("yajirusi", "→"),
            ("neko", "🐱"),
            ("nikoniko", "(^o^)"),
            ("sa-ba-", "server"),
        ] {
            type_str(&mut s, typed, Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            while s.preedit().unwrap().text != mark {
                let selected = s.candidates().unwrap().1;
                key(&mut s, Key::Space, Some(&engine));
                assert_ne!(s.candidates().unwrap().1, 0, "{mark} がない({selected} 個)");
            }
            let out = key(&mut s, Key::Enter, Some(&engine));
            assert_eq!(out.committed.as_deref(), Some(mark));
        }
        assert_eq!(learning::read(&shared).word_count(), 0);
    }

    #[test]
    fn no_learning_flag_records_nothing_but_keeps_the_order() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        s.set_no_learning(true);
        convert_kyou(&mut s, &engine, 1);
        assert!(learning::read(&shared).is_empty());
        // 覚えたものの順は、使う
        s.set_no_learning(false);
        let picked = convert_kyou(&mut s, &engine, 1);
        s.set_no_learning(true);
        assert_eq!(convert_kyou(&mut s, &engine, 0), picked);
    }

    #[test]
    fn ctrl_delete_forgets_the_selected_candidate() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        let first = convert_kyou(&mut session(), &engine, 0);
        let picked = convert_kyou(&mut s, &engine, 1);
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        assert_eq!(s.candidates().unwrap().0[0], picked);
        let ctrl_delete = KeyEvent::with(
            Key::Delete,
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        );
        let out = s.send_key(&ctrl_delete, Some(&engine));
        // 確定せず、変換中のまま
        assert!(out.consumed && out.committed.is_none() && s.is_composing());
        key(&mut s, Key::Escape, Some(&engine));
        key(&mut s, Key::Escape, Some(&engine));
        assert!(!s.is_composing());
        assert_eq!(convert_kyou(&mut s, &engine, 0), first);
    }

    #[test]
    fn live_conversion_shows_the_learned_surface() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        let first = convert_kyou(&mut session(), &engine, 0);
        let picked = convert_kyou(&mut s, &engine, 1);
        s.set_live(LiveOptions {
            enabled: true,
            ..LiveOptions::default()
        });
        let out = type_str(&mut s, "kyou", Some(&engine));
        let shown = preedit_text(&out);
        assert_eq!(shown, picked);
        assert_ne!(shown, first);
        // Enter で確定しても、同じ
        assert_eq!(
            key(&mut s, Key::Enter, Some(&engine)).committed,
            Some(picked)
        );
    }

    #[test]
    fn the_shape_of_the_marks_changes_only_what_is_shown_and_committed() {
        let engine = mini();
        let run = |punctuation: Punctuation, live: bool| {
            let shared = shared_learning();
            let mut s = learning_session(&shared);
            s.set_live(LiveOptions {
                enabled: live,
                ..LiveOptions::default()
            });
            s.set_punctuation(punctuation);
            let typed = preedit_text(&type_str(&mut s, "kyouha,kyouha.", Some(&engine)));
            let converted = preedit_text(&key(&mut s, Key::Space, Some(&engine)));
            let lengths = s.clauses().unwrap().0;
            assert_eq!(lengths.iter().sum::<usize>(), converted.chars().count());
            let (candidates, _) = s.candidates().unwrap();
            let unique: HashSet<&String> = candidates.iter().collect();
            assert_eq!(unique.len(), candidates.len());
            let committed = key(&mut s, Key::Enter, Some(&engine)).committed.unwrap();
            assert_eq!(converted, committed);
            // 変換していない読みも、同じ形で確定する
            type_str(&mut s, "a,", None);
            let kana = s.commit().committed.unwrap();
            (typed, committed, kana)
        };
        for live in [false, true] {
            let plain = run(Punctuation::default(), live);
            assert!(plain.0.contains('、') && plain.0.contains('。'));
            assert_eq!(plain.2, "あ、");
            for (comma, period) in [(true, true), (true, false), (false, true)] {
                let shown = run(Punctuation { comma, period }, live);
                let expected = |text: &str| {
                    let text = if comma {
                        text.replace('、', "，")
                    } else {
                        text.to_string()
                    };
                    if period {
                        text.replace('。', "．")
                    } else {
                        text
                    }
                };
                assert_eq!(shown.0, expected(&plain.0));
                assert_eq!(shown.1, expected(&plain.1));
                assert_eq!(shown.2, expected(&plain.2));
            }
        }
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
            KeyEvent::new(Key::Delete),
            KeyEvent::new(Key::PageUp),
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

    const SENTENCE: &str = "kyouhaiitenkidesune";

    /// 文を変換して、文節の状態を返す(読みは、きょうはいいてんきですね)。
    fn converting_sentence(engine: &Converter) -> Session {
        let mut s = session();
        type_str(&mut s, SENTENCE, Some(engine));
        key(&mut s, Key::Space, Some(engine));
        s
    }

    /// いま選んでいる文節の読み(候補の一覧の、最後から 2 番目がひらがな)。
    fn focused_reading(s: &Session) -> String {
        s.clause_reading().unwrap().to_string()
    }

    #[test]
    fn a_number_picks_from_the_current_page() {
        assert_eq!(candidate_on_page(0, 0, 12, 9), Some(0));
        assert_eq!(candidate_on_page(0, 8, 12, 9), Some(8));
        assert_eq!(candidate_on_page(10, 0, 12, 9), Some(9));
        assert_eq!(candidate_on_page(9, 2, 12, 9), Some(11));
        assert_eq!(candidate_on_page(9, 3, 12, 9), None);
        assert_eq!(candidate_on_page(0, 3, 3, 9), None);
        // 1 ページ 5 件のとき
        assert_eq!(candidate_on_page(0, 4, 12, 5), Some(4));
        assert_eq!(candidate_on_page(0, 5, 12, 5), None);
        assert_eq!(candidate_on_page(7, 0, 12, 5), Some(5));
        assert_eq!(candidate_on_page(7, 4, 12, 5), Some(9));
        assert_eq!(candidate_on_page(10, 2, 12, 5), None);
    }

    #[test]
    fn number_keys_select_a_candidate_without_committing() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        let list = s.candidates().unwrap().0.to_vec();
        assert!((2..=18).contains(&list.len()), "{list:?}");

        let out = type_str(&mut s, "2", Some(&engine));
        assert!(out.consumed && out.committed.is_none());
        assert_eq!(preedit_text(&out), list[1]);
        assert_eq!(s.candidates().unwrap().1, 1);

        // その番号の候補がないとき(1 ページ 5 件で、9)は、何も変えない
        s.set_page_size(5);
        let out = type_str(&mut s, "9", Some(&engine));
        assert!(out.consumed && out.committed.is_none());
        assert_eq!(preedit_text(&out), list[1]);

        // 0 は、今までどおり、確定して続ける
        let out = type_str(&mut s, "0", Some(&engine));
        assert_eq!(out.committed.as_deref(), Some(list[1].as_str()));
    }

    #[test]
    fn conversion_is_split_into_clauses_of_content_word_plus_attached_words() {
        let engine = mini();
        let s = converting_sentence(&engine);
        let p = s.preedit().unwrap();
        // 今日は / いい / 天気ですね(助詞・助動詞は、前の語にくっつく)
        assert_eq!(p.text, "今日はいい天気ですね");
        assert_eq!(s.clauses(), Some((vec![3, 2, 5], 0)));
        assert_eq!(p.cursor, 3);
        assert_eq!(focused_reading(&s), "きょうは");
    }

    #[test]
    fn left_and_right_move_between_clauses_and_stop_at_the_ends() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        let focus = |s: &Session| s.clauses().unwrap().1;
        let out = key(&mut s, Key::Left, Some(&engine));
        assert_eq!(focus(&s), 0, "先頭で ← は、動かない");
        assert!(out.committed.is_none());
        let p = key(&mut s, Key::Right, Some(&engine)).preedit.unwrap();
        assert_eq!((focus(&s), p.cursor), (1, 5));
        assert_eq!(focused_reading(&s), "いい");
        let p = key(&mut s, Key::Right, Some(&engine)).preedit.unwrap();
        assert_eq!((focus(&s), p.cursor), (2, 10));
        assert_eq!(focused_reading(&s), "てんきですね");
        key(&mut s, Key::Right, Some(&engine));
        assert_eq!(focus(&s), 2, "末尾で → は、動かない");
        assert!(s.is_composing());
        key(&mut s, Key::Left, Some(&engine));
        assert_eq!(focus(&s), 1);
    }

    #[test]
    fn home_and_end_jump_to_the_first_and_last_clause_without_committing() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        let out = key(&mut s, Key::End, Some(&engine));
        assert!(out.consumed && out.committed.is_none());
        assert_eq!(s.clauses().unwrap().1, 2);
        assert_eq!(out.preedit.unwrap().cursor, 10);
        let out = key(&mut s, Key::Home, Some(&engine));
        assert!(out.consumed && out.committed.is_none());
        assert_eq!(s.clauses().unwrap().1, 0);
        assert_eq!(out.preedit.unwrap().cursor, 3);
        assert!(s.is_composing());
    }

    #[test]
    fn candidates_are_chosen_per_clause_and_enter_commits_all() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        key(&mut s, Key::Right, Some(&engine));
        key(&mut s, Key::Right, Some(&engine)); // 天気ですね
        let before = s.preedit().unwrap();
        let lengths = s.clauses().unwrap().0;
        let out = key(&mut s, Key::Space, Some(&engine));
        let after = out.preedit.unwrap();
        // 選んだ文節だけが変わる
        assert_eq!(s.clauses().unwrap().0[..2], lengths[..2]);
        assert!(after.text.starts_with("今日はいい"));
        assert_ne!(after.text, before.text);
        assert_eq!(s.candidates().unwrap().1, 1);
        // 前の文節に移ると、そちらの候補の番号(0)
        key(&mut s, Key::Left, Some(&engine));
        assert_eq!(s.candidates().unwrap().1, 0);
        // 確定は、全体
        let out = key(&mut s, Key::Enter, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some(after.text.as_str()));
        assert!(out.preedit.is_none() && !s.is_composing());
    }

    #[test]
    fn shift_arrows_change_the_length_of_the_focused_clause() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        // 今日は → 今日(1 文字短く)。縮めた「は」は、あとの文節に回る
        let out = s.send_key(&KeyEvent::with(Key::Left, shift), Some(&engine));
        assert!(out.committed.is_none());
        assert_eq!(focused_reading(&s), "きょう");
        let all = |s: &mut Session| {
            let out = key(s, Key::Escape, Some(&engine));
            out.preedit.unwrap().text
        };
        // 読みの全体は、変わらない
        let mut check = converting_sentence(&engine);
        check.send_key(&KeyEvent::with(Key::Left, shift), Some(&engine));
        assert_eq!(all(&mut check), "きょうはいいてんきですね");
        // 伸ばすと、あとの文節から 1 文字取る
        let out = s.send_key(&KeyEvent::with(Key::Right, shift), Some(&engine));
        assert_eq!(focused_reading(&s), "きょうは");
        assert!(out.preedit.is_some() && s.clauses().unwrap().0.len() >= 2);
        s.send_key(&KeyEvent::with(Key::Right, shift), Some(&engine));
        assert_eq!(focused_reading(&s), "きょうはい");
        assert_eq!(s.clauses().unwrap().1, 0);
        assert_eq!(all(&mut s), "きょうはいいてんきですね");
    }

    #[test]
    fn clause_length_stops_at_one_character_and_at_the_end_of_the_reading() {
        let engine = mini();
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        let mut s = session();
        type_str(&mut s, "ki", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        assert_eq!(focused_reading(&s), "き");
        // これ以上、縮められない・伸ばせない(確定もしない)
        for event in [
            KeyEvent::with(Key::Left, shift),
            KeyEvent::with(Key::Right, shift),
        ] {
            let out = s.send_key(&event, Some(&engine));
            assert!(out.consumed && out.committed.is_none());
            assert_eq!(focused_reading(&s), "き");
        }
        assert!(s.is_composing());
    }

    #[test]
    fn resizing_the_second_clause_keeps_the_first_one() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        key(&mut s, Key::Space, Some(&engine)); // 1 つ目の文節の候補を変える
        let first = s.preedit().unwrap().text[..]
            .chars()
            .take(3)
            .collect::<String>();
        key(&mut s, Key::Right, Some(&engine));
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        s.send_key(&KeyEvent::with(Key::Right, shift), Some(&engine));
        let p = s.preedit().unwrap();
        assert_eq!(s.clauses().unwrap().1, 1);
        assert!(p.text.starts_with(&first), "{}", p.text);
        assert_eq!(focused_reading(&s), "いいて");
    }

    #[test]
    fn typing_while_converting_clauses_commits_everything() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        let all = s.preedit().unwrap().text;
        key(&mut s, Key::Right, Some(&engine));
        let out = s.send_key(&KeyEvent::char('t'), Some(&engine));
        assert_eq!(out.committed.as_deref(), Some(all.as_str()));
        assert_eq!(out.preedit.unwrap().text, "ｔ");
    }

    #[test]
    fn returning_from_clauses_keeps_letters_and_unknown_characters() {
        let engine = mini();
        // 辞書にない英字や、カタカナが混ざっても、読みは、そのまま戻る
        for typed in ["Abc", "kyouhaabc", "kyouhaRust"] {
            let mut s = session();
            let shown = preedit_text(&type_str(&mut s, typed, Some(&engine)));
            let mut other = session();
            type_str(&mut other, typed, Some(&engine));
            let reading = key(&mut other, Key::Enter, None).committed.unwrap();
            key(&mut s, Key::Space, Some(&engine));
            let out = key(&mut s, Key::Escape, Some(&engine));
            assert_eq!(preedit_text(&out), reading, "{typed} ({shown})");
        }
    }

    #[test]
    fn an_adjective_noun_word_in_the_dictionary_makes_two_clauses() {
        // 「いい天気」が 1 語で入っていても、「いい」と「天気ですね」は別の文節
        let engine = crate::testutil::mini_with(&[("いいてんき", 5, 1, 100, "いい天気")]);
        let mut s = converting_sentence(&engine);
        assert_eq!(s.preedit().unwrap().text, "今日はいい天気ですね");
        assert_eq!(s.clauses(), Some((vec![3, 2, 5], 0)));
        key(&mut s, Key::End, Some(&engine));
        assert_eq!(focused_reading(&s), "てんきですね");
        let out = key(&mut s, Key::Enter, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some("今日はいい天気ですね"));
    }

    #[test]
    fn a_language_model_chooses_the_first_result_and_orders_a_single_clause() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "hasi", Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_eq!(preedit_text(&out), "橋");
        s.reset();

        assert!(engine.attach_language_model(crate::rerank::tests::model(), 1.0));
        type_str(&mut s, "hasi", Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_eq!(preedit_text(&out), "箸");
        // 文節が 1 つなので、一覧の全体が、並べ替えた順(そのあとに、まだないかな)
        let expected: Vec<String> = engine
            .ranked("はし", NBEST)
            .iter()
            .map(Conversion::text)
            .collect();
        let (list, _) = s.candidates().unwrap();
        assert_eq!(list[..expected.len()], expected[..]);
        assert!(list.contains(&"はし".to_string()));
        assert!(list.contains(&"ハシ".to_string()));
        // 最後は、足した文字の形(半角カタカナ、打ったローマ字の英数字)
        assert_eq!(
            list[list.len() - 6..],
            ["ﾊｼ", "hasi", "Hasi", "HASI", "ｈａｓｉ", "ＨＡＳＩ"]
        );
    }

    #[test]
    fn a_language_model_keeps_the_dictionary_order_after_the_first_in_a_longer_input() {
        let engine = mini();
        assert!(engine.attach_language_model(crate::rerank::tests::model(), 1.0));
        let mut s = session();
        type_str(&mut s, "kyouhahasi", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        assert!(s.clauses().unwrap().0.len() >= 2);
        key(&mut s, Key::End, Some(&engine));
        let (list, _) = s.candidates().unwrap();
        // 1 番目は文全体で選んだ表記、そのあとは、この文節だけの辞書の順
        let mut expected = vec![list[0].clone()];
        for candidate in candidate_list(&engine, "はし") {
            if !expected.contains(&candidate) {
                expected.push(candidate);
            }
        }
        // そのあとに、足した候補(辞書の同じ読みの語・文字の形)
        more_candidates::append(&engine, "はし", &mut expected);
        expected.extend(more_candidates::letter_forms("hasi"));
        assert_eq!(list, expected);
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

    /// 大文字の語のあとの日本語を見分ける変換器。
    fn names_engine() -> Converter {
        let engine = crate::testutil::mini_with_english(
            "english",
            &[
                ("ごおｇぇ", "google"),
                ("いｐほね", "iPhone"),
                ("ぴｔほん", "python"),
                ("ぎてゅｂ", "github"),
                ("ごおｄ", "good"),
            ],
        );
        engine.attach_typed_lang(crate::typed_lang::tests::table());
        engine
    }

    #[test]
    fn japanese_after_a_name_in_capitals_is_read_as_kana() {
        let engine = names_engine();
        let shown = |typed: &str| {
            let mut s = session();
            preedit_text(&type_str(&mut s, typed, Some(&engine)))
        };
        assert_eq!(shown("IMEnogakushuudeeta"), "IMEのがくしゅうでえた");
        assert_eq!(shown("APIwo"), "APIを");
        assert_eq!(shown("PCgaugokanai"), "PCがうごかない");
        assert_eq!(shown("Googlewotsukau"), "Googleをつかう");
        assert_eq!(shown("GitHubnosettei"), "GitHubのせってい");
        assert_eq!(shown("kyouhaIMEwotsukau"), "きょうはIMEをつかう");
        assert_eq!(shown("IMEnoAPIwo"), "IMEのAPIを");
        assert_eq!(shown("iPhonewotsukau"), "iPhoneをつかう");
        assert_eq!(shown("kyouhaiPhonewo"), "きょうはiPhoneを");
        // 英字だけの語は、今までどおり
        for word in [
            "IME",
            "PCs",
            "URLs",
            "GitHub",
            "Google",
            "Hello",
            "README",
            "Rust",
            "OpenAI",
            "Goodnight",
            "NumPy",
            "Yanni",
            "iPhone",
        ] {
            assert_eq!(shown(word), word);
        }
    }

    #[test]
    fn backspace_after_a_name_in_capitals_goes_back_to_the_name() {
        let engine = names_engine();
        let mut s = session();
        type_str(&mut s, "kyouhaIMEnoga", Some(&engine));
        for expected in ["きょうはIMEの", "きょうはIME", "きょうはIM"] {
            assert_eq!(
                preedit_text(&key(&mut s, Key::Backspace, Some(&engine))),
                expected
            );
        }
        assert_eq!(
            preedit_text(&type_str(&mut s, "Ewo", Some(&engine))),
            "きょうはIMEを"
        );
    }

    #[test]
    fn space_after_a_name_and_japanese_converts() {
        let engine = names_engine();
        let mut s = session();
        type_str(&mut s, "IMEha", Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_eq!(out.committed, None);
        assert_eq!(preedit_text(&out), "IMEは");
        // 語だけなら、英語の語として、空白を付けて確定する(今までどおり)
        let mut s = session();
        type_str(&mut s, "IME", Some(&engine));
        assert_eq!(
            key(&mut s, Key::Space, Some(&engine)).committed.as_deref(),
            Some("IME ")
        );
    }

    #[test]
    fn unconvertible_reading_is_a_candidate_as_typed() {
        // 変換器がないとき、読みのまま確定する(全角の英字も、そのまま)
        let mut s = session();
        type_str(&mut s, "abc", None);
        let out = key(&mut s, Key::Space, None);
        assert_eq!(out.committed.as_deref(), Some("あｂｃ"));
    }

    // ---- 入力モード --------------------------------------------------------------

    #[test]
    fn a_new_session_starts_in_hiragana_mode() {
        let s = session();
        assert_eq!(s.mode(), Mode::Hiragana);
    }

    #[test]
    fn direct_mode_passes_every_key_except_the_toggle() {
        let mut s = session();
        s.set_mode(Mode::Direct);
        for event in [
            KeyEvent::char('k'),
            KeyEvent::char('1'),
            KeyEvent::new(Key::Space),
            KeyEvent::new(Key::Enter),
            KeyEvent::new(Key::Backspace),
            KeyEvent::new(Key::Left),
            KeyEvent::new(Key::Other),
        ] {
            assert!(!s.test_key(&event), "{event:?}");
            let out = s.send_key(&event, None);
            assert!(!out.consumed, "{event:?}");
            assert_eq!(out.mode, Some(Mode::Direct));
            assert!(!s.is_composing());
        }
        assert!(s.test_key(&KeyEvent::new(Key::ToggleMode)));
    }

    #[test]
    fn the_toggle_switches_between_the_modes_in_any_state() {
        let mut s = session();
        let out = key(&mut s, Key::ToggleMode, None);
        assert!(out.consumed);
        assert_eq!(out.mode, Some(Mode::Direct));
        assert_eq!(s.mode(), Mode::Direct);
        let out = key(&mut s, Key::ToggleMode, None);
        assert!(out.consumed);
        assert_eq!(out.mode, Some(Mode::Hiragana));
        // ひらがなに戻ると、また入力できる
        let out = type_str(&mut s, "ka", None);
        assert_eq!(out.preedit.unwrap().text, "か");
    }

    #[test]
    fn toggling_while_typing_commits_what_is_shown_first() {
        let mut s = session();
        type_str(&mut s, "kyouh", None);
        let out = key(&mut s, Key::ToggleMode, None);
        assert!(out.consumed);
        assert_eq!(out.committed.as_deref(), Some("きょうｈ"));
        assert!(out.preedit.is_none());
        assert_eq!(out.mode, Some(Mode::Direct));
        assert!(!s.is_composing());
    }

    #[test]
    fn toggling_with_the_cursor_inside_the_reading_commits_the_whole_text() {
        let mut s = session();
        type_str(&mut s, "kyouha", None);
        key(&mut s, Key::Left, None);
        key(&mut s, Key::Left, None);
        let out = key(&mut s, Key::ToggleMode, None);
        assert_eq!(out.committed.as_deref(), Some("きょうは"));
        assert_eq!(out.mode, Some(Mode::Direct));
        // 直接入力では、矢印も Delete も、アプリに渡す
        for k in [Key::Left, Key::Home, Key::Delete] {
            assert!(!s.test_key(&KeyEvent::new(k)), "{k:?}");
        }
    }

    #[test]
    fn toggling_while_converting_commits_the_selected_candidate() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyouha", Some(&engine));
        let shown = key(&mut s, Key::Space, Some(&engine));
        let text = shown.preedit.unwrap().text;
        let out = key(&mut s, Key::ToggleMode, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some(text.as_str()));
        assert_eq!(s.mode(), Mode::Direct);
        assert!(!s.is_composing());
    }

    #[test]
    fn commit_reports_the_mode() {
        let mut s = session();
        s.set_mode(Mode::Direct);
        assert_eq!(s.commit().mode, Some(Mode::Direct));
    }

    fn keypad(c: char) -> KeyEvent {
        KeyEvent::with(
            Key::Char(c),
            Modifiers {
                keypad: true,
                ..Modifiers::default()
            },
        )
    }

    #[test]
    fn digits_and_symbols_on_the_main_keys_start_input_as_halfwidth() {
        for (typed, shown) in [
            ("123", "123"),
            ("(", "("),
            ("->", "->"),
            ("<-", "<-"),
            ("3.14", "3.14"),
            ("1,000", "1,000"),
            ("090-1234", "090-1234"),
            ("-5", "-5"),
        ] {
            let mut s = session();
            let out = type_str(&mut s, typed, None);
            assert_eq!(preedit_text(&out), shown, "{typed}");
            let out = key(&mut s, Key::Enter, None);
            assert_eq!(out.committed.as_deref(), Some(shown), "{typed}");
        }
    }

    #[test]
    fn a_period_after_a_digit_turns_ascii_only_when_a_digit_follows() {
        let mut s = session();
        assert_eq!(preedit_text(&type_str(&mut s, "3.", None)), "3。");
        let out = type_str(&mut s, "1", None);
        assert_eq!(preedit_text(&out), "3.1");
        assert_eq!(out.preedit.unwrap().cursor, 3);
        // カーソルを動かしても、Backspace でも、同じ決まり
        key(&mut s, Key::Left, None);
        assert_eq!(s.preedit().unwrap().text, "3.1");
        key(&mut s, Key::End, None);
        assert_eq!(preedit_text(&key(&mut s, Key::Backspace, None)), "3。");
    }

    #[test]
    fn keypad_keys_are_appended_only_while_composing() {
        let mut s = session();
        assert!(!s.send_key(&keypad('1'), None).consumed);
        assert!(!s.is_composing());
        type_str(&mut s, "a", None);
        assert_eq!(preedit_text(&s.send_key(&keypad('1'), None)), "あ1");
    }

    #[test]
    fn a_keypad_key_while_converting_commits_it_with_the_candidate() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyouha", Some(&engine));
        let shown = key(&mut s, Key::Space, Some(&engine));
        let text = preedit_text(&shown);
        let out = s.send_key(&keypad('0'), Some(&engine));
        assert_eq!(out.committed, Some(format!("{text}0")));
        assert!(!s.is_composing());
    }

    /// 打って、Space を押したときの、候補の一覧と文節の数。
    fn converted(engine: &Converter, typed: &str) -> (Vec<String>, usize) {
        let mut s = session();
        type_str(&mut s, typed, Some(engine));
        key(&mut s, Key::Space, Some(engine));
        let candidates = s.candidates().unwrap().0.to_vec();
        (candidates, s.clauses().unwrap().0.len())
    }

    #[test]
    fn consecutive_letters_digits_and_symbols_are_one_clause() {
        let engine = mini();
        let (candidates, clauses) = converted(&engine, "ctrl");
        assert_eq!(clauses, 1);
        assert_eq!(candidates, ["ctrl", "ｃｔｒｌ", "Ctrl", "CTRL"]);
        let (candidates, clauses) = converted(&engine, "123");
        assert_eq!(clauses, 1);
        assert_eq!(candidates, ["123", "１２３", "百二十三", "一二三"]);
        let (candidates, clauses) = converted(&engine, "->");
        assert_eq!(clauses, 1);
        assert_eq!(candidates, ["->", "→", "⇒", "－＞"]);
    }

    #[test]
    fn dictionary_words_inside_a_run_do_not_split_it() {
        // 「23」の語があっても、「123」は分けない。まとまりの先頭から後ろへ続く語は、使える
        let engine = mini_with(&[("23", 1, 1, 100, "二三"), ("3がつ", 1, 1, 100, "3月")]);
        assert_eq!(engine.convert("123").segments.len(), 1);
        assert_eq!(engine.convert("3がつ").text(), "3月");
    }

    fn live_session(space: SpaceClause) -> Session {
        let mut s = session();
        s.set_live(LiveOptions {
            enabled: true,
            space,
        });
        s
    }

    const TYPED: &str = "kyouhaiitenkidesune";
    const READING: &str = "きょうはいいてんきですね";

    /// 文全体を、Space で変換した表記。
    fn converted_text(engine: &Converter) -> String {
        let mut s = session();
        type_str(&mut s, TYPED, Some(engine));
        preedit_text(&key(&mut s, Key::Space, Some(engine)))
    }

    #[test]
    fn live_conversion_is_off_by_default() {
        let engine = crate::testutil::mini();
        let mut s = session();
        let out = type_str(&mut s, TYPED, Some(&engine));
        assert_eq!(preedit_text(&out), READING);
    }

    #[test]
    fn live_conversion_shows_the_converted_text_while_typing() {
        let engine = crate::testutil::mini();
        let expected = converted_text(&engine);
        assert_ne!(expected, READING);
        let mut s = live_session(SpaceClause::Last);
        let out = type_str(&mut s, TYPED, Some(&engine));
        let preedit = out.preedit.unwrap();
        assert_eq!(preedit.text, expected);
        assert_eq!(preedit.cursor, expected.chars().count());
        assert_eq!(preedit.state, PreeditState::Input);
        assert!(s.candidates().is_none());

        // ローマ字が保留になっただけなら、変換した表示のあとに付く
        let out = type_str(&mut s, "k", Some(&engine));
        assert_eq!(preedit_text(&out), format!("{expected}ｋ"));
        // その 1 文字を消しても、変換した表示のまま
        let out = key(&mut s, Key::Backspace, Some(&engine));
        assert_eq!(preedit_text(&out), expected);

        // Enter は、見えているとおりに確定する
        let out = key(&mut s, Key::Enter, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some(expected.as_str()));
        assert!(!s.is_composing());
    }

    #[test]
    fn one_mora_is_not_converted_while_typing() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        assert_eq!(preedit_text(&type_str(&mut s, "ki", Some(&engine))), "き");
    }

    #[test]
    fn backspace_and_escape_go_back_to_kana() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, TYPED, Some(&engine));
        let out = key(&mut s, Key::Backspace, Some(&engine));
        assert_eq!(preedit_text(&out), "きょうはいいてんきです");
        // 次の文字を打つと、また変換する
        let out = type_str(&mut s, "ne", Some(&engine));
        assert_eq!(preedit_text(&out), converted_text(&engine));

        // Esc は、まずかなに戻し、次で取り消す
        let out = key(&mut s, Key::Escape, Some(&engine));
        assert_eq!(preedit_text(&out), READING);
        assert!(s.is_composing());
        key(&mut s, Key::Escape, Some(&engine));
        assert!(!s.is_composing());
    }

    #[test]
    fn moving_the_cursor_shows_the_reading() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, TYPED, Some(&engine));
        let preedit = key(&mut s, Key::Left, Some(&engine)).preedit.unwrap();
        assert_eq!(preedit.text, READING);
        assert_eq!(preedit.cursor, READING.chars().count() - 1);
        // 途中に打っている間は、かなのまま
        let out = type_str(&mut s, "a", Some(&engine));
        assert_eq!(preedit_text(&out), "きょうはいいてんきですあね");
    }

    #[test]
    fn space_starts_from_the_last_or_the_first_clause() {
        let engine = crate::testutil::mini();
        for space in [SpaceClause::Last, SpaceClause::First] {
            let mut s = live_session(space);
            type_str(&mut s, TYPED, Some(&engine));
            let out = key(&mut s, Key::Space, Some(&engine));
            assert_eq!(preedit_text(&out), converted_text(&engine));
            let (lengths, focus) = s.clauses().unwrap();
            assert!(lengths.len() > 1);
            let expected = match space {
                SpaceClause::Last => lengths.len() - 1,
                SpaceClause::First => 0,
            };
            assert_eq!(focus, expected);
            // 見せていた表記が、候補の先頭
            assert_eq!(s.candidates().unwrap().1, 0);
            // Esc は、かなの読みに戻す
            let out = key(&mut s, Key::Escape, Some(&engine));
            assert_eq!(preedit_text(&out), READING);
        }
    }

    #[test]
    fn a_pending_n_is_converted_on_commit() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        // 「きょうはいいてん」の最後の n は、まだ保留
        let shown = preedit_text(&type_str(&mut s, "kyouhaiiten", Some(&engine)));
        assert!(shown.ends_with('ｎ'), "{shown}");
        let committed = key(&mut s, Key::Enter, Some(&engine)).committed.unwrap();
        let expected: String = crate::live::clauses(&engine, "きょうはいいてん")
            .iter()
            .map(|c| c.surface.as_str())
            .collect();
        assert_eq!(committed, expected);
    }

    #[test]
    fn committing_without_the_engine_keeps_what_is_shown() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        let shown = preedit_text(&type_str(&mut s, TYPED, Some(&engine)));
        assert_eq!(s.commit().committed, Some(shown));
    }

    #[test]
    fn long_input_stays_fixed_when_deleting() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        let shown = preedit_text(&type_str(&mut s, &TYPED.repeat(3), Some(&engine)));
        let out = key(&mut s, Key::Backspace, Some(&engine));
        let after = preedit_text(&out);
        // 固定した前の部分は漢字のまま、後ろはかな
        let head: String = shown.chars().take(4).collect();
        assert!(after.starts_with(&head), "{after}");
        assert!(after.ends_with("です"), "{after}");
        assert_eq!(out.preedit.unwrap().cursor, after.chars().count());
        // 確定は、見えているとおり
        assert_eq!(
            key(&mut s, Key::Enter, Some(&engine)).committed,
            Some(after)
        );
    }

    #[test]
    fn turning_live_conversion_off_shows_the_reading() {
        let engine = crate::testutil::mini();
        let mut s = live_session(SpaceClause::Last);
        type_str(&mut s, TYPED, Some(&engine));
        s.set_live(LiveOptions::default());
        assert_eq!(s.preedit().unwrap().text, READING);
    }

    /// 「天気」「天ぷら」を知っている言語モデルを付けた変換器。
    fn predicting_engine() -> Converter {
        use kinamoci_dict::ngram::{NgramBuilder, NgramModel, vocab_key};

        let mut vocab = ["<unk>", "<s>", "</s>"].map(String::from).to_vec();
        vocab.push(vocab_key("天気", "てんき"));
        vocab.push(vocab_key("天ぷら", "てんぷら"));
        let mut builder = NgramBuilder::new(vocab).unwrap();
        builder.set_unigram(3, 0.3, 0.1);
        builder.set_unigram(4, 0.1, 0.1);
        let model = NgramModel::from_bytes(builder.build().unwrap()).unwrap();
        let engine = crate::testutil::mini();
        assert!(engine.attach_language_model(model, 0.5));
        engine.prepare_prediction();
        engine
    }

    fn predicting_session(live: bool) -> Session {
        let mut s = session();
        s.set_prediction(true);
        s.set_live(LiveOptions {
            enabled: live,
            space: SpaceClause::Last,
        });
        s
    }

    #[test]
    fn prediction_is_off_by_default() {
        let engine = predicting_engine();
        let mut s = session();
        type_str(&mut s, "kyouhaten", Some(&engine));
        assert_eq!(s.suggestions(), None);
        // 予測がなければ、Tab は、読みを確定する(今まで通り)
        let out = key(&mut s, Key::Tab, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some("きょうはてん"));
    }

    #[test]
    fn a_prediction_after_a_correction_keeps_the_corrected_front() {
        let engine = predicting_engine();
        let mut s = predicting_session(true);
        let before = preedit_text(&type_str(&mut s, "kyouhatenn", Some(&engine)));
        let corrected = before.replacen("今日は", "きょうは", 1);
        assert_ne!(before, corrected);
        let items = s.suggestions().unwrap().items;
        let reading = s.live_correction_reading().unwrap();
        let out = s.apply_correction(&engine, &reading, &corrected).unwrap();
        assert_eq!(preedit_text(&out), corrected);
        // 窓の中身は変わらず、位置だけ、伸びた分ずれる
        let shown = s.suggestions().unwrap();
        assert_eq!((shown.items, shown.start), (items, 4));
        let out = key(&mut s, Key::Tab, Some(&engine));
        assert_eq!(preedit_text(&out), "きょうは天気");
    }

    #[test]
    fn suggests_conversions_and_predictions_while_typing() {
        let engine = predicting_engine();
        let mut s = predicting_session(false);
        // 末尾の n は保留中なので、nn で「ん」にする
        let out = type_str(&mut s, "kyouhatenn", Some(&engine));
        assert_eq!(preedit_text(&out), "きょうはてん");
        let shown = s.suggestions().unwrap();
        assert!((1..=SUGGESTIONS).contains(&shown.prediction_start));
        assert_eq!(&shown.items[shown.prediction_start..], ["天気", "天ぷら"]);
        assert_eq!(shown.selected, None);
        assert_eq!((shown.start, shown.len), (4, 2));
    }

    #[test]
    fn predictions_start_at_the_first_character() {
        let engine = predicting_engine();
        for live in [false, true] {
            let mut s = predicting_session(live);
            type_str(&mut s, "te", Some(&engine));
            let shown = s.suggestions().unwrap();
            assert_eq!(&shown.items[shown.prediction_start..], ["天気", "天ぷら"]);
            let first = preedit_text(&key(&mut s, Key::Tab, Some(&engine)));
            assert_eq!(first, "天気");
        }
    }

    #[test]
    fn tab_selects_a_prediction_and_enter_commits_what_is_shown() {
        let engine = predicting_engine();
        for live in [false, true] {
            let mut s = predicting_session(live);
            let typed = preedit_text(&type_str(&mut s, "kyouhatenn", Some(&engine)));
            if live {
                assert_eq!(s.suggestions().unwrap().prediction_start, 0);
            }
            let first = preedit_text(&key(&mut s, Key::Tab, Some(&engine)));
            assert!(first.ends_with("天気"), "{first}");
            let shown = s.suggestions().unwrap();
            assert_eq!(shown.selected, Some(shown.prediction_start));
            assert_eq!(shown.start + shown.len, first.chars().count());
            // Space・↓ は次の予測、その先は選ばない状態
            let second = preedit_text(&key(&mut s, Key::Space, Some(&engine)));
            assert!(second.ends_with("天ぷら"), "{second}");
            let none = preedit_text(&key(&mut s, Key::Down, Some(&engine)));
            assert_eq!(none, typed);
            key(&mut s, Key::Tab, Some(&engine));
            let out = key(&mut s, Key::Enter, Some(&engine));
            assert_eq!(out.committed, Some(first));
            assert!(!s.is_composing());
            assert_eq!(s.suggestions(), None);
        }
    }

    #[test]
    fn escape_unselects_and_typing_commits_the_prediction() {
        let engine = predicting_engine();
        let mut s = predicting_session(false);
        type_str(&mut s, "tenn", Some(&engine));
        key(&mut s, Key::Tab, Some(&engine));
        let out = key(&mut s, Key::Escape, Some(&engine));
        assert_eq!(preedit_text(&out), "てん");
        assert_eq!(s.suggestions().unwrap().selected, None);

        key(&mut s, Key::Tab, Some(&engine));
        let out = type_str(&mut s, "a", Some(&engine));
        assert_eq!(out.committed.as_deref(), Some("天気"));
        assert_eq!(preedit_text(&out), "あ");
        assert_eq!(s.suggestions(), None);
    }

    #[test]
    fn space_without_a_selection_converts_as_before() {
        let engine = predicting_engine();
        let mut s = predicting_session(false);
        type_str(&mut s, "tenn", Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_eq!(out.preedit.unwrap().state, PreeditState::Converting);
        assert_eq!(s.suggestions(), None);
    }

    #[test]
    fn no_suggestions_while_the_cursor_is_inside_the_reading() {
        let engine = predicting_engine();
        let mut s = predicting_session(false);
        type_str(&mut s, "tenn", Some(&engine));
        key(&mut s, Key::Left, Some(&engine));
        assert_eq!(s.suggestions(), None);
    }

    // 打ち間違いを直して変換する(`typo::TypoCorrector` を、入力中の読みにつなぐ)

    /// 「きょうはいいてんき」の「て」を、隣のキーの w と打ち間違えた入力。
    const TYPO: &str = "kyouhaiitwnki";
    const FIXED: &str = "今日はいい天気";

    fn typo_session(live: bool) -> Session {
        let mut s = session();
        s.set_typo_absorption(true);
        if live {
            s.set_live(LiveOptions {
                enabled: true,
                space: SpaceClause::Last,
            });
        }
        s
    }

    #[test]
    fn typo_absorption_is_off_by_default() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, TYPO, Some(&engine));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_ne!(preedit_text(&out), FIXED);
    }

    #[test]
    fn space_converts_the_fixed_reading_and_the_preedit_stays_as_typed() {
        let engine = mini();
        let mut off = session();
        let mut on = typo_session(false);
        let shown_off = type_str(&mut off, TYPO, Some(&engine));
        let shown_on = type_str(&mut on, TYPO, Some(&engine));
        // 入力中の表示は、打ったとおり(変わらない)
        assert_eq!(preedit_text(&shown_on), preedit_text(&shown_off));
        let out = key(&mut on, Key::Space, Some(&engine));
        assert_eq!(preedit_text(&out), FIXED);
        assert_eq!(
            key(&mut on, Key::Enter, Some(&engine)).committed.as_deref(),
            Some(FIXED)
        );
    }

    #[test]
    fn escape_returns_to_what_was_typed() {
        let engine = mini();
        let mut s = typo_session(false);
        let typed_preedit = preedit_text(&type_str(&mut s, TYPO, Some(&engine)));
        key(&mut s, Key::Space, Some(&engine));
        // Esc で、打ったとおりの読みに戻る。もう一度 Space を押すと、打ったとおりの変換
        let out = key(&mut s, Key::Escape, Some(&engine));
        assert_eq!(preedit_text(&out), typed_preedit);
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_ne!(preedit_text(&out), FIXED);
    }

    #[test]
    fn the_as_typed_conversion_stays_in_the_candidates_of_a_single_clause() {
        let engine = mini();
        let mut s = typo_session(false);
        // a → s、s → w と 2 か所打ち間違えた「がくせい」
        let typed_preedit = preedit_text(&type_str(&mut s, "gskuwei", Some(&engine)));
        let out = key(&mut s, Key::Space, Some(&engine));
        assert_eq!(preedit_text(&out), "学生");
        let (candidates, _) = s.candidates().unwrap();
        assert!(
            candidates.contains(&typed_preedit),
            "{typed_preedit} {candidates:?}"
        );
    }

    #[test]
    fn live_conversion_shows_the_fixed_text_and_commits_it() {
        let engine = mini();
        let mut s = typo_session(true);
        let out = type_str(&mut s, TYPO, Some(&engine));
        assert_eq!(preedit_text(&out), FIXED);
        // ローマ字が保留になっただけなら、変換した表示のあとに付く
        let out = type_str(&mut s, "k", Some(&engine));
        assert_eq!(preedit_text(&out), format!("{FIXED}ｋ"));
        let out = key(&mut s, Key::Backspace, Some(&engine));
        assert_eq!(preedit_text(&out), FIXED);
        let out = key(&mut s, Key::Enter, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some(FIXED));
    }

    /// 打って、Enter で確定した文字列。
    fn commit_typed(engine: &Converter, keys: &str) -> String {
        let mut s = typo_session(true);
        type_str(&mut s, keys, Some(engine));
        let out = key(&mut s, Key::Enter, Some(engine));
        out.committed.unwrap_or_default()
    }

    /// 打ち間違いの途中の「わたい」が、辞書の語(渡井)になる変換器。
    fn swap_engine(english: &[(&str, &str)]) -> Converter {
        crate::testutil::mini_with_words_and_packs(
            &[
                ("わたい", 4, 4, 5000, "渡井"),
                ("わたし", 4, 4, 1000, "私"),
                ("の", 8, 8, 200, "の"),
            ],
            &[("english", english)],
        )
    }

    /// 母音と子音の入れ替わりで残った子音が、末尾にあるときも、英単語の頭に見えるときも直す。
    #[test]
    fn a_swapped_vowel_and_consonant_is_fixed_at_the_end_and_before_an_english_looking_tail() {
        let engine = swap_engine(&[("ｓのｗ", "snow")]);
        // `si` を `is`、`su` を `us` と打った。`sno` は `snow` の頭に見える
        for (keys, fixed) in [
            ("watais", "私"),
            ("gakuseideus", "学生です"),
            ("wataisno", "私の"),
        ] {
            assert_eq!(commit_typed(&engine, keys), fixed, "{keys}");
            // 入力中も同じに見える(直した子音を、あとに残さない)
            let mut s = typo_session(true);
            let shown = type_str(&mut s, keys, Some(&engine));
            assert_eq!(preedit_text(&shown), fixed, "{keys}");
        }
    }

    #[test]
    fn a_finished_english_word_is_not_taken_for_a_swap() {
        // 残った子音から始まる語と、入れ替える 2 打を含む語
        let engine = swap_engine(&[("ｓのｗ", "snow"), ("たいｓ", "tais")]);
        for keys in ["wataisnow", "watais"] {
            let text = commit_typed(&engine, keys);
            assert!(!text.contains('私'), "{keys}: {text}");
        }
    }

    #[test]
    fn deleting_the_swapped_key_returns_to_what_was_typed() {
        let engine = swap_engine(&[]);
        let mut s = typo_session(true);
        type_str(&mut s, "watais", Some(&engine));
        let out = key(&mut s, Key::Backspace, Some(&engine));
        // 消したあとは、固定していない部分を、かなで見せる
        assert_eq!(preedit_text(&out), "わたい");
    }

    /// 薬の名前(ピタバスタチン)と病名(低血圧)が、辞書にある変換器。
    fn medical_engine() -> Converter {
        crate::testutil::mini_with(&[
            ("ぴたばすたちん", 4, 4, 3000, "ピタバスタチン"),
            ("ていけつあつ", 4, 4, 3000, "低血圧"),
            ("これ", 4, 4, 1000, "これ"),
            ("を", 8, 8, 200, "を"),
            ("を", 4, 4, 9000, "尾"),
        ])
    }

    /// 「プラバスタチン」の打ち間違いとも、「ピタバスタチン」の打ち間違いともとれる入力。
    const DRUG: &str = "pirabasutachinn";

    #[test]
    fn a_typo_near_drug_names_is_shown_as_typed_and_not_changed() {
        let engine = medical_engine();
        for (keys, shown) in [
            (DRUG, "ぴらばすたちん"),
            ("pirabasutachinwo", "ぴらばすたちんを"),
            ("gakuseihapirabasutachinwo", "学生はぴらばすたちんを"),
            ("reiketsuatsuwo", "れいけつあつを"),
        ] {
            let mut s = typo_session(true);
            let out = type_str(&mut s, keys, Some(&engine));
            assert_eq!(preedit_text(&out), shown, "{keys}");
            let out = key(&mut s, Key::Enter, Some(&engine));
            assert_eq!(out.committed.as_deref(), Some(shown), "{keys}");
        }
        // 正しく打った名前と、ふつうの語の打ち間違いは、これまでどおり
        assert_eq!(
            commit_typed(&engine, "pitabasutachinwo"),
            "ピタバスタチンを"
        );
        assert_eq!(commit_typed(&engine, TYPO), FIXED);
    }

    #[test]
    fn space_offers_every_near_name_after_the_typed_kana() {
        let engine = medical_engine();
        for live in [true, false] {
            let mut s = typo_session(live);
            type_str(&mut s, "pirabasutachinwo", Some(&engine));
            let out = key(&mut s, Key::Space, Some(&engine));
            // Space だけでは、名前を選ばない
            assert_eq!(preedit_text(&out), "ぴらばすたちんを", "live {live}");
            let (candidates, selected) = s.candidates().unwrap();
            assert_eq!(selected, 0);
            for name in ["プラバスタチンを", "ピタバスタチンを"] {
                let at = candidates.iter().position(|c| c == name);
                assert!(at.is_some_and(|i| i < 5), "{name}: {candidates:?}");
            }
        }
    }

    #[test]
    fn a_name_typed_exactly_but_not_in_the_dictionary_is_the_first_candidate() {
        // 「プラバスタチン」は、辞書にない。正しく打っても、「ピタバスタチン」にしない
        let engine = medical_engine();
        let mut s = typo_session(true);
        let out = type_str(&mut s, "purabasutachinn", Some(&engine));
        assert!(!preedit_text(&out).contains("ピタバ"), "{out:?}");
        let out = key(&mut s, Key::Space, Some(&engine));
        assert!(!preedit_text(&out).contains("ピタバ"), "{out:?}");
    }

    #[test]
    fn a_name_chosen_for_a_typo_is_not_learned() {
        let engine = medical_engine();
        let shared = shared_learning();
        let mut s = typo_session(true);
        s.set_learning(Some(Arc::clone(&shared)));
        for _ in 0..3 {
            type_str(&mut s, DRUG, Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            key(&mut s, Key::Space, Some(&engine));
            let out = key(&mut s, Key::Enter, Some(&engine));
            assert!(out.committed.unwrap().ends_with("スタチン"));
        }
        assert!(learning::read(&shared).is_empty());
        let out = type_str(&mut s, DRUG, Some(&engine));
        assert_eq!(preedit_text(&out), "ぴらばすたちん");
    }

    #[test]
    fn the_rest_is_still_fixed_and_backspace_works_after_a_held_name() {
        let engine = medical_engine();
        let mut s = typo_session(true);
        let out = type_str(&mut s, &format!("pirabasutachinwo{TYPO}"), Some(&engine));
        assert_eq!(preedit_text(&out), format!("ぴらばすたちんを{FIXED}"));
        for _ in 0..30 {
            key(&mut s, Key::Backspace, Some(&engine));
        }
        assert_eq!(commit_typed(&engine, TYPO), FIXED);
    }

    #[test]
    fn a_fixed_word_stays_fixed_while_typing_goes_on() {
        let engine = mini();
        let mut s = typo_session(true);
        type_str(&mut s, TYPO, Some(&engine));
        let out = type_str(&mut s, "desune", Some(&engine));
        assert_eq!(preedit_text(&out), "今日はいい天気ですね");
    }

    #[test]
    fn typed_correctly_is_not_changed() {
        let engine = mini();
        let mut s = typo_session(true);
        let out = type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        assert_eq!(preedit_text(&out), "今日はいい天気ですね");
    }

    #[test]
    fn a_fixed_conversion_is_not_learned() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = typo_session(false);
        s.set_learning(Some(Arc::clone(&shared)));
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(learning::read(&shared).is_empty());
        // 直さなかった変換は、いつもどおり覚える
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(!learning::read(&shared).is_empty());
    }

    #[test]
    fn enter_without_conversion_commits_what_was_typed() {
        let engine = mini();
        let mut s = typo_session(false);
        type_str(&mut s, TYPO, Some(&engine));
        let shown = preedit_text(&s.send_key(&KeyEvent::char('k'), Some(&engine)));
        key(&mut s, Key::Backspace, Some(&engine));
        let out = key(&mut s, Key::Enter, Some(&engine));
        // 直さない: 打ったとおりの読み
        assert_eq!(
            out.committed.as_deref().map(|c| c.to_string()),
            Some(shown.trim_end_matches('ｋ').to_string())
        );
    }

    // 打ち間違いの記録(設定 typo_record.enabled。既定はオフ)

    fn recording_session(live: bool) -> Session {
        let mut s = typo_session(live);
        s.set_typo_record(true);
        s
    }

    #[test]
    fn nothing_is_recorded_unless_the_setting_is_on() {
        let engine = mini();
        let mut s = typo_session(false);
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn a_committed_fix_is_recorded_with_typed_reading_and_text() {
        let engine = mini();
        let mut s = recording_session(false);
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        let events = s.take_typo_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, TypoEventKind::Fixed);
        assert_eq!(events[0].typed, TYPO);
        assert_eq!(events[0].surface, FIXED);
        assert_eq!(events[0].reading, "きょうはいいてんき");
        // 取り出すと、なくなる
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn a_fix_committed_from_live_conversion_is_recorded() {
        let engine = mini();
        let mut s = recording_session(true);
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        let events = s.take_typo_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].typed, TYPO);
        assert_eq!(events[0].surface, FIXED);
    }

    #[test]
    fn going_back_to_what_was_typed_is_recorded_once() {
        let engine = mini();
        let mut s = recording_session(false);
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Escape, Some(&engine));
        let events = s.take_typo_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, TypoEventKind::Reverted);
        assert_eq!(events[0].typed, TYPO);
        assert_eq!(events[0].surface, FIXED);
        // 打ったとおりに戻したあとの確定は、直しを使っていないので、記録しない
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn typing_correctly_records_nothing() {
        let engine = mini();
        let mut s = recording_session(true);
        type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn nothing_is_recorded_where_nothing_is_learned() {
        let engine = mini();
        let mut s = recording_session(false);
        s.set_no_learning(true);
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Escape, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn turning_the_setting_off_drops_what_was_waiting() {
        let engine = mini();
        let mut s = recording_session(false);
        type_str(&mut s, TYPO, Some(&engine));
        key(&mut s, Key::Space, Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        s.set_typo_record(false);
        assert!(s.take_typo_events().is_empty());
    }

    fn fixed_and_committed(s: &mut Session, engine: &Converter) {
        type_str(s, TYPO, Some(engine));
        key(s, Key::Space, Some(engine));
        key(s, Key::Enter, Some(engine));
        assert_eq!(s.take_typo_events().len(), 1);
    }

    #[test]
    fn backspace_right_after_a_fix_is_recorded_once() {
        let engine = mini();
        let mut s = recording_session(false);
        fixed_and_committed(&mut s, &engine);
        assert!(s.watching_backspace());
        let out = key(&mut s, Key::Backspace, Some(&engine));
        assert!(!s.watching_backspace());
        // 答えは今までどおり(アプリに渡す)
        assert!(!out.consumed);
        let events = s.take_typo_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, TypoEventKind::Backspaced);
        assert_eq!(events[0].typed, TYPO);
        assert_eq!(events[0].surface, FIXED);
        // もう一度の Backspace は、記録しない
        key(&mut s, Key::Backspace, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn any_other_key_in_between_cancels_the_backspace_record() {
        let engine = mini();
        let mut s = recording_session(false);
        fixed_and_committed(&mut s, &engine);
        key(&mut s, Key::Left, Some(&engine));
        key(&mut s, Key::Backspace, Some(&engine));
        assert!(s.take_typo_events().is_empty());
        // 次の入力を始めたあとの Backspace も、対象外
        fixed_and_committed(&mut s, &engine);
        type_str(&mut s, "a", Some(&engine));
        key(&mut s, Key::Backspace, Some(&engine));
        key(&mut s, Key::Backspace, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn backspace_after_an_ordinary_commit_is_not_recorded() {
        let engine = mini();
        let mut s = recording_session(false);
        type_str(&mut s, "kyouhaiitenkidesune", Some(&engine));
        key(&mut s, Key::Enter, Some(&engine));
        assert!(!s.watching_backspace());
        key(&mut s, Key::Backspace, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    #[test]
    fn backspace_is_not_recorded_where_nothing_is_learned_or_when_off() {
        let engine = mini();
        let mut s = recording_session(false);
        fixed_and_committed(&mut s, &engine);
        s.set_no_learning(true);
        key(&mut s, Key::Backspace, Some(&engine));
        assert!(s.take_typo_events().is_empty());
        // 設定がオフになったら、元も捨てる
        s.set_no_learning(false);
        fixed_and_committed(&mut s, &engine);
        s.set_typo_record(false);
        key(&mut s, Key::Backspace, Some(&engine));
        assert!(s.take_typo_events().is_empty());
    }

    // ---- 変換・無変換・Ctrl+Space ------------------------------------------------

    fn bindings(assign: KeyAssign) -> KeyBindings {
        KeyBindings {
            henkan: assign,
            muhenkan: assign,
            ctrl_space: assign,
        }
    }

    #[test]
    fn henkan_turns_japanese_on_and_muhenkan_turns_it_off_by_default() {
        let mut s = session();
        // 日本語で変換キー: 受け取って、何もしない
        let out = key(&mut s, Key::Henkan, None);
        assert!(out.consumed && out.committed.is_none() && out.preedit.is_none());
        assert_eq!(out.mode, Some(Mode::Hiragana));
        assert_eq!(key(&mut s, Key::Muhenkan, None).mode, Some(Mode::Direct));
        let out = key(&mut s, Key::Muhenkan, None);
        assert!(out.consumed);
        assert_eq!(out.mode, Some(Mode::Direct));
        assert_eq!(key(&mut s, Key::Henkan, None).mode, Some(Mode::Hiragana));
        // Ctrl+Space は、アプリに渡す
        assert!(!s.test_key(&ctrl(Key::Space)));
    }

    #[test]
    fn assigned_keys_follow_the_bindings_when_not_composing() {
        let events = [
            KeyEvent::new(Key::Henkan),
            KeyEvent::new(Key::Muhenkan),
            ctrl(Key::Space),
        ];
        for event in events {
            for mode in [Mode::Direct, Mode::Hiragana] {
                let other = match mode {
                    Mode::Direct => Mode::Hiragana,
                    Mode::Hiragana => Mode::Direct,
                };
                for (assign, taken, after) in [
                    (KeyAssign::ImeOn, true, Mode::Hiragana),
                    (KeyAssign::ImeOff, true, Mode::Direct),
                    (KeyAssign::Toggle, true, other),
                    (KeyAssign::None, false, mode),
                ] {
                    let mut s = session();
                    s.set_mode(mode);
                    s.set_key_bindings(bindings(assign));
                    assert_eq!(s.test_key(&event), taken, "{event:?} {assign:?}");
                    let out = s.send_key(&event, None);
                    assert_eq!(out.consumed, taken, "{event:?} {assign:?}");
                    assert_eq!(s.mode(), after, "{event:?} {assign:?} {mode:?}");
                    assert!(out.committed.is_none());
                }
            }
        }
    }

    #[test]
    fn other_modifiers_are_not_assigned() {
        let mut s = session();
        s.set_key_bindings(bindings(KeyAssign::Toggle));
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        for event in [
            KeyEvent::with(Key::Henkan, shift),
            KeyEvent::with(Key::Muhenkan, shift),
            ctrl(Key::Henkan),
            ctrl(Key::Muhenkan),
        ] {
            assert!(!s.test_key(&event), "{event:?}");
        }
        // 入力中の Ctrl+無変換は、入力中の文字を変えない
        type_str(&mut s, "ka", None);
        let out = s.send_key(&ctrl(Key::Muhenkan), None);
        assert_eq!(preedit_text(&out), "か");
    }

    #[test]
    fn henkan_while_composing_is_the_same_as_space_whatever_the_binding() {
        let engine = mini();
        for assign in [KeyAssign::None, KeyAssign::ImeOff] {
            let (mut by_space, mut by_henkan) = (session(), session());
            by_henkan.set_key_bindings(bindings(assign));
            type_str(&mut by_space, "kyou", Some(&engine));
            type_str(&mut by_henkan, "kyou", Some(&engine));
            for _ in 0..3 {
                assert_eq!(
                    key(&mut by_henkan, Key::Henkan, Some(&engine)),
                    key(&mut by_space, Key::Space, Some(&engine))
                );
            }
            let shift = Modifiers {
                shift: true,
                ..Modifiers::default()
            };
            assert_eq!(
                by_henkan.send_key(&KeyEvent::with(Key::Henkan, shift), Some(&engine)),
                by_space.send_key(&KeyEvent::with(Key::Space, shift), Some(&engine))
            );
        }
    }

    #[test]
    fn muhenkan_while_typing_makes_the_whole_reading_katakana_and_back() {
        let engine = mini();
        for engine in [None, Some(&engine)] {
            for live in [false, true] {
                let mut s = session();
                s.set_live(LiveOptions {
                    enabled: live,
                    space: SpaceClause::Last,
                });
                type_str(&mut s, "kyouha", engine);
                assert_eq!(
                    preedit_text(&key(&mut s, Key::Muhenkan, engine)),
                    "キョウハ"
                );
                assert_eq!(
                    preedit_text(&key(&mut s, Key::Muhenkan, engine)),
                    "きょうは"
                );
                assert_eq!(
                    preedit_text(&key(&mut s, Key::Muhenkan, engine)),
                    "キョウハ"
                );
                assert_eq!(s.mode(), Mode::Hiragana);
                let out = key(&mut s, Key::Enter, engine);
                assert_eq!(out.committed.as_deref(), Some("キョウハ"));
            }
        }
    }

    #[test]
    fn escape_after_muhenkan_returns_to_the_reading() {
        let engine = mini();
        let mut s = session();
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Muhenkan, Some(&engine));
        assert_eq!(
            preedit_text(&key(&mut s, Key::Escape, Some(&engine))),
            "きょう"
        );
    }

    #[test]
    fn katakana_chosen_by_muhenkan_is_learned_like_a_picked_candidate() {
        let engine = mini();
        let shared = shared_learning();
        let mut s = learning_session(&shared);
        type_str(&mut s, "kyou", Some(&engine));
        key(&mut s, Key::Muhenkan, Some(&engine));
        let out = key(&mut s, Key::Enter, Some(&engine));
        assert_eq!(out.committed.as_deref(), Some("キョウ"));
        assert_eq!(convert_kyou(&mut s, &engine, 0), "キョウ");
    }

    #[test]
    fn muhenkan_while_converting_changes_only_the_focused_clause() {
        let engine = mini();
        let mut s = converting_sentence(&engine);
        key(&mut s, Key::Right, Some(&engine));
        let surfaces = |s: &Session| match &s.state {
            State::Converting { clauses, .. } => clauses
                .iter()
                .map(|c| c.surface().to_string())
                .collect::<Vec<_>>(),
            _ => panic!("変換中のはず"),
        };
        let before = surfaces(&s);
        assert!(before.len() >= 2);
        let reading = focused_reading(&s);
        key(&mut s, Key::Muhenkan, Some(&engine));
        let mut expected = before.clone();
        expected[1] = kana::hiragana_to_katakana(&reading);
        assert_eq!(surfaces(&s), expected);
        key(&mut s, Key::Muhenkan, Some(&engine));
        expected[1] = reading;
        assert_eq!(surfaces(&s), expected);
    }

    #[test]
    fn an_assigned_ctrl_space_while_composing_works_like_the_mode_keys() {
        let composing = |assign| {
            let mut s = session();
            s.set_key_bindings(bindings(assign));
            type_str(&mut s, "ka", None);
            let out = s.send_key(&ctrl(Key::Space), None);
            (out.committed.clone(), out.preedit.is_some(), s.mode())
        };
        let committed = Some("か".to_string());
        // アプリに渡す割り当てでも、入力中は、今までどおり確定してキーを捨てる
        assert_eq!(
            composing(KeyAssign::None),
            (committed.clone(), false, Mode::Hiragana)
        );
        assert_eq!(composing(KeyAssign::ImeOn), (None, true, Mode::Hiragana));
        for assign in [KeyAssign::ImeOff, KeyAssign::Toggle] {
            assert_eq!(composing(assign), (committed.clone(), false, Mode::Direct));
        }
    }
}

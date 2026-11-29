//! 不自然な候補を出にくくするための、コストの上乗せ(ペナルティ)。
//!
//! 辞書と連接表のコストだけでは防げない、次の3つの並び方にコストを足す。
//!
//! 1. **記号**: 表記が記号だけの語(「′′」「%」「℃」など)を、読みの一部に使うとき。
//!    読み全体がその語のとき(「びょう」だけを変換したとき)は足さない。
//!    Mozc の辞書には、読み「びょう」の「′′」のような記号が名詞として入っているため
//! 2. **ひらがなとカタカナの混ざり**: ひらがな1文字の語(助詞・助動詞を除く)と、カタカナの語が隣り合うとき。
//!    「な|ムル|ぞ」「こ|ロス」のように、1つの語の途中で文字の種類が変わって見える並び方を防ぐ。
//!    「ナムル|ぞ」(助詞)や「おいしい|ラーメン」(2文字以上)には足さない
//! 3. **文の終わりの接頭詞**: 接頭詞(「お」「ご」など)で文が終わるとき。
//!    Mozc の連接表は、文の終わり(EOS)へつなぐコストがすべて 0 なので、連接表では防げない
//!
//! どれも `kinamoci-eval` の「不要な候補」の数で効果を測る。値は [`Penalties::default`] を基準に調整する。

use kinamoci_dict::Connection;

use crate::lattice::Node;

/// ペナルティの大きさ。0 にすると、その決まりを使わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Penalties {
    /// 記号だけの語を、読みの一部に使うとき
    pub symbol: i16,
    /// ひらがな1文字の語とカタカナの語が隣り合うとき
    pub mixed_script: i16,
    /// 接頭詞で文が終わるとき
    pub prefix_at_end: i16,
}

impl Default for Penalties {
    fn default() -> Penalties {
        Penalties {
            symbol: 5000,
            mixed_script: 3000,
            prefix_at_end: 3000,
        }
    }
}

impl Penalties {
    /// どの決まりも使わない。
    pub fn none() -> Penalties {
        Penalties {
            symbol: 0,
            mixed_script: 0,
            prefix_at_end: 0,
        }
    }
}

/// 文字の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Hiragana,
    Katakana,
    /// 漢字・英数字・記号・長音記号「ー」など
    Other,
}

/// 文字の種類を返す。長音記号「ー」はひらがなにもカタカナにも付くので、どちらでもないものとする。
pub fn script_of(c: char) -> Script {
    // `matches!` は、パターンに合えば true を返す。`'a'..='z'` のような範囲のパターンも書ける
    if matches!(c, 'ぁ'..='ゖ' | 'ゝ' | 'ゞ') {
        Script::Hiragana
    } else if matches!(c, 'ァ'..='ヺ' | 'ヽ' | 'ヾ' | 'ㇰ'..='ㇿ') {
        Script::Katakana
    } else {
        Script::Other
    }
}

/// 表記が記号だけか(かな・漢字・英数字を1つも含まないか)。
pub fn is_symbol_only(surface: &str) -> bool {
    !surface.is_empty() && !surface.chars().any(is_word_char)
}

/// 記号ではない文字(かな・漢字・英数字と、々〆〇ヶー)か。
fn is_word_char(c: char) -> bool {
    script_of(c) != Script::Other
        || c.is_alphanumeric()
        || matches!(c, '々' | '〆' | '〇' | 'ヶ' | 'ー')
}

/// 品詞 ID ごとの、ペナルティの判定に使う性質(連接表の品詞の名前から作る)。
#[derive(Debug, Clone, Default)]
pub(crate) struct PosKinds {
    /// 助詞・助動詞か
    function_word: Vec<bool>,
    /// 接頭詞か
    prefix: Vec<bool>,
}

impl PosKinds {
    pub(crate) fn from_connection(connection: &Connection) -> PosKinds {
        let mut kinds = PosKinds::default();
        for id in 0..connection.pos_name_count() {
            let name = connection.pos_name(id as u16).unwrap_or("");
            kinds
                .function_word
                .push(name.starts_with("助詞") || name.starts_with("助動詞"));
            kinds.prefix.push(name.starts_with("接頭詞"));
        }
        kinds
    }

    fn is_function_word(&self, id: u16) -> bool {
        // 品詞の名前がない ID は、どちらでもないものとする
        self.function_word
            .get(id as usize)
            .copied()
            .unwrap_or(false)
    }

    fn is_prefix(&self, id: u16) -> bool {
        self.prefix.get(id as usize).copied().unwrap_or(false)
    }
}

impl Penalties {
    /// 節点そのものに足すペナルティ。`whole` は、その節点が読み全体にあたるか。
    pub(crate) fn node(&self, node: &Node, whole: bool) -> i16 {
        if !whole && is_symbol_only(&node.surface) {
            self.symbol
        } else {
            0
        }
    }

    /// 隣り合う2つの節点の間に足すペナルティ。
    pub(crate) fn between(&self, kinds: &PosKinds, prev: &Node, next: &Node) -> i64 {
        // `let (Some(a), Some(b)) = .. else` で、どちらかの表記が空なら 0 にする
        let (Some(last), Some(first)) = (
            prev.surface.chars().next_back(),
            next.surface.chars().next(),
        ) else {
            return 0;
        };
        // ひらがなの側の節点を選ぶ。種類が同じか、どちらかがかなでなければ足さない
        let hiragana_side = match (script_of(last), script_of(first)) {
            (Script::Hiragana, Script::Katakana) => prev,
            (Script::Katakana, Script::Hiragana) => next,
            _ => return 0,
        };
        let single_char = hiragana_side.surface.chars().count() == 1;
        if single_char && !kinds.is_function_word(hiragana_side.left_id) {
            i64::from(self.mixed_script)
        } else {
            0
        }
    }

    /// 文の最後の節点から、文の終わりへつなぐときのペナルティ。
    pub(crate) fn at_end(&self, kinds: &PosKinds, last: &Node) -> i64 {
        if kinds.is_prefix(last.right_id) {
            i64::from(self.prefix_at_end)
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts() {
        assert_eq!(script_of('あ'), Script::Hiragana);
        assert_eq!(script_of('ゞ'), Script::Hiragana);
        assert_eq!(script_of('ア'), Script::Katakana);
        assert_eq!(script_of('ヴ'), Script::Katakana);
        assert_eq!(script_of('ー'), Script::Other);
        assert_eq!(script_of('漢'), Script::Other);
    }

    #[test]
    fn symbols() {
        assert!(is_symbol_only("′′"));
        assert!(is_symbol_only("%"));
        assert!(is_symbol_only("℃"));
        assert!(is_symbol_only("「」"));
        assert!(!is_symbol_only("〇〇"));
        assert!(!is_symbol_only("生活′′"));
        assert!(!is_symbol_only("Α"));
        assert!(!is_symbol_only("10"));
        assert!(!is_symbol_only("ー"));
        assert!(!is_symbol_only(""));
    }
}

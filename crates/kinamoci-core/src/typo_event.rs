//! 打ち間違いの記録の、1 件分(設定 `typo_record.enabled` がオンのときだけ、Session が溜める)。
//!
//! 打ち間違いを直したときの出来事を、あとでテストセットを作る材料にするための記録。保存はサーバーの仕事で、
//! ここは「何を記録してよいか」を決めるだけ。形は `docs/dev/typo-record.md`。

/// 記録する出来事の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypoEventKind {
    /// 打ち間違いを直した読みで変換して、確定した
    Fixed,
    /// 直した変換を、Esc(か Backspace)で、打ったとおりに戻した
    Reverted,
    /// 打ち間違いを直した確定の直後に、Backspace が押された(確定した文字を、消し始めた)
    Backspaced,
}

impl TypoEventKind {
    /// ファイルに書く名前。
    pub fn name(self) -> &'static str {
        match self {
            TypoEventKind::Fixed => "fixed",
            TypoEventKind::Reverted => "reverted",
            TypoEventKind::Backspaced => "backspaced",
        }
    }
}

/// 記録 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypoEvent {
    pub kind: TypoEventKind,
    /// 打ったローマ字(打ったとおり)
    pub typed: String,
    /// 直した読み(かな)
    pub reading: String,
    /// 直した変換で、出ていた(確定した)表記
    pub surface: String,
}

/// 打ったローマ字の、長さの上限(文字数)。長い文を、丸ごとは残さない。
pub const MAX_TYPED_CHARS: usize = 60;

/// 一度に溜める件数の上限(サーバーが、キーごとに取り出す)。
pub(crate) const MAX_PENDING: usize = 16;

/// 記録してよい入力か。次のものは、記録しない。
///
/// - 空のもの、60 字を超えるもの
/// - ASCII の英字を 1 字も含まないもの(数字だけ、記号だけ)
/// - ASCII 以外の字や、制御文字(タブ・改行)を含むもの(ファイルの 1 行に収まらない)
pub fn recordable(typed: &str, reading: &str, surface: &str) -> bool {
    let n = typed.chars().count();
    if n == 0 || n > MAX_TYPED_CHARS {
        return false;
    }
    if !typed.chars().all(|c| c.is_ascii_graphic()) {
        return false;
    }
    if !typed.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    let clean = |s: &str| !s.is_empty() && !s.chars().any(char::is_control);
    clean(reading) && clean(surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_typing_is_recordable() {
        assert!(recordable("gskuwei", "がくせい", "学生"));
    }

    #[test]
    fn digits_only_and_symbols_only_are_not_recorded() {
        assert!(!recordable("12345", "１２３４５", "12345"));
        assert!(!recordable("-^-", "ー", "ー"));
        assert!(!recordable("", "", ""));
    }

    #[test]
    fn long_input_is_not_recorded() {
        let long = "a".repeat(MAX_TYPED_CHARS + 1);
        assert!(!recordable(&long, "あ", "亜"));
        let limit = "a".repeat(MAX_TYPED_CHARS);
        assert!(recordable(&limit, "あ", "亜"));
    }

    #[test]
    fn spaces_and_control_characters_are_not_recorded() {
        assert!(!recordable("a b", "あ", "亜"));
        assert!(!recordable("ab", "あ\tい", "亜"));
        assert!(!recordable("ab", "あ", "亜\n"));
    }
}

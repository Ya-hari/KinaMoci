//! Sudachi(sudachi.rs の CLI)の出力の読み込み。
//!
//! `sudachi -a -m C --split-sentences no` の出力を読む。1行が1語で、文の終わりに `EOS` の行が入る。
//!
//! ```text
//! 表記<TAB>品詞1,…,品詞6<TAB>正規化表記<TAB>辞書形<TAB>読み(カタカナ)<TAB>辞書の番号<TAB>[同義語]<TAB>(OOV)
//! ```
//!
//! 最後の欄は、辞書にない語なら `(OOV)`、そうでなければ空。
//!
//! 読みは次のように決める(IME で打つときの読みに合わせる)。
//! - 英数字・ASCII の記号だけの語(「GitHub」「2025」「３．１４」): 表記をそのまま読みにする(全角は半角にする)。
//!   Sudachi は数字に数の読み(ニセンニジュウゴ)を付けるが、IME では数字はそのまま打つため
//! - そのほかの記号(補助記号。「、」「（」「…」など): 表記を読みにする
//! - それ以外: Sudachi の読みをひらがなにしたもの
//! - 空白の語は取り除く(KinaMoci の読みに空白は使えないため)。区切り直した文の表記にも空白は残らない
//! - 数字とほかの文字が混ざった語(「100万」)がある文は使わない。Sudachi は「いちれいれいまん」のように
//!   数字を1桁ずつ読むため。英数字だけの語でないので、表記を読みにすることもできない
//! - かっこを含む語(「自治体（コムーネ）」)がある文は使わない。読みが、かっこの外の部分の分しかないため

use kinamoci_core::align::AlignToken;
use kinamoci_dict::kana;

/// Sudachi の出力の1語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Morpheme {
    pub surface: String,
    /// 品詞(6つの欄を `,` でつないだもの)
    pub pos: String,
    /// 読み(カタカナ)
    pub reading: String,
    pub oov: bool,
}

/// 語を使えなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    /// 読みがない、または読みに使えない文字がある
    Reading,
    /// 数字とほかの文字が混ざっている(「100万」)
    MixedDigits,
    /// 記号でない語の中にかっこがある(「自治体（コムーネ）」)
    Bracket,
}

/// 出力の1行(`EOS` 以外)を読む。
pub fn parse_line(line: &str) -> Result<Morpheme, String> {
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() < 5 {
        return Err(format!("Sudachi の出力の欄が足りません: {line}"));
    }
    Ok(Morpheme {
        surface: fields[0].to_string(),
        pos: fields[1].to_string(),
        reading: fields[4].to_string(),
        oov: fields.get(7).is_some_and(|f| *f == "(OOV)"),
    })
}

/// 全角の英数字・記号(U+FF01〜U+FF5E)を半角にする。ほかの文字はそのまま。
fn to_ascii(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// 英数字・ASCII の記号(全角を含む)だけでできているか。
fn is_alnum_word(surface: &str) -> bool {
    surface.chars().all(|c| to_ascii(c).is_ascii_graphic())
}

/// かっこの文字か。
fn is_bracket(c: char) -> bool {
    matches!(
        to_ascii(c),
        '(' | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '「'
            | '」'
            | '『'
            | '』'
            | '【'
            | '】'
            | '〈'
            | '〉'
            | '《'
            | '》'
    )
}

/// 1語を、強制アラインメントに渡すトークンにする。空白の語なら `Ok(None)`(取り除く)。
pub fn to_token(m: &Morpheme) -> Result<Option<AlignToken>, Reject> {
    if m.surface.chars().all(char::is_whitespace) {
        return Ok(None);
    }
    if m.surface.chars().any(char::is_whitespace) {
        return Err(Reject::Reading);
    }
    let alnum = is_alnum_word(&m.surface);
    if !alnum && m.surface.chars().any(|c| to_ascii(c).is_ascii_digit()) {
        return Err(Reject::MixedDigits);
    }
    let is_symbol = m.pos.starts_with("補助記号");
    if !alnum && !is_symbol && m.surface.chars().any(is_bracket) {
        return Err(Reject::Bracket);
    }
    let reading = if alnum {
        m.surface.chars().map(to_ascii).collect()
    } else if is_symbol {
        m.surface.clone()
    } else {
        kana::katakana_to_hiragana(&m.reading)
    };
    if reading.is_empty() || kana::encode(&reading).is_err() {
        return Err(Reject::Reading);
    }
    Ok(Some(AlignToken {
        reading,
        surface: m.surface.clone(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(line: &str) -> Result<Option<AlignToken>, Reject> {
        to_token(&parse_line(line).unwrap())
    }

    fn reading(line: &str) -> String {
        token(line).unwrap().unwrap().reading
    }

    #[test]
    fn parses_lines() {
        let m = parse_line("今日\t名詞,普通名詞,副詞可能,*,*,*\t今日\t今日\tキョウ\t0\t[981]\t")
            .unwrap();
        assert_eq!(m.surface, "今日");
        assert_eq!(m.reading, "キョウ");
        assert!(!m.oov);
        let m =
            parse_line("GitHub\t名詞,固有名詞,一般,*,*,*\tgithub\tgithub\tgithub\t-1\t[]\t(OOV)")
                .unwrap();
        assert!(m.oov);
        assert!(parse_line("EOSだけ").is_err());
    }

    #[test]
    fn readings() {
        assert_eq!(
            reading("今日\t名詞,普通名詞,副詞可能,*,*,*\t今日\t今日\tキョウ\t0\t[]\t"),
            "きょう"
        );
        // 英数字は表記をそのまま読みにする(全角は半角に)
        assert_eq!(
            reading("２０２５\t名詞,数詞,*,*,*,*\t2025\t2025\tニセンニジュウゴ\t0\t[]\t"),
            "2025"
        );
        assert_eq!(
            reading("GitHub\t名詞,固有名詞,一般,*,*,*\tgithub\tgithub\tgithub\t-1\t[]\t(OOV)"),
            "GitHub"
        );
        assert_eq!(
            reading("3.14\t名詞,数詞,*,*,*,*\t3.14\t3.14\tサンテンイチヨン\t-1\t[]\t(OOV)"),
            "3.14"
        );
        // 記号は表記を読みにする
        assert_eq!(
            reading("、\t補助記号,読点,*,*,*,*\t、\t、\t、\t0\t[]\t"),
            "、"
        );
        assert_eq!(
            reading("（\t補助記号,括弧開,*,*,*,*\t(\t(\tカッコ\t0\t[]\t"),
            "("
        );
    }

    #[test]
    fn rejects() {
        // 数字とほかの文字が混ざった語、かっこを含む語
        assert_eq!(
            token("100万\t名詞,数詞,*,*,*,*\t100万\t100万\tイチレイレイマン\t-1\t[]\t(OOV)"),
            Err(Reject::MixedDigits)
        );
        assert_eq!(
            token(
                "自治体（コムーネ）\t名詞,普通名詞,一般,*,*,*\t自治体\t自治体\tジチタイ\t-1\t[]\t(OOV)"
            ),
            Err(Reject::Bracket)
        );
        // 空白の語は取り除く
        assert_eq!(token(" \t空白,*,*,*,*,*\t \t \tキゴウ\t0\t[]\t"), Ok(None));
        // 読みがない語
        assert_eq!(
            token("𩸽\t補助記号,一般,*,*,*,*\t𩸽\t𩸽\t𩸽\t-1\t[]\t(OOV)"),
            Err(Reject::Reading)
        );
        assert_eq!(
            token("謎\t名詞,普通名詞,一般,*,*,*\t謎\t謎\t\t-1\t[]\t(OOV)"),
            Err(Reject::Reading)
        );
    }
}

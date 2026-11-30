//! 読みのかなを、トライで使う1バイトの符号に変換する。
//!
//! UTF-8 のままだと、ひらがな1文字が3バイトになり、トライを3回たどる必要がある。
//! 1文字を1バイトの符号にすると1回で済み、「1文字入力したら1歩進める」操作(ライブ変換用)とも一致する。
//!
//! | 符号 | 文字 |
//! |---|---|
//! | 0 | 使わない(トライの中で「ここで読みが終わる」印に使う) |
//! | 1〜86 | ひらがな(ぁ U+3041 〜 ゖ U+3096) |
//! | 87〜89 | ー ゝ ゞ |
//! | 90〜183 | 半角の英数字と記号(`!` U+0021 〜 `~` U+007E) |
//! | 184〜 | 和文の記号([`EXTRA`] の順) |
//!
//! この割り当てを変えると、作った辞書が読めなくなる。変えるときは辞書形式のバージョンを上げること。

const HIRAGANA_FIRST: char = 'ぁ';
const HIRAGANA_BASE: u8 = 1;
const CHOON: u8 = 87;
const ITERATION: u8 = 88;
const ITERATION_VOICED: u8 = 89;
const ASCII_FIRST: char = '!';
const ASCII_BASE: u8 = 90;
const EXTRA_BASE: u8 = 184;

/// 読みに使える和文の記号。
pub const EXTRA: [char; 16] = [
    '、', '。', '「', '」', '『', '』', '・', '〜', '…', '‥', '！', '？', '（', '）', '゛', '゜',
];

/// 使われている符号の最大値。
pub const MAX_CODE: u8 = EXTRA_BASE + EXTRA.len() as u8 - 1;

/// 1文字を符号にする。読みに使えない文字なら `None`。
pub fn code_of(c: char) -> Option<u8> {
    // `match` では `'a'..='z'` のような範囲もパターンに書ける(`..=` は終わりを含む)
    match c {
        'ぁ'..='ゖ' => Some((c as u32 - HIRAGANA_FIRST as u32) as u8 + HIRAGANA_BASE),
        'ー' => Some(CHOON),
        'ゝ' => Some(ITERATION),
        'ゞ' => Some(ITERATION_VOICED),
        '!'..='~' => Some((c as u32 - ASCII_FIRST as u32) as u8 + ASCII_BASE),
        // `position` は条件に合う最初の要素の番号を `Option<usize>` で返す。
        // `map` は `Some` のときだけ中身を変換する(`None` はそのまま `None`)
        _ => EXTRA
            .iter()
            .position(|&e| e == c)
            .map(|i| EXTRA_BASE + i as u8),
    }
}

/// 符号を1文字に戻す。使われていない符号なら `None`。
pub fn char_of(code: u8) -> Option<char> {
    let hiragana_last = HIRAGANA_BASE + ('ゖ' as u32 - HIRAGANA_FIRST as u32) as u8;
    let ascii_last = ASCII_BASE + ('~' as u32 - ASCII_FIRST as u32) as u8;
    // `char::from_u32` は、文字として正しくない数値なら `None` を返す
    match code {
        c if (HIRAGANA_BASE..=hiragana_last).contains(&c) => {
            char::from_u32(HIRAGANA_FIRST as u32 + (c - HIRAGANA_BASE) as u32)
        }
        CHOON => Some('ー'),
        ITERATION => Some('ゝ'),
        ITERATION_VOICED => Some('ゞ'),
        c if (ASCII_BASE..=ascii_last).contains(&c) => {
            char::from_u32(ASCII_FIRST as u32 + (c - ASCII_BASE) as u32)
        }
        // `.get()` は範囲外なら `None` を返す(`[]` だと範囲外でパニックする)。
        // `copied()` は `Option<&char>` を `Option<char>` にする
        c if c >= EXTRA_BASE => EXTRA.get((c - EXTRA_BASE) as usize).copied(),
        _ => None,
    }
}

/// 読みを符号の列にする。使えない文字があれば、その文字を `Err` で返す。
pub fn encode(reading: &str) -> Result<Vec<u8>, char> {
    // `ok_or(c)` は `None` を `Err(c)` に変える。`?` で、Err ならすぐに関数から返る
    reading.chars().map(|c| code_of(c).ok_or(c)).collect()
}

/// カタカナをひらがなにする(「ヴ」は「ゔ」、「ヵ」「ヶ」は「ゕ」「ゖ」)。ひらがなに当たる字がない文字はそのまま。
/// 辞書の元データや解析器の読み(カタカナ)を、KinaMoci の読み(ひらがな)にするのに使う。
pub fn katakana_to_hiragana(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            // ァ(U+30A1)〜ヶ(U+30F6) は、ぁ(U+3041)〜ゖ(U+3096) から 0x60 だけ後ろにある
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// ひらがなをカタカナにする(「ゔ」は「ヴ」、「ゕ」「ゖ」は「ヵ」「ヶ」)。カタカナに当たる字がない文字はそのまま。
/// 変換の候補に、読みのカタカナを足すのに使う。
pub fn hiragana_to_katakana(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            // ぁ(U+3041)〜ゖ(U+3096) は、ァ(U+30A1)〜ヶ(U+30F6) から 0x60 だけ前にある
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 符号の列を読みに戻す。使われていない符号があれば `None`。
pub fn decode(codes: &[u8]) -> Option<String> {
    // `Option` の要素を集めるときは、1つでも `None` があれば全体が `None` になる
    codes.iter().map(|&code| char_of(code)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_katakana() {
        assert_eq!(katakana_to_hiragana("トウキョウ"), "とうきょう");
        assert_eq!(katakana_to_hiragana("ヴァイオリン"), "ゔぁいおりん");
        assert_eq!(katakana_to_hiragana("ケーキ・ヶ"), "けーき・ゖ");
        assert_eq!(katakana_to_hiragana("ヷ"), "ヷ");
    }

    #[test]
    fn every_code_round_trips() {
        let mut count = 0;
        for code in 0..=u8::MAX {
            if let Some(c) = char_of(code) {
                assert_eq!(code_of(c), Some(code), "{c}");
                count += 1;
            }
        }
        // 符号 0 は使わない
        assert_eq!(char_of(0), None);
        assert_eq!(count, MAX_CODE as usize);
        assert_eq!(char_of(MAX_CODE + 1), None);
    }

    #[test]
    fn encodes_readings() {
        assert_eq!(encode("きなもち").unwrap().len(), 4);
        assert_eq!(
            decode(&encode("ゔぁいおりん").unwrap()).unwrap(),
            "ゔぁいおりん"
        );
        assert_eq!(decode(&encode("らーめん!").unwrap()).unwrap(), "らーめん!");
        assert_eq!(
            decode(&encode("abc123、。").unwrap()).unwrap(),
            "abc123、。"
        );
        // カタカナや漢字は読みに使えない
        assert_eq!(encode("きなモチ"), Err('モ'));
        assert_eq!(encode("今日"), Err('今'));
        assert_eq!(code_of(' '), None);
    }

    #[test]
    fn hiragana_to_katakana_round_trips() {
        assert_eq!(hiragana_to_katakana("きょうは"), "キョウハ");
        assert_eq!(hiragana_to_katakana("ゔぁいおりん"), "ヴァイオリン");
        // ひらがなでない文字は、そのまま
        assert_eq!(hiragana_to_katakana("abc漢字ー"), "abc漢字ー");
        assert_eq!(
            katakana_to_hiragana(&hiragana_to_katakana("ひらがな")),
            "ひらがな"
        );
    }
}

//! 打ったキーの 1 区切り(空白まで)が、英語か、日本語のローマ字かの見分け(`docs/dev/english-context.md`)。
//!
//! 表(`data/english/typed-lang.tsv`)は、語と 3 文字の並びの点で、大きいほど英語らしい。
//! 表を付けなければ([`Converter::attach_typed_lang`](crate::Converter::attach_typed_lang))、何もしない。

use std::collections::HashMap;
use std::sync::Arc;

use crate::converter::Converter;
use crate::romaji::{Composer, RomajiTable};

/// 英語の文の外で、小文字の語を英語とみなす点(これより大きい)。
const ENTER: i32 = 80;

/// 英語の語を 1 つ打ったあとで、次の語を英語とみなす点。`no`(6)や `go`(3)は、まだ助詞かもしれない
/// (`Rust` のあとの「の」)。
const SECOND: i32 = 10;

/// 英語の語が 2 つ以上続いたあとの、英語とみなす点。
const RUNNING: i32 = 0;

/// 語の末尾の、並びの点の合計が、これより小さければ、日本語が続いている(`prismawo` の `wo`)。
const JAPANESE_TAIL: i32 = -20;

/// 打ったキーの途中に、並びの点の合計がこれより大きい所があれば、はっきり英語(`prismawotukau` の `prisma`)。
/// 日本語の打ち間違い(1000 問)で、直せる数が減らない高さに決めた。
const CLEARLY: i32 = 220;

/// はっきり英語とみなす所の、最小の長さ。
const CLEARLY_LENGTH: usize = 5;

/// 英単語のあとに付く、点だけでは見分けにくい助詞など。
const PARTICLES: &[&str] = &["no", "de", "to", "ni", "wo", "ha", "ga", "mo", "made"];

/// 文字の種類: `a`〜`z`、`'`、語の始まり、語の終わり。
const KINDS: usize = 29;
const START: usize = 27;
const END: usize = 28;

fn kind(c: u8) -> Option<usize> {
    match c {
        b'a'..=b'z' => Some(usize::from(c - b'a')),
        b'\'' => Some(26),
        b'^' => Some(START),
        b'$' => Some(END),
        _ => None,
    }
}

/// 語と、3 文字の並びの点の表。
pub struct TypedLang {
    grams: Vec<i16>,
    words: HashMap<Box<str>, i16>,
}

impl TypedLang {
    /// 表の文字列を読む。`#words` の行までが並び、そのあとが語。
    pub fn parse(text: &str) -> Result<TypedLang, String> {
        let mut table = TypedLang {
            grams: vec![0; KINDS * KINDS * KINDS],
            words: HashMap::new(),
        };
        let mut in_words = false;
        for (i, line) in text.lines().enumerate() {
            if line == "#words" {
                in_words = true;
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = || format!("{} 行目が読めません", i + 1);
            let (key, score) = line.split_once('\t').ok_or_else(bad)?;
            let score: i16 = score.parse().map_err(|_| bad())?;
            if in_words {
                table.words.insert(key.into(), score);
            } else {
                let kinds: Option<Vec<usize>> = key.bytes().map(kind).collect();
                let Some(&[a, b, c]) = kinds.as_deref() else {
                    return Err(bad());
                };
                table.grams[(a * KINDS + b) * KINDS + c] = score;
            }
        }
        if !in_words {
            return Err("語の部分(#words)がありません".to_string());
        }
        Ok(table)
    }

    /// 語の中の、3 文字の並びの点(前から順。始まりと終わりを含む)。
    fn gram_scores(&self, word: &str) -> Vec<i32> {
        let mut kinds = vec![START, START];
        kinds.extend(word.bytes().filter_map(kind));
        kinds.push(END);
        kinds
            .windows(3)
            .map(|w| i32::from(self.grams[(w[0] * KINDS + w[1]) * KINDS + w[2]]))
            .collect()
    }

    /// 打ったキー `typed` の中の、はっきり英語らしい所。語の始まりになれる所(先頭と、母音か `n` のあと)から見る。
    ///
    /// 辞書にない英単語(`prisma` `vitest`)を、日本語の打ち間違いとして直さないために使う。
    pub(crate) fn clearly_english(&self, typed: &str) -> Vec<std::ops::Range<usize>> {
        let keys = typed.as_bytes();
        let mut found = Vec::new();
        let mut from = 0;
        while from < keys.len() {
            // 途中の `wo` は「を」(`kagiwookwasurete`)
            let starts = from == 0
                || (matches!(keys[from - 1], b'a' | b'i' | b'u' | b'e' | b'o' | b'n')
                    && !keys[from..].starts_with(b"wo"));
            let mut best = (CLEARLY, from);
            if starts {
                let (mut a, mut b, mut total) = (START, START, 0);
                for (at, &c) in keys.iter().enumerate().skip(from) {
                    let Some(c) = kind(c).filter(|_| c.is_ascii_lowercase()) else {
                        break;
                    };
                    total += i32::from(self.grams[(a * KINDS + b) * KINDS + c]);
                    (a, b) = (b, c);
                    if at + 1 - from >= CLEARLY_LENGTH && total > best.0 {
                        best = (total, at + 1);
                    }
                }
            }
            if best.1 > from {
                found.push(from..best.1);
            }
            from = best.1.max(from + 1);
        }
        found
    }

    /// 語(小文字)の点。日本語が続いている形なら `None`。
    ///
    /// 日本語が続いている形に見える英単語(`everyone` の「よね」、`inside` の「で」)は、表に入れてある。
    fn score(&self, word: &str) -> Option<i32> {
        if let Some(&score) = self.words.get(word) {
            return Some(score.into());
        }
        let mut tail = 0;
        for score in self.gram_scores(word).iter().rev() {
            tail += score;
            if tail < JAPANESE_TAIL {
                return None;
            }
        }
        // 英単語に、助詞などが付いた形(`prismano`)
        let with_particle = PARTICLES.iter().any(|p| {
            word.strip_suffix(p).is_some_and(|head| {
                head.len() >= 3 && self.gram_scores(head).iter().sum::<i32>() > ENTER
            })
        });
        (!with_particle).then_some(tail)
    }
}

/// 打ったキー `keys` を、英語とみなすか。`before` は、すぐ前に続いている英語の語の数、
/// `kana` は、`keys` が全部かなとして読めるか。
///
/// - 大文字で始まる語は、英語(もともと、英字のまま残る)
/// - 英語の文の外の小文字の語は、かなとして全部読めるなら、英語にしない(`time` は「ちめ」。0.5 の決まり)
/// - 英語の語のすぐあとは、`to` や `me` のような、どちらにも読める語も、点で決める
pub(crate) fn is_english(converter: &Converter, keys: &[char], before: usize, kana: bool) -> bool {
    let Some(table) = converter.typed_lang() else {
        return false;
    };
    if keys.is_empty() || !keys.iter().all(char::is_ascii_graphic) {
        return false;
    }
    match keys.iter().find(|c| c.is_ascii_alphabetic()) {
        // 数字と記号だけなら、文の続き
        None => return before > 0,
        Some(c) if c.is_ascii_uppercase() => return true,
        _ if before == 0 && kana => return false,
        _ => {}
    }
    let text: String = keys.iter().map(char::to_ascii_lowercase).collect();
    let mut total = 0;
    for word in text
        .split(|c: char| !(c.is_ascii_lowercase() || c == '\''))
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
    {
        let Some(score) = table.score(word) else {
            return false;
        };
        total += score;
    }
    total
        > match before {
            0 => ENTER,
            1 => SECOND,
            _ => RUNNING,
        }
}

/// 大文字の語のすぐあとに来ると、日本語が続いているとみなす、読みの始まり(助詞など)。
const AFTER_NAME: &[&str] = &[
    "の", "を", "は", "が", "に", "で", "と", "も", "や", "へ", "から", "まで", "って", "だ",
    "より", "さん",
];

/// `keys`(`iPhone…`)が、小文字の `i` で始まる名前か(`iPhone` `iPad` のように、3 字以上が英単語の辞書の語)。
pub(crate) fn starts_with_small_i(
    converter: &Converter,
    romaji: &Arc<RomajiTable>,
    keys: &[char],
) -> bool {
    let word: Vec<char> = keys.iter().map(char::to_ascii_lowercase).collect();
    (MIN_NAME..=word.len()).any(|end| {
        let mut composer = Composer::new(Arc::clone(romaji));
        composer.push_str(&word[..end].iter().collect::<String>());
        composer.flush();
        // `kaiIn` のような、たまたまの並びを避ける: 辞書の表記も `i` のあとが大文字
        converter.is_small_i_name(&composer.kana())
    })
}

/// 日本語が続く語の、最小の長さ。
const MIN_NAME: usize = 3;

/// `keys`(大文字で始まる英字)が、英字の語と、そのあとの日本語なら、語の長さ(`IMEnogakushuu` は 3)。
///
/// - 大文字が 2 つ以上続く略語(`IME`)のあとの、小文字: かなとして読めて、英語らしくなければ、日本語
/// - ほかの語(`Google`): 前の部分が、知っている英単語で、続きが助詞などで始まるときだけ。英単語の途中かもしれない間は、待つ
pub(crate) fn name_before_japanese(
    converter: &Converter,
    romaji: &Arc<RomajiTable>,
    keys: &[char],
) -> Option<usize> {
    let table = converter.typed_lang()?;
    // 次の大文字の語の手前まで(`IMEnoAPIwo`)だけを見る
    let caps = keys
        .iter()
        .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .count();
    let kana = |keys: &[char]| {
        let mut composer = Composer::new(Arc::clone(romaji));
        composer.push_str(&keys.iter().collect::<String>());
        (composer.kana(), composer.pending().to_string())
    };
    // 日本語の続き: 1 字以上がかなになり、かなにならない英字が残らない
    let japanese = |tail: &[char]| {
        let (text, _) = kana(tail);
        (!text.is_empty() && !text.contains(|c: char| c.is_ascii_alphabetic())).then_some(text)
    };
    let until_capital = |from: usize| {
        let len = keys[from..]
            .iter()
            .position(char::is_ascii_uppercase)
            .unwrap_or(keys.len() - from);
        &keys[from..from + len]
    };
    let lower = |keys: &[char]| -> String { keys.iter().map(char::to_ascii_lowercase).collect() };
    // 辞書の英単語は、かなにした読みで引く(末尾の `n` は「ん」)。かなとして全部読める語は、点の表で見る
    let reading = |word: &str| {
        let (mut text, pending) = kana(&word.chars().collect::<Vec<_>>());
        text.push_str(if pending == "n" { "ん" } else { &pending });
        text
    };
    let known = |word: &str| {
        converter.is_english_word(&reading(word))
            || table.words.get(word).is_some_and(|&s| i32::from(s) > ENTER)
    };

    if caps >= 2 {
        let tail = until_capital(caps);
        let text = japanese(tail)?;
        let letters = lower(tail);
        let particle = AFTER_NAME.contains(&text.as_str());
        let english = known(&lower(&keys[..caps + tail.len()]))
            || table
                .score(letters.trim_matches(|c: char| !c.is_ascii_lowercase()))
                .is_some_and(|s| s > SECOND);
        return (particle || !english).then_some(caps);
    }
    // 語の中の大文字(`GitHub`)も、語の一部
    let last_capital = keys.iter().rposition(char::is_ascii_uppercase)?;
    let word = lower(keys);
    // 打っている途中の、長い英単語かもしれない(`Cartoon` の `Carto`)
    if known(&word)
        || converter.english_prefix(&reading(&word))
        || word
            .strip_suffix('n')
            .is_some_and(|w| converter.english_prefix(&reading(w)))
    {
        return None;
    }
    (MIN_NAME.max(last_capital + 1)..keys.len())
        .rev()
        .find(|&end| {
            let head = &word[..end];
            japanese(&keys[end..]).is_some_and(|text| AFTER_NAME.iter().any(|p| text.starts_with(p)))
                // 3 字の語は、人名の頭とも重なる(`Yan|ni`)ので、自作の技術用語の一覧の語(`Git`)だけ
                && (end > MIN_NAME || converter.technical_term_ends(&reading(head)))
                && known(head)
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testutil::mini;

    pub(crate) fn table() -> TypedLang {
        TypedLang::parse(include_str!("../../../data/english/typed-lang.tsv")).unwrap()
    }

    fn judge(keys: &str, before: usize, kana: bool) -> bool {
        let converter = mini();
        converter.attach_typed_lang(table());
        is_english(&converter, &keys.chars().collect::<Vec<_>>(), before, kana)
    }

    #[test]
    fn words_after_english_are_english_and_japanese_is_not() {
        for word in ["to", "me", "the", "don't", "world.", "time,", "3", "-", "I"] {
            assert!(judge(word, 2, true), "{word}");
        }
        for word in ["desu", "kyouha", "wo", "ni", "de", "sore", "nihongo,"] {
            assert!(!judge(word, 2, true), "{word}");
        }
        // 英語の語が 1 つだけのあとの「の」「ご」は、助詞などかもしれない
        assert!(!judge("no", 1, true));
        assert!(judge("no", 2, true));
    }

    #[test]
    fn the_first_word_must_be_clearly_english() {
        assert!(judge("Hello", 0, false));
        assert!(judge("neofetch", 0, false));
        // かなとして全部読める語は、最初の語では、英語にしない
        assert!(!judge("time", 0, true));
        assert!(!judge("kyouha", 0, true));
        assert!(!judge("3", 0, false));
        // 日本語が続いている
        assert!(!judge("neofetchwotukau", 0, false));
        assert!(!judge("prismawo", 1, true));
    }

    #[test]
    fn nothing_is_english_without_the_table_or_when_turned_off() {
        let converter = mini();
        let keys: Vec<char> = "Hello".chars().collect();
        assert!(!is_english(&converter, &keys, 0, false));
        converter.attach_typed_lang(table());
        assert!(is_english(&converter, &keys, 0, false));
        converter.set_english_enabled(false);
        assert!(!is_english(&converter, &keys, 0, false));
    }

    #[test]
    fn english_words_may_look_like_japanese_at_the_end_but_words_with_particles_may_not() {
        for word in ["everyone", "inside", "photo", "prisma"] {
            assert!(judge(word, 2, true), "{word}");
        }
        for word in ["prismano", "prismade", "prismato", "prismawotukau"] {
            assert!(!judge(word, 2, true), "{word}");
        }
    }

    #[test]
    fn clearly_english_parts_are_found_but_japanese_is_not() {
        let table = table();
        let parts = |typed: &str| -> Vec<String> {
            let found = table.clearly_english(typed);
            found.into_iter().map(|r| typed[r].to_string()).collect()
        };
        assert_eq!(parts("prismawotukau"), ["prisma"]);
        assert_eq!(parts("korehaprismadesu"), ["prisma"]);
        for typed in [
            "",
            "kyouhaiitenkidesu",
            "tofemosukidesu",
            // 「を」の `wo` は、英単語の頭ではない
            "kagiwookwasuretekita",
        ] {
            assert!(parts(typed).is_empty(), "{typed}");
        }
    }

    #[test]
    fn a_broken_table_is_an_error() {
        assert!(TypedLang::parse("abc\t1\n").is_err());
        assert!(TypedLang::parse("ab\t1\n#words\n").is_err());
        assert!(TypedLang::parse("abc\tx\n#words\n").is_err());
        assert!(TypedLang::parse("abc\t1\n#words\nto\t3\n").is_ok());
    }
}

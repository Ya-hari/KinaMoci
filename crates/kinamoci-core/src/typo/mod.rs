//! 打ち間違いを直して変換する(0.4。実験の記録は `experiment/typo` ブランチ、計画は `docs/plans/typo-absorption-plan.md`)。
//!
//! 打ったローマ字を、いまの変換で変換する。結果に怪しい語(辞書にない語、英字が残った語、1 字あたりの
//! コストが高い語)があるときだけ、その近くで、隣のキー・抜け・余計な 1 文字・入れ替え・JIS の「^」を
//! 直した読みも試す。直した並びの点が、いまの変換より良ければ、それを返す。
//!
//! - 直すのは、1 つの語につき 2 か所まで(1 か所で見つからないときだけ、2 か所に広げる)
//! - 直した語には、直した数に応じてコストを足す
//! - 英字・数字・記号は、直さない
//! - 薬と病名には、黙って直さない([`guard`])
//! - 怪しい語がなければ、何もしない(いまの変換と同じ。速さも同じ)
//!
//! まだ、変換の流れにはつないでいない(つなぐのは、あとの PR)。呼び出し側は、末尾の 30 打ほどだけを渡す。

mod fuzzy;
mod graph;
pub(crate) mod guard;

/// 読み `reading` の点(コストの一番安い並びの、コストと言語モデル。小さいほど良い)。読みどうしを比べるのに使う。
/// 速さのため、言語モデルでの並べ替えはしない。
pub(crate) fn reading_score(converter: &crate::Converter, reading: &str) -> f64 {
    graph::score(converter, &converter.convert(reading))
}

use std::sync::Arc;

use crate::converter::{Conversion, Converter};
use crate::lattice::Origin;
use crate::romaji::{Composer, RomajiTable};

use fuzzy::Fuzzy;
pub use guard::Held;

/// 直した語に足すコスト(直した数をかける)。
const PENALTY: i16 = 6000;
/// 1 つの語で直してよい数。
const MAX_EDITS: u8 = 2;
/// 直すのを止めた所を除いて、調べ直す回数の上限。
const MAX_RETRIES: usize = 4;
/// 1 字あたりの語のコストが、これを超える語を、怪しい語とする。
const ODD_COST_PER_CHAR: f64 = 2000.0;
/// 怪しい語の前後、何打まで直してよいか。
const MARGIN: usize = 2;
/// これより長い入力は、扱わない(呼び出し側が、末尾に絞る)。
const MAX_TYPED: usize = 100;

/// 直した語 1 つ分: 打った字の範囲(`start..end`、バイト)と、直した読み(かな)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedSpan {
    pub start: usize,
    pub end: usize,
    pub reading: String,
}

/// 直した結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// 直した読みの変換(1 位)
    pub conversion: Conversion,
    /// 直した語。打った字のこの範囲を、この読みに置き換えれば、直した読みになる(ほかは、打ったまま)
    pub spans: Vec<TypedSpan>,
    /// 薬や病名に変わるので、直すのを止めた所。前から順。`spans` とは重ならない
    pub held: Vec<Held>,
}

/// 打ち間違いを直して変換する部品。ローマ字の表ごとに 1 つ作って、使い回す。
pub struct TypoCorrector {
    table: Arc<RomajiTable>,
    fuzzy: Fuzzy,
}

impl TypoCorrector {
    pub fn new(table: Arc<RomajiTable>) -> TypoCorrector {
        TypoCorrector {
            fuzzy: Fuzzy::new(&table),
            table,
        }
    }

    /// 打ったローマ字 `typed`(ひらがなにする前のキー)を、打ち間違いを直して変換する。
    ///
    /// 直した並びのほうが良いとき(直すのを止めた所があるときも)だけ `Some`。何もしないほうが良いときや、入力が ASCII でない・長すぎるときは `None`
    /// (呼び出し側は、いまの変換をそのまま使う)。
    ///
    /// `doubted` は、語に関わらず怪しい、打った字の位置(短い英単語とみなさなかった所。`shit|iinda`)。
    pub fn correct(
        &self,
        converter: &Converter,
        typed: &str,
        doubted: &[usize],
    ) -> Option<Correction> {
        if typed.is_empty() || !typed.is_ascii() || typed.len() > MAX_TYPED {
            return None;
        }
        let base = converter.best(&self.kana(typed));
        let mut allow = self.allowed(converter, typed, &base);
        for &at in doubted {
            allow[at.saturating_sub(MARGIN)..(at + MARGIN).min(typed.len())].fill(true);
        }
        // 辞書にない英単語(`prisma`)は、正しく打った英語なので、直さない
        if let Some(table) = converter.typed_lang() {
            for range in table.clearly_english(typed) {
                if !doubted.iter().any(|at| range.contains(at)) {
                    allow[range].fill(false);
                }
            }
        }
        for range in small_vowels(typed) {
            allow[range].fill(false);
        }
        if !allow.iter().any(|&a| a) {
            return None;
        }
        let base_score = graph::score(converter, &base);
        // 薬や病名に変わる所は、打ったままにして、ほかの所だけ調べ直す
        let mut held: Vec<Held> = Vec::new();
        for _ in 0..=MAX_RETRIES {
            let Some(found) = self.search(converter, typed, &allow, doubted, base_score) else {
                break;
            };
            let words: Vec<guard::Word> = found
                .conversion
                .segments
                .iter()
                .zip(&found.ranges)
                .map(|(segment, &(start, end))| guard::Word {
                    surface: &segment.surface,
                    range: start..end,
                    edited: segment.penalty > 0,
                })
                .collect();
            let stopped = guard::held(typed, &words);
            if stopped.is_empty() {
                return Some(Correction {
                    conversion: found.conversion,
                    spans: found
                        .spans
                        .into_iter()
                        .map(|(start, end, reading)| TypedSpan {
                            start,
                            end,
                            reading,
                        })
                        .collect(),
                    held,
                });
            }
            for h in stopped {
                allow[h.range.clone()].fill(false);
                guard::add(&mut held, h);
            }
        }
        (!held.is_empty()).then_some(Correction {
            conversion: base,
            spans: Vec::new(),
            held,
        })
    }

    /// 直した並びのうち、いまの変換より良いもの。まず 1 か所まで。見つからなければ 2 か所まで。
    fn search(
        &self,
        converter: &Converter,
        typed: &str,
        allow: &[bool],
        doubted: &[usize],
        base_score: f64,
    ) -> Option<graph::Path> {
        (1..=MAX_EDITS).find_map(|level| {
            self.fuzzy
                .graph(converter, typed, PENALTY, allow, level, doubted)
                .search(converter)
                .into_iter()
                .find(|p| p.edited && p.score < base_score)
        })
    }

    fn kana(&self, typed: &str) -> String {
        let mut composer = Composer::new(Arc::clone(&self.table));
        composer.push_str(typed);
        composer.flush();
        composer.kana()
    }

    /// 打った字の位置のうち、直してよいところ(いまの変換で怪しい語の近く)。
    fn allowed(&self, converter: &Converter, typed: &str, base: &Conversion) -> Vec<bool> {
        let len = typed.len();
        // 打った i 字までが、かな何字になるか
        let mut counts = vec![0usize; len + 1];
        for (i, count) in counts.iter_mut().enumerate().skip(1) {
            *count = self.kana(&typed[..i]).chars().count();
        }
        let mut allow = vec![false; len];
        let mut done = 0usize;
        for seg in &base.segments {
            let n = seg.reading.chars().count();
            let (from, to) = (done, done + n);
            done = to;
            // 英単語の辞書の語は、正しく打った英語なので、怪しいとしない
            let english_word = matches!(seg.origin, Origin::Dictionary { dictionary, .. } if converter.is_english_dictionary(dictionary));
            // 取り込んだ辞書の語は、コストが大きいだけで、打ち間違いではない
            let imported = seg.origin == Origin::Imported && n >= 3;
            let odd = !english_word
                && !imported
                && (seg.origin == Origin::Unknown
                    || seg.surface.chars().any(|c| c.is_ascii_alphabetic())
                    || f64::from(seg.word_cost) / n.max(1) as f64 > ODD_COST_PER_CHAR);
            if !odd {
                continue;
            }
            let lo = counts.iter().rposition(|&c| c <= from).unwrap_or(0);
            let hi = counts.iter().position(|&c| c >= to).unwrap_or(len);
            let lo = lo.saturating_sub(MARGIN);
            let hi = (hi + MARGIN).min(len);
            allow[lo..hi].iter_mut().for_each(|a| *a = true);
        }
        allow
    }
}

/// 前の音を伸ばす小さい母音を打った所(`naggele` の `ggele`)。前の 1 音(「っげ」)も含む。
/// 前の母音と違うもの(`kotolurai`)は、`k` と `l` などの打ち間違いかもしれないので、含めない。
///
/// わざわざ打ったものなので、打ち間違いとして直さない(「なっげぇ」を「投げぇ」にしない)。
fn small_vowels(typed: &str) -> Vec<std::ops::Range<usize>> {
    let b = typed.as_bytes();
    let vowel = |c: u8| b"aiueo".contains(&c);
    (1..b.len().saturating_sub(1))
        .filter(|&i| matches!(b[i], b'l' | b'x') && vowel(b[i - 1]) && b[i - 1] == b[i + 1])
        .map(|i| {
            let mut start = i;
            while start > 0 && vowel(b[start - 1]) {
                start -= 1;
            }
            while start > 0 && b[start - 1].is_ascii_lowercase() && !vowel(b[start - 1]) {
                start -= 1;
            }
            start..i + 2
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{mini, mini_with, mini_with_english};

    fn corrector() -> TypoCorrector {
        TypoCorrector::new(Arc::new(RomajiTable::builtin()))
    }

    fn text(converter: &Converter, typed: &str) -> Option<String> {
        corrector()
            .correct(converter, typed, &[])
            .map(|c| c.conversion.text())
    }

    const WORDS: &[(&str, &str)] = &[("あばんどｎ", "abandon"), ("ｂぉｗぁｍｐ", "blowlamp")];

    #[test]
    fn a_correctly_typed_english_word_is_kept_and_not_fixed() {
        let c = mini_with_english("english", WORDS);
        assert_eq!(c.english_dictionary(), Some(1));
        assert_eq!(c.best("あばんどｎ").text(), "abandon");
        assert_eq!(text(&c, "blowlamp"), None);
    }

    #[test]
    fn english_typos_are_not_fixed() {
        // 英語の打ち間違いは直さない(英単語の辞書の語を、直した語として作らない)
        let c = mini_with_english("english", WORDS);
        for typed in ["blowlapm", "blowlaml", "abandpn"] {
            assert_eq!(text(&c, typed), None, "{typed}");
        }
    }

    /// 辞書にない英単語も、打ったキーがはっきり英語なら、日本語の打ち間違いとして直さない。
    #[test]
    fn english_words_not_in_the_dictionary_are_not_fixed() {
        let converter = mini_with(&[("ぽりさま", 2, 2, 3000, "ポリ様")]);
        assert_eq!(text(&converter, "prisma").as_deref(), Some("ポリ様"));
        converter.attach_typed_lang(crate::typed_lang::tests::table());
        assert_eq!(text(&converter, "prisma"), None);
        // 日本語の打ち間違いは、直す
        assert_eq!(text(&converter, "porisms").as_deref(), Some("ポリ様"));
    }

    #[test]
    fn japanese_typos_are_still_fixed_with_the_english_dictionary() {
        let c = mini_with_english("english", WORDS);
        assert_eq!(text(&c, "kyouhaiitwnki").as_deref(), Some("今日はいい天気"));
    }

    #[test]
    fn small_vowels_typed_on_purpose_are_not_typos() {
        let ranges = |s: &str| {
            small_vowels(s)
                .into_iter()
                .map(|r| s[r].to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(ranges("naggele"), ["ggele"]);
        assert_eq!(ranges("sugexe"), ["gexe"]);
        assert_eq!(ranges("nemuili"), ["muili"]);
        assert!(ranges("hitokotolurai").is_empty() && ranges("yukixarou").is_empty());
        assert!(ranges("kakunin").is_empty() && ranges("la").is_empty());
        // 「っ」の 1 打を、余計な字として消さない
        let c = mini_with(&[("なげ", 1, 1, 3000, "投げ")]);
        assert_eq!(text(&c, "naggele"), None);
    }

    #[test]
    fn a_missing_vowel_is_fixed_only_near_a_doubted_word() {
        let c = mini_with(&[
            ("し", 1, 1, 2000, "し"),
            ("て", 1, 1, 0, "て"),
            ("いい", 1, 1, 2000, "いい"),
            ("しち", 1, 1, 8000, "質"),
        ]);
        let fixed = |doubted: &[usize]| {
            corrector()
                .correct(&c, "shitii", doubted)
                .map(|x| x.conversion.text())
        };
        assert!(fixed(&[]).is_none_or(|t| t.chars().count() < 4));
        // 母音のどれか(この小さな辞書では「と」)を補って、「し・て・いい」の形にする
        let text = fixed(&[4]).unwrap_or_default();
        assert!(text.starts_with('し') && text.ends_with("いい"), "{text}");
        assert_eq!(text.chars().count(), 4, "{text}");
    }

    #[test]
    fn typed_correctly_is_left_alone() {
        let c = mini();
        assert_eq!(text(&c, "kyouhaiitenkidesune"), None);
        assert_eq!(text(&c, "watashihagakuseidesu"), None);
    }

    #[test]
    fn fixes_an_adjacent_key() {
        // e のつもりで、隣の w
        assert_eq!(
            text(&mini(), "kyouhaiitwnki").as_deref(),
            Some("今日はいい天気")
        );
    }

    #[test]
    fn fixes_a_missing_key() {
        assert_eq!(
            text(&mini(), "kyouhaiitnki").as_deref(),
            Some("今日はいい天気")
        );
    }

    #[test]
    fn fixes_an_extra_key() {
        assert_eq!(
            text(&mini(), "kyouhaiiteenki").as_deref(),
            Some("今日はいい天気")
        );
    }

    #[test]
    fn fixes_swapped_keys() {
        // se を es と打った
        assert_eq!(text(&mini(), "gakuesi").as_deref(), Some("学生"));
    }

    #[test]
    fn fixes_the_jis_caret_for_the_long_vowel_key() {
        let c = mini_with(&[("らーめん", 1, 1, 3000, "ラーメン")]);
        assert_eq!(text(&c, "ra^men").as_deref(), Some("ラーメン"));
    }

    #[test]
    fn fixes_two_places_in_one_word_but_not_three() {
        let c = mini();
        // a → s、s → w(どちらも隣のキー)
        assert_eq!(text(&c, "gskuwei").as_deref(), Some("学生"));
        // さらに i → o
        assert_ne!(text(&c, "gskuweo").as_deref(), Some("学生"));
    }

    #[test]
    fn spans_replace_only_the_edited_words() {
        let correction = corrector().correct(&mini(), "kyouhaiitwnki", &[]).unwrap();
        // 直したのは「てんき」(typed の 7..13 の "itwnki" ではなく、語の範囲)だけ
        assert_eq!(correction.spans.len(), 1);
        let span = &correction.spans[0];
        assert_eq!(span.reading, "てんき");
        let mut typed = "kyouhaiitwnki".to_string();
        typed.replace_range(span.start..span.end, &span.reading);
        assert_eq!(typed, "kyouhaiiてんき");
    }

    #[test]
    fn never_drops_a_whole_kana_such_as_ha() {
        let c = mini();
        // 「は」を ah と打った(入れ替え)。1 字の語は直さない。余計な字として a と h を消して、
        // 「今日いい天気」のように、は を消した文にしてはいけない
        assert_ne!(text(&c, "kyouahiitenki").as_deref(), Some("今日いい天気"));
        // 助詞が正しく打ててあれば、ほかの打ち間違いを直しても、そのまま残る
        assert_eq!(
            text(&c, "kyouhaiitwnkidesune").as_deref(),
            Some("今日はいい天気ですね")
        );
    }

    #[test]
    fn does_not_touch_symbols_digits_or_non_ascii() {
        let c = mini();
        assert_eq!(text(&c, "kyou123"), None);
        assert_eq!(text(&c, "きょう"), None);
        assert_eq!(text(&c, ""), None);
        assert_eq!(text(&c, &"a".repeat(MAX_TYPED + 1)), None);
    }

    #[test]
    fn result_segments_carry_their_readings() {
        let correction = corrector().correct(&mini(), "kyouhaiitwnki", &[]).unwrap();
        let conversion = correction.conversion;
        let reading: String = conversion
            .segments
            .iter()
            .map(|s| s.reading.as_str())
            .collect();
        assert_eq!(reading, "きょうはいいてんき");
    }
}

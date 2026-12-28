//! Space で変換したときの、候補の一覧に足す候補(1 位と、今までの候補の並びは変えない)。
//!
//! 1 位がカタカナ語なら、英語のつづりを 1 位のすぐあとに入れる(`アクセスポイント` → `access point`。[`loanwords`])。
//!
//! 1 位が小文字の英単語なら、ふつうの書き方を 1 位のすぐあとに入れる(`github` → `GitHub`。[`usual_style`])。
//!
//! ほかは、今までの候補(変換の N-best → ひらがな → カタカナ)のあとに、次の順で足す。
//!
//! 1. 読みがぴったり合う記号と絵文字の、はじめの [`FRONT`] 個(後ろに埋もれないように、前に出す)
//! 2. 辞書の同じ読みの語: 文節の頭の語と同じ読みの、辞書のほかの語(後ろの助詞などは、そのまま付ける)
//! 3. 文字の形: 半角カタカナと、打ったローマ字の英数字([`letter_forms`])。その前に、1 位がカタカナ語でないときの英語のつづり
//! 4. 単漢字と、1 位の字を旧字体・異体字にしたもの
//! 5. 記号・絵文字の残りと、顔文字
//!
//! 英語のつづり・書き方と 1・4・5 は、変換器に表を付けたときだけ([`candidate_data`](crate::candidate_data))。
//! 打っている途中(ライブ変換・予測)では使わない。打鍵の時間は変わらない。

use std::collections::HashSet;

use kinamoci_dict::kana;

use crate::candidate_data::Table;
use crate::{Converter, Segment, alnum, romaji_word};

/// 辞書の同じ読みの語を、多くても何個足すか(一覧が長くなりすぎないように)。
pub const MAX_DICTIONARY_WORDS: usize = 60;

/// 記号と絵文字を、合わせて何個まで前に出すか。
pub const FRONT: usize = 9;

/// 前に出す中で、絵文字のために空けておく数(記号が多い読みでも、絵文字が見えるように)。
const FRONT_EMOJI: usize = 4;

/// 英語のつづりを、多くても何個出すか。
const MAX_SPELLINGS: usize = 3;

/// 前に出さなかった記号と絵文字を、それぞれ多くても何個足すか(`きごう`・`はた` などは、とても多い)。
pub const MAX_REST: usize = 100;

/// `list`(今までの候補)に、足す候補を付ける。先頭と、今までの候補の並びは変えない。`list` にすでにあるものは、足さない。
///
/// 足した中の、記号・絵文字・顔文字・英語のつづり(学習で覚えないもの。1 回選んだだけで、次から 1 位に出さないため)を返す。
pub fn append(converter: &Converter, reading: &str, list: &mut Vec<String>) -> HashSet<String> {
    let segments = converter.convert(reading).segments;
    let data = converter.candidate_data();
    let first = list.first().cloned().unwrap_or_default();
    let mut marks = HashSet::new();

    let more = converter.spellings();
    // Wikipedia の表は語が多いので、1 位がカタカナで始まるときだけ使う(`がん` → `癌` に、関係のない英語を足さない)
    let katakana = first.starts_with(|c| ('ァ'..='ヶ').contains(&c));
    let tables: Vec<Table> = data
        .map(|d| d.loanwords)
        .into_iter()
        .chain(more.filter(|_| katakana))
        .collect();
    let mut english = loanwords(&tables, &segments);
    english.retain(|e| !list.contains(&e.text));
    marks.extend(english.iter().map(|e| e.text.clone()));
    // 1 位がその語のカタカナのときだけ、1 位のすぐあとに出す(`がん` → `癌` のときの `gun` は、じゃまになる)
    let (front, english): (Vec<_>, Vec<_>) = english.into_iter().partition(|e| e.katakana == first);
    list.splice(
        list.len().min(1)..list.len().min(1),
        front.into_iter().map(|e| e.text),
    );
    if let Some(styled) = more.and_then(|table| usual_style(table, &first)) {
        // 後ろのほうにもうあるなら(`html` の大文字の形)、2 番目に動かす
        match list.iter().position(|c| *c == styled) {
            Some(at) => {
                list.remove(at);
            }
            None => {
                marks.insert(styled.clone());
            }
        }
        list.insert(1, styled);
    }

    let mut seen: HashSet<String> = list.iter().cloned().collect();
    // 新しく足したら `true`
    let mut push = |list: &mut Vec<String>, text: String| {
        let new = !text.is_empty() && seen.insert(text.clone());
        if new {
            list.push(text);
        }
        new
    };

    let symbols: Vec<&str> = data.map_or_else(Vec::new, |d| d.symbols.get(reading).collect());
    let emoji: Vec<&str> = data.map_or_else(Vec::new, |d| d.emoji.get(reading).collect());
    let front_symbols = symbols.len().min(FRONT - emoji.len().min(FRONT_EMOJI));
    let front_emoji = emoji.len().min(FRONT - front_symbols);
    let (symbols, more_symbols) = symbols.split_at(front_symbols);
    let (emoji, more_emoji) = emoji.split_at(front_emoji);
    for &mark in symbols.iter().chain(emoji) {
        if push(list, mark.to_string()) {
            marks.insert(mark.to_string());
        }
    }

    for word in same_reading_words(converter, &segments) {
        push(list, word);
    }
    for word in english {
        push(list, word.text);
    }
    if let Some(half) = halfwidth_katakana(reading) {
        push(list, half);
    }
    // 英数字だけの文節には、打ったとおりの文字の候補が、もうある(`alnum::arrange`)
    let letters = (!reading.chars().all(alnum::is_run_char))
        .then(|| romaji_word::typed_letters(reading))
        .flatten();
    if let Some(letters) = letters {
        for form in letter_forms(&letters) {
            push(list, form);
        }
    }

    if let Some(data) = data {
        for kanji in data.single_kanji.get(reading) {
            push(list, kanji.to_string());
        }
        for variant in variant_forms(&first, |c| data.variants.get(c).collect()) {
            push(list, variant);
        }
        let rest = more_symbols
            .iter()
            .take(MAX_REST)
            .chain(more_emoji.iter().take(MAX_REST))
            .copied();
        for mark in rest.chain(data.emoticons.get(reading)) {
            if push(list, mark.to_string()) {
                marks.insert(mark.to_string());
            }
        }
    }
    marks
}

/// 英語のつづりの候補。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Loanword {
    /// 英語のつづり(後ろの助詞などは、そのまま付ける)
    text: String,
    /// 同じ語の、カタカナの表記
    katakana: String,
}

/// 文節の頭の語(いくつかの語の並びでもよい。`アクセス` + `ポイント`)の、英語のつづり。いちばん長く表にある読みだけを使う。
///
/// 後ろに残る語は、かなのままのもの(助詞など)だけ。1 語ずつの英語をつなげて作ることはしない(違うつづりになりやすい)。
///
/// 表がいくつかあるときは、いちばん長い読みを、前の表から順に出す(大文字と小文字だけが違うつづりは、前の表のものだけ)。
/// 多くても [`MAX_SPELLINGS`] 個。
fn loanwords(tables: &[Table], segments: &[Segment]) -> Vec<Loanword> {
    for n in (1..=segments.len()).rev() {
        let (word, rest) = segments.split_at(n);
        if rest.iter().any(|s| s.surface != s.reading) {
            break;
        }
        let reading: String = word.iter().map(|s| s.reading.as_str()).collect();
        let tail: String = rest.iter().map(|s| s.surface.as_str()).collect();
        let katakana = kana::hiragana_to_katakana(&reading) + &tail;
        let mut spellings: Vec<&str> = Vec::new();
        for spelling in tables.iter().flat_map(|t| t.get(&reading)) {
            if !spellings.iter().any(|s| s.eq_ignore_ascii_case(spelling)) {
                spellings.push(spelling);
            }
        }
        if !spellings.is_empty() {
            return spellings
                .into_iter()
                .take(MAX_SPELLINGS)
                .map(|spelling| Loanword {
                    text: format!("{spelling}{tail}"),
                    katakana: katakana.clone(),
                })
                .collect();
        }
    }
    Vec::new()
}

/// 1 位 `first` が、小文字の英単語(後ろに助詞などが続いてもよい)なら、ふつうの書き方にしたもの(`githubを` → `GitHubを`)。
fn usual_style(table: Table, first: &str) -> Option<String> {
    let end = first
        .find(|c: char| !c.is_ascii_lowercase())
        .unwrap_or(first.len());
    let (word, tail) = first.split_at(end);
    // `git-lfs` や `web2` の一部は、替えない
    if word.is_empty() || tail.starts_with(|c: char| c.is_ascii()) {
        return None;
    }
    let style = table.get(word).next()?;
    Some(format!("{style}{tail}"))
}

/// 打ったローマ字の英数字の形: `neko`・`Neko`・`NEKO`・`ｎｅｋｏ`・`ＮＥＫＯ`。英字がなければ空。
pub fn letter_forms(letters: &str) -> Vec<String> {
    if !letters.chars().any(|c| c.is_ascii_alphabetic()) {
        return Vec::new();
    }
    let upper = letters.to_ascii_uppercase();
    let mut capital = letters.to_string();
    if let Some(first) = capital.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    vec![
        letters.to_string(),
        capital,
        upper.clone(),
        alnum::fullwidth(letters),
        alnum::fullwidth(&upper),
    ]
}

/// `text` の字を、旧字体・異体字に替えたもの。1 字ずつ替えたもののあとに、2 字以上替えられるなら、
/// 替えられる字を全部(それぞれ最初の異体字に)替えたもの。`variants` は、字から異体字を引く。
fn variant_forms<'a>(text: &str, variants: impl Fn(&str) -> Vec<&'a str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut all = String::new();
    let mut replaced = 0;
    for (at, c) in text.char_indices() {
        let (before, rest) = text.split_at(at);
        let (own, after) = rest.split_at(c.len_utf8());
        let found = variants(own);
        out.extend(found.iter().map(|v| format!("{before}{v}{after}")));
        all.push_str(found.first().copied().unwrap_or(own));
        replaced += usize::from(!found.is_empty());
    }
    if replaced > 1 {
        out.push(all);
    }
    out
}

/// 文節の頭の語と同じ読みの、辞書の語(コストの小さい順)。後ろの語(助詞など)の表記は、そのまま付ける。
///
/// 後ろに語が続くときは、頭の語と右の品詞が同じ語だけにする(後ろとのつながりが、同じになる)。
/// 文節が 1 語だけなら、品詞は問わない(人名・地名なども出る)。英単語の辞書と、無効にした辞書は引かない。
pub fn dictionary_words(converter: &Converter, reading: &str) -> Vec<String> {
    same_reading_words(converter, &converter.convert(reading).segments)
}

/// [`dictionary_words`] の、変換した語の並び `segments` から探す部分。
fn same_reading_words(converter: &Converter, segments: &[Segment]) -> Vec<String> {
    let Some(head) = segments.first() else {
        return Vec::new();
    };
    let tail: String = segments[1..].iter().map(|s| s.surface.as_str()).collect();
    let mut found: Vec<(i16, String)> = Vec::new();
    let imported = converter.imported();
    let packs = converter.dictionaries().iter().enumerate();
    let packs =
        packs.filter(|&(i, _)| !converter.is_english_dictionary(i) && !converter.is_disabled(i));
    for dictionary in packs.map(|(_, d)| d).chain(imported.iter().map(|d| &**d)) {
        for entry in dictionary.lookup(&head.reading) {
            if !tail.is_empty() && entry.right_id != head.right_id {
                continue;
            }
            found.push((entry.cost, format!("{}{tail}", entry.surface)));
        }
    }
    // 同じコストなら、辞書の順(基本の辞書が先)
    found.sort_by_key(|(cost, _)| *cost);
    let mut out: Vec<String> = Vec::new();
    for (_, text) in found {
        if !out.contains(&text) {
            out.push(text);
            if out.len() == MAX_DICTIONARY_WORDS {
                break;
            }
        }
    }
    out
}

/// ひらがな(とカタカナ・長音)だけの読みを、半角カタカナにする。半角にない字(ゎ・ゐ・ゑ など)があれば `None`。
pub fn halfwidth_katakana(reading: &str) -> Option<String> {
    let mut out = String::new();
    for c in kana::hiragana_to_katakana(reading).chars() {
        out.push_str(halfwidth_of(c)?);
    }
    (!out.is_empty()).then_some(out)
}

/// 全角カタカナ 1 字の、半角の形(濁点・半濁点は、2 字になる)。
fn halfwidth_of(c: char) -> Option<&'static str> {
    const PLAIN: &str = "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン";
    const HALF: [&str; 46] = [
        "ｱ", "ｲ", "ｳ", "ｴ", "ｵ", "ｶ", "ｷ", "ｸ", "ｹ", "ｺ", "ｻ", "ｼ", "ｽ", "ｾ", "ｿ", "ﾀ", "ﾁ", "ﾂ",
        "ﾃ", "ﾄ", "ﾅ", "ﾆ", "ﾇ", "ﾈ", "ﾉ", "ﾊ", "ﾋ", "ﾌ", "ﾍ", "ﾎ", "ﾏ", "ﾐ", "ﾑ", "ﾒ", "ﾓ", "ﾔ",
        "ﾕ", "ﾖ", "ﾗ", "ﾘ", "ﾙ", "ﾚ", "ﾛ", "ﾜ", "ｦ", "ﾝ",
    ];
    if let Some(i) = PLAIN.chars().position(|p| p == c) {
        return Some(HALF[i]);
    }
    Some(match c {
        'ァ' => "ｧ",
        'ィ' => "ｨ",
        'ゥ' => "ｩ",
        'ェ' => "ｪ",
        'ォ' => "ｫ",
        'ッ' => "ｯ",
        'ャ' => "ｬ",
        'ュ' => "ｭ",
        'ョ' => "ｮ",
        'ー' => "ｰ",
        '・' => "･",
        'ガ' => "ｶﾞ",
        'ギ' => "ｷﾞ",
        'グ' => "ｸﾞ",
        'ゲ' => "ｹﾞ",
        'ゴ' => "ｺﾞ",
        'ザ' => "ｻﾞ",
        'ジ' => "ｼﾞ",
        'ズ' => "ｽﾞ",
        'ゼ' => "ｾﾞ",
        'ゾ' => "ｿﾞ",
        'ダ' => "ﾀﾞ",
        'ヂ' => "ﾁﾞ",
        'ヅ' => "ﾂﾞ",
        'デ' => "ﾃﾞ",
        'ド' => "ﾄﾞ",
        'バ' => "ﾊﾞ",
        'ビ' => "ﾋﾞ",
        'ブ' => "ﾌﾞ",
        'ベ' => "ﾍﾞ",
        'ボ' => "ﾎﾞ",
        'パ' => "ﾊﾟ",
        'ピ' => "ﾋﾟ",
        'プ' => "ﾌﾟ",
        'ペ' => "ﾍﾟ",
        'ポ' => "ﾎﾟ",
        'ヴ' => "ｳﾞ",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{mini, mini_with};

    #[test]
    fn halfwidth_katakana_covers_voiced_small_and_long_marks() {
        assert_eq!(halfwidth_katakana("ねこ").as_deref(), Some("ﾈｺ"));
        assert_eq!(
            halfwidth_katakana("がっこうぱーてぃー").as_deref(),
            Some("ｶﾞｯｺｳﾊﾟｰﾃｨｰ")
        );
        assert_eq!(halfwidth_katakana("ゔぁ").as_deref(), Some("ｳﾞｧ"));
        // 半角にない字があれば、出さない
        assert_eq!(halfwidth_katakana("くゎ"), None);
        assert_eq!(halfwidth_katakana("abc"), None);
        assert_eq!(halfwidth_katakana(""), None);
    }

    #[test]
    fn dictionary_words_keep_the_tail_and_the_same_right_part_of_speech() {
        // てんき(天気・転機)は同じ品詞。てんき + が(助詞)なら、どちらにも「が」を付ける
        let converter = mini_with(&[("てんき", 1, 1, 9000, "転機")]);
        let words = dictionary_words(&converter, "てんき");
        assert!(words.contains(&"天気".to_string()), "{words:?}");
        assert!(words.contains(&"転機".to_string()), "{words:?}");
        let mut list = vec!["天気".to_string()];
        append(&converter, "てんき", &mut list);
        // 先頭は変えない。後ろに、辞書の語と半角カタカナ
        assert_eq!(list[0], "天気");
        assert!(list.contains(&"転機".to_string()), "{list:?}");
        assert_eq!(list.last().map(String::as_str), Some("ﾃﾝｷ"));
        assert_eq!(list.iter().filter(|s| *s == "天気").count(), 1);
    }

    #[test]
    fn letters_have_five_forms() {
        assert_eq!(
            letter_forms("neko"),
            ["neko", "Neko", "NEKO", "ｎｅｋｏ", "ＮＥＫＯ"]
        );
        assert!(letter_forms("-").is_empty());
    }

    #[test]
    fn old_forms_replace_one_character_and_then_all() {
        let table = |c: &str| match c {
            "学" => vec!["學", "斈"],
            "会" => vec!["會"],
            _ => Vec::new(),
        };
        assert_eq!(
            variant_forms("学会に", table),
            ["學会に", "斈会に", "学會に", "學會に"]
        );
        assert!(variant_forms("ねこ", table).is_empty());
    }

    #[test]
    fn marks_come_right_after_the_old_list_and_the_rest_at_the_end() {
        let converter = mini();
        let old = vec!["矢印".to_string(), "やじるし".into(), "ヤジルシ".into()];
        // 表を付けなければ、記号は出ない
        let mut list = old.clone();
        assert!(append(&converter, "やじるし", &mut list).is_empty());
        assert!(!list.contains(&"→".to_string()));

        converter.use_candidate_data();
        let mut list = old.clone();
        let marks = append(&converter, "やじるし", &mut list);
        assert_eq!(list[..3], old);
        assert_eq!(list[3], "→");
        assert!(
            list[3..3 + FRONT].iter().all(|c| marks.contains(c)),
            "{list:?}"
        );
        assert!(list[3 + FRONT - 1].chars().count() <= 2);
        let half = list.iter().position(|c| c == "ﾔｼﾞﾙｼ").unwrap();
        assert!(half >= 3 + FRONT, "{list:?}");
        // 残りの記号は、文字の形より後ろ
        assert!(list.len() > half + 50, "{}", list.len());
        assert!(!marks.contains("ﾔｼﾞﾙｼ"));
        let unique: HashSet<&String> = list.iter().collect();
        assert_eq!(unique.len(), list.len());
    }

    /// 1 位が `first` のときの、候補の一覧と、覚えない候補。
    fn appended(
        converter: &Converter,
        reading: &str,
        first: &str,
    ) -> (Vec<String>, HashSet<String>) {
        let mut list = vec![first.to_string(), reading.to_string()];
        let marks = append(converter, reading, &mut list);
        assert_eq!(list[0], first);
        (list, marks)
    }

    #[test]
    fn english_spellings_come_second_after_a_katakana_word() {
        let converter = mini_with(&[
            ("あくせす", 1, 1, 100, "アクセス"),
            ("ぽいんと", 1, 1, 100, "ポイント"),
            ("こんとりびゅーたー", 1, 1, 100, "コントリビューター"),
        ]);
        // 表を付けなければ、出ない
        let (list, _) = appended(&converter, "あくせす", "アクセス");
        assert!(!list.contains(&"access".to_string()));

        converter.use_candidate_data();
        for (reading, first, english) in [
            ("こんとりびゅーたー", "コントリビューター", "contributor"),
            // 辞書では 2 語でも、表の 1 語として引く
            ("あくせすぽいんと", "アクセスポイント", "access point"),
            // 助詞は、そのまま付ける
            ("あくせすぽいんとが", "アクセスポイントが", "access pointが"),
        ] {
            let (list, marks) = appended(&converter, reading, first);
            assert_eq!(list[1], english, "{list:?}");
            assert_eq!(list[2], reading, "今までの候補は、そのまま続く");
            assert!(marks.contains(english) && !marks.contains(first));
        }
    }

    #[test]
    fn the_wikipedia_table_adds_spellings_and_usual_styles() {
        let converter = mini_with(&[
            ("ぐらふぁな", 1, 1, 100, "グラファナ"),
            ("あくせす", 1, 1, 100, "アクセス"),
            ("がん", 1, 1, 100, "癌"),
        ]);
        converter.use_candidate_data();
        converter.attach_spellings(
            "# 見出し\ngithub\tGitHub\nあくせす\tAccess\tAXS\nがん\tGunn\nぐらふぁな\tGrafana\n"
                .into(),
        );
        let (list, marks) = appended(&converter, "ぐらふぁな", "グラファナ");
        assert_eq!(list[1], "Grafana");
        assert!(marks.contains("Grafana"));
        // 前からある表のつづりが先。大文字と小文字だけの違いは、重ねない
        let (list, _) = appended(&converter, "あくせす", "アクセス");
        assert_eq!(list[1..3], ["access", "AXS"]);
        assert!(!list.contains(&"Access".to_string()));
        // 1 位がカタカナでなければ、Wikipedia の表は使わない
        let (list, _) = appended(&converter, "がん", "癌");
        assert!(!list.contains(&"Gunn".to_string()));

        // 小文字で打った語は、1 位はそのまま、2 番目にふつうの書き方
        for (first, styled) in [("github", "GitHub"), ("githubを", "GitHubを")] {
            let mut list = vec![first.to_string(), "ほか".into()];
            let marks = append(&converter, "ぎてゅｂ", &mut list);
            assert_eq!(list[..3], [first, styled, "ほか"]);
            assert!(marks.contains(styled));
        }
        // もうある候補は、2 番目に動かす。覚えられるまま
        let mut list = vec!["github".to_string(), "ほか".into(), "GitHub".into()];
        let marks = append(&converter, "ぎてゅｂ", &mut list);
        assert_eq!(list[..3], ["github", "GitHub", "ほか"]);
        assert_eq!(list.iter().filter(|c| *c == "GitHub").count(), 1);
        assert!(!marks.contains("GitHub"));
        for first in ["github-x", "github2", "GitHub", "gitlab", "を"] {
            let mut list = vec![first.to_string()];
            append(&converter, "ぎてゅｂ", &mut list);
            assert!(
                !list[1..].iter().any(|c| c.starts_with("GitHub")),
                "{first}"
            );
        }
    }

    #[test]
    fn english_spellings_stay_low_when_the_first_is_not_katakana() {
        let converter = mini_with(&[("がん", 1, 1, 100, "癌")]);
        converter.use_candidate_data();
        let (list, marks) = appended(&converter, "がん", "癌");
        assert!(
            list.iter().position(|c| c == "gun").unwrap() > 1,
            "{list:?}"
        );
        assert!(marks.contains("gun"));
        // すでにある候補は、動かさず、覚えられるまま
        let mut list = vec!["ガン".to_string(), "癌".into(), "gun".into()];
        let marks = append(&converter, "がん", &mut list);
        assert_eq!(list[..3], ["ガン", "癌", "gun"]);
        assert!(!marks.contains("gun"));
    }

    #[test]
    fn nothing_is_added_for_an_empty_reading() {
        let converter = mini();
        assert!(dictionary_words(&converter, "").is_empty());
        let mut list = Vec::new();
        append(&converter, "", &mut list);
        assert!(list.is_empty());
    }
}

//! 利用者がファイルから取り込んだ辞書(ひとまとまりごと)。設計は `docs/dev/imported-dictionaries.md`。
//!
//! - ユーザー辞書([`crate::userdict`])とは別に持つ。1 位に固定せず、普通の辞書の語と同じようにラティスで比べる
//! - 語が何十万あってもよいように、配る辞書と同じ形(`.kmdic`)にして、mmap で引く
//! - ファイルの読み書きと、オン・オフの管理は、ここではしない(`kinamoci-server` の `imported_store`)

use std::collections::HashMap;

use kinamoci_dict::{Connection, DictError, DictionaryBuilder, Entry};

use crate::converter::UserPosIds;
use crate::userdict::UserWord;

/// 1 つの辞書に入れられる語の数の上限。オンにした辞書の合計も、これまで。
pub const MAX_WORDS: usize = 1_000_000;

/// 入れられる読みの長さ(文字)。これより長い読みは飛ばす。
pub const MAX_READING_CHARS: usize = 64;

/// 入れられる表記の長さ(文字)。
pub const MAX_SURFACE_CHARS: usize = 300;

/// 1 つの読みから、ラティスに置く語の数。同じ読みの語がとても多い辞書でも、打つ速さを落とさないため。
/// これより後ろの語も、文節の候補の一覧には出る([`crate::more_candidates`])。
pub(crate) const MAX_PER_READING: usize = 8;

/// 取り込んだ語のコスト。元のファイルに頻度がないので、読みの長さだけで決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    /// 4 文字以上の読みの語のコスト
    pub base: i16,
    /// 読みが 4 文字より 1 文字短いごとに足す値(短い読みほど、普通の語と重なりやすい)
    pub short: i16,
}

impl Default for Cost {
    fn default() -> Cost {
        Cost {
            base: 9000,
            short: 1500,
        }
    }
}

impl Cost {
    /// 読みが `reading_chars` 文字で、同じ読みの中で `rank` 番目(0 から)の語のコスト。
    pub fn of(self, reading_chars: usize, rank: usize) -> i16 {
        let missing = 4usize.saturating_sub(reading_chars) as i32;
        let cost = i32::from(self.base) + i32::from(self.short) * missing;
        // 同じ読みの中では、ファイルに書いてある順にする(辞書は、コストの小さい順に並ぶ)
        (cost + rank.min(100) as i32).min(i32::from(i16::MAX)) as i16
    }
}

/// 取り込んだ語から、辞書(`.kmdic`)のバイト列を作る。戻り値の数は、入れた語の数。
/// 長すぎる語と、同じ読み・表記の 2 つ目からは、入れない。
pub fn build(
    words: &[UserWord],
    connection: &Connection,
    meta_json: String,
    cost: Cost,
) -> Result<(Vec<u8>, usize), DictError> {
    let ids = UserPosIds::from_connection(connection, crate::converter::BOS_EOS_ID);
    let mut builder = DictionaryBuilder::new(connection.pos_system_id());
    builder.set_meta_json(meta_json);
    let mut seen: HashMap<&str, Vec<&str>> = HashMap::new();
    for word in words {
        let chars = word.reading.chars().count();
        if chars > MAX_READING_CHARS || word.surface.chars().count() > MAX_SURFACE_CHARS {
            continue;
        }
        let same = seen.entry(&word.reading).or_default();
        if same.contains(&word.surface.as_str()) {
            continue;
        }
        let (left, right) = ids.ids(word.pos);
        let entry = Entry::new(&word.surface, left, right, cost.of(chars, same.len()));
        builder.add(&word.reading, entry)?;
        same.push(&word.surface);
    }
    let count = builder.len();
    Ok((builder.build()?, count))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kinamoci_dict::Dictionary;

    use super::*;
    use crate::Converter;
    use crate::lattice::Origin;
    use crate::testutil::mini;
    use crate::userdict::from_mozc;

    fn dictionary(c: &Converter, text: &str) -> Arc<Dictionary> {
        let words = from_mozc(text, 0).words;
        let (bytes, _) = build(&words, c.connection(), "{}".into(), Cost::default()).unwrap();
        Arc::new(Dictionary::from_bytes(bytes).unwrap())
    }

    #[test]
    fn words_convert_while_attached_and_leave_no_trace_when_removed() {
        let c = mini();
        let readings = ["きょうは", "ねこみみずく", "きょうはねこみみずくですね", ""];
        let all = |c: &Converter| -> Vec<String> {
            readings
                .iter()
                .map(|r| format!("{:?} {:?}", c.lattice(r), c.nbest(r, 50)))
                .collect()
        };
        let before = all(&c);
        let d = dictionary(&c, "ねこみみずく\t猫木菟\t名詞\nきょう\t卿\t名詞\n");
        assert!(c.set_imported(vec![Arc::clone(&d)]));
        assert_eq!(c.convert("ねこみみずく").text(), "猫木菟");
        assert_eq!(
            c.convert("ねこみみずく").segments[0].origin,
            Origin::Imported
        );
        // もともと変換できる語は、変わらない
        assert_eq!(c.convert("きょうは").text(), "今日は");
        assert_eq!(
            c.convert("きょうはねこみみずくですね").text(),
            "今日は猫木菟ですね"
        );
        assert!(crate::more_candidates::dictionary_words(&c, "きょう").contains(&"卿".into()));
        c.set_imported(Vec::new());
        assert_eq!(all(&c), before);
        // 外したあとは、変換器が持ち続けない(ファイルを消せるように)
        assert_eq!(Arc::strong_count(&d), 1);
    }

    #[test]
    fn a_dictionary_for_another_pos_system_is_refused() {
        let c = mini();
        let other = DictionaryBuilder::new(1).build().unwrap();
        let other = Arc::new(Dictionary::from_bytes(other).unwrap());
        assert!(!c.set_imported(vec![other]));
        assert_eq!(c.convert("きょうは").text(), "今日は");
    }

    #[test]
    fn long_words_and_duplicates_are_left_out_and_the_file_order_is_kept() {
        let c = mini();
        let long = "あ".repeat(MAX_READING_CHARS + 1);
        let text = format!("{long}\t長\nねこ\t根子\nねこ\t寝子\nねこ\t根子\n");
        let words = from_mozc(&text, 0).words;
        let (bytes, count) = build(&words, c.connection(), "{}".into(), Cost::default()).unwrap();
        assert_eq!(count, 2);
        let d = Dictionary::from_bytes(bytes).unwrap();
        let found: Vec<_> = d.lookup("ねこ").iter().map(|e| e.surface).collect();
        assert_eq!(found, ["根子", "寝子"]);
    }

    #[test]
    fn a_reading_with_very_many_words_does_not_fill_the_lattice() {
        let c = mini();
        let text: String = (0..500).map(|i| format!("ねこみ\t猫{i}\n")).collect();
        c.set_imported(vec![dictionary(&c, &text)]);
        let lattice = c.lattice("ねこみ");
        let n = lattice
            .nodes()
            .iter()
            .filter(|n| n.origin == Origin::Imported);
        assert_eq!(n.count(), MAX_PER_READING);
    }
}

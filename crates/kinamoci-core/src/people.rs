//! 予測に出さない語。人の名前と性に関する語は、読みを全部打つまで予測に出さない(変換の候補には出す)。
//!
//! 人名かどうかは、辞書の品詞と、固有名詞パックの META の `people`(Wikipedia で人の記事になっている語)で見分ける。
//! 辞書の品詞だけでは、組織などに分類された人名が残る。

use std::collections::HashSet;

use serde_json::Value;

use crate::Converter;

/// 性に関する語。打ち終えるまで予測に出さない。
const HIDDEN: &str = include_str!("../../../data/prediction-hidden.txt");

/// META の中の項目の名前。値は、`読み<TAB>表記` の文字列の一覧。
const KEY: &str = "people";

pub(crate) fn read_meta(meta: &str) -> HashSet<String> {
    let value: Value = serde_json::from_str(meta).unwrap_or_default();
    value[KEY]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

impl Converter {
    /// 辞書にある (`reading`, `surface`) の品詞の名前。
    fn pos_of<'a>(&'a self, reading: &'a str, surface: &'a str) -> impl Iterator<Item = &'a str> {
        self.dictionaries
            .iter()
            .flat_map(move |d| d.lookup(reading))
            .filter(move |e| e.surface == surface)
            .filter_map(|e| self.connection.pos_name(e.left_id))
    }

    /// 打ち終えるまで予測に出さない語か(人の名前と、性に関する語)。
    pub(crate) fn is_hidden_from_prediction(&self, reading: &str, surface: &str) -> bool {
        self.is_person(reading, surface) || HIDDEN.lines().any(|w| w == surface)
    }

    /// 人の名前(姓と名のそろったもの、呼び名、芸名など)か。
    fn is_person(&self, reading: &str, surface: &str) -> bool {
        // 固有名詞パックの一覧は、普通の語を除いて作ってある
        if self.people.contains(&format!("{reading}\t{surface}")) {
            return true;
        }
        let mut person = false;
        for pos in self.pos_of(reading, surface) {
            if pos.starts_with("名詞,固有名詞,人名,一般") {
                person = true;
            } else if !pos.starts_with("名詞,固有名詞") {
                return false;
            }
        }
        person
    }

    /// 人の名前に付く語(「ちゃん」など)か。前の語が辞書になくても、つなげると名前になる。
    pub(crate) fn is_name_suffix(&self, reading: &str, surface: &str) -> bool {
        self.pos_of(reading, surface)
            .any(|pos| pos.starts_with("名詞,接尾,人名"))
    }

    /// 固有名詞にもなる語か。予測で、この語とはつなげない(人の名前や、長い名前になるため)。
    pub(crate) fn is_proper(&self, reading: &str, surface: &str) -> bool {
        self.pos_of(reading, surface)
            .any(|pos| pos.starts_with("名詞,固有名詞"))
    }

    /// 打った姓のあとに、名を補うことになるか。
    pub(crate) fn is_given_name_after(
        &self,
        before_reading: &str,
        before: &str,
        reading: &str,
        surface: &str,
    ) -> bool {
        self.pos_of(before_reading, before)
            .any(|pos| pos.starts_with("名詞,固有名詞,人名,姓"))
            && self
                .pos_of(reading, surface)
                .any(|pos| pos.starts_with("名詞,固有名詞,人名,名"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_people_of_the_names_pack() {
        let found = read_meta(r#"{"name":"names","people":["かくう\tろまん"]}"#);
        assert!(found.contains("かくう\tろまん"));
        assert!(read_meta(r#"{"name":"names"}"#).is_empty());
        assert!(read_meta("").is_empty());
    }
}

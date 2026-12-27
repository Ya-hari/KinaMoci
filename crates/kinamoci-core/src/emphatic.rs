//! 話し言葉の、強めた形容詞(「なっげぇ」「うっめぇ」「さっみぃ」)を、ひらがなの 1 語としてラティスに置く。
//!
//! 辞書にあるのは一部(「すっげぇ」「やっべぇ」)だけで、ないものは「なっゲェ」「うっメェ」のように分かれてしまうため。

use kinamoci_dict::kana;

use crate::lattice::{Lattice, Node, Origin, UnknownWord};

/// 置く語のコスト。辞書にある語(「すっげぇ」「くっつけ」など)があれば、そちらが勝つ大きさ。
const COST: i16 = 6000;

/// `chars` が「1 字・っ・エ段かイ段・ぇかぃ」の形か。外来語の音(`ティ` `ジェ`)になる組は除く。
fn is_emphatic(chars: &[char]) -> bool {
    let [head, 'っ', body, small] = chars else {
        return false;
    };
    matches!(head, 'あ'..='わ')
        && !"ぁぃぅぇぉっゃゅょゎ".contains(*head)
        && match small {
            'ぇ' => "えけげせぜねべめれ".contains(*body),
            'ぃ' => "いきぎしにびみり".contains(*body),
            _ => false,
        }
}

pub(crate) fn add_nodes(lattice: &mut Lattice, unknown: UnknownWord) {
    let chars: Vec<char> = lattice.reading(0, lattice.len()).chars().collect();
    for (start, part) in chars.windows(4).enumerate() {
        if !is_emphatic(part) {
            continue;
        }
        let surface: String = part.iter().collect();
        debug_assert!(kana::encode(&surface).is_ok());
        lattice.add_node(Node {
            start,
            end: start + part.len(),
            surface,
            left_id: unknown.left_id,
            right_id: unknown.right_id,
            cost: COST,
            penalty: 0,
            origin: Origin::Unknown,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::mini;

    #[test]
    fn only_the_emphatic_shape_is_taken() {
        let shape = |s: &str| is_emphatic(&s.chars().collect::<Vec<_>>());
        for word in ["なっげぇ", "うっめぇ", "さっみぃ", "はっえぇ", "うっぜぇ"]
        {
            assert!(shape(word), "{word}");
        }
        for word in [
            "べっでぃ",
            "まっじぇ",
            "かって",
            "なっげえ",
            "っっげぇ",
            "もってぇ",
        ] {
            assert!(!shape(word), "{word}");
        }
    }

    #[test]
    fn emphatic_words_stay_in_hiragana() {
        assert_eq!(mini().best("なっげぇ").text(), "なっげぇ");
    }
}

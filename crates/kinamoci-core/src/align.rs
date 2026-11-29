//! 強制アラインメント(表記と読みがわかっている文を、KinaMoci の語の単位に区切り直す)。
//!
//! コーパス(Wikipedia など)の文は、形態素解析器(Sudachi)で区切って読みを付ける。ただ、Sudachi の語の区切りは
//! KinaMoci の辞書(Mozc)の語の区切りと違う(Mozc には「いい天気」が1語で入っている、など)。
//! そのままでは、コーパスから数えた統計をラティスの語に結びつけられない。
//!
//! そこで、文の読みから KinaMoci のラティスを作り、**表記をつなげると文の表記に一致する並び方**だけを探して、
//! その中でコストが一番小さいものを選ぶ(制約つきのビタビ探索)。
//!
//! - 解析器の語(トークン)の境目では、読みの位置と表記の位置が必ず対応する。そこで、並び方の語の境目が
//!   トークンの境目の読みの位置にあれば、表記の位置もトークンの境目に合っていなければならない、とする(逆も同じ)
//! - KinaMoci の1語が、トークンをいくつかまたいでも、トークンの途中で切れてもよい
//! - 辞書にない語のために、トークンごとに「そのトークンをそのまま1語にした節点」を置く([`FALLBACK_COST`])。
//!   こうしておくと、どんな文でも必ず並び方が見つかる

use std::collections::HashMap;

use crate::converter::Converter;
use crate::lattice::{Node, Origin};

/// トークンをそのまま1語にした節点のコスト。辞書の語より選ばれにくいよう、大きくしておく。
pub const FALLBACK_COST: i16 = 20000;

/// 解析器の1語(読みはひらがな)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignToken {
    pub reading: String,
    pub surface: String,
}

/// 区切り直した1語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignedWord {
    pub reading: String,
    pub surface: String,
    pub left_id: u16,
    pub right_id: u16,
    /// 辞書の語か(false なら、辞書になかったので読みや表記をそのまま語にしたもの)
    pub known: bool,
}

/// 区切り直した文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alignment {
    pub words: Vec<AlignedWord>,
    pub cost: i64,
}

/// 探索の状態: (節点の番号, その節点の表記が始まる位置)。同じ節点でも、表記の位置が違えば別の状態
type State = (usize, usize);

impl Converter {
    /// トークンの並びを、KinaMoci の語の単位に区切り直す。読みが空のトークンがあれば `None`。
    pub fn align(&self, tokens: &[AlignToken]) -> Option<Alignment> {
        if tokens.is_empty()
            || tokens
                .iter()
                .any(|t| t.reading.is_empty() || t.surface.is_empty())
        {
            return None;
        }
        let reading: String = tokens.iter().map(|t| t.reading.as_str()).collect();
        let surface: Vec<char> = tokens.iter().flat_map(|t| t.surface.chars()).collect();

        // トークンの境目: 読みの位置 → 表記の位置 と、その逆
        let mut by_reading = HashMap::new();
        let mut by_surface = HashMap::new();
        let (mut r, mut s) = (0, 0);
        for token in tokens {
            r += token.reading.chars().count();
            s += token.surface.chars().count();
            by_reading.insert(r, s);
            by_surface.insert(s, r);
        }

        // 表記が文の表記に含まれない語は使えないので、ラティスに置かない
        let sentence: String = surface.iter().collect();
        let mut lattice = self.lattice_filtered(&reading, &|s| sentence.contains(s));
        // トークンごとに、そのトークンをそのまま1語にした節点を置く
        let unknown = self.unknown_word();
        let mut start = 0;
        for token in tokens {
            let end = start + token.reading.chars().count();
            lattice.add_node(Node {
                start,
                end,
                surface: token.surface.clone(),
                left_id: unknown.left_id,
                right_id: unknown.right_id,
                cost: FALLBACK_COST,
                penalty: 0,
                origin: Origin::Unknown,
            });
            start = end;
        }

        // 節点の表記の文字の数(何度も数えないよう、先に数えておく)
        let lens: Vec<usize> = lattice
            .nodes()
            .iter()
            .map(|n| n.surface.chars().count())
            .collect();
        // 節点 `id` を表記の位置 `at` に置けるか(表記が一致し、境目の決まりを守るか)
        let fits = |id: usize, at: usize| -> bool {
            let node = lattice.node(id);
            let end = at + lens[id];
            if end > surface.len() || !node.surface.chars().eq(surface[at..end].iter().copied()) {
                return false;
            }
            // 語の終わりがトークンの境目なら、読みと表記の両方がそろっていること
            let reading_ok = by_reading.get(&node.end).is_none_or(|&s| s == end);
            let surface_ok = by_surface.get(&end).is_none_or(|&r| r == node.end);
            reading_ok && surface_ok
        };

        // best[状態] = (ここまでの一番安いコスト, 1つ前の状態)
        let mut best: HashMap<State, (i64, Option<State>)> = HashMap::new();
        // ends[読みの位置] = その位置で終わる状態
        let mut ends: Vec<Vec<State>> = vec![Vec::new(); lattice.len() + 1];
        for pos in 0..lattice.len() {
            // この位置から始まる節点の、1つ前の候補(文の始めなら BOS)
            let prevs: Vec<Option<State>> = if pos == 0 {
                vec![None]
            } else {
                ends[pos].iter().copied().map(Some).collect()
            };
            for &id in lattice.starts_at(pos) {
                let node = lattice.node(id);
                for &prev in &prevs {
                    let (at, base, link) = match prev {
                        None => (0, 0, self.bos_cost(node)),
                        Some(p) => {
                            let at = p.1 + lens[p.0];
                            (
                                at,
                                best[&p].0,
                                self.transition_cost(lattice.node(p.0), node),
                            )
                        }
                    };
                    if !fits(id, at) {
                        continue;
                    }
                    let total = base + link + node.total_cost();
                    let key = (id, at);
                    // `entry` で、なければ足し、あれば安いほうに書き換える
                    match best.get(&key) {
                        Some(&(cost, _)) if cost <= total => {}
                        Some(_) => {
                            best.insert(key, (total, prev));
                        }
                        None => {
                            best.insert(key, (total, prev));
                            ends[node.end].push(key);
                        }
                    }
                }
            }
        }

        // 読みも表記も最後まで来た状態から、文の終わりへつなぐ
        let last = ends[lattice.len()]
            .iter()
            .filter(|&&(id, at)| at + lens[id] == surface.len())
            .map(|&key| (best[&key].0 + self.eos_cost(lattice.node(key.0)), key))
            .min()?;

        let mut words = Vec::new();
        let mut current = Some(last.1);
        while let Some(key) = current {
            let node = lattice.node(key.0);
            words.push(AlignedWord {
                reading: lattice.reading(node.start, node.end),
                surface: node.surface.clone(),
                left_id: node.left_id,
                right_id: node.right_id,
                known: node.origin != Origin::Unknown,
            });
            current = best[&key].1;
        }
        words.reverse();
        Some(Alignment {
            words,
            cost: last.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::mini;

    fn tokens(list: &[(&str, &str)]) -> Vec<AlignToken> {
        list.iter()
            .map(|(r, s)| AlignToken {
                reading: r.to_string(),
                surface: s.to_string(),
            })
            .collect()
    }

    fn words(alignment: &Alignment) -> Vec<(String, String, bool)> {
        alignment
            .words
            .iter()
            .map(|w| (w.reading.clone(), w.surface.clone(), w.known))
            .collect()
    }

    fn w(r: &str, s: &str, known: bool) -> (String, String, bool) {
        (r.to_string(), s.to_string(), known)
    }

    #[test]
    fn follows_the_surface() {
        let c = mini();
        // 「きょうと」は普通は「京都」に変換するが、表記が「今日と」なら、それに合わせる
        let a = c
            .align(&tokens(&[("きょう", "今日"), ("と", "と")]))
            .unwrap();
        assert_eq!(words(&a), [w("きょう", "今日", true), w("と", "と", true)]);
        assert_eq!(a.words[0].left_id, 3);
    }

    #[test]
    fn may_join_or_split_tokens() {
        let c = mini();
        // 2つのトークンを、辞書の1語(京都)にまとめる
        let a = c.align(&tokens(&[("きょう", "京"), ("と", "都")])).unwrap();
        assert_eq!(words(&a), [w("きょうと", "京都", true)]);
        // 1つのトークンを、辞書の2語に分ける
        let a = c.align(&tokens(&[("きょうは", "今日は")])).unwrap();
        assert_eq!(words(&a), [w("きょう", "今日", true), w("は", "は", true)]);
    }

    #[test]
    fn unknown_tokens_become_fallback_words() {
        let c = mini();
        let a = c
            .align(&tokens(&[
                ("あるぱか", "アルパカ"),
                ("と", "と"),
                ("あそぶ", "遊ぶ"),
            ]))
            .unwrap();
        assert_eq!(
            words(&a),
            [
                w("あるぱか", "アルパカ", false),
                w("と", "と", true),
                w("あそぶ", "遊ぶ", true)
            ]
        );
    }

    #[test]
    fn respects_token_boundaries() {
        let c = mini();
        // 読み「きょう|と」・表記「京都|と」はありえない組だが、境目の決まりで「京都(きょうと)」にはならない。
        // 読み 3 文字目の境目は、表記 2 文字目の境目と対応しなければならないため
        let a = c
            .align(&tokens(&[("きょう", "京都"), ("と", "と")]))
            .unwrap();
        assert_eq!(words(&a), [w("きょう", "京都", false), w("と", "と", true)]);
    }

    #[test]
    fn rejects_empty_tokens() {
        let c = mini();
        assert!(c.align(&[]).is_none());
        assert!(c.align(&tokens(&[("", "今日")])).is_none());
    }
}

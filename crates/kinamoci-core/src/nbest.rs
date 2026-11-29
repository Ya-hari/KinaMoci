//! N-best(コストの合計が小さい順に、上位 N 件の並び方を出す)。
//!
//! # しくみ(前向きのビタビ + 後ろ向きの A* 探索)
//!
//! 1. 前向きのビタビ(内部の `Converter::forward`)で、節点ごとに「文の始めからその節点までの一番安いコスト」を求める
//! 2. 文の終わりから後ろ向きに、並び方を1語ずつ伸ばしていく。伸ばしかけの並び方には
//!    「その並び方の先頭の節点までの一番安いコスト(1 で求めた値)+ 先頭の節点から文の終わりまでのコスト」
//!    という見積もりを付け、見積もりが一番小さいものから順に伸ばす
//! 3. 1 の値はちょうどの最小値なので、見積もりは「その並び方を文の始めまで伸ばしたときの、一番安い合計」に等しい。
//!    そのため、文の始めまで届いた並び方は、コストの小さい順に出てくる
//!
//! IME の候補として使うので、表記が同じ並び方(区切り方や品詞だけが違うもの)は、一番安いものだけを残す。

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use crate::converter::{Conversion, Converter, segment};
use crate::lattice::Lattice;

/// 伸ばす回数の上限の既定値。表記が同じ並び方がとても多いときに、探索が終わらなくなるのを防ぐ。
pub const DEFAULT_MAX_EXPANSIONS: usize = 20_000;

/// 伸ばしかけの並び方(文の終わり側から作る)。
struct Partial {
    /// 並び方の先頭の節点
    node: usize,
    /// 並び方の2番目以降(`arena` の添字)。先頭の節点が文の最後の語なら None
    rest: Option<usize>,
    /// 先頭の節点の語のコストを除いた、そこから文の終わりまでのコスト(語のコストと連接コスト)
    back: i64,
}

impl Converter {
    /// 読みを変換し、コストの小さい順に、表記の違う並び方を最大 `n` 件返す。
    /// 1件目は [`Converter::convert`] と同じ結果になる。
    pub fn nbest(&self, reading: &str, n: usize) -> Vec<Conversion> {
        let lattice = self.lattice(reading);
        self.nbest_paths(&lattice, n, DEFAULT_MAX_EXPANSIONS)
    }

    /// ラティスから、上位 `n` 件の並び方を返す。伸ばす回数が `max_expansions` を超えたら、そこまでの結果を返す。
    pub fn nbest_paths(
        &self,
        lattice: &Lattice,
        n: usize,
        max_expansions: usize,
    ) -> Vec<Conversion> {
        if n == 0 {
            return Vec::new();
        }
        if lattice.is_empty() {
            return vec![self.best_path(lattice)];
        }

        let forward = self.forward(lattice);
        // 伸ばしかけの並び方はすべてここに置き、互いを添字で指す(2番目以降を共有して、複製しないため)
        let mut arena: Vec<Partial> = Vec::new();
        // `BinaryHeap` は大きい順に取り出すので、`Reverse` で小さい順にする。
        // (見積もり, arena の添字) の組で、見積もりが同じなら先に作ったものから取り出す
        let mut heap: BinaryHeap<Reverse<(i64, usize)>> = BinaryHeap::new();

        // 文の終わりで終わる節点から始める
        for &id in lattice.ends_at(lattice.len()) {
            let Some((to_here, _)) = forward[id] else {
                continue;
            };
            let back = self.eos_cost(lattice.node(id));
            heap.push(Reverse((to_here + back, arena.len())));
            arena.push(Partial {
                node: id,
                rest: None,
                back,
            });
        }

        let mut results = Vec::new();
        let mut seen = HashSet::new();
        let mut expansions = 0;
        // `while let` は、パターンに合う間くり返す(ヒープが空になったら終わる)
        while let Some(Reverse((estimate, index))) = heap.pop() {
            expansions += 1;
            if expansions > max_expansions {
                break;
            }
            let node = lattice.node(arena[index].node);

            if node.start == 0 {
                // 文の始めまで届いた。見積もりがそのまま合計のコスト
                let conversion = self.collect(lattice, &arena, index, estimate);
                // `insert` は、まだなかったときだけ true を返す
                if seen.insert(conversion.text()) {
                    results.push(conversion);
                    if results.len() == n {
                        break;
                    }
                }
                continue;
            }

            // 1語前に伸ばす。位置 node.start で終わる節点が、この節点の前に来られる
            let after = arena[index].back + node.total_cost();
            for &prev in lattice.ends_at(node.start) {
                let Some((to_prev, _)) = forward[prev] else {
                    continue;
                };
                let back = after + self.transition_cost(lattice.node(prev), node);
                heap.push(Reverse((to_prev + back, arena.len())));
                arena.push(Partial {
                    node: prev,
                    rest: Some(index),
                    back,
                });
            }
        }
        results
    }

    /// `arena[index]` から始まる並び方を、変換結果にする。
    fn collect(&self, lattice: &Lattice, arena: &[Partial], index: usize, cost: i64) -> Conversion {
        let mut segments = Vec::new();
        let mut current = Some(index);
        while let Some(i) = current {
            segments.push(segment(lattice, lattice.node(arena[i].node)));
            current = arena[i].rest;
        }
        Conversion { segments, cost }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::lattice::Node;
    use crate::testutil::mini;

    /// ラティスの並び方をすべて数え上げ、表記ごとの一番安いコストを、安い順に返す(答え合わせ用)。
    fn brute_force(converter: &Converter, reading: &str) -> Vec<(String, i64)> {
        let lattice = converter.lattice(reading);
        let mut best: HashMap<String, i64> = HashMap::new();
        // 再帰で、位置 pos から文の終わりまでの並び方をすべてたどる
        // `prev` は1つ前の節点(文の始めなら None)
        fn walk(
            c: &Converter,
            lattice: &Lattice,
            prev: Option<&Node>,
            text: String,
            cost: i64,
            best: &mut HashMap<String, i64>,
        ) {
            let pos = prev.map_or(0, |p| p.end);
            if pos == lattice.len() {
                // 読みが空でなければ、ここに来るときは必ず prev がある
                let total = cost + prev.map_or(0, |p| c.eos_cost(p));
                let entry = best.entry(text).or_insert(i64::MAX);
                *entry = (*entry).min(total);
                return;
            }
            for &id in lattice.starts_at(pos) {
                let node = lattice.node(id);
                let link = match prev {
                    Some(p) => c.transition_cost(p, node),
                    None => c.bos_cost(node),
                };
                let cost = cost + link + node.total_cost();
                walk(
                    c,
                    lattice,
                    Some(node),
                    text.clone() + &node.surface,
                    cost,
                    best,
                );
            }
        }
        walk(converter, &lattice, None, String::new(), 0, &mut best);
        let mut list: Vec<(String, i64)> = best.into_iter().collect();
        list.sort_by_key(|(text, cost)| (*cost, text.clone()));
        list
    }

    #[test]
    fn matches_brute_force() {
        let converter = mini();
        for reading in ["きょうは", "きょうと", "はしをもつ", "きょうとあそぶ"]
        {
            let expected = brute_force(&converter, reading);
            let got = converter.nbest(reading, 30);
            assert_eq!(got.len(), expected.len().min(30), "{reading}");
            for (conversion, (text, cost)) in got.iter().zip(&expected) {
                // 同じコストの並び方は順番が入れ替わりうるので、コストの並びと表記の集合で比べる
                assert_eq!(conversion.cost, *cost, "{reading}");
                assert!(
                    expected
                        .iter()
                        .any(|(t, c)| t == &conversion.text() && c == cost),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn first_is_the_best_path() {
        let converter = mini();
        for reading in ["きょうはいいてんきですね", "こどもとあそぶ", "あるぱか"]
        {
            let best = converter.convert(reading);
            let nbest = converter.nbest(reading, 5);
            assert_eq!(nbest[0].text(), best.text());
            assert_eq!(nbest[0].cost, best.cost);
        }
    }

    #[test]
    fn sorted_and_distinct() {
        let nbest = mini().nbest("きょうと", 10);
        let texts: Vec<String> = nbest.iter().map(Conversion::text).collect();
        assert_eq!(&texts[..2], ["京都", "今日と"]);
        assert!(nbest.windows(2).all(|w| w[0].cost <= w[1].cost));
        let unique: HashSet<&String> = texts.iter().collect();
        assert_eq!(unique.len(), texts.len());
    }

    #[test]
    fn edge_cases() {
        let converter = mini();
        assert!(converter.nbest("きょう", 0).is_empty());
        let empty = converter.nbest("", 3);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].text(), "");
        // 上限に達したら、そこまでの結果を返す(パニックしない)
        let lattice = converter.lattice("きょうはいいてんきですね");
        assert!(converter.nbest_paths(&lattice, 100, 3).len() <= 3);
    }
}

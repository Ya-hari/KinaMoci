//! 位置の単位を、打ったローマ字の位置にしたラティスと、その N-best 探索。
//!
//! 打ったローマ字の位置を使うと、打ち間違いを直した語(読みが打った字と合わない語)を混ぜられる。
//! 探索は [`crate::nbest`] と同じ考え方(前向きの動的計画法 + 後ろ向きの A*)で、
//! 言語モデルがあれば、候補を並べ替える。

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use kinamoci_dict::ngram::NgramModel;

use crate::converter::{Conversion, Converter, Segment};
use crate::lattice::Node;

/// 1 つの位置で終わる語は、安いほうからこの数まで残す。
const BEAM: usize = 15;
/// 1 つの語の「直前の語」は、安いほうからこの数まで残す。
const PREVS: usize = 5;
/// 言語モデルで並べ替える候補の数。
const CANDIDATES: usize = 10;
/// 後ろからたどる回数の上限。
const MAX_EXPANSIONS: usize = 20_000;

pub(super) struct Graph {
    pub len: usize,
    pub nodes: Vec<Node>,
    /// `nodes` と同じ順の、かなの読み
    pub readings: Vec<String>,
}

/// 探索で見つかった 1 つの並び。
pub(super) struct Path {
    pub conversion: Conversion,
    /// 変換のコスト + 言語モデル(小さいほど上)
    pub score: f64,
    /// 直した語(打ち間違いのコストが付いた語)を含むか
    pub edited: bool,
    /// 直した語の、打った字の範囲(`start..end`、バイト)と、直した読み。前から順。
    pub spans: Vec<(usize, usize, String)>,
    /// 語ごとの、打った字の範囲(`conversion.segments` と同じ順)
    pub ranges: Vec<(usize, usize)>,
}

/// 並びの点(小さいほど上)。言語モデルがなければ、コストだけ。
pub(super) fn score(converter: &Converter, conversion: &Conversion) -> f64 {
    match converter.language_model.get() {
        Some((model, weight)) => rerank_score(model, *weight, conversion),
        None => conversion.cost as f64,
    }
}

fn rerank_score(model: &NgramModel, weight: f64, conversion: &Conversion) -> f64 {
    let ids: Vec<u32> = conversion
        .segments
        .iter()
        .map(|s| crate::rerank::word_id(model, &s.surface, &s.reading))
        .collect();
    conversion.cost as f64 + weight * -model.sentence_log10(&ids) * 1000.0
}

impl Graph {
    /// コストの安い順に、言語モデルで並べ替えた並びを返す。
    pub fn search(&self, converter: &Converter) -> Vec<Path> {
        let mut starts: Vec<Vec<usize>> = vec![Vec::new(); self.len + 1];
        for (i, n) in self.nodes.iter().enumerate() {
            starts[n.start].push(i);
        }
        // 語ごとの (前向きのコスト, 直前の語)。語は、始まりの位置の順に見る
        let mut forward: Vec<Option<(i64, Vec<usize>)>> = vec![None; self.nodes.len()];
        let mut ends: Vec<Vec<usize>> = vec![Vec::new(); self.len + 1];
        for pos in 0..self.len {
            ends[pos].sort_unstable_by_key(|&p| (forward[p].as_ref().map_or(i64::MAX, |f| f.0), p));
            ends[pos].truncate(BEAM);
            for &id in &starts[pos] {
                let node = &self.nodes[id];
                let word = node.total_cost();
                let (cost, prevs) = if pos == 0 {
                    (converter.bos_cost(node) + word, Vec::new())
                } else {
                    let mut options: Vec<(i64, usize)> = ends[pos]
                        .iter()
                        .map(|&p| {
                            let c = forward[p].as_ref().map_or(i64::MAX, |f| f.0);
                            (c + converter.transition_cost(&self.nodes[p], node), p)
                        })
                        .collect();
                    options.sort_unstable();
                    options.truncate(PREVS);
                    let Some(&(best, _)) = options.first() else {
                        continue;
                    };
                    (best + word, options.into_iter().map(|(_, p)| p).collect())
                };
                forward[id] = Some((cost, prevs));
                ends[node.end].push(id);
            }
        }

        // 後ろから、安い順に取り出す
        let mut arena: Vec<(usize, Option<usize>, i64)> = Vec::new();
        let mut heap = BinaryHeap::new();
        for &id in &ends[self.len] {
            let Some((cost, _)) = &forward[id] else {
                continue;
            };
            let back = converter.eos_cost(&self.nodes[id]);
            heap.push(Reverse((cost + back, arena.len())));
            arena.push((id, None, back));
        }
        let mut found: Vec<Path> = Vec::new();
        let mut seen = HashSet::new();
        let mut expansions = 0;
        while let Some(Reverse((estimate, index))) = heap.pop() {
            expansions += 1;
            if expansions > MAX_EXPANSIONS || found.len() == CANDIDATES {
                break;
            }
            let (id, _, back) = arena[index];
            let node = &self.nodes[id];
            if node.start == 0 {
                let mut segments = Vec::new();
                let mut edited = false;
                let mut spans = Vec::new();
                let mut ranges = Vec::new();
                let mut current = Some(index);
                while let Some(i) = current {
                    let id = arena[i].0;
                    let node = &self.nodes[id];
                    if node.penalty > 0 {
                        edited = true;
                        spans.push((node.start, node.end, self.readings[id].clone()));
                    }
                    ranges.push((node.start, node.end));
                    segments.push(self.segment(id));
                    current = arena[i].1;
                }
                let conversion = Conversion {
                    segments,
                    cost: estimate,
                };
                if seen.insert(conversion.text()) {
                    found.push(Path {
                        score: score(converter, &conversion),
                        conversion,
                        edited,
                        spans,
                        ranges,
                    });
                }
                continue;
            }
            let after = back + node.total_cost();
            if let Some((_, prevs)) = &forward[id] {
                for &p in prevs {
                    let cost = forward[p].as_ref().map_or(i64::MAX, |f| f.0);
                    let back = after + converter.transition_cost(&self.nodes[p], node);
                    heap.push(Reverse((cost + back, arena.len())));
                    arena.push((p, Some(index), back));
                }
            }
        }
        found.sort_by(|a, b| a.score.total_cmp(&b.score));
        found
    }

    fn segment(&self, id: usize) -> Segment {
        let node = &self.nodes[id];
        Segment {
            reading: self.readings[id].clone(),
            surface: node.surface.clone(),
            left_id: node.left_id,
            right_id: node.right_id,
            word_cost: node.cost,
            penalty: node.penalty,
            origin: node.origin,
        }
    }
}

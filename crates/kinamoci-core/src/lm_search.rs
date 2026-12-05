//! 3-gram のスコアを使ったラティス上の A* 探索。
//!
//! 変換コストだけで作った N-best を後から並べ替える方式と違い、部分経路を伸ばすたびに
//! 直前2語を使って言語モデルのコストを加える。Mozc の連接コストはそのまま使う。

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use kinamoci_dict::ngram::{BOS, EOS, NgramModel, UNK};

use crate::converter::{Conversion, Converter, segment};
use crate::lattice::Lattice;
use crate::rerank::Reranked;

/// 言語モデル探索で部分経路を展開する最大回数。
pub const DEFAULT_MAX_EXPANSIONS: usize = 20_000;

/// ラティス探索の候補と、探索上限に達したかどうか。
#[derive(Debug, Default)]
pub struct LmSearchResult {
    pub candidates: Vec<Reranked>,
    pub expansions: usize,
    pub hit_limit: bool,
}

#[derive(Clone)]
struct Partial {
    node: usize,
    rest: Option<usize>,
    u: u32,
    v: u32,
    conversion_cost: i64,
    lm_log10: f64,
}

impl Converter {
    /// 3-gram を使ってラティス上を探索し、言語モデルのスコア順に上位 `n` 件を返す。
    ///
    /// A* の見積もりには、言語モデルを除いた残りの最小変換コストを使う。
    /// 言語モデルの追加コストは非負なので、この値は解のスコアを過大評価しない。
    pub fn nbest_lm_search(
        &self,
        reading: &str,
        n: usize,
        model: &NgramModel,
        weight: f64,
        max_expansions: usize,
    ) -> LmSearchResult {
        if n == 0 || max_expansions == 0 || !weight.is_finite() || weight < 0.0 {
            return LmSearchResult::default();
        }

        let lattice = self.lattice(reading);
        if lattice.is_empty() {
            let conversion = self.best_path(&lattice);
            let lm_log10 = model.sentence_log10(&[]);
            return LmSearchResult {
                candidates: vec![Reranked {
                    score: conversion.cost as f64 + weight * -lm_log10 * 1000.0,
                    conversion,
                    lm_log10,
                }],
                expansions: 0,
                hit_limit: false,
            };
        }

        let suffix = self.suffix_costs(&lattice);
        let mut arena = Vec::<Partial>::new();
        let mut queue = BinaryHeap::<Reverse<(i64, usize)>>::new();

        for &node_id in lattice.starts_at(0) {
            let node = lattice.node(node_id);
            let id = model.word_id(&node.surface, &lattice.reading(node.start, node.end));
            let log10 = word_log10(model, BOS, BOS, id);
            let conversion_cost = self.bos_cost(node) + node.total_cost();
            let score = conversion_cost as f64 + weight * -log10 * 1000.0;
            let index = arena.len();
            arena.push(Partial {
                node: node_id,
                rest: None,
                u: BOS,
                v: id,
                conversion_cost,
                lm_log10: log10,
            });
            queue.push(Reverse((score_key(score + suffix[node_id] as f64), index)));
        }

        let mut completed = HashMap::<String, Reranked>::new();
        let mut expansions = 0;
        let mut hit_limit = false;
        while let Some(Reverse((_, index))) = queue.pop() {
            if expansions == max_expansions {
                hit_limit = true;
                break;
            }
            expansions += 1;

            let partial = arena[index].clone();
            let node = lattice.node(partial.node);
            if node.end == lattice.len() {
                let eos_log10 = word_log10(model, partial.u, partial.v, EOS);
                let conversion = self
                    .collect_path(&lattice, &arena, index)
                    .with_eos(self.eos_cost(node));
                let lm_log10 = partial.lm_log10 + eos_log10;
                let result = Reranked {
                    score: conversion.cost as f64 + weight * -lm_log10 * 1000.0,
                    conversion,
                    lm_log10,
                };
                let text = result.conversion.text();
                if completed
                    .get(&text)
                    .is_none_or(|old| result.score < old.score)
                {
                    completed.insert(text, result);
                }

                if completed.len() >= n {
                    let threshold = nth_score(&completed, n);
                    if queue
                        .peek()
                        .is_none_or(|Reverse((estimate, _))| *estimate >= threshold_key(threshold))
                    {
                        break;
                    }
                }
                continue;
            }

            for &next_id in lattice.starts_at(node.end) {
                let next = lattice.node(next_id);
                let word_id = model.word_id(&next.surface, &lattice.reading(next.start, next.end));
                let log10 = word_log10(model, partial.u, partial.v, word_id);
                let conversion_cost =
                    partial.conversion_cost + self.transition_cost(node, next) + next.total_cost();
                let lm_log10 = partial.lm_log10 + log10;
                let score = conversion_cost as f64 + weight * -lm_log10 * 1000.0;
                let next_index = arena.len();
                arena.push(Partial {
                    node: next_id,
                    rest: Some(index),
                    u: partial.v,
                    v: word_id,
                    conversion_cost,
                    lm_log10,
                });
                queue.push(Reverse((
                    score_key(score + suffix[next_id] as f64),
                    next_index,
                )));
            }
        }

        let mut results: Vec<_> = completed.into_values().collect();
        results.sort_by(|a, b| a.score.total_cmp(&b.score));
        results.truncate(n);
        LmSearchResult {
            candidates: results,
            expansions,
            hit_limit,
        }
    }

    fn suffix_costs(&self, lattice: &Lattice) -> Vec<i64> {
        let mut suffix = vec![0; lattice.nodes().len()];
        for start in (0..lattice.len()).rev() {
            for &id in lattice.starts_at(start) {
                let node = lattice.node(id);
                suffix[id] = if node.end == lattice.len() {
                    self.eos_cost(node)
                } else {
                    lattice
                        .starts_at(node.end)
                        .iter()
                        .map(|&next_id| {
                            let next = lattice.node(next_id);
                            self.transition_cost(node, next) + next.total_cost() + suffix[next_id]
                        })
                        .min()
                        .unwrap_or(0)
                };
            }
        }
        suffix
    }

    fn collect_path(&self, lattice: &Lattice, arena: &[Partial], index: usize) -> Conversion {
        let mut segments = Vec::new();
        let mut current = Some(index);
        while let Some(i) = current {
            segments.push(segment(lattice, lattice.node(arena[i].node)));
            current = arena[i].rest;
        }
        segments.reverse();
        Conversion {
            segments,
            cost: arena[index].conversion_cost,
        }
    }
}

trait WithEos {
    fn with_eos(self, eos_cost: i64) -> Conversion;
}

impl WithEos for Conversion {
    fn with_eos(mut self, eos_cost: i64) -> Conversion {
        self.cost += eos_cost;
        self
    }
}

fn word_log10(model: &NgramModel, u: u32, v: u32, w: u32) -> f64 {
    let log10 = model.prob(u, v, w).clamp(1e-12, 1.0).log10();
    if w == UNK {
        log10 - (model.unk_types() as f64).log10()
    } else {
        log10
    }
}

fn score_key(score: f64) -> i64 {
    (score * 1_000_000.0).floor() as i64
}

fn threshold_key(score: f64) -> i64 {
    (score * 1_000_000.0).ceil() as i64
}

fn nth_score(results: &HashMap<String, Reranked>, n: usize) -> f64 {
    let mut scores: Vec<_> = results.values().map(|r| r.score).collect();
    scores.sort_by(f64::total_cmp);
    scores[n - 1]
}

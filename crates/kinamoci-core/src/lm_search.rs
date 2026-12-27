//! 3-gram のスコアを使ったラティス上の動的計画法。
//!
//! 同じ現在語と直前語を持つ部分経路をまとめ、各状態の上位候補だけを残す。
//! Mozc の連接コストは変えず、各語を追加する時点で言語モデルのコストを加える。

use std::collections::HashMap;

use kinamoci_dict::ngram::{BOS, EOS, NgramModel, UNK};

use crate::converter::{Conversion, Converter, segment};
use crate::lattice::Lattice;
use crate::rerank::Reranked;

/// 言語モデル探索で部分経路を展開する最大回数。
pub const DEFAULT_MAX_EXPANSIONS: usize = 20_000;
/// 1つの読み位置から先へ保持する部分経路数。
pub const DEFAULT_BEAM_WIDTH: usize = 128;

/// ラティス探索の候補と、探索上限に達したかどうか。
#[derive(Debug, Default)]
pub struct LmSearchResult {
    pub candidates: Vec<Reranked>,
    pub expansions: usize,
    pub hit_limit: bool,
    /// 測定用: ビーム幅を超えて、部分経路を切り捨てた読み位置の数
    pub beam_cut_positions: usize,
    /// 測定用: ビーム幅で切り捨てた部分経路の数(のべ)
    pub beam_dropped: usize,
    /// 測定用: 探索だけでは候補が `n` 件に足りず、N-best の並べ替えで補ったか
    pub used_fallback: bool,
}

#[derive(Clone)]
struct Partial {
    path: Vec<usize>,
    text: String,
    u: u32,
    v: u32,
    conversion_cost: i64,
    lm_log10: f64,
    score: f64,
}

impl Converter {
    /// 3-gram を使ってラティス上を探索し、上位 `n` 件を返す。
    ///
    /// 状態は `(現在のラティス節点, 直前より前の語ID)`。現在語IDは節点から決まるため、
    /// 直前2語の履歴を保ちながら、同じ状態への経路をまとめられる。
    pub fn nbest_lm_search(
        &self,
        reading: &str,
        n: usize,
        model: &NgramModel,
        weight: f64,
        max_expansions: usize,
        beam_width: usize,
    ) -> LmSearchResult {
        if n == 0 || !weight.is_finite() || weight < 0.0 {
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
                ..LmSearchResult::default()
            };
        }

        let mut states: Vec<HashMap<(usize, u32), Vec<Partial>>> =
            (0..=lattice.len()).map(|_| HashMap::new()).collect();
        for &node_id in lattice.starts_at(0) {
            let node = lattice.node(node_id);
            let word_id = node_word_id(model, &lattice, node_id);
            let lm_log10 = word_log10(model, BOS, BOS, word_id);
            let conversion_cost = self.bos_cost(node) + node.total_cost();
            let score = conversion_cost as f64 + weight * -lm_log10 * 1000.0;
            let partial = Partial {
                path: vec![node_id],
                text: node.surface.clone(),
                u: BOS,
                v: word_id,
                conversion_cost,
                lm_log10,
                score,
            };
            insert_partial(&mut states[node.end], (node_id, BOS), partial, n);
        }

        let mut completed = HashMap::<String, Reranked>::new();
        let mut expansions = 0;
        let mut hit_limit = false;
        let mut beam_cut_positions = 0;
        let mut beam_dropped = 0;

        'positions: for position in 0..=lattice.len() {
            let mut current: Vec<_> = std::mem::take(&mut states[position])
                .into_iter()
                .flat_map(|(key, partials)| partials.into_iter().map(move |p| (key, p)))
                .collect();
            current.sort_by(|a, b| {
                a.1.score
                    .total_cmp(&b.1.score)
                    .then_with(|| a.0.cmp(&b.0))
                    .then_with(|| a.1.text.cmp(&b.1.text))
            });
            if current.len() > beam_width {
                beam_cut_positions += 1;
                beam_dropped += current.len() - beam_width;
            }
            current.truncate(beam_width);
            for ((node_id, _), partial) in current {
                let node = lattice.node(node_id);
                if expansions >= max_expansions {
                    hit_limit = true;
                    break 'positions;
                }
                expansions += 1;

                if node.end == lattice.len() {
                    let lm_log10 = partial.lm_log10 + word_log10(model, partial.u, partial.v, EOS);
                    let conversion = collect_path(
                        &lattice,
                        &partial.path,
                        partial.conversion_cost + self.eos_cost(node),
                    );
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
                    continue;
                }

                for &next_id in lattice.starts_at(node.end) {
                    let next = lattice.node(next_id);
                    let word_id = node_word_id(model, &lattice, next_id);
                    let step_log10 = word_log10(model, partial.u, partial.v, word_id);
                    let conversion_cost = partial.conversion_cost
                        + self.transition_cost(node, next)
                        + next.total_cost();
                    let lm_log10 = partial.lm_log10 + step_log10;
                    let score = conversion_cost as f64 + weight * -lm_log10 * 1000.0;
                    let mut path = partial.path.clone();
                    path.push(next_id);
                    let candidate = Partial {
                        path,
                        text: format!("{}{}", partial.text, next.surface),
                        u: partial.v,
                        v: word_id,
                        conversion_cost,
                        lm_log10,
                        score,
                    };
                    insert_partial(&mut states[next.end], (next_id, partial.v), candidate, n);
                }
            }
        }

        let used_fallback = completed.len() < n;
        if used_fallback {
            let fallback = self.nbest(reading, n.max(50));
            let rerank = crate::rerank::Rerank {
                model,
                weight,
                candidates: fallback.len(),
            };
            for result in rerank.apply(fallback) {
                let text = result.conversion.text();
                if completed
                    .get(&text)
                    .is_none_or(|old| result.score < old.score)
                {
                    completed.insert(text, result);
                }
            }
        }

        let mut candidates: Vec<_> = completed.into_values().collect();
        candidates.sort_by(|a, b| a.score.total_cmp(&b.score));
        candidates.truncate(n);
        LmSearchResult {
            candidates,
            expansions,
            hit_limit,
            beam_cut_positions,
            beam_dropped,
            used_fallback,
        }
    }
}

fn insert_partial(
    states: &mut HashMap<(usize, u32), Vec<Partial>>,
    key: (usize, u32),
    candidate: Partial,
    n: usize,
) {
    let partials = states.entry(key).or_default();
    if let Some(existing) = partials.iter_mut().find(|p| p.text == candidate.text) {
        if existing.score <= candidate.score {
            return;
        }
        *existing = candidate;
    } else {
        partials.push(candidate);
    }
    partials.sort_by(|a, b| a.score.total_cmp(&b.score));
    partials.truncate(n);
}

fn node_word_id(model: &NgramModel, lattice: &Lattice, node_id: usize) -> u32 {
    let node = lattice.node(node_id);
    crate::rerank::word_id(model, &node.surface, &lattice.reading(node.start, node.end))
}

fn collect_path(lattice: &Lattice, path: &[usize], cost: i64) -> Conversion {
    Conversion {
        segments: path
            .iter()
            .map(|&node_id| segment(lattice, lattice.node(node_id)))
            .collect(),
        cost,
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

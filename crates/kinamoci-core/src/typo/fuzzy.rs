//! やり方 A(ルール): 隣のキー・抜け・余計な 1 文字・入れ替えを、コストを足して探索に混ぜる。
//!
//! 打ったローマ字の上で、1 拍ずつ「そのまま」か「1 か所直して」読み、辞書のトライを同時にたどる。
//! 直すのは、1 語につき 1 か所まで。語をまたぐ入れ替えは扱わない。

use std::collections::HashMap;

use crate::Converter;
use crate::converter::UNKNOWN_COST;
use crate::lattice::{Node, Origin};
use crate::romaji::RomajiTable;
use kinamoci_dict::kana;
use kinamoci_dict::trie::NodeId;

use super::graph::Graph;

/// 直した語は、読み 2 文字以上で、同じ範囲ではコストの安いほうからこの数まで。
const EDITED_PER_SPAN: usize = 30;

/// 1 つの始まりから調べる、直した状態の数の上限(1 打鍵を 30 ms に収めるため。実験で決めた)。
const STATE_CAP: usize = 150;

/// 余計に打った 1 文字として、ありそうか: 前か後ろの字と同じか、そのキーの隣にある。
/// (ありそうにない字は、消さない。「は」の `ah` のように、かなの 1 拍が丸ごと消えるのを防ぐ。)
fn plausible_extra(c: u8, prev: Option<u8>, next: Option<u8>) -> bool {
    [prev, next]
        .into_iter()
        .flatten()
        .any(|x| x == c || adjacent(c, x))
}

/// 短い英単語とみなさなかった所の、母音の打ち忘れのコスト。英単語と重なるつづりになるのは、打ち忘れのしるしなので、
/// ほかの直しより軽い。
const FORGOTTEN_VOWEL: i16 = 3000;

/// キーボードで隣り合うキーか(QWERTY)。
pub fn adjacent(a: u8, b: u8) -> bool {
    let pos = |c: u8| -> Option<(f32, f32)> {
        ["1234567890-^", "qwertyuiop", "asdfghjkl", "zxcvbnm"]
            .iter()
            .enumerate()
            .find_map(|(row, keys)| {
                keys.bytes()
                    .position(|k| k == c)
                    .map(|col| (col as f32 + [0.0, 0.5, 0.75, 1.25][row], row as f32))
            })
    };
    match (pos(a), pos(b)) {
        (Some((x1, y1)), Some((x2, y2))) => {
            a != b && (x1 - x2).abs() <= 1.0 && (y1 - y2).abs() <= 1.0
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct Step {
    next: usize,
    /// 次の拍の先頭に戻す 1 文字(拍の境目の入れ替え)
    carry: Option<u8>,
    /// `Fuzzy::kanas` の番号
    kana: u16,
    edit: bool,
}

/// 一度にたどれる辞書の数(`Tries` の大きさ)。英単語の辞書のように、たどらない辞書は数えない
const MAX_DICTS: usize = 8;
type Tries = [Option<NodeId>; MAX_DICTS];

pub struct Fuzzy {
    /// (打つキー, かなの番号, 残るキーの数)
    rules: Vec<(Vec<u8>, u16, usize)>,
    /// (かな, 辞書の符号)。最後の 1 つは「ん」。
    kanas: Vec<(String, Vec<u8>)>,
}

impl Fuzzy {
    pub fn new(table: &RomajiTable) -> Fuzzy {
        let mut raw: Vec<_> = table
            .rules()
            .filter(|(i, r)| i.is_ascii() && r.output.chars().all(|c| kana::code_of(c).is_some()))
            .map(|(i, r)| (i.as_bytes().to_vec(), r.output.clone(), r.rest.len()))
            .collect();
        raw.sort();
        let mut kanas = Vec::new();
        let mut rules = Vec::new();
        for (input, output, rest) in raw {
            let codes = output.chars().filter_map(kana::code_of).collect();
            rules.push((input, kanas.len() as u16, rest));
            kanas.push((output, codes));
        }
        kanas.push(("ん".to_string(), vec![kana::code_of('ん').expect("ん")]));
        Fuzzy { rules, kanas }
    }

    fn steps(&self, typed: &[u8], at: usize, carry: Option<u8>, allow: &[bool]) -> Vec<Step> {
        let n_kana = (self.kanas.len() - 1) as u16;
        let mut s: Vec<u8> = carry.into_iter().collect();
        s.extend_from_slice(&typed[at..]);
        // `s` の中の長さを、`typed` の位置にする
        let to = |n: usize| at + n - usize::from(carry.is_some());
        let mut out = Vec::new();
        if s.is_empty() {
            return out;
        }
        let step = |n: usize, kana: u16, edit: bool| Step {
            next: to(n),
            carry: None,
            kana,
            edit,
        };
        // 単独の n は「ん」
        if s[0] == b'n' && !s.get(1).is_some_and(|c| b"aiueony".contains(c)) {
            out.push(step(1, n_kana, false));
        }
        for (r, kana, rest) in self.rules.iter().map(|(r, k, rest)| (r, *k, rest)) {
            let n = r.len();
            let used = n - rest;
            if s.starts_with(r) {
                out.push(step(used, kana, false));
                continue;
            }
            if *rest > 0 {
                continue;
            }
            // 隣のキー
            if s.len() >= n {
                let diff: Vec<usize> = (0..n).filter(|&i| s[i] != r[i]).collect();
                if diff.len() == 1 && adjacent(s[diff[0]], r[diff[0]]) {
                    out.push(step(n, kana, true));
                }
                // 拍の中の入れ替え
                if diff.len() == 2
                    && diff[1] == diff[0] + 1
                    && s[diff[0]] == r[diff[1]]
                    && s[diff[1]] == r[diff[0]]
                {
                    out.push(step(n, kana, true));
                }
            }
            // 抜け
            if n >= 2 {
                if s.len() + 1 >= n
                    && (0..n).any(|k| {
                        let m = n - 1;
                        s.len() >= m && s[..k.min(m)] == r[..k.min(m)] && s[k..m] == r[k + 1..n]
                    })
                {
                    out.push(step(n - 1, kana, true));
                }
            } else if carry.is_none() && b"aiueo".contains(&r[0]) {
                // 母音 1 打の抜け(1 打の記号は、抜けたことにしない)
                out.push(step(0, kana, true));
            }
            // 余計な 1 文字(拍の前か中)
            if s.len() > n
                && (0..n).any(|k| {
                    let prev = if k > 0 {
                        Some(s[k - 1])
                    } else if carry.is_none() && at > 0 {
                        Some(typed[at - 1])
                    } else {
                        None
                    };
                    s[..k] == r[..k]
                        && s[k + 1..=n] == r[k..n]
                        && plausible_extra(s[k], prev, s.get(k + 1).copied())
                })
            {
                out.push(step(n + 1, kana, true));
            }
            // 拍の境目の入れ替え(この拍の最後の字が、次の字と入れ替わった)
            if s.len() > n && s[..n - 1] == r[..n - 1] && s[n] == r[n - 1] && s[n - 1] != r[n - 1] {
                out.push(Step {
                    next: to(n + 1),
                    carry: Some(s[n - 1]),
                    kana,
                    edit: true,
                });
            }
        }
        // 直すのは、英字と「-」だけ(記号や数字は、打ったまま)
        out.retain(|s| {
            !s.edit || {
                let end = s.next.max(at + 1).min(typed.len());
                typed[at..s.next.max(at)]
                    .iter()
                    .all(|c| c.is_ascii_lowercase() || *c == b'-' || *c == b'^')
                    && allow[at..end].iter().any(|&a| a)
            }
        });
        out
    }

    /// 打ったローマ字 `typed` のラティス。直した語には `penalty` を足す。
    pub fn graph(
        &self,
        converter: &Converter,
        typed: &str,
        penalty: i16,
        allow: &[bool],
        max_edits: u8,
        doubted: &[usize],
    ) -> Graph {
        let typed = typed.as_bytes();
        let len = typed.len();
        // 拍の候補(どの位置からでも同じ)。番号で引く
        let mut store: Vec<Vec<Step>> = Vec::new();
        let mut cache: HashMap<(usize, Option<u8>), usize> = HashMap::new();
        let mut reach = vec![false; len + 1];
        reach[0] = true;
        // (始まり, 終わり, 辞書, 語のまとまり) → (直した数, 読み)
        let mut words: HashMap<(usize, usize, usize, u32), (u8, String)> = HashMap::new();
        let mut unknown: HashMap<(usize, usize, String), ()> = HashMap::new();
        let dictionaries = converter.dictionaries();
        // 英単語の辞書は、たどらない(直した語を英単語にしない。打ったままの英単語は、いつもの変換が引く)
        // 文学パックとオタクパックも、いつもたどらない
        let walked: Vec<usize> = (0..dictionaries.len())
            .filter(|&i| {
                !converter.is_english_dictionary(i)
                    && !converter.never_corrects(i)
                    && !converter.is_disabled(i)
            })
            .collect();
        assert!(walked.len() <= MAX_DICTS);
        let cap = STATE_CAP;
        // 読みは、たどった拍の連なりから、語が見つかったときだけ組み立てる
        let mut arena: Vec<(u32, u16)> = Vec::new();
        let reading_of = |arena: &[(u32, u16)], mut at: u32| -> String {
            let mut parts = Vec::new();
            while at != u32::MAX {
                let (parent, kana) = arena[at as usize];
                parts.push(kana);
                at = parent;
            }
            parts
                .iter()
                .rev()
                .map(|&k| self.kanas[k as usize].0.as_str())
                .collect()
        };
        for start in 0..len {
            if !reach[start] {
                continue;
            }
            let mut roots: Tries = [None; MAX_DICTS];
            for (slot, &d) in roots.iter_mut().zip(&walked) {
                *slot = Some(dictionaries[d].trie().root());
            }
            arena.clear();
            // (位置, 戻した 1 文字, 直した数, 読みの終わり(arena の番号), たどる辞書ごとのトライの位置)
            let mut stack = vec![(start, None::<u8>, 0u8, u32::MAX, roots)];
            let mut seen = std::collections::HashSet::new();
            while let Some((at, carry, edits, tail, tries)) = stack.pop() {
                let index = *cache.entry((at, carry)).or_insert_with(|| {
                    store.push(self.steps(typed, at, carry, allow));
                    store.len() - 1
                });
                let empty = tail == u32::MAX;
                // 語の末尾の余計な 1 文字
                if !empty
                    && edits < max_edits
                    && carry.is_none()
                    && at < len
                    && typed[at].is_ascii_lowercase()
                    && allow[at]
                    && plausible_extra(
                        typed[at],
                        at.checked_sub(1).map(|i| typed[i]),
                        typed.get(at + 1).copied(),
                    )
                {
                    for (node, &d) in tries.iter().zip(&walked) {
                        if let Some(group) = node.and_then(|n| dictionaries[d].trie().value(n)) {
                            reach[at + 1] = true;
                            let better = words
                                .get(&(start, at + 1, d, group))
                                .is_none_or(|e| e.0 > edits + 1);
                            if better {
                                words.insert(
                                    (start, at + 1, d, group),
                                    (edits + 1, reading_of(&arena, tail)),
                                );
                            }
                        }
                    }
                }
                // 辞書にない 1 拍(そのまま打った場合だけ)
                if empty {
                    let mut exact = false;
                    for s in store[index]
                        .iter()
                        .filter(|s| !s.edit && s.carry.is_none() && s.next > at)
                    {
                        exact = true;
                        reach[s.next] = true;
                        unknown.insert((start, s.next, self.kanas[s.kana as usize].0.clone()), ());
                    }
                    if !exact {
                        reach[start + 1] = true;
                        let c = char::from(typed[start]);
                        let wide = char::from_u32(u32::from(c) + 0xFEE0).unwrap_or(c);
                        unknown.insert((start, start + 1, wide.to_string()), ());
                    }
                }
                for &s in &store[index] {
                    if s.edit && edits >= max_edits {
                        continue;
                    }
                    let mut next = tries;
                    for &code in &self.kanas[s.kana as usize].1 {
                        for (node, &d) in next.iter_mut().zip(&walked) {
                            *node = node.and_then(|n| dictionaries[d].trie().step(n, code));
                        }
                    }
                    if next.iter().all(Option::is_none) {
                        continue;
                    }
                    let edits = edits + u8::from(s.edit);
                    let key = (
                        s.next,
                        s.carry,
                        edits,
                        next.map(|n| n.map_or(u32::MAX, NodeId::as_u32)),
                    );
                    if edits > 0 && seen.len() >= cap {
                        continue;
                    }
                    if !seen.insert(key) {
                        continue;
                    }
                    arena.push((tail, s.kana));
                    let tail = (arena.len() - 1) as u32;
                    if s.carry.is_none() && s.next > start {
                        for (node, &d) in next.iter().zip(&walked) {
                            if let Some(group) = node.and_then(|n| dictionaries[d].trie().value(n))
                            {
                                reach[s.next] = true;
                                let better = words
                                    .get(&(start, s.next, d, group))
                                    .is_none_or(|e| e.0 > edits);
                                if better {
                                    words.insert(
                                        (start, s.next, d, group),
                                        (edits, reading_of(&arena, tail)),
                                    );
                                }
                            }
                        }
                    }
                    stack.push((s.next, s.carry, edits, tail, next));
                }
            }
        }

        // 辞書にない語の品詞
        let unknown_word = converter.unknown_word();
        let (left_id, right_id) = (unknown_word.left_id, unknown_word.right_id);
        let mut graph = Graph {
            len,
            nodes: Vec::new(),
            readings: Vec::new(),
        };
        let mut words: Vec<_> = words.into_iter().collect();
        words.sort();
        let mut edited_nodes: HashMap<(usize, usize), Vec<(Node, String)>> = HashMap::new();
        for ((start, end, d, group), (edits, reading)) in words {
            let edited = edits > 0;
            // 1 字の語は直さない。ただし、短い英単語とみなさなかった所(`shit|iinda`)の、母音の打ち忘れ(「て」)は直す
            let forgotten = doubted.iter().any(|&p| p == start + 1 && end == p);
            if edited && reading.chars().count() < 1 + usize::from(edits) && !forgotten {
                continue;
            }
            // 打ち間違いを直した語は、英単語にしない(英語の打ち間違いは直さない)
            if edited && converter.is_english_dictionary(d) {
                continue;
            }
            for entry in dictionaries[d].entries(group) {
                let node = Node {
                    start,
                    end,
                    surface: entry.surface.to_string(),
                    left_id: entry.left_id,
                    right_id: entry.right_id,
                    cost: entry.cost,
                    penalty: if forgotten { FORGOTTEN_VOWEL } else { penalty }
                        .saturating_mul(i16::from(edits)),
                    origin: Origin::Dictionary {
                        dictionary: d,
                        source: entry.source,
                    },
                };
                if edited {
                    edited_nodes
                        .entry((start, end))
                        .or_default()
                        .push((node, reading.clone()));
                } else {
                    graph.nodes.push(node);
                    graph.readings.push(reading.clone());
                }
            }
        }
        let mut spans: Vec<_> = edited_nodes.into_iter().collect();
        spans.sort_by_key(|s| s.0);
        for (_, mut list) in spans {
            list.sort_by_key(|(n, _)| n.cost);
            for (node, reading) in list.into_iter().take(EDITED_PER_SPAN) {
                graph.nodes.push(node);
                graph.readings.push(reading);
            }
        }
        let mut unknown: Vec<_> = unknown.into_keys().collect();
        unknown.sort();
        for (start, end, surface) in unknown {
            graph.nodes.push(Node {
                start,
                end,
                surface: surface.clone(),
                left_id,
                right_id,
                cost: UNKNOWN_COST,
                penalty: 0,
                origin: Origin::Unknown,
            });
            graph.readings.push(surface);
        }
        graph
    }
}

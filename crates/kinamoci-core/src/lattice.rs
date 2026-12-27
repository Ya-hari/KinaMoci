//! ラティス(読みの区切り方と、そこに当てはまる語の候補を、すべて並べたグラフ)。
//!
//! 「きょうは」なら、位置 0〜1 に「木・気」、0〜2 に「今日・京」、2〜3 に「は・歯」…のように、
//! 読みのどこからどこまでにどの語が当てはまるかを、節点(ノード)として持つ。
//! 位置は文字の数で数える(「きょうは」は 4 文字なので、位置は 0〜4)。
//!
//! 一番よい並び方(1位の変換)を選ぶのは [`crate::converter`] のビタビ探索。

use std::sync::Arc;

use kinamoci_dict::{Dictionary, kana};

use crate::alnum;
use crate::imported::MAX_PER_READING;

/// 英数字・記号のまとまりに置く語のコスト。辞書の数字の語(2000〜3000 くらい)にそろえる。
const NUMBER_RUN_COST: i16 = 2500;
const OTHER_RUN_COST: i16 = 3000;

/// 辞書にない読みを1文字の語として置くときの、品詞とコスト。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownWord {
    pub left_id: u16,
    pub right_id: u16,
    /// 1文字あたりのコスト。辞書の語より選ばれにくいよう、大きくしておく
    pub cost: i16,
}

/// 語がどこから来たか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// 辞書の語。`dictionary` は Converter に渡した辞書の何番目か、`source` はその辞書の中の出典の番号
    Dictionary { dictionary: usize, source: u8 },
    /// 利用者がファイルから取り込んだ辞書の語([`crate::imported`])
    Imported,
    /// 辞書になかったので、読みの1文字をそのまま語にしたもの
    Unknown,
    /// 利用者がユーザー辞書に登録した語
    User,
    /// 変換の 1 位に決めた語([`crate::ranked`])。ラティスには入れず、結果に差し込む
    Ranked,
    /// 辞書にない英単語を、打ったキーそのもの(半角の英字)にした語([`crate::romaji_word`])
    Typed,
}

/// ラティスの1つの節点(読みの `start..end` に当てはまる1語)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub surface: String,
    pub left_id: u16,
    pub right_id: u16,
    pub cost: i16,
    /// 不自然な候補を出にくくするために足したコスト([`crate::penalty`])。語のコストとは別に持つ
    pub penalty: i16,
    pub origin: Origin,
}

impl Node {
    /// 語のコストとペナルティの合計。
    pub fn total_cost(&self) -> i64 {
        i64::from(self.cost) + i64::from(self.penalty)
    }
}

/// ラティス。
#[derive(Debug, Clone)]
pub struct Lattice {
    chars: Vec<char>,
    nodes: Vec<Node>,
    /// `starts[i]` は位置 i で始まる節点の番号(`nodes` の添字)
    starts: Vec<Vec<usize>>,
    /// `ends[i]` は位置 i で終わる節点の番号
    ends: Vec<Vec<usize>>,
}

impl Lattice {
    /// 読み(ひらがな)からラティスを作る。
    ///
    /// どの位置にも、辞書にない場合に備えて1文字の語([`Origin::Unknown`])を必ず置く。
    /// こうしておくと、どんな読みでも文の始めから終わりまでの並び方が少なくとも1つある。
    pub fn build(reading: &str, dictionaries: &[Dictionary], unknown: UnknownWord) -> Lattice {
        Lattice::build_filtered(reading, dictionaries, unknown, &|_| true, &|_| false)
    }

    /// 表記が `keep` に合う辞書の語だけを置いて、ラティスを作る。1文字の語は `keep` に関係なく必ず置く。
    ///
    /// `skip` が `true` を返す番号の辞書は、使わない(英単語の辞書や文学パックがオフのとき)。
    ///
    /// 強制アラインメントでは、文の表記に含まれない語は使えないので、先に除いておくと速くなる
    /// (語の表記の文字列を作る前に除けるため)。
    // `&dyn Fn(&str) -> bool` は「&str を受け取って bool を返す関数なら何でも」の意味
    pub fn build_filtered(
        reading: &str,
        dictionaries: &[Dictionary],
        unknown: UnknownWord,
        keep: &dyn Fn(&str) -> bool,
        skip: &dyn Fn(usize) -> bool,
    ) -> Lattice {
        let chars: Vec<char> = reading.chars().collect();
        // 文字ごとの符号。辞書の読みに使えない文字(漢字など)は None
        let codes: Vec<Option<u8>> = chars.iter().map(|&c| kana::code_of(c)).collect();

        let mut lattice = Lattice {
            starts: vec![Vec::new(); chars.len()],
            ends: vec![Vec::new(); chars.len() + 1],
            nodes: Vec::new(),
            chars,
        };

        for start in 0..lattice.chars.len() {
            for (index, dict) in dictionaries.iter().enumerate() {
                if skip(index) {
                    continue;
                }
                let origin = |source| Origin::Dictionary {
                    dictionary: index,
                    source,
                };
                lattice.add_words_from(start, &codes, dict, usize::MAX, &origin, keep);
            }
            lattice.push(Node {
                start,
                end: start + 1,
                surface: lattice.chars[start].to_string(),
                left_id: unknown.left_id,
                right_id: unknown.right_id,
                cost: unknown.cost,
                penalty: 0,
                origin: Origin::Unknown,
            });
        }
        lattice
    }

    /// 取り込んだ辞書の語を置く。辞書が空なら、何もしない。
    pub(crate) fn add_imported(
        &mut self,
        dictionaries: &[Arc<Dictionary>],
        keep: &dyn Fn(&str) -> bool,
    ) {
        if dictionaries.is_empty() {
            return;
        }
        let codes: Vec<Option<u8>> = self.chars.iter().map(|&c| kana::code_of(c)).collect();
        for start in 0..codes.len() {
            for dict in dictionaries {
                self.add_words_from(
                    start,
                    &codes,
                    dict,
                    MAX_PER_READING,
                    &|_| Origin::Imported,
                    keep,
                );
            }
        }
    }

    /// 位置 `start` から始まる、辞書 `dict` の語を、読みごとに `limit` 語まで置く。
    fn add_words_from(
        &mut self,
        start: usize,
        codes: &[Option<u8>],
        dict: &Dictionary,
        limit: usize,
        origin: &dyn Fn(u8) -> Origin,
        keep: &dyn Fn(&str) -> bool,
    ) {
        let trie = dict.trie();
        let mut node = trie.root();
        // トライを1文字ずつ進め、読みが登録されている所に来るたびに、その読みの語を置く
        for (offset, code) in codes[start..].iter().enumerate() {
            // `let Some(x) = ... else { break }` で、使えない文字かトライの行き止まりで止める
            let Some(code) = *code else { break };
            let Some(next) = trie.step(node, code) else {
                break;
            };
            node = next;
            let Some(group) = trie.value(node) else {
                continue;
            };
            let end = start + offset + 1;
            for entry in dict.entries(group).take(limit) {
                if !keep(entry.surface) {
                    continue;
                }
                self.push(Node {
                    start,
                    end,
                    surface: entry.surface.to_string(),
                    left_id: entry.left_id,
                    right_id: entry.right_id,
                    cost: entry.cost,
                    penalty: 0,
                    origin: origin(entry.source),
                });
            }
        }
    }

    /// 英数字・記号のまとまり([`alnum::runs`])を、途中で区切れないようにする。まとまりの中で始まる語と
    /// 終わる語を除き、まとまり全体を 1 語(表記は半角)として置く。数なら、品詞は `number_id`。
    pub(crate) fn isolate_runs(&mut self, number_id: Option<u16>, unknown: UnknownWord) {
        let runs = alnum::runs(&self.chars);
        if runs.is_empty() {
            return;
        }
        let inside = |p: usize| runs.iter().any(|r| r.start < p && p < r.end);
        let nodes = std::mem::take(&mut self.nodes);
        self.starts.iter_mut().for_each(Vec::clear);
        self.ends.iter_mut().for_each(Vec::clear);
        for node in nodes {
            // まとまり全体の「辞書にない 1 文字」は、下で置く半角の語に代える
            let replaced = node.origin == Origin::Unknown && runs.contains(&(node.start..node.end));
            if !inside(node.start) && !inside(node.end) && !replaced {
                self.push(node);
            }
        }
        for run in runs {
            let surface = alnum::halfwidth(&self.reading(run.start, run.end));
            let known = self.starts_at(run.start).iter().any(|&id| {
                let node = self.node(id);
                node.end == run.end && node.surface == surface
            });
            if known {
                continue;
            }
            let number = number_id.filter(|_| alnum::is_number(&surface));
            self.push(Node {
                start: run.start,
                end: run.end,
                left_id: number.unwrap_or(unknown.left_id),
                right_id: number.unwrap_or(unknown.right_id),
                cost: if number.is_some() {
                    NUMBER_RUN_COST
                } else {
                    OTHER_RUN_COST
                },
                penalty: 0,
                origin: Origin::Unknown,
                surface,
            });
        }
    }

    fn push(&mut self, node: Node) {
        let id = self.nodes.len();
        self.starts[node.start].push(id);
        self.ends[node.end].push(id);
        self.nodes.push(node);
    }

    /// 読みの文字の数。
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// 読みが空か。
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// 読みの `start..end` の部分。
    pub fn reading(&self, start: usize, end: usize) -> String {
        self.chars[start..end].iter().collect()
    }

    /// すべての節点。
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// 節点を足す(強制アラインメントで、辞書にない語の代わりの節点を置くのに使う)。
    pub(crate) fn add_node(&mut self, node: Node) -> usize {
        self.push(node);
        self.nodes.len() - 1
    }

    /// すべての節点(書き換え用。ペナルティを足すのに使う)。
    pub(crate) fn nodes_mut(&mut self) -> &mut [Node] {
        &mut self.nodes
    }

    /// 番号 `id` の節点。
    pub fn node(&self, id: usize) -> &Node {
        &self.nodes[id]
    }

    /// 位置 `pos` で始まる節点の番号。
    pub fn starts_at(&self, pos: usize) -> &[usize] {
        // `get` は範囲外なら None。`map_or` で、範囲外なら空のスライスを返す
        self.starts.get(pos).map_or(&[], Vec::as_slice)
    }

    /// 位置 `pos` で終わる節点の番号。
    pub fn ends_at(&self, pos: usize) -> &[usize] {
        self.ends.get(pos).map_or(&[], Vec::as_slice)
    }
}

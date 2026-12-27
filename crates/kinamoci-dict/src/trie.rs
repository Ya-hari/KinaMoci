//! ダブル配列トライ。
//!
//! キー(読みの符号の列。[`crate::kana`])から値(`u32`)を引く。
//!
//! # しくみ
//! トライは「1文字ずつたどる木」。ダブル配列は、この木を `base` と `check` の2つの配列で表す。
//! ノード `s` から符号 `c` でたどった先は `t = base[s] + c` で、本当にそこが `s` の子かは
//! `check[t] == s` で確かめる。配列を引くだけなので、1文字あたり定数時間でたどれる。
//!
//! - キーの終わりは、符号 0 でたどった先の「葉」で表す。葉の `base` には値を入れる
//! - 根はいつも 0 番。根の `check` には空きの印(`u32::MAX`)を入れる(どのノードの子でもないため)
//!
//! # ファイル上の並び
//! 1つのノード(ユニット)は8バイト。`base: u32` と `check: u32` をリトルエンディアンで並べる。

use std::fmt;

/// `check` の「空き」の印。どのノードの番号とも一致しない。
const EMPTY: u32 = u32::MAX;

/// 1ユニットのバイト数。
pub const UNIT_SIZE: usize = 8;

/// 配列が足りなくなったときに、まとめて増やす数。
const GROW_STEP: usize = 1024;

/// トライのノードの番号。
///
/// [`Trie::step`] で1文字ずつ進めるときに使う。ライブ変換では、読みの途中まで進めたノードを覚えておき、
/// 1文字入るたびにそこから1歩だけ進める。
// `Copy` を付けると、代入や引数渡しで「移動」ではなく「コピー」になる(数値と同じ扱い)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(u32);

impl NodeId {
    /// 番号を数値で返す。
    pub fn as_u32(self) -> u32 {
        self.0
    }
}

/// 読み取り用のトライ。ユニットを並べたバイト列を借りて使う。
///
/// `Trie<'a>` の `'a` は「借りているバイト列が生きている間だけ使える」という印(ライフタイム)。
/// [`crate::Dictionary::trie`] から受け取って使う分には、意識しなくてよい。
#[derive(Debug, Clone, Copy)]
pub struct Trie<'a> {
    units: &'a [u8],
}

impl<'a> Trie<'a> {
    /// ユニットを並べたバイト列から作る。中身の検査はしない(壊れていても、たどれないだけでパニックはしない)。
    pub fn from_bytes(units: &'a [u8]) -> Trie<'a> {
        Trie { units }
    }

    /// ユニットの数。
    pub fn unit_count(&self) -> usize {
        self.units.len() / UNIT_SIZE
    }

    fn base(&self, index: u32) -> Option<u32> {
        crate::bytes::u32_at(self.units, (index as usize).checked_mul(UNIT_SIZE)?)
    }

    fn check(&self, index: u32) -> Option<u32> {
        crate::bytes::u32_at(self.units, (index as usize).checked_mul(UNIT_SIZE)? + 4)
    }

    /// 根(何もたどっていない状態)。
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// `node` から符号 `code` で1歩進む。その先がなければ `None`。
    pub fn step(&self, node: NodeId, code: u8) -> Option<NodeId> {
        // 符号 0 は「キーの終わり」の印なので、外からはたどらせない
        if code == 0 {
            return None;
        }
        self.child(node, code)
    }

    fn child(&self, node: NodeId, label: u8) -> Option<NodeId> {
        let next = self.base(node.0)?.checked_add(label as u32)?;
        if self.check(next)? == node.0 {
            Some(NodeId(next))
        } else {
            None
        }
    }

    /// `node` までの読みがキーとして登録されていれば、その値を返す。
    pub fn value(&self, node: NodeId) -> Option<u32> {
        let leaf = self.child(node, 0)?;
        self.base(leaf.0)
    }

    /// キーにぴったり一致する値を返す。
    pub fn exact(&self, key: &[u8]) -> Option<u32> {
        let mut node = self.root();
        for &code in key {
            node = self.step(node, code)?;
        }
        self.value(node)
    }

    /// `key` で始まる、それより長いキーのうち、いちばん短いもの(同じ長さなら、符号の小さい順)の、残りの符号と値。
    pub fn shortest_completion(&self, key: &[u8]) -> Option<(Vec<u8>, u32)> {
        /// たどる状態の数の上限(打つ速さを落とさないため)
        const MAX_NODES: usize = 1000;
        let mut node = self.root();
        for &code in key {
            node = self.step(node, code)?;
        }
        // 幅優先: (状態, 1 つ前の番号, そこへ進んだ符号)
        let mut queue = vec![(node, 0, 0)];
        let mut at = 0;
        while at < queue.len() {
            let (node, _, _) = queue[at];
            if at > 0
                && let Some(value) = self.value(node)
            {
                let mut rest = Vec::new();
                let mut back = at;
                while back > 0 {
                    rest.push(queue[back].2);
                    back = queue[back].1;
                }
                rest.reverse();
                return Some((rest, value));
            }
            for code in 1..=crate::kana::MAX_CODE {
                if queue.len() == MAX_NODES {
                    break;
                }
                if let Some(next) = self.step(node, code) {
                    queue.push((next, at, code));
                }
            }
            at += 1;
        }
        None
    }

    /// `key` の先頭部分のうち、キーとして登録されているものをすべて返す。
    /// 戻り値は (先頭からの符号の数, 値) の組で、短い順に並ぶ。
    ///
    /// 例: キーに「き」「きょう」があるとき、「きょうは」を渡すと `[(1, 「き」の値), (3, 「きょう」の値)]`
    pub fn common_prefix(&self, key: &[u8]) -> Vec<(usize, u32)> {
        let mut found = Vec::new();
        let mut node = self.root();
        for (i, &code) in key.iter().enumerate() {
            // `let ... else` は「パターンに合わなければ else を実行する」書き方。
            // else の中では必ず抜ける(break・return など)必要がある
            let Some(next) = self.step(node, code) else {
                break;
            };
            node = next;
            if let Some(value) = self.value(node) {
                found.push((i + 1, value));
            }
        }
        found
    }
}

/// トライを作るときのエラー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrieError {
    /// 空のキーがあった
    EmptyKey,
    /// キーに符号 0 が入っていた
    ZeroCode { index: usize },
    /// キーが昇順に並んでいない、または重複している
    NotSorted { index: usize },
    /// ユニットの数が `u32` に収まらない
    TooLarge,
}

impl fmt::Display for TrieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrieError::EmptyKey => write!(f, "空のキーは登録できません"),
            TrieError::ZeroCode { index } => {
                write!(f, "{index} 番目のキーに符号 0 が入っています")
            }
            TrieError::NotSorted { index } => {
                write!(
                    f,
                    "{index} 番目のキーが昇順に並んでいないか、重複しています"
                )
            }
            TrieError::TooLarge => write!(f, "トライが大きすぎます"),
        }
    }
}

impl std::error::Error for TrieError {}

/// キーと値の組からトライを作り、ファイルに書けるバイト列を返す。
///
/// `keys` は、キーの昇順に並べ、重複をなくしておくこと。キーは空でなく、符号 0 を含まないこと。
pub fn build(keys: &[(Vec<u8>, u32)]) -> Result<Vec<u8>, TrieError> {
    for (index, (key, _)) in keys.iter().enumerate() {
        if key.is_empty() {
            return Err(TrieError::EmptyKey);
        }
        if key.contains(&0) {
            return Err(TrieError::ZeroCode { index });
        }
        // `index >= 1` のときだけ、1つ前のキーと比べる
        if index > 0 && keys[index - 1].0 >= *key {
            return Err(TrieError::NotSorted { index });
        }
    }

    let mut builder = Builder::new();
    if !keys.is_empty() {
        builder.insert_children(0, keys, 0)?;
    }
    Ok(builder.into_bytes())
}

/// トライを作る途中の状態。
///
/// 空いているユニットを「空きリスト」(双方向の連結リスト)でつないでおき、
/// 子を置ける場所(base)を探すときは空いているユニットだけを順に試す。
struct Builder {
    base: Vec<u32>,
    check: Vec<u32>,
    /// 空きリストの次と前。空いていないユニットでは使わない
    next_free: Vec<u32>,
    prev_free: Vec<u32>,
    /// 空きリストの先頭と末尾。空きがなければ EMPTY
    free_head: u32,
    free_tail: u32,
}

impl Builder {
    fn new() -> Builder {
        // 0 番は根。空きリストには入れない
        Builder {
            base: vec![0],
            check: vec![EMPTY],
            next_free: vec![EMPTY],
            prev_free: vec![EMPTY],
            free_head: EMPTY,
            free_tail: EMPTY,
        }
    }

    fn len(&self) -> usize {
        self.base.len()
    }

    /// ユニットを `new_len` 個まで増やし、増えた分を空きリストの末尾につなぐ。
    fn grow(&mut self, new_len: usize) -> Result<(), TrieError> {
        if new_len > EMPTY as usize {
            return Err(TrieError::TooLarge);
        }
        while self.len() < new_len {
            let index = self.len() as u32;
            self.base.push(0);
            self.check.push(EMPTY);
            self.next_free.push(EMPTY);
            self.prev_free.push(self.free_tail);
            if self.free_tail == EMPTY {
                self.free_head = index;
            } else {
                self.next_free[self.free_tail as usize] = index;
            }
            self.free_tail = index;
        }
        Ok(())
    }

    fn is_free(&self, index: usize) -> bool {
        index != 0 && self.check[index] == EMPTY
    }

    /// 空きユニット `index` を、`parent` の子として使う(空きリストから外す)。
    fn take(&mut self, index: usize, parent: u32) {
        let prev = self.prev_free[index];
        let next = self.next_free[index];
        if prev == EMPTY {
            self.free_head = next;
        } else {
            self.next_free[prev as usize] = next;
        }
        if next == EMPTY {
            self.free_tail = prev;
        } else {
            self.prev_free[next as usize] = prev;
        }
        self.check[index] = parent;
    }

    /// すべての `labels` について `base + label` が空いているような base を探す。
    fn find_base(&mut self, labels: &[u8]) -> Result<u32, TrieError> {
        let first = labels[0] as u32;
        let mut candidate = self.free_head;
        loop {
            if candidate == EMPTY {
                // 空きがもうない → 配列を増やし、増えた分から探す
                let old_len = self.len();
                self.grow(old_len + GROW_STEP)?;
                candidate = old_len as u32;
            }
            // 最初のラベルを空きユニット `candidate` に置くとすると、base = candidate - first。
            // base は 1 以上にする(base が 0 だと、子が根の 0 番と重なりうるため)
            if candidate > first {
                let base = candidate - first;
                if self.fits(base, labels)? {
                    return Ok(base);
                }
            }
            candidate = self.next_free[candidate as usize];
        }
    }

    fn fits(&mut self, base: u32, labels: &[u8]) -> Result<bool, TrieError> {
        for &label in labels {
            let index = base as usize + label as usize;
            if index >= self.len() {
                self.grow(index + 1)?;
            }
            if !self.is_free(index) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// ノード `node` の子を置く。`keys` は、`depth` 文字目までが同じキーの集まり。
    fn insert_children(
        &mut self,
        node: u32,
        keys: &[(Vec<u8>, u32)],
        depth: usize,
    ) -> Result<(), TrieError> {
        // `depth` 文字目の符号ごとにキーをまとめる。キーが `depth` 文字で終わるものは符号 0。
        // キーは昇順なので、同じ符号のキーは隣り合い、0(終わり)は必ず先頭に来る
        let mut groups: Vec<(u8, usize, usize)> = Vec::new(); // (符号, 始まり, 終わり)
        for (i, (key, _)) in keys.iter().enumerate() {
            let label = key.get(depth).copied().unwrap_or(0);
            // `match` のガード(`if ...`)で、「最後のグループと符号が同じとき」だけに絞る
            match groups.last_mut() {
                Some(group) if group.0 == label => group.2 = i + 1,
                _ => groups.push((label, i, i + 1)),
            }
        }

        let labels: Vec<u8> = groups.iter().map(|group| group.0).collect();
        let base = self.find_base(&labels)?;
        self.base[node as usize] = base;
        for &label in &labels {
            self.take(base as usize + label as usize, node);
        }

        for (label, start, end) in groups {
            let child = base + label as u32;
            if label == 0 {
                // 葉: base に値を入れる。キーに重複はないので、ここに来るキーは1つだけ
                self.base[child as usize] = keys[start].1;
            } else {
                self.insert_children(child, &keys[start..end], depth + 1)?;
            }
        }
        Ok(())
    }

    fn into_bytes(self) -> Vec<u8> {
        // 末尾の使っていないユニットは書かない
        let mut len = self.len();
        while len > 1 && self.check[len - 1] == EMPTY {
            len -= 1;
        }
        let mut bytes = Vec::with_capacity(len * UNIT_SIZE);
        for i in 0..len {
            bytes.extend_from_slice(&self.base[i].to_le_bytes());
            bytes.extend_from_slice(&self.check[i].to_le_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn keys(list: &[&[u8]]) -> Vec<(Vec<u8>, u32)> {
        let mut keys: Vec<(Vec<u8>, u32)> = list
            .iter()
            .enumerate()
            .map(|(i, key)| (key.to_vec(), i as u32 * 10))
            .collect();
        keys.sort();
        keys
    }

    #[test]
    fn exact_and_common_prefix() {
        let keys = keys(&[&[1], &[1, 2], &[1, 2, 3], &[2, 5], &[3]]);
        let bytes = build(&keys).unwrap();
        let trie = Trie::from_bytes(&bytes);

        for (key, value) in &keys {
            assert_eq!(trie.exact(key), Some(*value));
        }
        assert_eq!(trie.exact(&[2]), None); // 途中までしかない
        assert_eq!(trie.exact(&[4]), None);
        assert_eq!(trie.exact(&[1, 2, 3, 4]), None);

        let found = trie.common_prefix(&[1, 2, 3, 4]);
        let lengths: Vec<usize> = found.iter().map(|&(len, _)| len).collect();
        assert_eq!(lengths, vec![1, 2, 3]);
    }

    #[test]
    fn step_one_code_at_a_time() {
        let keys = keys(&[&[5, 6], &[5, 6, 7]]);
        let bytes = build(&keys).unwrap();
        let trie = Trie::from_bytes(&bytes);

        let n1 = trie.step(trie.root(), 5).unwrap();
        assert_eq!(trie.value(n1), None);
        let n2 = trie.step(n1, 6).unwrap();
        assert!(trie.value(n2).is_some());
        let n3 = trie.step(n2, 7).unwrap();
        assert!(trie.value(n3).is_some());
        assert_eq!(trie.step(n3, 7), None);
        assert_eq!(trie.step(trie.root(), 0), None);
    }

    #[test]
    fn empty_trie() {
        let bytes = build(&[]).unwrap();
        let trie = Trie::from_bytes(&bytes);
        assert_eq!(trie.exact(&[1]), None);
        assert_eq!(trie.value(trie.root()), None);
        assert!(trie.common_prefix(&[1, 2]).is_empty());
    }

    #[test]
    fn rejects_bad_keys() {
        assert_eq!(build(&[(vec![], 0)]), Err(TrieError::EmptyKey));
        assert_eq!(
            build(&[(vec![1, 0], 0)]),
            Err(TrieError::ZeroCode { index: 0 })
        );
        assert_eq!(
            build(&[(vec![2], 0), (vec![1], 0)]),
            Err(TrieError::NotSorted { index: 1 })
        );
        assert_eq!(
            build(&[(vec![1], 0), (vec![1], 0)]),
            Err(TrieError::NotSorted { index: 1 })
        );
    }

    /// 乱数で作ったキーを、標準ライブラリの BTreeMap の結果と比べる。
    #[test]
    fn matches_btreemap_on_random_keys() {
        let mut rng = Lcg(12345);
        let mut map = BTreeMap::new();
        for i in 0..3000 {
            let len = 1 + rng.next() % 8;
            // 符号の種類を少なくして、共通の接頭辞を多くする
            let key: Vec<u8> = (0..len).map(|_| 1 + (rng.next() % 12) as u8).collect();
            map.insert(key, i);
        }
        let keys: Vec<(Vec<u8>, u32)> = map.iter().map(|(k, &v)| (k.clone(), v)).collect();
        let bytes = build(&keys).unwrap();
        let trie = Trie::from_bytes(&bytes);

        for (key, value) in &keys {
            assert_eq!(trie.exact(key), Some(*value));
        }
        for _ in 0..3000 {
            let len = 1 + rng.next() % 10;
            let query: Vec<u8> = (0..len).map(|_| 1 + (rng.next() % 12) as u8).collect();
            assert_eq!(trie.exact(&query), map.get(&query).copied());

            let expected: Vec<(usize, u32)> = (1..=query.len())
                .filter_map(|n| map.get(&query[..n]).map(|&v| (n, v)))
                .collect();
            assert_eq!(trie.common_prefix(&query), expected);
        }
    }

    /// 大きな入力での作成時間を見る。普段は実行しない:
    /// `cargo test -p kinamoci-dict --release -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn build_one_million_keys() {
        let mut rng = Lcg(1);
        let mut map = BTreeMap::new();
        while map.len() < 1_000_000 {
            let len = 2 + rng.next() % 10;
            let key: Vec<u8> = (0..len).map(|_| 1 + (rng.next() % 86) as u8).collect();
            let value = map.len() as u32;
            map.entry(key).or_insert(value);
        }
        let keys: Vec<(Vec<u8>, u32)> = map.into_iter().collect();
        let start = std::time::Instant::now();
        let bytes = build(&keys).unwrap();
        let elapsed = start.elapsed();
        let trie = Trie::from_bytes(&bytes);
        println!(
            "キー {} 個: {:?}、ユニット {} 個({} MB)",
            keys.len(),
            elapsed,
            trie.unit_count(),
            bytes.len() / 1_000_000
        );
        for (key, value) in keys.iter().step_by(997) {
            assert_eq!(trie.exact(key), Some(*value));
        }
    }

    /// テスト用の簡単な乱数(線形合同法)。外部のクレートを使わずに済ませるため
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize
        }
    }
}

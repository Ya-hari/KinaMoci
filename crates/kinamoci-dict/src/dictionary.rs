//! 辞書(`.kmdic`)の書き込みと読み込み。
//!
//! 形式の詳しい説明は `docs/dev/format.md` にある。
//!
//! # セクション
//! | タグ | 中身 |
//! |---|---|
//! | `META` | 辞書パックの情報(名前・出典・ライセンスなど)。UTF-8 の JSON。中身は辞書ツールが決める |
//! | `TRIE` | 読み → グループ番号 のダブル配列トライ([`crate::trie`]) |
//! | `GRUP` | グループごとのエントリの始まり(`u32`)。グループ数 + 1 個並び、最後はエントリの総数 |
//! | `ENTR` | エントリ(1つ16バイト)。同じ読みのものが続けて並ぶ(コストの小さい順) |
//! | `STRS` | 表記の文字列(UTF-8)をつなげたもの。同じ表記は1回だけ入れる |
//!
//! # エントリ(16バイト)
//! | 位置 | 型 | 内容 |
//! |---|---|---|
//! | 0 | u16 | 左文脈 ID |
//! | 2 | u16 | 右文脈 ID |
//! | 4 | i16 | コスト(小さいほど出やすい) |
//! | 6 | u8 | 出典の番号(`META` の出典の一覧の何番目か) |
//! | 7 | u8 | フラグ(予約。いまは 0) |
//! | 8 | u32 | 表記の位置(`STRS` の中のバイト位置) |
//! | 12 | u16 | 表記の長さ(バイト数) |
//! | 14 | u16 | 語義の番号(予約。0 は未指定。説明文の辞書パックと結びつけるときに使う) |

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use crate::bytes::{i16_at, u16_at, u32_at};
use crate::container::{ContainerHeader, ContainerWriter, KIND_DICT};
use crate::error::DictError;
use crate::kana;
use crate::storage::{Storage, write_atomically};
use crate::trie::{self, Trie, UNIT_SIZE};

/// 辞書形式のバージョン。形式を変えたら上げる。0 は「まだ固まっていない」の意味。
pub const DICT_VERSION: u16 = 0;

const ENTRY_SIZE: usize = 16;

const TAG_META: [u8; 4] = *b"META";
const TAG_TRIE: [u8; 4] = *b"TRIE";
const TAG_GROUPS: [u8; 4] = *b"GRUP";
const TAG_ENTRIES: [u8; 4] = *b"ENTR";
const TAG_STRINGS: [u8; 4] = *b"STRS";

/// 辞書に入れる1語(書き込み用)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 表記(例: `今日`)
    pub surface: String,
    pub left_id: u16,
    pub right_id: u16,
    pub cost: i16,
    /// 出典の番号
    pub source: u8,
    /// 語義の番号。0 は未指定
    pub sense: u16,
}

impl Entry {
    /// 出典 0・語義未指定のエントリを作る。
    pub fn new(surface: &str, left_id: u16, right_id: u16, cost: i16) -> Entry {
        Entry {
            surface: surface.to_string(),
            left_id,
            right_id,
            cost,
            source: 0,
            sense: 0,
        }
    }
}

/// 辞書から読み出した1語。表記は辞書のバイト列を借りている。
///
/// `EntryRef<'a>` の `'a` は、借りている辞書([`Dictionary`])が生きている間だけ使える、という印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryRef<'a> {
    pub surface: &'a str,
    pub left_id: u16,
    pub right_id: u16,
    pub cost: i16,
    pub source: u8,
    pub sense: u16,
}

/// 辞書を作る。
pub struct DictionaryBuilder {
    pos_system_id: u64,
    meta_json: String,
    items: Vec<(Vec<u8>, Entry)>,
}

impl DictionaryBuilder {
    /// `pos_system_id` は品詞体系の ID。組み合わせて使う連接表と同じ値にする。
    pub fn new(pos_system_id: u64) -> DictionaryBuilder {
        DictionaryBuilder {
            pos_system_id,
            meta_json: "{}".to_string(),
            items: Vec::new(),
        }
    }

    /// `META` セクションに入れる JSON を決める。
    pub fn set_meta_json(&mut self, json: String) {
        self.meta_json = json;
    }

    /// 1語足す。読みに使えない文字があるなどのときはエラー。
    pub fn add(&mut self, reading: &str, entry: Entry) -> Result<(), DictError> {
        if reading.is_empty() {
            return Err(DictError::format("読みが空です"));
        }
        let codes = kana::encode(reading).map_err(|c| {
            DictError::format(format!("読み「{reading}」に使えない文字「{c}」があります"))
        })?;
        if entry.surface.is_empty() || entry.surface.len() > u16::MAX as usize {
            return Err(DictError::format(format!(
                "読み「{reading}」の表記が空か、長すぎます"
            )));
        }
        self.items.push((codes, entry));
        Ok(())
    }

    /// これまでに足した語の数。
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// まだ1語も足していないか。
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// 辞書のバイト列を作る。
    // `mut self` は「self を受け取り(所有権ごと)、中で書き換える」。呼んだあと builder は使えなくなる
    pub fn build(mut self) -> Result<Vec<u8>, DictError> {
        // 読み → コスト → 表記 → ID の順に並べる。同じ入力からは必ず同じファイルができるようにするため
        self.items.sort_by(|(ra, a), (rb, b)| {
            ra.cmp(rb)
                .then(a.cost.cmp(&b.cost))
                .then_with(|| a.surface.cmp(&b.surface))
                .then(a.left_id.cmp(&b.left_id))
                .then(a.right_id.cmp(&b.right_id))
                .then(a.source.cmp(&b.source))
                .then(a.sense.cmp(&b.sense))
        });
        if self.items.len() > u32::MAX as usize {
            return Err(DictError::format("エントリが多すぎます"));
        }

        let mut keys: Vec<(Vec<u8>, u32)> = Vec::new();
        let mut group_starts: Vec<u8> = Vec::new();
        let mut entries: Vec<u8> = Vec::with_capacity(self.items.len() * ENTRY_SIZE);
        let mut strings: Vec<u8> = Vec::new();
        // 同じ表記は1回だけ入れる。表記 → STRS の中の位置
        let mut string_offsets: HashMap<&str, u32> = HashMap::new();

        for (index, (reading, entry)) in self.items.iter().enumerate() {
            // 前のエントリと読みが違えば、新しいグループを始める。
            // `map(|(k, _)| k)` で、最後の組のキーだけを取り出して比べる
            if keys.last().map(|(k, _)| k) != Some(reading) {
                let group = keys.len() as u32;
                keys.push((reading.clone(), group));
                group_starts.extend_from_slice(&(index as u32).to_le_bytes());
            }

            let offset = match string_offsets.get(entry.surface.as_str()) {
                Some(&offset) => offset,
                None => {
                    let offset = u32::try_from(strings.len())
                        .map_err(|_| DictError::format("表記の合計が大きすぎます"))?;
                    strings.extend_from_slice(entry.surface.as_bytes());
                    string_offsets.insert(&entry.surface, offset);
                    offset
                }
            };

            entries.extend_from_slice(&entry.left_id.to_le_bytes());
            entries.extend_from_slice(&entry.right_id.to_le_bytes());
            entries.extend_from_slice(&entry.cost.to_le_bytes());
            entries.push(entry.source);
            entries.push(0); // フラグ(予約)
            entries.extend_from_slice(&offset.to_le_bytes());
            entries.extend_from_slice(&(entry.surface.len() as u16).to_le_bytes());
            entries.extend_from_slice(&entry.sense.to_le_bytes());
        }
        group_starts.extend_from_slice(&(self.items.len() as u32).to_le_bytes());

        let trie = trie::build(&keys).map_err(|err| DictError::format(err.to_string()))?;

        let mut writer = ContainerWriter::new(KIND_DICT, DICT_VERSION, self.pos_system_id);
        writer.add_section(TAG_META, self.meta_json.clone().into_bytes());
        writer.add_section(TAG_TRIE, trie);
        writer.add_section(TAG_GROUPS, group_starts);
        writer.add_section(TAG_ENTRIES, entries);
        writer.add_section(TAG_STRINGS, strings);
        Ok(writer.to_bytes())
    }

    /// 辞書を作ってファイルに書く。
    ///
    /// いったん `<path>.tmp` に書いてから名前を変えるので、途中で失敗しても元のファイルは壊れない。
    /// また、使用中の辞書ファイルの中身が書き換わることもない([`Dictionary::open`] の安全性の前提)。
    pub fn write_to(self, path: &Path) -> Result<(), DictError> {
        let bytes = self.build()?;
        write_atomically(path, &bytes)
    }
}

/// 読み込んだ辞書。
pub struct Dictionary {
    storage: Storage,
    pos_system_id: u64,
    meta: Range<usize>,
    trie: Range<usize>,
    groups: Range<usize>,
    entries: Range<usize>,
    strings: Range<usize>,
}

impl Dictionary {
    /// [`Dictionary::open`] で mmap した、ファイルの中身。メモリに固定するために使う。バイト列から作ったときは `None`。
    pub fn mapped_bytes(&self) -> Option<&[u8]> {
        self.storage.mapped()
    }

    /// 辞書ファイルを mmap で開く。中身は開くときにひととおり検査する。
    ///
    /// 前提: 開いている間、ほかのプロセスがこのファイルの中身を書き換えたり切り詰めたりしないこと
    /// (unsafe の理由は `storage.rs` の SAFETY コメントを参照)。
    pub fn open(path: &Path) -> Result<Dictionary, DictError> {
        Dictionary::from_storage(Storage::map(path)?, true)
    }

    /// [`Dictionary::open`] から、全部の語の表記の検査を省いたもの。サーバーが、配った辞書を読むときに使う。
    /// 検査は、ファイルのほぼ全体を読むので、起動直後で OS のキャッシュにないと、数秒から数十秒かかる。
    /// 省いても、語は読むたびに範囲と UTF-8 を確かめるので、壊れた語は出ないだけで、落ちない。
    pub fn open_without_surface_check(path: &Path) -> Result<Dictionary, DictError> {
        Dictionary::from_storage(Storage::map(path)?, false)
    }

    /// メモリ上のバイト列から読み込む。
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Dictionary, DictError> {
        Dictionary::from_storage(Storage::Owned(bytes), true)
    }

    fn from_storage(storage: Storage, surfaces: bool) -> Result<Dictionary, DictError> {
        let bytes = storage.bytes();
        let header = ContainerHeader::parse(bytes)?;
        header.expect(KIND_DICT, DICT_VERSION)?;

        let meta = header.require(TAG_META)?;
        let trie = header.require(TAG_TRIE)?;
        let groups = header.require(TAG_GROUPS)?;
        let entries = header.require(TAG_ENTRIES)?;
        let strings = header.require(TAG_STRINGS)?;

        if std::str::from_utf8(&bytes[meta.clone()]).is_err() {
            return Err(DictError::format("META が UTF-8 ではありません"));
        }
        if trie.len() < UNIT_SIZE || trie.len() % UNIT_SIZE != 0 {
            return Err(DictError::format("TRIE の長さが正しくありません"));
        }
        if entries.len() % ENTRY_SIZE != 0 {
            return Err(DictError::format("ENTR の長さが正しくありません"));
        }
        let entry_count = entries.len() / ENTRY_SIZE;
        check_groups(&bytes[groups.clone()], entry_count)?;
        if surfaces {
            check_surfaces(&bytes[entries.clone()], &bytes[strings.clone()])?;
        }

        let pos_system_id = header.pos_system_id;
        Ok(Dictionary {
            storage,
            pos_system_id,
            meta,
            trie,
            groups,
            entries,
            strings,
        })
    }

    fn bytes(&self) -> &[u8] {
        self.storage.bytes()
    }

    /// 品詞体系の ID。
    pub fn pos_system_id(&self) -> u64 {
        self.pos_system_id
    }

    /// 辞書パックの情報(JSON)。
    pub fn meta_json(&self) -> &str {
        // 開くときに UTF-8 か確かめてあるので、失敗しない
        std::str::from_utf8(&self.bytes()[self.meta.clone()]).unwrap_or("")
    }

    /// 読みのトライ。値はグループ番号で、[`Dictionary::entries`] に渡すとその読みの語が得られる。
    // 戻り値の `Trie<'_>` の `'_` は「self から借りている」という意味(書かなくても同じだが、目印に書いている)
    pub fn trie(&self) -> Trie<'_> {
        Trie::from_bytes(&self.bytes()[self.trie.clone()])
    }

    /// 読みの種類の数。
    pub fn group_count(&self) -> usize {
        self.groups.len() / 4 - 1
    }

    /// 語の数。
    pub fn entry_count(&self) -> usize {
        self.entries.len() / ENTRY_SIZE
    }

    /// グループ(同じ読みの語の集まり)の語を、コストの小さい順に返す。
    pub fn entries(&self, group: u32) -> impl Iterator<Item = EntryRef<'_>> {
        let groups = &self.bytes()[self.groups.clone()];
        let start = u32_at(groups, group as usize * 4).unwrap_or(0) as usize;
        let end = u32_at(groups, (group as usize + 1) * 4).unwrap_or(0) as usize;
        // `move` は、クロージャの中で使う変数(ここでは self)をクロージャに持たせる指定
        (start..end).filter_map(move |index| self.entry_at(index))
    }

    fn entry_at(&self, index: usize) -> Option<EntryRef<'_>> {
        let entries = &self.bytes()[self.entries.clone()];
        let strings = &self.bytes()[self.strings.clone()];
        let at = index.checked_mul(ENTRY_SIZE)?;
        let offset = u32_at(entries, at + 8)? as usize;
        let len = u16_at(entries, at + 12)? as usize;
        let surface = std::str::from_utf8(strings.get(offset..offset + len)?).ok()?;
        Some(EntryRef {
            surface,
            left_id: u16_at(entries, at)?,
            right_id: u16_at(entries, at + 2)?,
            cost: i16_at(entries, at + 4)?,
            source: *entries.get(at + 6)?,
            sense: u16_at(entries, at + 14)?,
        })
    }

    /// `reading` で始まる、それより長い読みのうち、いちばん短いもの。戻り値は、(残りの読み, グループ番号)。
    /// 調べる量に上限があるので、ずっと先にしかないときは見つからない。
    pub fn shortest_completion(&self, reading: &str) -> Option<(String, u32)> {
        let codes = kana::encode(reading).ok()?;
        let (rest, group) = self.trie().shortest_completion(&codes)?;
        Some((kana::decode(&rest)?, group))
    }

    /// 読みにぴったり一致する語を返す。読みに使えない文字があれば空。
    pub fn lookup(&self, reading: &str) -> Vec<EntryRef<'_>> {
        // `let Ok(x) = ... else { ... }` で、Err のときは空の Vec を返して終わる
        let Ok(codes) = kana::encode(reading) else {
            return Vec::new();
        };
        match self.trie().exact(&codes) {
            Some(group) => self.entries(group).collect(),
            None => Vec::new(),
        }
    }
}

/// GRUP が「0 から始まり、減らずに、最後がエントリの総数」になっているか。
fn check_groups(groups: &[u8], entry_count: usize) -> Result<(), DictError> {
    let bad = || DictError::format("GRUP の中身が正しくありません");
    if groups.len() < 4 || !groups.len().is_multiple_of(4) {
        return Err(bad());
    }
    let mut previous = 0u32;
    // `as_chunks::<4>()` は4バイトずつに区切った配列を順に返す(端数は、上で長さを確かめてあるので、ない)
    for (i, raw) in groups.as_chunks::<4>().0.iter().enumerate() {
        let start = u32::from_le_bytes(*raw);
        if (i == 0 && start != 0) || start < previous {
            return Err(bad());
        }
        previous = start;
    }
    if previous as usize != entry_count {
        return Err(bad());
    }
    Ok(())
}

/// すべてのエントリの表記が STRS の範囲に収まり、UTF-8 として正しいか。
fn check_surfaces(entries: &[u8], strings: &[u8]) -> Result<(), DictError> {
    for (i, entry) in entries.as_chunks::<ENTRY_SIZE>().0.iter().enumerate() {
        let offset = u32_at(entry, 8).unwrap_or(u32::MAX) as usize;
        let len = u16_at(entry, 12).unwrap_or(0) as usize;
        let ok = strings
            .get(offset..offset.saturating_add(len))
            .is_some_and(|s| std::str::from_utf8(s).is_ok());
        if !ok {
            return Err(DictError::format(format!(
                "{i} 番目のエントリの表記が壊れています"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut builder = DictionaryBuilder::new(42);
        builder.set_meta_json(r#"{"name":"test"}"#.to_string());
        let words = [
            ("きょう", "京", 1, 1, 5000),
            ("きょう", "今日", 2, 2, 3000),
            ("き", "木", 3, 3, 4000),
            ("きょうと", "京都", 4, 4, 3500),
            ("は", "は", 5, 5, 100),
            ("はし", "橋", 6, 6, 4000),
            ("はし", "箸", 6, 6, 4100),
            ("かわ", "川", 7, 7, 4000),
            ("かわ", "京", 1, 1, 9000), // 表記「京」の使い回し
        ];
        for (reading, surface, left, right, cost) in words {
            builder
                .add(reading, Entry::new(surface, left, right, cost))
                .unwrap();
        }
        builder.build().unwrap()
    }

    fn surfaces(entries: &[EntryRef<'_>]) -> Vec<String> {
        entries.iter().map(|e| e.surface.to_string()).collect()
    }

    #[test]
    fn lookup_sorted_by_cost() {
        let dict = Dictionary::from_bytes(sample()).unwrap();
        assert_eq!(dict.pos_system_id(), 42);
        assert_eq!(dict.meta_json(), r#"{"name":"test"}"#);
        assert_eq!(dict.entry_count(), 9);
        assert_eq!(dict.group_count(), 6);

        let kyou = dict.lookup("きょう");
        assert_eq!(surfaces(&kyou), vec!["今日", "京"]);
        assert_eq!(kyou[0].left_id, 2);
        assert_eq!(kyou[0].cost, 3000);
        assert_eq!(surfaces(&dict.lookup("はし")), vec!["橋", "箸"]);
        assert_eq!(surfaces(&dict.lookup("かわ")), vec!["川", "京"]);
        assert!(dict.lookup("きょ").is_empty());
        assert!(dict.lookup("ない").is_empty());
        assert!(dict.lookup("カナ").is_empty());
    }

    #[test]
    fn common_prefix_through_trie() {
        let dict = Dictionary::from_bytes(sample()).unwrap();
        let codes = kana::encode("きょうとは").unwrap();
        let found: Vec<(usize, Vec<String>)> = dict
            .trie()
            .common_prefix(&codes)
            .into_iter()
            .map(|(len, group)| {
                (
                    len,
                    dict.entries(group).map(|e| e.surface.to_string()).collect(),
                )
            })
            .collect();
        assert_eq!(
            found,
            vec![
                (1, vec!["木".to_string()]),
                (3, vec!["今日".to_string(), "京".to_string()]),
                (4, vec!["京都".to_string()]),
            ]
        );
    }

    #[test]
    fn same_input_gives_same_bytes() {
        assert_eq!(sample(), sample());
    }

    #[test]
    fn empty_dictionary() {
        let bytes = DictionaryBuilder::new(0).build().unwrap();
        let dict = Dictionary::from_bytes(bytes).unwrap();
        assert_eq!(dict.entry_count(), 0);
        assert!(dict.lookup("き").is_empty());
    }

    #[test]
    fn rejects_bad_words() {
        let mut builder = DictionaryBuilder::new(0);
        assert!(builder.add("", Entry::new("x", 0, 0, 0)).is_err());
        assert!(builder.add("キョウ", Entry::new("今日", 0, 0, 0)).is_err());
        assert!(builder.add("きょう", Entry::new("", 0, 0, 0)).is_err());
        assert!(builder.is_empty());
    }

    #[test]
    fn broken_bytes_never_panic() {
        let bytes = sample();
        // どこで切れても、パニックせずにエラーになる
        for len in 0..bytes.len() {
            assert!(Dictionary::from_bytes(bytes[..len].to_vec()).is_err());
        }
        // 1バイトずつ壊しても、パニックしない(開けた場合は引いてみる)
        for i in 0..bytes.len() {
            let mut broken = bytes.clone();
            broken[i] ^= 0xFF;
            if let Ok(dict) = Dictionary::from_bytes(broken) {
                for reading in ["き", "きょう", "きょうと", "はし", "かわ", "は"] {
                    let _ = dict.lookup(reading);
                }
            }
        }
    }

    #[test]
    fn open_with_mmap() {
        let dir = std::env::temp_dir().join(format!("kinamoci-dict-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.kmdic");

        let mut builder = DictionaryBuilder::new(7);
        builder.add("もち", Entry::new("餅", 1, 1, 3000)).unwrap();
        builder
            .add("きなこ", Entry::new("きな粉", 1, 1, 3000))
            .unwrap();
        builder.write_to(&path).unwrap();

        // ブロック `{ ... }` の終わりで dict が捨てられ、mmap が解除される。
        // Windows では割り当て中のファイルを消せないので、消す前に解除しておく
        {
            let dict = Dictionary::open(&path).unwrap();
            assert_eq!(dict.pos_system_id(), 7);
            assert_eq!(surfaces(&dict.lookup("もち")), vec!["餅"]);
            assert_eq!(surfaces(&dict.lookup("きなこ")), vec!["きな粉"]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_words_are_skipped_without_the_surface_check() {
        let mut builder = DictionaryBuilder::new(7);
        builder.add("もち", Entry::new("餅", 1, 1, 3000)).unwrap();
        builder.add("もち", Entry::new("持ち", 1, 1, 4000)).unwrap();
        let mut bytes = builder.build().unwrap();
        let entries = ContainerHeader::parse(&bytes)
            .unwrap()
            .require(TAG_ENTRIES)
            .unwrap();
        // 先頭の語の、表記の位置を壊す
        bytes[entries.start + 8..entries.start + 12].copy_from_slice(&u32::MAX.to_le_bytes());

        let dir = std::env::temp_dir().join(format!("kinamoci-dict-lazy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("broken.kmdic");
        std::fs::write(&path, &bytes).unwrap();
        assert!(Dictionary::open(&path).is_err());
        {
            let dict = Dictionary::open_without_surface_check(&path).unwrap();
            assert_eq!(surfaces(&dict.lookup("もち")), vec!["持ち"]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_other_kinds_and_versions() {
        let other = ContainerWriter::new(*b"CONN", DICT_VERSION, 0).to_bytes();
        assert!(Dictionary::from_bytes(other).is_err());
        let newer = ContainerWriter::new(KIND_DICT, DICT_VERSION + 1, 0).to_bytes();
        assert!(Dictionary::from_bytes(newer).is_err());
    }
}

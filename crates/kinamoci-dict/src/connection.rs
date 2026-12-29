//! 連接表(`.kmcon`)の書き込みと読み込み。
//!
//! 連接コストは「前の語の右文脈 ID」と「次の語の左文脈 ID」の組で決まる(小さいほどつながりやすい)。
//! 形式の詳しい説明は `docs/dev/format.md` にある。
//!
//! # セクション
//! | タグ | 中身 |
//! |---|---|
//! | `META` | 出典などの情報(UTF-8 の JSON) |
//! | `DIMS` | 行の数(右文脈 ID の数)と列の数(左文脈 ID の数)。どちらも `u32` |
//! | `COST` | コスト(`i16`)を行ごとに並べたもの。`[右文脈 ID][左文脈 ID]` |
//! | `POSN` | 文脈 ID ごとの品詞の名前(UTF-8、改行区切り、ID の順)。なくてもよい |

use std::ops::Range;
use std::path::Path;

use crate::bytes::{i16_at, u32_at};
use crate::container::{ContainerHeader, ContainerWriter, KIND_CONN};
use crate::error::DictError;
use crate::storage::{Storage, write_atomically};

/// 連接表の形式のバージョン。0 は「まだ固まっていない」の意味。
pub const CONN_VERSION: u16 = 0;

/// 表の外の ID の組に返すコスト(つながらない扱い)。
pub const INVALID_COST: i16 = i16::MAX;

const TAG_META: [u8; 4] = *b"META";
const TAG_DIMS: [u8; 4] = *b"DIMS";
const TAG_COST: [u8; 4] = *b"COST";
const TAG_POS_NAMES: [u8; 4] = *b"POSN";

/// 品詞の名前の一覧から、品詞体系の ID を作る(FNV-1a 64bit)。
///
/// 辞書と連接表に同じ値を入れておき、組み合わせが正しいかを確かめるのに使う。
/// 同じ品詞の一覧からは必ず同じ値になる。コストを変えても、品詞の一覧が同じなら値は変わらない。
pub fn pos_system_id(pos_names: &[String]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for name in pos_names {
        // 名前の区切りに改行を入れる(「ab」「c」と「a」「bc」を区別するため)
        for &byte in name.as_bytes().iter().chain(b"\n") {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(PRIME);
        }
    }
    hash
}

/// 連接表を作る。
pub struct ConnectionBuilder {
    rows: usize,
    cols: usize,
    costs: Vec<i16>,
    pos_names: Vec<String>,
    pos_system_id: u64,
    meta_json: String,
}

impl ConnectionBuilder {
    /// `rows` は右文脈 ID の数、`cols` は左文脈 ID の数。コストはすべて 0 で始まる。
    pub fn new(rows: usize, cols: usize, pos_system_id: u64) -> ConnectionBuilder {
        ConnectionBuilder {
            rows,
            cols,
            costs: vec![0; rows * cols],
            pos_names: Vec::new(),
            pos_system_id,
            meta_json: "{}".to_string(),
        }
    }

    /// 手書き用のテキスト形式から連接表を作る(テスト用の小さな表のため)。
    ///
    /// 1行に1つ、タブ区切りで書く。空の行と `#` で始まる行は読み飛ばす。
    ///
    /// ```text
    /// pos      0  BOS/EOS,*,*,*,*,*,*   品詞の名前(ID は 0 から順に)
    /// default  4000                     書いていない組のコスト
    /// cost     1-4  7  100              前の語の右 ID・次の語の左 ID・コスト
    /// ```
    ///
    /// `cost` の ID は `1-4`(範囲)や `1,3`(並べる)でも書ける。同じ組を2回書いたら、後の行が勝つ。
    /// 品詞体系の ID は、品詞の名前から [`pos_system_id`] で作る。
    pub fn from_text(text: &str) -> Result<ConnectionBuilder, DictError> {
        let mut names = Vec::new();
        let mut default = 0;
        // (行番号, 右 ID の一覧, 左 ID の一覧, コスト)。品詞の数がわかってから表に入れる
        let mut costs = Vec::new();

        for (index, line) in text.lines().enumerate() {
            let line_no = index + 1;
            let bad = |what: &str| DictError::format(format!("{line_no} 行目: {what}"));
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            // スライスのパターンで、列の数と中身を同時に調べる
            match fields.as_slice() {
                ["pos", id, name] => {
                    if id.parse::<usize>().ok() != Some(names.len()) {
                        return Err(bad("pos の ID が 0 から順に並んでいません"));
                    }
                    names.push(name.to_string());
                }
                ["default", cost] => {
                    default = cost
                        .parse()
                        .map_err(|_| bad("コストが i16 ではありません"))?;
                }
                ["cost", right, left, cost] => {
                    let right = parse_ids(right).ok_or_else(|| bad("右 ID が読めません"))?;
                    let left = parse_ids(left).ok_or_else(|| bad("左 ID が読めません"))?;
                    let cost: i16 = cost
                        .parse()
                        .map_err(|_| bad("コストが i16 ではありません"))?;
                    costs.push((line_no, right, left, cost));
                }
                _ => return Err(bad("pos・default・cost のどれかの形で書いてください")),
            }
        }

        let size = names.len();
        let mut builder = ConnectionBuilder::new(size, size, pos_system_id(&names));
        builder.costs.fill(default);
        for (line_no, rights, lefts, cost) in costs {
            for &right in &rights {
                for &left in &lefts {
                    builder
                        .set(right, left, cost)
                        .map_err(|e| DictError::format(format!("{line_no} 行目: {e}")))?;
                }
            }
        }
        builder.set_pos_names(names);
        Ok(builder)
    }

    /// 前の語の右文脈 ID `right_id` と、次の語の左文脈 ID `left_id` の組のコストを決める。
    pub fn set(&mut self, right_id: usize, left_id: usize, cost: i16) -> Result<(), DictError> {
        if right_id >= self.rows || left_id >= self.cols {
            return Err(DictError::format(format!(
                "ID の組 ({right_id}, {left_id}) が表の外です"
            )));
        }
        self.costs[right_id * self.cols + left_id] = cost;
        Ok(())
    }

    /// 品詞の名前の一覧(ID の順)を決める。
    pub fn set_pos_names(&mut self, names: Vec<String>) {
        self.pos_names = names;
    }

    /// `META` セクションに入れる JSON を決める。
    pub fn set_meta_json(&mut self, json: String) {
        self.meta_json = json;
    }

    /// 連接表のバイト列を作る。
    pub fn build(&self) -> Result<Vec<u8>, DictError> {
        let rows = u32::try_from(self.rows).map_err(|_| DictError::format("行が多すぎます"))?;
        let cols = u32::try_from(self.cols).map_err(|_| DictError::format("列が多すぎます"))?;
        if self.pos_names.iter().any(|name| name.contains('\n')) {
            return Err(DictError::format("品詞の名前に改行は使えません"));
        }

        let mut dims = Vec::new();
        dims.extend_from_slice(&rows.to_le_bytes());
        dims.extend_from_slice(&cols.to_le_bytes());

        let mut costs = Vec::with_capacity(self.costs.len() * 2);
        for cost in &self.costs {
            costs.extend_from_slice(&cost.to_le_bytes());
        }

        let mut writer = ContainerWriter::new(KIND_CONN, CONN_VERSION, self.pos_system_id);
        writer.add_section(TAG_META, self.meta_json.clone().into_bytes());
        writer.add_section(TAG_DIMS, dims);
        writer.add_section(TAG_COST, costs);
        if !self.pos_names.is_empty() {
            writer.add_section(TAG_POS_NAMES, self.pos_names.join("\n").into_bytes());
        }
        Ok(writer.to_bytes())
    }

    /// 連接表を作ってファイルに書く(一時ファイルに書いてから名前を変える)。
    pub fn write_to(&self, path: &Path) -> Result<(), DictError> {
        write_atomically(path, &self.build()?)
    }
}

/// `1-4,7` のような ID の書き方を、ID の一覧にする。読めなければ `None`。
/// ID は `u16` に入る数だけ。大きすぎる範囲は、一覧を作る前に断る(メモリを使い切らないように)。
fn parse_ids(text: &str) -> Option<Vec<usize>> {
    let mut ids = Vec::new();
    for part in text.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (from, to): (u16, u16) = (from.parse().ok()?, to.parse().ok()?);
        if from > to {
            return None;
        }
        // `a..=b` は b を含む範囲
        ids.extend((from..=to).map(usize::from));
        // 同じ範囲を何度も並べたもの
        if ids.len() > usize::from(u16::MAX) + 1 {
            return None;
        }
    }
    Some(ids)
}

/// 読み込んだ連接表。
pub struct Connection {
    storage: Storage,
    pos_system_id: u64,
    rows: usize,
    cols: usize,
    meta: Range<usize>,
    costs: Range<usize>,
    /// 品詞の名前ごとの、ファイルの中の範囲(ID の順)
    pos_names: Vec<Range<usize>>,
}

impl Connection {
    /// [`Connection::open`] で mmap した、ファイルの中身。メモリに固定するために使う。バイト列から作ったときは `None`。
    pub fn mapped_bytes(&self) -> Option<&[u8]> {
        self.storage.mapped()
    }

    /// 連接表ファイルを mmap で開く。前提は [`crate::Dictionary::open`] と同じ。
    pub fn open(path: &Path) -> Result<Connection, DictError> {
        Connection::from_storage(Storage::map(path)?)
    }

    /// メモリ上のバイト列から読み込む。
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Connection, DictError> {
        Connection::from_storage(Storage::Owned(bytes))
    }

    fn from_storage(storage: Storage) -> Result<Connection, DictError> {
        let bytes = storage.bytes();
        let header = ContainerHeader::parse(bytes)?;
        header.expect(KIND_CONN, CONN_VERSION)?;

        let meta = header.require(TAG_META)?;
        let dims = header.require(TAG_DIMS)?;
        let costs = header.require(TAG_COST)?;

        if std::str::from_utf8(&bytes[meta.clone()]).is_err() {
            return Err(DictError::format("META が UTF-8 ではありません"));
        }
        let bad_dims = || DictError::format("DIMS の中身が正しくありません");
        let rows = u32_at(&bytes[dims.clone()], 0).ok_or_else(bad_dims)? as usize;
        let cols = u32_at(&bytes[dims.clone()], 4).ok_or_else(bad_dims)? as usize;
        let expected = rows
            .checked_mul(cols)
            .and_then(|n| n.checked_mul(2))
            .ok_or_else(bad_dims)?;
        if costs.len() != expected {
            return Err(DictError::format("COST の長さが DIMS と合いません"));
        }

        // 品詞の名前は、改行の位置を探して ID ごとの範囲にしておく
        let mut pos_names = Vec::new();
        if let Some(names) = header.section(TAG_POS_NAMES) {
            if std::str::from_utf8(&bytes[names.clone()]).is_err() {
                return Err(DictError::format("POSN が UTF-8 ではありません"));
            }
            let mut start = names.start;
            for (i, &byte) in bytes[names.clone()].iter().enumerate() {
                if byte == b'\n' {
                    pos_names.push(start..names.start + i);
                    start = names.start + i + 1;
                }
            }
            pos_names.push(start..names.end);
        }

        let pos_system_id = header.pos_system_id;
        Ok(Connection {
            storage,
            pos_system_id,
            rows,
            cols,
            meta,
            costs,
            pos_names,
        })
    }

    fn bytes(&self) -> &[u8] {
        self.storage.bytes()
    }

    /// 前の語の右文脈 ID と、次の語の左文脈 ID の組のコスト。表の外なら [`INVALID_COST`]。
    pub fn cost(&self, right_id: u16, left_id: u16) -> i16 {
        let (right, left) = (right_id as usize, left_id as usize);
        if right >= self.rows || left >= self.cols {
            return INVALID_COST;
        }
        let at = self.costs.start + (right * self.cols + left) * 2;
        i16_at(self.bytes(), at).unwrap_or(INVALID_COST)
    }

    /// 行の数(右文脈 ID の数)。
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// 列の数(左文脈 ID の数)。
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// 品詞体系の ID。
    pub fn pos_system_id(&self) -> u64 {
        self.pos_system_id
    }

    /// 出典などの情報(JSON)。
    pub fn meta_json(&self) -> &str {
        std::str::from_utf8(&self.bytes()[self.meta.clone()]).unwrap_or("")
    }

    /// 文脈 ID の品詞の名前。`POSN` がないか、ID が範囲外なら `None`。
    pub fn pos_name(&self, id: u16) -> Option<&str> {
        let range = self.pos_names.get(id as usize)?.clone();
        std::str::from_utf8(&self.bytes()[range]).ok()
    }

    /// 品詞の名前の数。
    pub fn pos_name_count(&self) -> usize {
        self.pos_names.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["BOS/EOS", "名詞", "助詞"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    fn sample() -> Vec<u8> {
        let names = names();
        let mut builder = ConnectionBuilder::new(3, 3, pos_system_id(&names));
        for r in 0..3 {
            for l in 0..3 {
                builder.set(r, l, (r * 10 + l) as i16).unwrap();
            }
        }
        builder.set(1, 2, -5).unwrap();
        builder.set_pos_names(names);
        builder.set_meta_json(r#"{"name":"test"}"#.to_string());
        builder.build().unwrap()
    }

    #[test]
    fn round_trip() {
        let conn = Connection::from_bytes(sample()).unwrap();
        assert_eq!((conn.rows(), conn.cols()), (3, 3));
        assert_eq!(conn.cost(0, 0), 0);
        assert_eq!(conn.cost(2, 1), 21);
        assert_eq!(conn.cost(1, 2), -5);
        assert_eq!(conn.cost(3, 0), INVALID_COST);
        assert_eq!(conn.cost(0, 3), INVALID_COST);
        assert_eq!(conn.pos_name(1), Some("名詞"));
        assert_eq!(conn.pos_name(3), None);
        assert_eq!(conn.pos_name_count(), 3);
        assert_eq!(conn.pos_system_id(), pos_system_id(&names()));
        assert_eq!(conn.meta_json(), r#"{"name":"test"}"#);
    }

    #[test]
    fn pos_system_id_depends_on_names() {
        let a = pos_system_id(&["ab".to_string(), "c".to_string()]);
        let b = pos_system_id(&["a".to_string(), "bc".to_string()]);
        assert_ne!(a, b);
        assert_eq!(a, pos_system_id(&["ab".to_string(), "c".to_string()]));
    }

    #[test]
    fn from_text() {
        let text = "# 注釈\n\
                    pos\t0\tBOS/EOS\n\
                    pos\t1\t名詞\n\
                    pos\t2\t助詞\n\
                    default\t4000\n\
                    cost\t0\t1-2\t100\n\
                    cost\t1\t0,2\t50\n\
                    cost\t1\t2\t10\n";
        let conn =
            Connection::from_bytes(ConnectionBuilder::from_text(text).unwrap().build().unwrap())
                .unwrap();
        assert_eq!((conn.rows(), conn.cols()), (3, 3));
        assert_eq!(conn.cost(0, 0), 4000);
        assert_eq!(conn.cost(0, 1), 100);
        assert_eq!(conn.cost(0, 2), 100);
        assert_eq!(conn.cost(1, 0), 50);
        // 後の行が勝つ
        assert_eq!(conn.cost(1, 2), 10);
        assert_eq!(conn.cost(2, 2), 4000);
        assert_eq!(conn.pos_name(2), Some("助詞"));
        let names: Vec<String> = ["BOS/EOS", "名詞", "助詞"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(conn.pos_system_id(), pos_system_id(&names));
    }

    #[test]
    fn from_text_rejects_bad_lines() {
        assert!(ConnectionBuilder::from_text("pos\t1\t名詞\n").is_err());
        assert!(ConnectionBuilder::from_text("pos\t0\tA\ncost\t0\t1\t5\n").is_err());
        assert!(ConnectionBuilder::from_text("pos\t0\tA\ncost\t0\t0\tx\n").is_err());
        assert!(ConnectionBuilder::from_text("pos\t0\tA\ncost\t0-x\t0\t1\n").is_err());
        assert!(ConnectionBuilder::from_text("what\n").is_err());
        // 大きすぎる範囲は、一覧を作らずに断る
        for ids in ["0-18446744073709551615", "0-4294967295", "0-65535,0-65535"] {
            let text = format!("pos\t0\tA\ncost\t{ids}\t0\t1\n");
            assert!(ConnectionBuilder::from_text(&text).is_err(), "{ids}");
        }
    }

    #[test]
    fn rejects_out_of_range_set() {
        let mut builder = ConnectionBuilder::new(2, 2, 0);
        assert!(builder.set(2, 0, 1).is_err());
        assert!(builder.set(0, 2, 1).is_err());
    }

    #[test]
    fn broken_bytes_never_panic() {
        let bytes = sample();
        for len in 0..bytes.len() {
            let _ = Connection::from_bytes(bytes[..len].to_vec());
        }
        for i in 0..bytes.len() {
            let mut broken = bytes.clone();
            broken[i] ^= 0xFF;
            if let Ok(conn) = Connection::from_bytes(broken) {
                for r in 0..4 {
                    for l in 0..4 {
                        let _ = conn.cost(r, l);
                    }
                    let _ = conn.pos_name(r);
                }
            }
        }
    }
}

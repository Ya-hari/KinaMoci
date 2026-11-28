//! KinaMoci のファイルに共通する入れ物(コンテナ)。
//!
//! 辞書(`.kmdic`)も連接表(`.kmcon`)も、同じ形のヘッダーと「セクション」の並びでできている。
//! セクションは4文字の名前(タグ)が付いたバイト列。知らないタグのセクションは読み飛ばすので、
//! あとからセクションを足しても、古いプログラムで読める。
//!
//! # ヘッダー(32バイト、リトルエンディアン)
//! | 位置 | 大きさ | 内容 |
//! |---|---|---|
//! | 0 | 8 | マジック `KINAMOCI` |
//! | 8 | 4 | 種類(`DICT`・`CONN` など) |
//! | 12 | 2 | 形式のバージョン(種類ごと) |
//! | 14 | 2 | 予約(0) |
//! | 16 | 8 | 品詞体系の ID(辞書と連接表の組み合わせが正しいかを確かめる) |
//! | 24 | 4 | セクションの数 |
//! | 28 | 4 | 予約(0) |
//!
//! ヘッダーのあとに、セクションの一覧(1つ24バイト: タグ4 + 予約4 + 位置8 + 長さ8)が続く。
//! セクションの中身は、それぞれ8バイト境界から始まる。

use std::ops::Range;

use crate::bytes::{u16_at, u32_at, u64_at};
use crate::error::DictError;

/// ファイルの先頭の8バイト。
pub const MAGIC: [u8; 8] = *b"KINAMOCI";

/// 辞書の種類。
pub const KIND_DICT: [u8; 4] = *b"DICT";
/// 連接表の種類。
pub const KIND_CONN: [u8; 4] = *b"CONN";

const HEADER_SIZE: usize = 32;
const SECTION_ENTRY_SIZE: usize = 24;
const ALIGN: usize = 8;

/// コンテナを書き出す。
pub struct ContainerWriter {
    kind: [u8; 4],
    version: u16,
    pos_system_id: u64,
    sections: Vec<([u8; 4], Vec<u8>)>,
}

impl ContainerWriter {
    pub fn new(kind: [u8; 4], version: u16, pos_system_id: u64) -> ContainerWriter {
        ContainerWriter {
            kind,
            version,
            pos_system_id,
            sections: Vec::new(),
        }
    }

    /// セクションを足す。
    pub fn add_section(&mut self, tag: [u8; 4], data: Vec<u8>) {
        self.sections.push((tag, data));
    }

    /// ファイルに書くバイト列にする。
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.kind);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&self.pos_system_id.to_le_bytes());
        out.extend_from_slice(&(self.sections.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());

        // 先に各セクションの位置を決めてから、一覧と中身を書く
        let mut offset = align_up(HEADER_SIZE + SECTION_ENTRY_SIZE * self.sections.len());
        let mut offsets = Vec::new();
        for (_, data) in &self.sections {
            offsets.push(offset);
            offset = align_up(offset + data.len());
        }

        for ((tag, data), &offset) in self.sections.iter().zip(&offsets) {
            out.extend_from_slice(tag);
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(offset as u64).to_le_bytes());
            out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        }
        for ((_, data), &offset) in self.sections.iter().zip(&offsets) {
            out.resize(offset, 0); // 8バイト境界まで 0 で埋める
            out.extend_from_slice(data);
        }
        out
    }
}

fn align_up(n: usize) -> usize {
    n.div_ceil(ALIGN) * ALIGN
}

/// 読み込んだヘッダー。セクションは、ファイル全体のバイト列の中の範囲で持つ。
#[derive(Debug, Clone)]
pub struct ContainerHeader {
    pub kind: [u8; 4],
    pub version: u16,
    pub pos_system_id: u64,
    sections: Vec<([u8; 4], Range<usize>)>,
}

impl ContainerHeader {
    /// バイト列からヘッダーを読む。セクションがファイルの範囲に収まっているかも確かめる。
    pub fn parse(bytes: &[u8]) -> Result<ContainerHeader, DictError> {
        if bytes.len() < HEADER_SIZE || bytes[..8] != MAGIC {
            return Err(DictError::format("KinaMoci のファイルではありません"));
        }
        // `[8..12]` で取り出したスライスを、固定長の配列 `[u8; 4]` にする。
        // 長さは上で確かめてあるので、`expect` が失敗することはない
        let kind: [u8; 4] = bytes[8..12].try_into().expect("長さは確認済み");
        let short = || DictError::format("ヘッダーが途中で切れています");
        let version = u16_at(bytes, 12).ok_or_else(short)?;
        let pos_system_id = u64_at(bytes, 16).ok_or_else(short)?;
        let count = u32_at(bytes, 24).ok_or_else(short)? as usize;

        let mut sections = Vec::new();
        for i in 0..count {
            let at = HEADER_SIZE + SECTION_ENTRY_SIZE * i;
            let tag: [u8; 4] = bytes
                .get(at..at + 4)
                .and_then(|raw| raw.try_into().ok())
                .ok_or_else(|| DictError::format("セクションの一覧が途中で切れています"))?;
            let offset = u64_at(bytes, at + 8).ok_or_else(short)?;
            let len = u64_at(bytes, at + 16).ok_or_else(short)?;
            // `checked_add` は、足し算があふれたら `None` を返す(壊れたファイル対策)
            let end = offset
                .checked_add(len)
                .filter(|&end| end <= bytes.len() as u64)
                .ok_or_else(|| {
                    DictError::format(format!(
                        "セクション {} がファイルの外を指しています",
                        tag_name(&tag)
                    ))
                })?;
            sections.push((tag, offset as usize..end as usize));
        }

        Ok(ContainerHeader {
            kind,
            version,
            pos_system_id,
            sections,
        })
    }

    /// 種類とバージョンが期待どおりか確かめる。
    pub fn expect(&self, kind: [u8; 4], version: u16) -> Result<(), DictError> {
        if self.kind != kind {
            return Err(DictError::format(format!(
                "種類が {} です({} が必要です)",
                tag_name(&self.kind),
                tag_name(&kind)
            )));
        }
        if self.version != version {
            return Err(DictError::format(format!(
                "形式のバージョン {} には対応していません({} に対応しています)",
                self.version, version
            )));
        }
        Ok(())
    }

    /// タグのセクションの範囲を返す。同じタグが複数あれば最初のもの。
    pub fn section(&self, tag: [u8; 4]) -> Option<Range<usize>> {
        self.sections
            .iter()
            .find(|(t, _)| *t == tag)
            .map(|(_, range)| range.clone())
    }

    /// タグのセクションの範囲を返す。なければエラー。
    pub fn require(&self, tag: [u8; 4]) -> Result<Range<usize>, DictError> {
        self.section(tag)
            .ok_or_else(|| DictError::format(format!("セクション {} がありません", tag_name(&tag))))
    }
}

/// タグを表示用の文字列にする(ASCII 以外は `?` にする)。
pub fn tag_name(tag: &[u8; 4]) -> String {
    tag.iter()
        .map(|&b| if b.is_ascii_graphic() { b as char } else { '?' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut writer = ContainerWriter::new(KIND_DICT, 3, 0xABCD);
        writer.add_section(*b"AAAA", vec![1, 2, 3]);
        writer.add_section(*b"BBBB", vec![]);
        writer.add_section(*b"CCCC", vec![9; 20]);
        writer.to_bytes()
    }

    #[test]
    fn round_trip() {
        let bytes = sample();
        let header = ContainerHeader::parse(&bytes).unwrap();
        assert_eq!(header.kind, KIND_DICT);
        assert_eq!(header.version, 3);
        assert_eq!(header.pos_system_id, 0xABCD);
        assert_eq!(&bytes[header.section(*b"AAAA").unwrap()], &[1, 2, 3]);
        assert!(bytes[header.section(*b"BBBB").unwrap()].is_empty());
        let c = header.section(*b"CCCC").unwrap();
        assert_eq!(c.start % ALIGN, 0);
        assert_eq!(&bytes[c], &[9; 20]);
        assert!(header.section(*b"ZZZZ").is_none());
        assert!(header.expect(KIND_DICT, 3).is_ok());
        assert!(header.expect(KIND_CONN, 3).is_err());
        assert!(header.expect(KIND_DICT, 4).is_err());
    }

    #[test]
    fn rejects_broken_files() {
        assert!(ContainerHeader::parse(b"").is_err());
        assert!(ContainerHeader::parse(b"NOTKINAMOCI_____________________").is_err());

        // どこで切れていても、パニックせずにエラーか成功を返す
        let bytes = sample();
        for len in 0..bytes.len() {
            let _ = ContainerHeader::parse(&bytes[..len]);
        }
        // 最後のセクションの途中で切れたらエラー
        assert!(ContainerHeader::parse(&bytes[..bytes.len() - 1]).is_err());
    }
}

//! Space で変換したときの候補に足す、記号・絵文字・顔文字・単漢字・異体字・カタカナ語の英語のつづりの表(`data/candidates/*.tsv`)。
//!
//! Mozc のデータから、`kinamoci-dictool import-candidates` で作る。英語のつづりは、`import-loanwords` で作る(ライセンスは `THIRD-PARTY-NOTICES.md`)。
//! プログラムに埋め込んだ文字列を、そのまま二分探索で引く(読み込みの時間も、メモリの複製もない)。
//!
//! 変換器に [`Converter::use_candidate_data`](crate::Converter::use_candidate_data) で付けたときだけ使う。付けない
//! プログラム(IME の DLL)には、表は入らない。
//!
//! Wikipedia から作った英語のつづりの表(`data/english/wikipedia-spellings.tsv`)は、ライセンスが CC BY-SA なので埋め込まず、
//! 別のファイルとして配る。サーバーが読んで [`Converter::attach_spellings`](crate::Converter::attach_spellings) で付ける。

/// 1 つの表。1 行が「見出し・タブ・候補(タブ区切り)」で、見出しのバイト順に並んでいる。`#` の行は先頭にだけある。
#[derive(Debug, Clone, Copy)]
pub struct Table<'a>(&'a str);

impl<'a> Table<'a> {
    /// ファイルから読んだ表。
    pub fn new(text: &'a str) -> Table<'a> {
        Table(text)
    }

    /// 見出し `key` の候補(出す順)。なければ空。
    pub fn get(self, key: &str) -> impl Iterator<Item = &'a str> {
        self.line(key).unwrap_or("").split('\t').skip(1)
    }

    /// 見出しが `key` の行。
    fn line(self, key: &str) -> Option<&'a str> {
        let text = self.0;
        let bytes = text.as_bytes();
        // 先頭の説明の行を飛ばす
        let mut low = 0;
        while bytes.get(low) == Some(&b'#') {
            low = end_of_line(bytes, low) + 1;
        }
        let mut high = bytes.len();
        while low < high {
            let middle = low + (high - low) / 2;
            let start = bytes[low..middle]
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(low, |i| low + i + 1);
            let end = end_of_line(bytes, start);
            let line = &text[start..end];
            let found = line.split('\t').next().unwrap_or("");
            match found.as_bytes().cmp(key.as_bytes()) {
                std::cmp::Ordering::Equal => return Some(line),
                std::cmp::Ordering::Less => low = end + 1,
                std::cmp::Ordering::Greater => high = start,
            }
        }
        None
    }
}

/// `from` を含む行の、改行の位置(最後の行なら、文字列の終わり)。
fn end_of_line(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |i| from + i)
}

/// 候補に足す表のまとまり。
#[derive(Debug, Clone, Copy)]
pub struct CandidateData {
    /// 読み → 記号
    pub symbols: Table<'static>,
    /// 読み → 絵文字
    pub emoji: Table<'static>,
    /// 読み → 顔文字
    pub emoticons: Table<'static>,
    /// 読み → 漢字 1 字
    pub single_kanji: Table<'static>,
    /// よく使う字 → 旧字体・異体字など
    pub variants: Table<'static>,
    /// カタカナ語の読み → 英語のつづり
    pub loanwords: Table<'static>,
}

impl CandidateData {
    /// プログラムに埋め込んだ表。
    pub fn builtin() -> CandidateData {
        CandidateData {
            symbols: Table(include_str!("../../../data/candidates/symbols.tsv")),
            emoji: Table(include_str!("../../../data/candidates/emoji.tsv")),
            emoticons: Table(include_str!("../../../data/candidates/emoticons.tsv")),
            single_kanji: Table(include_str!("../../../data/candidates/single_kanji.tsv")),
            variants: Table(include_str!("../../../data/candidates/variants.tsv")),
            loanwords: Table(include_str!("../../../data/candidates/loanwords.tsv")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_the_builtin_tables_is_found() {
        let data = CandidateData::builtin();
        for table in [
            data.symbols,
            data.emoji,
            data.emoticons,
            data.single_kanji,
            data.variants,
            data.loanwords,
        ] {
            let lines: Vec<&str> = table.0.lines().filter(|l| !l.starts_with('#')).collect();
            assert!(lines.len() > 200);
            for line in lines {
                let (key, items) = line.split_once('\t').unwrap();
                let found: Vec<&str> = table.get(key).collect();
                assert_eq!(found.join("\t"), items, "{key}");
            }
            for missing in ["", "\u{1}", "ねこねこねこ", "\u{10FFFF}"] {
                assert_eq!(table.get(missing).count(), 0);
            }
        }
    }

    /// 配る Wikipedia の表: 並び順が正しく、カタカナ語の読みと、小文字の英単語の両方を引ける。
    #[test]
    fn the_wikipedia_spellings_are_sorted_and_found() {
        let text = include_str!("../../../data/english/wikipedia-spellings.tsv");
        let table = Table::new(text);
        let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert!(lines.len() > 40_000);
        assert!(lines.is_sorted_by(|a, b| a.split('\t').next() < b.split('\t').next()));
        for line in lines.iter().step_by(97) {
            let (key, items) = line.split_once('\t').unwrap();
            assert_eq!(table.get(key).collect::<Vec<_>>().join("\t"), items);
        }
        for (word, spelling) in [("github", "GitHub"), ("iphone", "iPhone"), ("html", "HTML")] {
            assert_eq!(table.get(word).next(), Some(spelling));
        }
        assert_eq!(table.get("computer").count(), 0);
    }

    #[test]
    fn common_readings_have_the_expected_items() {
        let data = CandidateData::builtin();
        assert!(data.symbols.get("やじるし").any(|s| s == "→"));
        assert!(data.emoji.get("ねこ").any(|s| s == "🐱"));
        assert!(data.emoticons.get("にこにこ").any(|s| s == "(^o^)"));
        assert!(data.single_kanji.get("あお").any(|s| s == "碧"));
        assert!(data.variants.get("高").any(|s| s == "髙"));
    }
}

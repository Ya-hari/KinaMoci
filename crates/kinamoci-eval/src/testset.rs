//! テストセット(TSV)の読み込み。形式は data/eval/README.md(v2)。
//!
//! 列の並びは、列名を書いたコメント行(`# reading<TAB>expected<TAB>...`)で決まる。
//! その行がなければ v2 の並び([`DEFAULT_COLUMNS`])とみなす。v1 のファイルも、列名の行があればそのまま読める。

use std::error::Error;
use std::path::{Path, PathBuf};

/// 列名の行がないときの列の並び(v2)。
pub const DEFAULT_COLUMNS: [Column; 6] = [
    Column::Reading,
    Column::Expected,
    Column::Tags,
    Column::LeftContext,
    Column::Unwanted,
    Column::Note,
];

/// テストセットの列。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Reading,
    Expected,
    Tags,
    LeftContext,
    Unwanted,
    Note,
}

impl Column {
    fn from_name(name: &str) -> Option<Column> {
        // 文字列のパターンで match すると、名前ごとに分けられる
        match name {
            "reading" => Some(Column::Reading),
            "expected" => Some(Column::Expected),
            "tags" => Some(Column::Tags),
            "left_context" => Some(Column::LeftContext),
            "unwanted" => Some(Column::Unwanted),
            "note" => Some(Column::Note),
            _ => None,
        }
    }
}

/// テストセットの1問。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// 読んだファイル
    pub file: String,
    /// ファイルの中の行番号(1から)
    pub line: usize,
    pub reading: String,
    /// 正解の表記(1つ以上)
    pub expected: Vec<String>,
    pub tags: Vec<String>,
    /// 直前に確定していた文字列。まだ変換には渡さない(`--zenz` が、ある問題の数だけを出す)
    pub left_context: String,
    /// 候補に出てほしくない文字列。上位 N 件の候補に、これを含むものがあれば数える
    pub unwanted: Vec<String>,
}

/// 区切り文字で分け、空の部分を除く。
fn split_list(text: &str, separator: char) -> Vec<String> {
    text.split(separator)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// コメント行が列名の行(`# reading<TAB>...`)なら、列の並びを返す。そうでなければ `Ok(None)`。
fn parse_header(comment: &str) -> Result<Option<Vec<Column>>, String> {
    let names: Vec<&str> = comment.trim_start().split('\t').collect();
    if names.first() != Some(&"reading") {
        return Ok(None);
    }
    let mut columns = Vec::new();
    for name in names {
        let column =
            Column::from_name(name.trim()).ok_or(format!("列名「{name}」がわかりません"))?;
        if columns.contains(&column) {
            return Err(format!("列名「{name}」が2回あります"));
        }
        columns.push(column);
    }
    if !columns.contains(&Column::Expected) {
        return Err("列名に expected がありません".to_string());
    }
    Ok(Some(columns))
}

/// TSV の中身を読む。`file` はエラーの表示と結果の記録に使う名前。
pub fn parse(text: &str, file: &str) -> Result<Vec<Case>, Box<dyn Error>> {
    let mut columns: Vec<Column> = DEFAULT_COLUMNS.to_vec();
    let mut cases = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_no = index + 1;
        // `lines()` は "\n" で区切るので、CRLF の "\r" が残る。それだけ取り除く(空白は取り除かない)
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            let header = parse_header(comment).map_err(|e| format!("{file}:{line_no}: {e}"))?;
            if let Some(header) = header {
                columns = header;
            }
            continue;
        }

        let mut case = Case {
            file: file.to_string(),
            line: line_no,
            reading: String::new(),
            expected: Vec::new(),
            tags: Vec::new(),
            left_context: String::new(),
            unwanted: Vec::new(),
        };
        // `zip` で、列の種類と中身を1つずつ組にする(書かれていない後ろの列は空のまま)
        for (column, value) in columns.iter().zip(line.split('\t')) {
            match column {
                Column::Reading => case.reading = value.to_string(),
                Column::Expected => case.expected = split_list(value, '|'),
                Column::Tags => case.tags = split_list(value, ','),
                Column::LeftContext => case.left_context = value.to_string(),
                Column::Unwanted => case.unwanted = split_list(value, '|'),
                Column::Note => {}
            }
        }
        if case.reading.is_empty() {
            return Err(format!("{file}:{line_no}: 読み(reading)が空です").into());
        }
        if case.expected.is_empty() {
            return Err(format!("{file}:{line_no}: 正解(expected)がありません").into());
        }
        cases.push(case);
    }
    Ok(cases)
}

/// ファイルかディレクトリの一覧から、テストセットのファイル(.tsv)を集める。
/// ディレクトリは中の .tsv を名前の順に読む(下のディレクトリは見ない)。
pub fn collect_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(path)
                .map_err(|e| format!("{} を読めません: {e}", path.display()))?
                // `filter_map` で、読めた項目のパスだけを取り出す
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "tsv"))
                .collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(path.clone());
        }
    }
    Ok(files)
}

/// ファイルを読んで、問題の一覧にする。
pub fn load(path: &Path) -> Result<Vec<Case>, Box<dyn Error>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
    parse(&text, &display_path(path))
}

/// パスの区切りを "/" にそろえた文字列。Windows と Linux で表示と結果の記録が同じになるようにする。
pub fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_columns() {
        // 列名の行がなければ v2 の並び
        let text = "# ただのコメント\n\
                    \n\
                    きょう\t今日\tdaily\n\
                    こども\t子供|子ども\tdaily,chat\t前の文\tコドモ|子共\tメモ\r\n\
                    き\t木\t\t前\n";
        let cases = parse(text, "a.tsv").unwrap();
        assert_eq!(cases.len(), 3);
        assert_eq!(cases[0].line, 3);
        assert_eq!(cases[0].expected, ["今日"]);
        assert_eq!(cases[0].tags, ["daily"]);
        assert_eq!(cases[1].expected, ["子供", "子ども"]);
        assert_eq!(cases[1].tags, ["daily", "chat"]);
        assert_eq!(cases[1].left_context, "前の文");
        assert_eq!(cases[1].unwanted, ["コドモ", "子共"]);
        assert!(cases[2].tags.is_empty());
        assert_eq!(cases[2].left_context, "前");
        assert!(cases[2].unwanted.is_empty());
    }

    #[test]
    fn header_sets_column_order() {
        // v1 の列名の行(unwanted がなく、5列目が note)
        let v1 = "# reading\texpected\ttags\tleft_context\tnote\nきょう\t今日\t\t\tメモ\n";
        let cases = parse(v1, "a.tsv").unwrap();
        assert!(cases[0].unwanted.is_empty());
        // 並びを変えてもよい
        let text = "# reading\tunwanted\texpected\nきょう\t京\t今日\n";
        let cases = parse(text, "a.tsv").unwrap();
        assert_eq!(cases[0].expected, ["今日"]);
        assert_eq!(cases[0].unwanted, ["京"]);
        // 知らない列名・同じ列名が2つ・expected がないのはエラー
        assert!(parse("# reading\twhat\n", "a.tsv").is_err());
        assert!(parse("# reading\treading\texpected\n", "a.tsv").is_err());
        assert!(parse("# reading\ttags\n", "a.tsv").is_err());
    }

    #[test]
    fn keeps_spaces() {
        // 列の前後の空白は取り除かない
        let cases = parse("きょう \t 今日\n", "a.tsv").unwrap();
        assert_eq!(cases[0].reading, "きょう ");
        assert_eq!(cases[0].expected, [" 今日"]);
    }

    #[test]
    fn rejects_missing_columns() {
        assert!(parse("きょう\n", "a.tsv").is_err());
        assert!(parse("\t今日\n", "a.tsv").is_err());
        let err = parse("# c\nきょう\t\n", "a.tsv").unwrap_err().to_string();
        assert!(err.starts_with("a.tsv:2:"), "{err}");
    }

    #[test]
    fn repository_test_sets_are_valid() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/eval");
        let files = collect_files(&[dir]).unwrap();
        assert!(!files.is_empty());
        for file in files {
            assert!(!load(&file).unwrap().is_empty());
        }
    }

    /// 英語まじりと、日本語だけのセット(data/eval/english)の決まり。
    #[test]
    fn english_test_sets_can_be_typed() {
        use crate::misses::has_letter;
        use crate::typed_keys::{Style, typed_keys};

        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/eval/english");
        for (name, english) in [("mixed.tsv", true), ("japanese.tsv", false)] {
            let cases = load(&dir.join(name)).unwrap();
            assert!(cases.len() >= 300, "{name}");
            let mut seen = std::collections::HashSet::new();
            for case in &cases {
                assert!(
                    typed_keys(&case.reading, Style::default()).is_some(),
                    "打てない: {}",
                    case.reading
                );
                assert!(seen.insert(&case.reading), "2 回ある: {}", case.reading);
                assert_eq!(has_letter(&case.reading), english, "{}", case.reading);
                assert!(
                    case.expected.iter().all(|e| has_letter(e) == english),
                    "{}",
                    case.reading
                );
            }
        }
    }
}

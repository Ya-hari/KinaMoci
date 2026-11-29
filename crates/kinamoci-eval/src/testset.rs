//! テストセット(TSV)の読み込み。形式は data/eval/README.md(v1)。

use std::error::Error;
use std::path::{Path, PathBuf};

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
    /// 直前に確定していた文字列。いまの評価では使わない(将来の並べ替えの評価用)
    pub left_context: String,
}

/// TSV の中身を読む。`file` はエラーの表示と結果の記録に使う名前。
pub fn parse(text: &str, file: &str) -> Result<Vec<Case>, Box<dyn Error>> {
    let mut cases = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_no = index + 1;
        // `lines()` は "\n" で区切るので、CRLF の "\r" が残る。それだけ取り除く(空白は取り除かない)
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut columns = line.split('\t');
        // `next()` は、次の列があれば Some、なければ None を返す
        let reading = columns.next().unwrap_or_default();
        let expected = columns.next().unwrap_or_default();
        let tags = columns.next().unwrap_or_default();
        let left_context = columns.next().unwrap_or_default();
        // 5列目(note)以降は使わない

        if reading.is_empty() {
            return Err(format!("{file}:{line_no}: 読み(1列目)が空です").into());
        }
        let expected: Vec<String> = expected
            .split('|')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if expected.is_empty() {
            return Err(format!("{file}:{line_no}: 正解(2列目)がありません").into());
        }
        cases.push(Case {
            file: file.to_string(),
            line: line_no,
            reading: reading.to_string(),
            expected,
            tags: tags
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            left_context: left_context.to_string(),
        });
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
        let text = "# reading\texpected\n\
                    \n\
                    きょう\t今日\tdaily\n\
                    こども\t子供|子ども\tdaily,chat\t前の文\tメモ\r\n\
                    き\t木\t\t前\n";
        let cases = parse(text, "a.tsv").unwrap();
        assert_eq!(cases.len(), 3);
        assert_eq!(cases[0].line, 3);
        assert_eq!(cases[0].expected, ["今日"]);
        assert_eq!(cases[0].tags, ["daily"]);
        assert_eq!(cases[1].expected, ["子供", "子ども"]);
        assert_eq!(cases[1].tags, ["daily", "chat"]);
        assert_eq!(cases[1].left_context, "前の文");
        assert!(cases[2].tags.is_empty());
        assert_eq!(cases[2].left_context, "前");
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
}

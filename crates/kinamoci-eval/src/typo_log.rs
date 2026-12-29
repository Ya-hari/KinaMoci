//! 打ち間違いの記録(`%LOCALAPPDATA%\KinaMoci\typo-log\typo-log.tsv`。形は `docs/dev/typo-record.md`)から、
//! 打ち間違いのテストセット(`docs/dev/typo-eval.md`)の材料を書き出す(`--export-typo-log`)。
//!
//! 記録にある「表記」は、IME が出したもので、**本当に打ちたかった文ではない**。そこで、書き出した行は「見直す材料」にする:
//! - `fixed`(直して確定した): ふつうの行にする。タグは `from-log,fixed`、メモは「要確認」と日付
//! - `reverted`(直したのを、打ったとおりに戻した)と `backspaced`(確定の直後に Backspace で消した): **コメントの行**(`#? ` で始まる)にする。直しが外れだったので、
//!   読みと正解は、本人が書く。IME の直しは、メモに残す。書いたら、行頭の `#? ` を消す
//! - 同じ打ち間違い(`typed` と表記が同じ)は、1 行にまとめる
//!
//! 打った文字や表記は、画面に出さない(数だけ)。

use std::collections::BTreeSet;
use std::error::Error;

/// 記録ファイルの 1 行目の印。
const MAGIC: &str = "# kinamoci typo-log v1";

/// 書き出した結果。
#[derive(Debug, PartialEq, Eq)]
pub struct Export {
    /// テストセットの TSV(1 行目は列名)
    pub text: String,
    /// 読めた記録の数
    pub records: usize,
    /// ふつうの行にした数(`fixed`、同じものをまとめたあと)
    pub rows: usize,
    /// 見直してから使う行にした数(`reverted`、同じものをまとめたあと)
    pub to_review: usize,
    /// 読めなかった行の数
    pub skipped: usize,
}

struct Record<'a> {
    date: &'a str,
    kind: &'a str,
    typed: &'a str,
    reading: &'a str,
    surface: &'a str,
}

fn parse_line(line: &str) -> Option<Record<'_>> {
    let mut f = line.split('\t');
    let record = Record {
        date: f.next()?,
        kind: f.next()?,
        typed: f.next()?,
        reading: f.next()?,
        surface: f.next()?,
    };
    (f.next().is_none() && !record.typed.is_empty()).then_some(record)
}

/// 記録の中身を、テストセットの材料にする。1 行目が記録の印でなければ、エラー。
pub fn export(log: &str) -> Result<Export, Box<dyn Error>> {
    let log = log.strip_prefix('\u{feff}').unwrap_or(log);
    let mut lines = log.lines();
    if !lines.next().is_some_and(|l| l.starts_with(MAGIC)) {
        return Err(
            "打ち間違いの記録ではありません(1 行目が `# kinamoci typo-log v1` ではありません)"
                .into(),
        );
    }
    let mut seen = BTreeSet::new();
    let mut fixed = Vec::new();
    let mut reverted = Vec::new();
    let (mut records, mut skipped) = (0, 0);
    for line in lines {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(r) = parse_line(line) else {
            skipped += 1;
            continue;
        };
        if !matches!(r.kind, "fixed" | "reverted" | "backspaced") {
            skipped += 1;
            continue;
        }
        records += 1;
        if !seen.insert((r.kind, r.typed, r.surface)) {
            continue;
        }
        if r.kind == "fixed" {
            fixed.push(format!(
                "{}\t{}\t{}\tfrom-log,fixed\t要確認 {}",
                r.typed, r.reading, r.surface, r.date
            ));
        } else {
            reverted.push(format!(
                "#? {}\t\t\tfrom-log,{}\t要確認 {} IMEの直し: {} → {}(読みと正解を書いて、行頭の「#? 」を消す)",
                r.typed, r.kind, r.date, r.reading, r.surface
            ));
        }
    }
    let mut text = String::from("# typed\treading\texpected\ttags\tnote\n");
    for l in fixed.iter().chain(&reverted) {
        text.push_str(l);
        text.push('\n');
    }
    Ok(Export {
        text,
        records,
        rows: fixed.len(),
        to_review: reverted.len(),
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typos;

    const LOG: &str = "# kinamoci typo-log v1\tdate\tkind\ttyped\treading\tsurface\n\
2026-12-13\tfixed\tkyouhaiitwnki\tきょうはいいてんき\t今日はいい天気\n\
2026-12-14\tfixed\tkyouhaiitwnki\tきょうはいいてんき\t今日はいい天気\n\
2026-12-14\treverted\tgskuwei\tがくせい\t学生\n\
2026-12-15\tbackspaced\tgakuwsi\tがくうぃ\tがくうぃ\n\
broken line\n";

    #[test]
    fn fixed_rows_become_test_cases_and_reverted_ones_wait_for_review() {
        let e = export(LOG).unwrap();
        assert_eq!((e.records, e.rows, e.to_review, e.skipped), (4, 1, 2, 1));
        assert!(e.text.contains("from-log,backspaced"));
        // 書き出したものは、そのまま打ち間違いのテストセットとして読める(見直し待ちの行は、コメントなので読まれない)
        let cases = typos::parse(&e.text, "x").unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].typed, "kyouhaiitwnki");
        assert_eq!(cases[0].reading.as_deref(), Some("きょうはいいてんき"));
        assert_eq!(cases[0].expected, ["今日はいい天気"]);
        assert_eq!(cases[0].tags, ["from-log", "fixed"]);
        assert!(e.text.contains("#? gskuwei"));
    }

    #[test]
    fn a_review_row_becomes_a_case_when_the_marker_is_removed_and_filled_in() {
        let e = export(LOG).unwrap();
        let edited = e
            .text
            .lines()
            .map(|l| match l.strip_prefix("#? ") {
                Some(rest) => {
                    let mut f: Vec<&str> = rest.split('\t').collect();
                    f[1] = "がくせい";
                    f[2] = "学生";
                    f.join("\t")
                }
                None => l.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(typos::parse(&edited, "x").unwrap().len(), 3);
    }

    #[test]
    fn a_file_that_is_not_a_typo_log_is_refused() {
        assert!(export("typed\treading\n").is_err());
        assert!(export("").is_err());
    }

    #[test]
    fn an_empty_log_gives_only_the_header() {
        let e = export("# kinamoci typo-log v1\tdate\tkind\ttyped\treading\tsurface\n").unwrap();
        assert_eq!((e.records, e.rows, e.to_review), (0, 0, 0));
        assert_eq!(e.text.lines().count(), 1);
    }
}

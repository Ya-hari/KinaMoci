//! 文と Sudachi の出力を突き合わせて、KinaMoci の語の単位に区切り直す。
//!
//! 文のファイル(`extract` の出力)と、その3列目を Sudachi に通した出力を、同じ順に1文ずつ読む。
//! Sudachi は `--split-sentences no` で動かすので、文1つに対して `EOS` が1つ出る。
//! 語の表記をつなげたものが文と一致しなければ、ずれているので止める。

use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use kinamoci_core::Converter;

use crate::record::Record;
use crate::sudachi::{Reject, parse_line, to_token};

/// 区切り直しの結果の数。
#[derive(Debug, Default)]
pub struct Report {
    pub sentences: usize,
    pub written: usize,
    /// 空白の語を取り除いた文
    pub spaces_removed: usize,
    /// 読みがない、または使えない文字がある語がある文
    pub rejected_reading: usize,
    /// 数字とほかの文字が混ざった語(「100万」)がある文
    pub rejected_mixed_digits: usize,
    /// かっこを含む語(「自治体（コムーネ）」)がある文
    pub rejected_bracket: usize,
    pub words: usize,
    /// 辞書の語でなかった語(トークンをそのまま語にしたもの)
    pub unknown_words: usize,
    /// すべての語が辞書の語だった文
    pub all_known: usize,
}

/// 区切り直して、`output`(gzip)に書く。`oov` を渡すと、辞書になかった語を出現回数の多い順に書く。
pub fn realign(
    sentences: &Path,
    sudachi: impl BufRead,
    converter: &Converter,
    output: &Path,
    oov: Option<&Path>,
) -> Result<Report, Box<dyn Error>> {
    let sentence_file = BufReader::new(
        File::open(sentences).map_err(|e| format!("{} を開けません: {e}", sentences.display()))?,
    );
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = GzEncoder::new(BufWriter::new(File::create(output)?), Compression::fast());
    let mut sudachi_lines = sudachi.lines();
    let mut report = Report::default();
    let mut unknown: HashMap<(String, String), u64> = HashMap::new();

    for (index, line) in sentence_file.lines().enumerate() {
        let line = line?;
        let line_no = index + 1;
        let mut fields = line.splitn(3, '\t');
        let (Some(id), Some(split), Some(text)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(format!("{}:{line_no}: 欄が足りません", sentences.display()).into());
        };
        let page_id: u64 = id.parse().map_err(|_| {
            format!(
                "{}:{line_no}: 記事の ID が数ではありません",
                sentences.display()
            )
        })?;
        report.sentences += 1;

        // この文の Sudachi の出力を、EOS まで読む
        let mut morphemes = Vec::new();
        loop {
            let Some(sudachi_line) = sudachi_lines.next() else {
                return Err(format!("{line_no} 文目で Sudachi の出力が終わりました").into());
            };
            let sudachi_line = sudachi_line?;
            if sudachi_line == "EOS" {
                break;
            }
            morphemes.push(parse_line(&sudachi_line)?);
        }
        let joined: String = morphemes.iter().map(|m| m.surface.as_str()).collect();
        if joined != text {
            return Err(format!(
                "{line_no} 文目で、文と Sudachi の出力がずれています\n  文: {text}\n  出力: {joined}"
            )
            .into());
        }

        // 語ごとに読みを決める。使えない語が1つでもあれば、その文は使わない
        let tokens: Result<Vec<_>, Reject> = morphemes.iter().map(to_token).collect();
        let tokens = match tokens {
            Ok(tokens) => tokens,
            Err(reject) => {
                match reject {
                    Reject::Reading => report.rejected_reading += 1,
                    Reject::MixedDigits => report.rejected_mixed_digits += 1,
                    Reject::Bracket => report.rejected_bracket += 1,
                }
                continue;
            }
        };
        // 空白の語(None)を取り除く。`flatten` は Option の中身だけを取り出す
        let before = tokens.len();
        let tokens: Vec<_> = tokens.into_iter().flatten().collect();
        if tokens.len() != before {
            report.spaces_removed += 1;
        }
        let Some(alignment) = converter.align(&tokens) else {
            report.rejected_reading += 1;
            continue;
        };

        let record = Record::from_alignment(page_id, split == "held", &alignment);
        report.words += record.words.len();
        if record.all_known() {
            report.all_known += 1;
        }
        for word in alignment.words.iter().filter(|w| !w.known) {
            report.unknown_words += 1;
            // 英数字だけの語(数字・英単語)は数えない(種類が多すぎるため)
            if oov.is_some() && !word.reading.is_ascii() {
                *unknown
                    .entry((word.reading.clone(), word.surface.clone()))
                    .or_default() += 1;
            }
        }
        writeln!(out, "{}", record.to_line())?;
        report.written += 1;
        if report.sentences % 1_000_000 == 0 {
            eprintln!("  {} 文", report.sentences);
        }
    }
    if sudachi_lines.next().is_some() {
        return Err("文の数より Sudachi の出力が多くあります".into());
    }
    out.finish()?.flush()?;

    if let Some(path) = oov {
        let mut list: Vec<_> = unknown.into_iter().collect();
        // 出現回数の多い順、同じなら読みと表記の順
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut file = BufWriter::new(File::create(path)?);
        for ((reading, surface), count) in list {
            writeln!(file, "{count}\t{reading}\t{surface}")?;
        }
        file.flush()?;
    }
    Ok(report)
}

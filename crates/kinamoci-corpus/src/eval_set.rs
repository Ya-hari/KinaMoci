//! 取り置いた記事の文から、評価用のテストセット(`data/eval/README.md` の v2)を作る。
//!
//! 使う文の決まり:
//! - 評価用に取り置いた記事(`held`)の文
//! - 表記が `min_chars`〜`max_chars` 文字で、すべての語が辞書の語で、読みに英数字を含まない
//!
//! その中から、決まった乱数の種で `count` 文を選ぶ(リザーバーサンプリング。全体を読み込まずに選べる)。
//! **出力は Wikipedia の文そのものなので、CC BY-SA になる。リポジトリには入れず、`work/` に置く。**

use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use flate2::read::MultiGzDecoder;

use crate::record::Record;

/// 評価セットの設定。
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub count: usize,
    pub min_chars: usize,
    pub max_chars: usize,
    pub seed: u64,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            count: 2000,
            min_chars: 8,
            max_chars: 60,
            seed: 20261129,
        }
    }
}

/// 簡単な乱数(xorshift64)。結果を毎回同じにするため、自分で持つ。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// 文が評価に使えるか。
pub fn usable(record: &Record, options: &Options) -> bool {
    let len = record.surface.chars().count();
    record.held
        && (options.min_chars..=options.max_chars).contains(&len)
        && record.all_known()
        && !record.reading.chars().any(|c| c.is_ascii_alphanumeric())
}

/// `inputs`(区切り直した文の gzip)から評価セットを作り、`output` に書く。使える文の数を返す。
pub fn make_eval(
    inputs: &[PathBuf],
    output: &Path,
    options: Options,
) -> Result<usize, Box<dyn Error>> {
    let mut rng = Rng(options.seed.max(1));
    // (読んだ順の番号, 読み, 表記)
    let mut sample: Vec<(usize, String, String)> = Vec::with_capacity(options.count);
    let mut seen = 0;
    for input in inputs {
        let file =
            File::open(input).map_err(|e| format!("{} を開けません: {e}", input.display()))?;
        for line in BufReader::new(MultiGzDecoder::new(file)).lines() {
            let line = line?;
            let Some(record) = Record::parse(&line) else {
                return Err(format!("{} に読めない行があります", input.display()).into());
            };
            if !usable(&record, &options) {
                continue;
            }
            // リザーバーサンプリング: i 番目の文を、count / (i + 1) の確率で入れ替える
            if sample.len() < options.count {
                sample.push((seen, record.reading, record.surface));
            } else {
                let j = (rng.next() % (seen as u64 + 1)) as usize;
                if j < options.count {
                    sample[j] = (seen, record.reading, record.surface);
                }
            }
            seen += 1;
        }
    }
    // 読んだ順に並べ直す(毎回同じ並びにするため)
    sample.sort();

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = BufWriter::new(File::create(output)?);
    writeln!(
        out,
        "# Wikipedia(日本語版)の文から作った評価セット。CC BY-SA 4.0。リポジトリに入れないこと"
    )?;
    writeln!(
        out,
        "# kinamoci-corpus make-eval で作った(取り置いた記事の文から {} 文)",
        sample.len()
    )?;
    writeln!(
        out,
        "# reading\texpected\ttags\tleft_context\tunwanted\tnote"
    )?;
    for (_, reading, surface) in &sample {
        writeln!(out, "{reading}\t{surface}\twiki")?;
    }
    out.flush()?;
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_sentences() {
        let options = Options::default();
        let line = |held: &str, reading: &str, surface: &str, known: u8| {
            let words = format!(
                "{},{},1,1,{known}",
                reading.chars().count(),
                surface.chars().count()
            );
            Record::parse(&format!("1\t{held}\t{reading}\t{surface}\t{words}")).unwrap()
        };
        assert!(usable(
            &line("held", "きょうはいいてんきです", "今日はいい天気です", 1),
            &options
        ));
        // 学習用の記事の文は使わない
        assert!(!usable(
            &line("train", "きょうはいいてんきです", "今日はいい天気です", 1),
            &options
        ));
        // 辞書にない語がある文は使わない
        assert!(!usable(
            &line("held", "きょうはいいてんきです", "今日はいい天気です", 0),
            &options
        ));
        // 短すぎる文・英数字を含む文は使わない
        assert!(!usable(&line("held", "きょう", "今日", 1), &options));
        assert!(!usable(
            &line("held", "2025ねんのてんき", "2025年の天気", 1),
            &options
        ));
    }

    #[test]
    fn rng_is_deterministic() {
        let (mut a, mut b) = (Rng(5), Rng(5));
        assert_eq!((a.next(), a.next()), (b.next(), b.next()));
    }
}

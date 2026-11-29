//! 取り置いた記事の文から、評価用のテストセット(`data/eval/README.md` の v2)を作る。
//!
//! 使う文の決まり:
//! - 評価用に取り置いた記事(`held`)の文
//! - 表記が `min_chars`〜`max_chars` 文字で、すべての語が辞書の語で、読みに英数字を含まない
//!
//! その中から、決まった乱数の種で `count` 文を選ぶ(リザーバーサンプリング。全体を読み込まずに選べる)。
//!
//! 評価セットは2つ作る。取り置いた記事を、記事の ID で半分ずつに分ける。
//! - `wiki-dev.tsv`: 重みなどを決める(調整する)ときに使う
//! - `wiki-test.tsv`: 決めたあとの結果を測るときに使う。調整には使わない
//!
//! 調整に使った文で結果を測ると、よく見えすぎるため。記事で分けるので、同じ記事の文が両方に入ることはない。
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

/// 決まった数の文を、全体を読み込まずに無作為に選ぶ(リザーバーサンプリング)。
struct Sampler {
    rng: Rng,
    count: usize,
    seen: usize,
    /// (読んだ順の番号, 読み, 表記)
    sample: Vec<(usize, String, String)>,
}

impl Sampler {
    fn new(count: usize, seed: u64) -> Sampler {
        Sampler {
            rng: Rng(seed.max(1)),
            count,
            seen: 0,
            sample: Vec::with_capacity(count),
        }
    }

    /// i 番目の文を、count / (i + 1) の確率で、選んだものと入れ替える。
    fn offer(&mut self, reading: String, surface: String) {
        if self.sample.len() < self.count {
            self.sample.push((self.seen, reading, surface));
        } else {
            let j = (self.rng.next() % (self.seen as u64 + 1)) as usize;
            if j < self.count {
                self.sample[j] = (self.seen, reading, surface);
            }
        }
        self.seen += 1;
    }

    /// 選んだ文を `path` に書く。
    fn write(mut self, path: &Path, part: &str) -> Result<(), Box<dyn Error>> {
        // 読んだ順に並べ直す(毎回同じ並びにするため)
        self.sample.sort();
        let mut out = BufWriter::new(File::create(path)?);
        writeln!(
            out,
            "# Wikipedia(日本語版)の文から作った評価セット({part})。CC BY-SA 4.0。リポジトリに入れないこと"
        )?;
        writeln!(
            out,
            "# kinamoci-corpus make-eval で作った(取り置いた記事の文から {} 文)",
            self.sample.len()
        )?;
        writeln!(out, "# reading	expected	tags	left_context	unwanted	note")?;
        for (_, reading, surface) in &self.sample {
            writeln!(out, "{reading}	{surface}	wiki,wiki-{part}")?;
        }
        out.flush()?;
        Ok(())
    }
}

/// 取り置いた記事のうち、dev に使う記事か(記事の ID を 100 で割った数が奇数)。
fn is_dev(page_id: u64) -> bool {
    (page_id / 100) % 2 == 1
}

/// `inputs`(区切り直した文の gzip)から評価セットを作り、`out_dir` に
/// `wiki-dev.tsv` と `wiki-test.tsv` を書く。使える文の数を (dev, test) で返す。
pub fn make_eval(
    inputs: &[PathBuf],
    out_dir: &Path,
    options: Options,
) -> Result<(usize, usize), Box<dyn Error>> {
    // dev と test で別の種にする
    let mut dev = Sampler::new(options.count, options.seed);
    let mut test = Sampler::new(options.count, options.seed.wrapping_add(1));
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
            let sampler = if is_dev(record.page_id) {
                &mut dev
            } else {
                &mut test
            };
            sampler.offer(record.reading, record.surface);
        }
    }
    let seen = (dev.seen, test.seen);
    std::fs::create_dir_all(out_dir)?;
    dev.write(&out_dir.join("wiki-dev.tsv"), "dev")?;
    test.write(&out_dir.join("wiki-test.tsv"), "test")?;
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
    fn dev_and_test_are_split_by_article() {
        assert!(!is_dev(0));
        assert!(is_dev(100));
        assert!(!is_dev(200));
        let mut sampler = Sampler::new(2, 7);
        for i in 0..10 {
            sampler.offer(format!("r{i}"), format!("s{i}"));
        }
        assert_eq!(sampler.sample.len(), 2);
        assert_eq!(sampler.seen, 10);
    }

    #[test]
    fn rng_is_deterministic() {
        let (mut a, mut b) = (Rng(5), Rng(5));
        assert_eq!((a.next(), a.next()), (b.next(), b.next()));
    }
}

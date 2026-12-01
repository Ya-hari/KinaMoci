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
use kinamoci_dict::Dictionary;

use crate::record::Record;

/// 評価セットの設定。
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub count: usize,
    pub min_chars: usize,
    pub max_chars: usize,
    pub seed: u64,
    /// `make-eval-open` で、1 文に含んでよい、辞書にない語の数の上限。穴が多い文は、1 位の完全一致がほぼ 0% になり、
    /// パックを足しても数字が動かないので、1〜2 個の文に絞る
    pub max_holes: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            count: 2000,
            min_chars: 8,
            max_chars: 60,
            seed: 20261129,
            max_holes: 2,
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

// ---- 辞書に偏らない評価セット(make-eval-open) ----------------------------------------------------
//
// `make-eval` は「すべての語が辞書の語の文」だけを選ぶので、辞書にない語(固有名詞や専門用語)が、評価に入らない。
// そのため、辞書パックの効果が、この評価セットでは測れない。そこで、**辞書にない語を含む文**から選ぶ評価セットを、別に作る。
//
// 文の決まり:
// - 取り置いた記事(`held`)の文で、表記が `min_chars`〜`max_chars` 文字、読みに英数字を含まない(`make-eval` と同じ)
// - 辞書にない語を 1 つ以上、`max_holes`(2)個以下含み、辞書にない語は、**カタカナだけの語**か、**漢字を含む語**だけ
//   (記号・ひらがなの語を含む文は、辞書の問題ではないので使わない)
// - 次の 3 つの層から、それぞれ決まった数を選ぶ。1 文は、上にある層に入れる
//   1. `open-kata`: カタカナの、辞書にない語を含む(外国の人名・地名・固有名詞など)
//   2. `open-kanji`: 漢字を含む、辞書にない語があり、その語の**読みは辞書にある**(表記が足りない)
//   3. `open-kanji-new`: 漢字を含む、辞書にない語があり、その語の読みも辞書にない(語そのものが足りない)
//
// dev と test は、`make-eval` と同じく、記事の ID で分ける。層の数の割り合いは、2:2:1。
// **正解は Wikipedia の表記、読みは Sudachi の読みなので、読みの誤りで外れる問題も混ざる。** 絶対の値ではなく、パックの前後の比較に使う。

/// 辞書にない語の字種。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoleKind {
    Katakana,
    /// 漢字を含み、読みは辞書にある
    KanjiKnownReading,
    /// 漢字を含み、読みも辞書にない
    KanjiNewReading,
    /// 記号・ひらがななど(この語を含む文は使わない)
    Other,
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '々' | '〆' | 'ヶ')
}

fn classify_hole(reading: &str, surface: &str, dicts: &[Dictionary]) -> HoleKind {
    if !surface.is_empty()
        && surface
            .chars()
            .all(|c| ('ァ'..='ヺ').contains(&c) || matches!(c, 'ー' | '・'))
    {
        HoleKind::Katakana
    } else if surface.chars().any(is_kanji) {
        if dicts.iter().any(|d| !d.lookup(reading).is_empty()) {
            HoleKind::KanjiKnownReading
        } else {
            HoleKind::KanjiNewReading
        }
    } else {
        HoleKind::Other
    }
}

/// 文が属する層(0: kata、1: kanji、2: kanji-new)と、含む穴の種類。使えない文なら `None`。
fn open_stratum(
    record: &Record,
    options: &Options,
    dicts: &[Dictionary],
) -> Option<(usize, [bool; 3])> {
    let len = record.surface.chars().count();
    if !record.held
        || !(options.min_chars..=options.max_chars).contains(&len)
        || record.reading.chars().any(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    let reading: Vec<char> = record.reading.chars().collect();
    let surface: Vec<char> = record.surface.chars().collect();
    let (mut r, mut s) = (0, 0);
    let mut has = [false; 3];
    let mut holes = 0;
    for word in &record.words {
        let (r_end, s_end) = (r + word.reading_len, s + word.surface_len);
        if r_end > reading.len() || s_end > surface.len() {
            return None;
        }
        if !word.known {
            holes += 1;
            if holes > options.max_holes {
                return None;
            }
            let w_reading: String = reading[r..r_end].iter().collect();
            let w_surface: String = surface[s..s_end].iter().collect();
            match classify_hole(&w_reading, &w_surface, dicts) {
                HoleKind::Katakana => has[0] = true,
                HoleKind::KanjiKnownReading => has[1] = true,
                HoleKind::KanjiNewReading => has[2] = true,
                HoleKind::Other => return None,
            }
        }
        (r, s) = (r_end, s_end);
    }
    let stratum = has.iter().position(|&h| h)?;
    Some((stratum, has))
}

/// 層の名前(タグ)。
const OPEN_TAGS: [&str; 3] = ["open-kata", "open-kanji", "open-kanji-new"];

/// 辞書に偏らない評価セットの、層ごとの文の数(dev と test の、それぞれ)。2:2:1 の割り合い。
pub fn open_quota(count: usize) -> [usize; 3] {
    let kata = count * 2 / 5;
    let kanji = count * 2 / 5;
    [kata, kanji, count - kata - kanji]
}

/// 選んだ 1 文(読んだ順の番号, 読み, 表記, 含む穴の種類)。
type OpenRow = (usize, String, String, [bool; 3]);

/// 1 つの層から、決まった数を選ぶ(リザーバーサンプリング)。
struct Stratum {
    rng: Rng,
    quota: usize,
    seen: usize,
    sample: Vec<OpenRow>,
}

impl Stratum {
    fn new(quota: usize, seed: u64) -> Stratum {
        Stratum {
            rng: Rng(seed.max(1)),
            quota,
            seen: 0,
            sample: Vec::with_capacity(quota),
        }
    }

    fn offer(&mut self, order: usize, reading: String, surface: String, has: [bool; 3]) {
        if self.sample.len() < self.quota {
            self.sample.push((order, reading, surface, has));
        } else if self.quota > 0 {
            let j = (self.rng.next() % (self.seen as u64 + 1)) as usize;
            if j < self.quota {
                self.sample[j] = (order, reading, surface, has);
            }
        }
        self.seen += 1;
    }
}

/// `make_eval_open` が返す、使える文の数と、選んだ文の数(層ごと)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// [dev, test] × [kata, kanji, kanji-new] の、使える文の数
    pub eligible: [[usize; 3]; 2],
    /// [dev, test] × [kata, kanji, kanji-new] の、選んだ文の数
    pub selected: [[usize; 3]; 2],
}

/// 辞書にない語を含む文から、評価セットを作る。`out_dir` に `wiki-open-dev.tsv` と `wiki-open-test.tsv` を書く。
/// `dicts` は、「読みが辞書にあるか」を調べるのに使う(`realign` に使ったものと同じにすること)。
pub fn make_eval_open(
    inputs: &[PathBuf],
    dicts: &[Dictionary],
    out_dir: &Path,
    options: Options,
) -> Result<OpenReport, Box<dyn Error>> {
    let quota = open_quota(options.count);
    // [dev, test] × 3 層。層ごとに別の種にする
    let mut strata: Vec<Vec<Stratum>> = (0..2u64)
        .map(|split| {
            (0..3u64)
                .map(|i| {
                    Stratum::new(
                        quota[i as usize],
                        options.seed.wrapping_add(10 + split * 3 + i),
                    )
                })
                .collect()
        })
        .collect();
    let mut order = 0usize;
    for input in inputs {
        let file =
            File::open(input).map_err(|e| format!("{} を開けません: {e}", input.display()))?;
        for line in BufReader::new(MultiGzDecoder::new(file)).lines() {
            let line = line?;
            let Some(record) = Record::parse(&line) else {
                return Err(format!("{} に読めない行があります", input.display()).into());
            };
            order += 1;
            let Some((stratum, has)) = open_stratum(&record, &options, dicts) else {
                continue;
            };
            let split = usize::from(!is_dev(record.page_id));
            strata[split][stratum].offer(order, record.reading, record.surface, has);
        }
    }

    std::fs::create_dir_all(out_dir)?;
    let mut report = OpenReport::default();
    for (split, name) in ["dev", "test"].iter().enumerate() {
        let mut rows: Vec<(OpenRow, usize)> = Vec::new();
        for (i, stratum) in strata[split].iter().enumerate() {
            report.eligible[split][i] = stratum.seen;
            report.selected[split][i] = stratum.sample.len();
            for row in &stratum.sample {
                rows.push((row.clone(), i));
            }
        }
        // 読んだ順に並べ直す(毎回同じ並びにするため)
        rows.sort();
        let mut out = BufWriter::new(File::create(out_dir.join(format!("wiki-open-{name}.tsv")))?);
        writeln!(
            out,
            "# Wikipedia(日本語版)の、辞書にない語を含む文から作った評価セット({name})。CC BY-SA 4.0。リポジトリに入れないこと"
        )?;
        writeln!(
            out,
            "# kinamoci-corpus make-eval-open で作った(取り置いた記事の文から {} 文)",
            rows.len()
        )?;
        writeln!(
            out,
            "# reading\texpected\ttags\tleft_context\tunwanted\tnote"
        )?;
        for ((_, reading, surface, has), stratum) in &rows {
            // 層のタグに加えて、文に含まれる穴の種類のタグも付ける(1 文に、カタカナと漢字の両方があることがある)
            let mut tags = vec!["wiki".to_string(), format!("wiki-open-{name}")];
            tags.push(OPEN_TAGS[*stratum].to_string());
            for (i, tag) in OPEN_TAGS.iter().enumerate() {
                if has[i] && i != *stratum {
                    tags.push(format!("also-{tag}"));
                }
            }
            writeln!(out, "{reading}\t{surface}\t{}", tags.join(","))?;
        }
        out.flush()?;
    }
    Ok(report)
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

    fn mini_dictionary() -> Dictionary {
        use kinamoci_dict::{DictionaryBuilder, Entry};
        let mut builder = DictionaryBuilder::new(0);
        builder
            .add("きょう", Entry::new("今日", 1, 1, 1000))
            .unwrap();
        Dictionary::from_bytes(builder.build().unwrap()).unwrap()
    }

    /// 語 (読み, 表記, 辞書の語か) の並びから、1 文の記録を作る。
    fn sentence(held: &str, words: &[(&str, &str, bool)]) -> Record {
        let reading: String = words.iter().map(|w| w.0).collect();
        let surface: String = words.iter().map(|w| w.1).collect();
        let spans: Vec<String> = words
            .iter()
            .map(|w| {
                format!(
                    "{},{},1,1,{}",
                    w.0.chars().count(),
                    w.1.chars().count(),
                    u8::from(w.2)
                )
            })
            .collect();
        Record::parse(&format!(
            "1\t{held}\t{reading}\t{surface}\t{}",
            spans.join(" ")
        ))
        .unwrap()
    }

    const KATA: (&str, &str, bool) = ("ふらつぃおーね", "フラツィオーネ", false);

    #[test]
    fn open_strata_follow_the_kind_of_the_unknown_word() {
        let dicts = [mini_dictionary()];
        let options = Options::default();
        // カタカナの穴 → 層 0
        let kata = sentence(
            "held",
            &[("きょうは", "今日は", true), KATA, ("です", "です", true)],
        );
        assert_eq!(
            open_stratum(&kata, &options, &dicts),
            Some((0, [true, false, false]))
        );
        // 漢字の穴で、読みは辞書にある → 層 1(「今日」と同じ読みの「凶」)
        let kanji = sentence(
            "held",
            &[
                ("きょう", "凶", false),
                ("いいてんきですね", "いい天気ですね", true),
            ],
        );
        assert_eq!(
            open_stratum(&kanji, &options, &dicts),
            Some((1, [false, true, false]))
        );
        // 漢字の穴で、読みも辞書にない → 層 2
        let fresh = sentence(
            "held",
            &[
                ("ごじゅうおん", "五十音", false),
                ("いいてんきですね", "いい天気ですね", true),
            ],
        );
        assert_eq!(
            open_stratum(&fresh, &options, &dicts),
            Some((2, [false, false, true]))
        );
        // 両方あるときは、上の層
        let both = sentence(
            "held",
            &[
                KATA,
                ("ごじゅうおん", "五十音", false),
                ("です", "です", true),
            ],
        );
        assert_eq!(
            open_stratum(&both, &options, &dicts),
            Some((0, [true, false, true]))
        );
    }

    #[test]
    fn open_sentences_without_dictionary_holes_or_with_other_holes_are_rejected() {
        let dicts = [mini_dictionary()];
        let options = Options::default();
        // 穴がない文
        let known = sentence(
            "held",
            &[
                ("きょうは", "今日は", true),
                ("いいてんきです", "いい天気です", true),
            ],
        );
        assert_eq!(open_stratum(&known, &options, &dicts), None);
        // 記号の穴(波ダッシュ)を含む文は、辞書の問題ではないので使わない
        let symbol = sentence("held", &[KATA, ("〜", "〜", false), ("です", "です", true)]);
        assert_eq!(open_stratum(&symbol, &options, &dicts), None);
        // 学習用の記事の文・英数字を含む読み・短すぎる文は使わない
        let kata = [KATA, ("です", "です", true)];
        assert_eq!(
            open_stratum(&sentence("train", &kata), &options, &dicts),
            None
        );
        let digits = sentence("held", &[("2025ねん", "2025年", false), KATA]);
        assert_eq!(open_stratum(&digits, &options, &dicts), None);
        let short = sentence("held", &[("ふら", "フラ", false)]);
        assert_eq!(open_stratum(&short, &options, &dicts), None);
    }

    #[test]
    fn open_sentences_with_too_many_holes_are_rejected() {
        let dicts = [mini_dictionary()];
        let options = Options::default();
        let known = ("いいてんきですね", "いい天気ですね", true);
        let two = sentence("held", &[KATA, ("ごじゅうおん", "五十音", false), known]);
        assert!(open_stratum(&two, &options, &dicts).is_some());
        let three = sentence(
            "held",
            &[KATA, ("ごじゅうおん", "五十音", false), KATA, known],
        );
        assert_eq!(open_stratum(&three, &options, &dicts), None);
        let relaxed = Options {
            max_holes: 3,
            ..options
        };
        assert!(open_stratum(&three, &relaxed, &dicts).is_some());
    }

    #[test]
    fn open_quota_is_two_two_one() {
        assert_eq!(open_quota(1000), [400, 400, 200]);
        assert_eq!(open_quota(7), [2, 2, 3]);
        assert_eq!(open_quota(0), [0, 0, 0]);
    }
}

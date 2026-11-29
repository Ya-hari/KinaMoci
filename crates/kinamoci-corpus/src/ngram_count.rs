//! 区切り直したコーパスから、単語の 3-gram を数えて、補間した Modified Kneser-Ney の言語モデル(`.kmlm`)を作る。
//!
//! メモリ 10GiB の VM でも動くよう、次のように分けて数える。
//!
//! 1. **語彙**: 学習用の記事(`train`)の、辞書の語(表記 + 読み)を数え、`min_count` 回以上の語に ID を振る。
//!    それより少ない語と、辞書にない語は `<unk>` にする。`<unk>` にした語の種類の数も数えて、`.kmlm` に入れる
//!    (使うときに `<unk>` の確率をこの数で割り、語彙にない語1つの確率にするため)
//! 2. **ID の並びにする**: 文を語の ID の並びにして、`ids-NN.bin`(1語4バイト、文の終わりは `</s>`)に書く。
//!    このあとは、このファイルを何度も読む(gzip を毎回ほどくより、ずっと速い)
//! 3. **3-gram を数える**: 3-gram (u v w) を、真ん中の語 v のハッシュで `partitions` 個に分け、1つずつ数える。
//!    3-gram の文脈 (u v) も、2-gram の続き方の数 N1+(• v w)(v の前に来た語の種類の数)も、v で決まるので、
//!    分けた中だけで計算できる。同時に `threads` 個を並べて数える
//! 4. **割引**: Modified Kneser-Ney の割引(D1・D2・D3+)は、n-gram の出現回数ごとの数(n1〜n4)から決まる。
//!    これは、最初に数える1つ分(ハッシュで分けたので、全体から無作為に選んだのと同じ)から見積もる
//! 5. **1-gram**: p1(w) は、N1+(• w)(w の前に来た語の種類の数)から決める。これはすべての分を数え終わってから計算する
//!
//! 間引き: 3-gram は `min_trigram` 回未満、2-gram は続き方の数が `min_bigram` 未満のものを捨てる。
//! 残りの重み γ を「1 − 残した α の合計」にするので、間引いても確率の合計は 1 のまま。

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs::File;
use std::hash::{BuildHasherDefault, Hasher};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::MultiGzDecoder;
use kinamoci_dict::ngram::{BOS, EOS, NgramBuilder, UNK, key2, key3, vocab_key};

use crate::record::Record;

/// 数え方の設定。
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub min_count: u64,
    pub min_bigram: u32,
    pub min_trigram: u32,
    pub partitions: u32,
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            min_count: 2,
            min_bigram: 2,
            min_trigram: 2,
            partitions: 32,
            threads: 8,
        }
    }
}

/// u64 の鍵を速く扱うための、簡単なハッシュ(標準の SipHash は、ここでは遅すぎる)。
#[derive(Default)]
pub struct FastHasher(u64);

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0 ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 ^= self.0 >> 29;
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

/// 語 v が、どの分に入るか。
fn partition_of(v: u32, partitions: u32) -> u32 {
    ((u64::from(v).wrapping_mul(0x9e37_79b9) >> 16) % u64::from(partitions)) as u32
}

/// Modified Kneser-Ney の割引。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Discounts {
    pub d1: f64,
    pub d2: f64,
    pub d3: f64,
}

impl Discounts {
    /// 出現回数が 1・2・3・4 回の n-gram の数から決める。数が足りないときは、よく使われる値にする。
    pub fn from_counts(n: [u64; 4]) -> Discounts {
        let [n1, n2, n3, n4] = n.map(|x| x as f64);
        if n1 == 0.0 || n2 == 0.0 || n3 == 0.0 || n4 == 0.0 {
            return Discounts {
                d1: 0.5,
                d2: 1.0,
                d3: 1.5,
            };
        }
        let y = n1 / (n1 + 2.0 * n2);
        // 割引は 0 以上・回数以下にする(データが少ないと範囲の外に出ることがある)
        let clamp = |d: f64, max: f64| d.clamp(0.0, max);
        Discounts {
            d1: clamp(1.0 - 2.0 * y * n2 / n1, 1.0),
            d2: clamp(2.0 - 3.0 * y * n3 / n2, 2.0),
            d3: clamp(3.0 - 4.0 * y * n4 / n3, 3.0),
        }
    }

    fn of(&self, count: u64) -> f64 {
        match count {
            0 => 0.0,
            1 => self.d1,
            2 => self.d2,
            _ => self.d3,
        }
    }
}

fn count_of_counts(counts: impl Iterator<Item = u64>) -> [u64; 4] {
    let mut n = [0; 4];
    for c in counts {
        if (1..=4).contains(&c) {
            n[c as usize - 1] += 1;
        }
    }
    n
}

/// 結果の数。
#[derive(Debug, Default)]
pub struct Report {
    pub sentences: u64,
    pub tokens: u64,
    pub vocab: usize,
    pub unk_tokens: u64,
    /// `<unk>` にした語の種類の数
    pub unk_types: u64,
    pub distinct_trigrams: u64,
    pub trigram_discounts: Option<Discounts>,
    pub bigram_discounts: Option<Discounts>,
    pub unigram_discounts: Option<Discounts>,
    pub kept: (usize, usize, usize, usize),
}

/// 1つのファイルの語の数え。
type WordCounts = (HashMap<String, u64>, HashSet<String>);

/// 1. 語彙を作る。戻り値は (ID の順の語(先頭は `<unk>`・`<s>`・`</s>`), `<unk>` にした語の種類の数)。
fn build_vocab(
    inputs: &[PathBuf],
    options: &Options,
) -> Result<(Vec<String>, u64), Box<dyn Error>> {
    let results: Vec<Result<WordCounts, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = inputs
            .iter()
            .map(|input| {
                scope.spawn(move || -> Result<WordCounts, String> {
                    // 辞書の語は回数を数え、辞書にない語は種類だけを集める
                    let mut counts: HashMap<String, u64> = HashMap::new();
                    let mut unknown: HashSet<String> = HashSet::new();
                    for_each_record(input, |record| {
                        for (w, (reading, surface)) in
                            record.words.iter().zip(record.word_strings())
                        {
                            let key = vocab_key(&surface, &reading);
                            if w.known {
                                *counts.entry(key).or_default() += 1;
                            } else {
                                unknown.insert(key);
                            }
                        }
                    })
                    .map_err(|e| e.to_string())?;
                    Ok((counts, unknown))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("語彙を数える処理が止まりました"))
            .collect()
    });
    let mut total: HashMap<String, u64> = HashMap::new();
    let mut unknown: HashSet<String> = HashSet::new();
    for result in results {
        let (counts, unknown_part) = result?;
        for (word, count) in counts {
            *total.entry(word).or_default() += count;
        }
        unknown.extend(unknown_part);
    }
    // <unk> にする語の種類: 回数が少ない辞書の語と、辞書にない語(同じ語を2回数えないように)
    let rare = total.values().filter(|&&c| c < options.min_count).count();
    let unknown_only = unknown.iter().filter(|w| !total.contains_key(*w)).count();
    drop(unknown);
    let unk_types = (rare + unknown_only) as u64;
    let mut words: Vec<(String, u64)> = total
        .into_iter()
        .filter(|(_, c)| *c >= options.min_count)
        .collect();
    // 多い順、同じなら語の順(毎回同じ ID になるように)
    words.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut vocab = vec!["<unk>".to_string(), "<s>".to_string(), "</s>".to_string()];
    vocab.extend(words.into_iter().map(|(w, _)| w));
    Ok((vocab, unk_types))
}

/// gzip の区切り直した文を1行ずつ読み、学習用の記事の文だけを `f` に渡す。
fn for_each_record(input: &Path, mut f: impl FnMut(&Record)) -> Result<(), Box<dyn Error>> {
    let file = File::open(input).map_err(|e| format!("{} を開けません: {e}", input.display()))?;
    for line in BufReader::with_capacity(1 << 20, MultiGzDecoder::new(file)).lines() {
        let line = line?;
        let record = Record::parse(&line)
            .ok_or_else(|| format!("{} に読めない行があります", input.display()))?;
        if !record.held {
            f(&record);
        }
    }
    Ok(())
}

/// 2. 文を ID の並びにして書く。戻り値は (文の数, 語の数, `<unk>` の数)。
fn encode(
    input: &Path,
    output: &Path,
    vocab: &HashMap<&str, u32>,
) -> Result<(u64, u64, u64), Box<dyn Error>> {
    let mut out = BufWriter::with_capacity(1 << 20, File::create(output)?);
    let (mut sentences, mut tokens, mut unk) = (0, 0, 0);
    for_each_record(input, |record| {
        for (w, (reading, surface)) in record.words.iter().zip(record.word_strings()) {
            let id = if w.known {
                vocab
                    .get(vocab_key(&surface, &reading).as_str())
                    .copied()
                    .unwrap_or(UNK)
            } else {
                UNK
            };
            if id == UNK {
                unk += 1;
            }
            // 書けないときは、あとの flush で失敗するので、ここでは無視する
            let _ = out.write_all(&id.to_le_bytes());
            tokens += 1;
        }
        let _ = out.write_all(&EOS.to_le_bytes());
        sentences += 1;
    })?;
    out.flush()?;
    Ok((sentences, tokens, unk))
}

/// ID の並びのファイルを読み、3-gram (u v w) を1つずつ `f` に渡す。
fn for_each_trigram(path: &Path, mut f: impl FnMut(u32, u32, u32)) -> Result<(), Box<dyn Error>> {
    let mut reader = BufReader::with_capacity(1 << 22, File::open(path)?);
    let mut buf = vec![0u8; 1 << 22];
    let (mut u, mut v) = (BOS, BOS);
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        // 4 バイトずつ読めるよう、端数があれば読み足す
        let mut n = n;
        while n % 4 != 0 {
            let m = reader.read(&mut buf[n..n + (4 - n % 4)])?;
            if m == 0 {
                return Err(format!("{} の長さが 4 の倍数ではありません", path.display()).into());
            }
            n += m;
        }
        for chunk in buf[..n].chunks_exact(4) {
            let w = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            f(u, v, w);
            if w == EOS {
                u = BOS;
                v = BOS;
            } else {
                u = v;
                v = w;
            }
        }
    }
    Ok(())
}

/// 1つの分(真ん中の語が `part` に入る 3-gram)を、すべてのファイルから数える。
fn count_partition(
    files: &[PathBuf],
    part: u32,
    partitions: u32,
) -> Result<FastMap<u64, u32>, String> {
    let mut counts: FastMap<u64, u32> = FastMap::default();
    for file in files {
        for_each_trigram(file, |u, v, w| {
            if partition_of(v, partitions) == part {
                *counts.entry(key3(u, v, w)).or_default() += 1;
            }
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(counts)
}

/// 鍵から3つの ID を取り出す。
fn split3(key: u64) -> (u32, u32, u32) {
    let mask = (1u64 << 21) - 1;
    (
        (key >> 42) as u32,
        ((key >> 21) & mask) as u32,
        (key & mask) as u32,
    )
}

/// 3-gram の回数から、2-gram の続き方の数 c'(v w) = N1+(• v w) を作る。
/// `<s>` のあとの 2-gram は、前に語が来ないので、続き方の数の代わりに回数そのものを使う。
fn continuation_counts(trigrams: &FastMap<u64, u32>) -> FastMap<u64, u64> {
    let mut cont: FastMap<u64, u64> = FastMap::default();
    for (&key, &count) in trigrams {
        let (_, v, w) = split3(key);
        let add = if v == BOS { u64::from(count) } else { 1 };
        *cont.entry(key2(v, w)).or_default() += add;
    }
    cont
}

/// 1つの分から作った、言語モデルの部品。
#[derive(Default)]
struct PartResult {
    trigrams: Vec<(u64, f32)>,
    contexts: Vec<(u64, f32)>,
    bigrams: Vec<(u64, f32)>,
    /// 2-gram の文脈 v の γ2
    gamma2: Vec<(u32, f32)>,
    /// 1-gram の続き方の数 N1+(• w) に足す分(w ごと)
    unigram_cont: Vec<(u32, u64)>,
    distinct_trigrams: u64,
}

/// 1つの分の回数から、α と γ を計算する。
fn estimate(
    trigrams: FastMap<u64, u32>,
    d3: Discounts,
    d2: Discounts,
    options: &Options,
) -> PartResult {
    let mut result = PartResult {
        distinct_trigrams: trigrams.len() as u64,
        ..PartResult::default()
    };
    let cont = continuation_counts(&trigrams);

    // 3-gram: 文脈 (u v) ごとにまとめるため、鍵の順に並べる(同じ文脈の 3-gram が並ぶ)
    let mut list: Vec<(u64, u32)> = trigrams.into_iter().collect();
    list.sort_unstable_by_key(|e| e.0);
    let mut i = 0;
    while i < list.len() {
        let context = list[i].0 >> 21;
        let mut j = i;
        let mut total = 0u64;
        while j < list.len() && list[j].0 >> 21 == context {
            total += u64::from(list[j].1);
            j += 1;
        }
        let mut kept_alpha = 0.0;
        let mut kept_any = false;
        for &(key, count) in &list[i..j] {
            if count < options.min_trigram {
                continue;
            }
            let alpha = (f64::from(count) - d3.of(u64::from(count))) / total as f64;
            kept_alpha += alpha;
            kept_any = true;
            result.trigrams.push((key, alpha as f32));
        }
        if kept_any {
            let (u, v, _) = split3(list[i].0);
            result
                .contexts
                .push((key2(u, v), (1.0 - kept_alpha).max(0.0) as f32));
        }
        i = j;
    }
    drop(list);

    // 2-gram: 文脈 v ごとにまとめる
    let mut list: Vec<(u64, u64)> = cont.into_iter().collect();
    list.sort_unstable_by_key(|e| e.0);
    let mut i = 0;
    while i < list.len() {
        let v = (list[i].0 >> 21) as u32;
        let mut j = i;
        let mut total = 0u64;
        while j < list.len() && (list[j].0 >> 21) as u32 == v {
            total += list[j].1;
            j += 1;
        }
        let mut kept_alpha = 0.0;
        for &(key, count) in &list[i..j] {
            let w = (key & ((1 << 21) - 1)) as u32;
            // 1-gram の続き方の数: w の前に来た語の種類(この 2-gram は1種類)
            result.unigram_cont.push((w, 1));
            if count < u64::from(options.min_bigram) {
                continue;
            }
            let alpha = (count as f64 - d2.of(count)) / total as f64;
            kept_alpha += alpha;
            result.bigrams.push((key, alpha as f32));
        }
        result.gamma2.push((v, (1.0 - kept_alpha).max(0.0) as f32));
        i = j;
    }
    result
}

/// 言語モデルを作る。`work_dir` に ID の並びのファイルを書き、`output` に `.kmlm` を書く。
pub fn count_ngrams(
    inputs: &[PathBuf],
    work_dir: &Path,
    output: &Path,
    meta_json: String,
    options: Options,
) -> Result<Report, Box<dyn Error>> {
    let mut report = Report::default();
    let started = std::time::Instant::now();
    let log = |message: &str| eprintln!("[{:>5.0} 秒] {message}", started.elapsed().as_secs_f64());

    log("語彙を数える");
    let (vocab, unk_types) = build_vocab(inputs, &options)?;
    report.vocab = vocab.len();
    report.unk_types = unk_types;
    log(&format!(
        "語彙 {} 語(<unk> にした語 {unk_types} 種類)",
        vocab.len()
    ));

    log("文を ID の並びにする");
    std::fs::create_dir_all(work_dir)?;
    let index: HashMap<&str, u32> = vocab
        .iter()
        .enumerate()
        .map(|(i, w)| (w.as_str(), i as u32))
        .collect();
    let id_files: Vec<PathBuf> = (0..inputs.len())
        .map(|i| work_dir.join(format!("ids-{i:02}.bin")))
        .collect();
    let encoded: Vec<Result<(u64, u64, u64), String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = inputs
            .iter()
            .zip(&id_files)
            .map(|(input, out)| {
                let index = &index;
                scope.spawn(move || encode(input, out, index).map_err(|e| e.to_string()))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("ID の並びにする処理が止まりました"))
            .collect()
    });
    drop(index);
    for result in encoded {
        let (s, t, u) = result?;
        report.sentences += s;
        report.tokens += t;
        report.unk_tokens += u;
    }
    log(&format!(
        "文 {}、語 {}(<unk> {})",
        report.sentences, report.tokens, report.unk_tokens
    ));

    // 割引を決めるため、最初の分を先に数える(ファイルごとに並べて数え、足し合わせる)
    log("割引を決めるため、最初の分を数える");
    let parts: Vec<Result<FastMap<u64, u32>, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = id_files
            .iter()
            .map(|file| {
                scope.spawn(move || {
                    count_partition(std::slice::from_ref(file), 0, options.partitions)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("数える処理が止まりました"))
            .collect()
    });
    let mut first: FastMap<u64, u32> = FastMap::default();
    for part in parts {
        for (key, count) in part? {
            *first.entry(key).or_default() += count;
        }
    }
    let d3 = Discounts::from_counts(count_of_counts(first.values().map(|&c| u64::from(c))));
    let d2 = Discounts::from_counts(count_of_counts(
        continuation_counts(&first).values().copied(),
    ));
    report.trigram_discounts = Some(d3);
    report.bigram_discounts = Some(d2);
    log(&format!("割引 3-gram {d3:?}、2-gram {d2:?}"));

    let mut builder = NgramBuilder::new(vocab)?;
    let mut unigram_cont = vec![0u64; report.vocab];
    let mut gamma2 = vec![1.0f32; report.vocab];
    let mut absorb = |result: PartResult, builder: &mut NgramBuilder, report: &mut Report| {
        report.distinct_trigrams += result.distinct_trigrams;
        for (key, alpha) in result.trigrams {
            let (u, v, w) = split3(key);
            builder.add_trigram(u, v, w, alpha);
        }
        for (key, gamma) in result.contexts {
            builder.add_context((key >> 21) as u32, (key & ((1 << 21) - 1)) as u32, gamma);
        }
        for (key, alpha) in result.bigrams {
            builder.add_bigram((key >> 21) as u32, (key & ((1 << 21) - 1)) as u32, alpha);
        }
        for (v, g) in result.gamma2 {
            gamma2[v as usize] = g;
        }
        for (w, c) in result.unigram_cont {
            unigram_cont[w as usize] += c;
        }
    };

    absorb(estimate(first, d3, d2, &options), &mut builder, &mut report);
    log(&format!("分 1/{} を終えた", options.partitions));

    // 残りの分を、threads 個ずつ並べて数える
    let rest: Vec<u32> = (1..options.partitions).collect();
    for batch in rest.chunks(options.threads.max(1)) {
        let results: Vec<Result<PartResult, String>> = std::thread::scope(|scope| {
            let handles: Vec<_> = batch
                .iter()
                .map(|&part| {
                    let files = &id_files;
                    scope.spawn(move || {
                        count_partition(files, part, options.partitions)
                            .map(|counts| estimate(counts, d3, d2, &options))
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("数える処理が止まりました"))
                .collect()
        });
        for result in results {
            absorb(result?, &mut builder, &mut report);
        }
        log(&format!(
            "分 {}/{} を終えた",
            batch.last().unwrap_or(&0) + 1,
            options.partitions
        ));
    }

    // 1-gram: p1(w) = (c''(w) − D(c''))/Σc'' + γ1/|V|。<s> は予測しないので 0
    unigram_cont[BOS as usize] = 0;
    let total: u64 = unigram_cont.iter().sum();
    let d1 = Discounts::from_counts(count_of_counts(unigram_cont.iter().copied()));
    report.unigram_discounts = Some(d1);
    let mass: f64 = unigram_cont.iter().map(|&c| d1.of(c)).sum::<f64>() / total.max(1) as f64;
    let uniform = mass / (report.vocab - 1) as f64;
    for (id, &c) in unigram_cont.iter().enumerate() {
        let p1 = if id as u32 == BOS {
            0.0
        } else {
            (c as f64 - d1.of(c)).max(0.0) / total.max(1) as f64 + uniform
        };
        builder.set_unigram(id as u32, p1 as f32, gamma2[id]);
    }

    report.kept = builder.counts();
    log(&format!(
        "書く(語彙・2-gram・文脈・3-gram = {:?})",
        report.kept
    ));
    builder.set_meta_json(meta_json);
    builder.set_unk_types(report.unk_types);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.write_to(output)?;
    log("終わり");
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_dict::ngram::NgramModel;

    fn write_corpus(dir: &Path) -> PathBuf {
        // 3文。「今日 は 晴れ」が2回、「今日 は 雨」が1回
        let lines = [
            "1\ttrain\tきょうははれ\t今日は晴れ\t3,2,1,1,1 1,1,2,2,1 2,2,3,3,1",
            "2\ttrain\tきょうははれ\t今日は晴れ\t3,2,1,1,1 1,1,2,2,1 2,2,3,3,1",
            "3\ttrain\tきょうはあめ\t今日は雨\t3,2,1,1,1 1,1,2,2,1 2,1,3,3,1",
            // 評価用の記事は数えない
            "100\theld\tきょうはくもり\t今日は曇り\t3,2,1,1,1 1,1,2,2,1 3,2,3,3,1",
        ];
        let path = dir.join("aligned-00.tsv.gz");
        let mut gz = flate2::write::GzEncoder::new(
            File::create(&path).unwrap(),
            flate2::Compression::fast(),
        );
        for line in lines {
            writeln!(gz, "{line}").unwrap();
        }
        gz.finish().unwrap();
        path
    }

    #[test]
    fn builds_a_normalized_model() {
        let dir = std::env::temp_dir().join(format!("kinamoci-ngram-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = write_corpus(&dir);
        let output = dir.join("test.kmlm");
        let options = Options {
            min_count: 1,
            min_bigram: 1,
            min_trigram: 1,
            partitions: 3,
            threads: 2,
        };
        let report = count_ngrams(
            &[input],
            &dir.join("work"),
            &output,
            "{}".to_string(),
            options,
        )
        .unwrap();
        assert_eq!(report.sentences, 3);
        assert_eq!(report.tokens, 9);
        // <unk> <s> </s> と、今日・は・晴れ・雨(曇りは評価用の記事にしかない)
        assert_eq!(report.vocab, 7);
        assert_eq!(report.unk_types, 0);

        let model = NgramModel::open(&output).unwrap();
        // 種類が 0 のときは 1 として書く
        assert_eq!(model.unk_types(), 1);
        let kyou = model.word_id("今日", "きょう");
        let ha = model.word_id("は", "は");
        let hare = model.word_id("晴れ", "はれ");
        let ame = model.word_id("雨", "あめ");
        assert_ne!(kyou, UNK);
        // どの文脈でも、すべての語(<s> を除く)の確率の合計は 1
        for (u, v) in [(BOS, BOS), (BOS, kyou), (kyou, ha), (ha, hare), (hare, ame)] {
            let sum: f64 = (0..model.vocab_len() as u32)
                .filter(|&w| w != BOS)
                .map(|w| model.prob(u, v, w))
                .sum();
            assert!((sum - 1.0).abs() < 1e-5, "({u}, {v}) の合計 {sum}");
        }
        // 2回出た「晴れ」のほうが、1回の「雨」より出やすい
        assert!(model.prob(kyou, ha, hare) > model.prob(kyou, ha, ame));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn counts_unk_types() {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-ngram-unk-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = write_corpus(&dir);
        let output = dir.join("test.kmlm");
        // 2回より少ない「雨」だけが <unk> になる(「曇り」は評価用の記事にしかないので数えない)
        let options = Options {
            min_count: 2,
            min_bigram: 1,
            min_trigram: 1,
            partitions: 2,
            threads: 2,
        };
        let report = count_ngrams(
            &[input],
            &dir.join("work"),
            &output,
            "{}".to_string(),
            options,
        )
        .unwrap();
        assert_eq!(report.vocab, 6);
        assert_eq!(report.unk_tokens, 1);
        assert_eq!(report.unk_types, 1);
        let model = NgramModel::open(&output).unwrap();
        assert_eq!(model.unk_types(), 1);
        assert_eq!(model.word_id("雨", "あめ"), UNK);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn discounts() {
        let d = Discounts::from_counts([100, 40, 20, 10]);
        assert!(d.d1 > 0.0 && d.d1 < 1.0);
        assert!(d.d2 > d.d1 && d.d3 > d.d2);
        assert_eq!(Discounts::from_counts([0, 0, 0, 0]).d1, 0.5);
        assert_eq!(count_of_counts([1, 1, 2, 5, 4].into_iter()), [2, 1, 0, 1]);
    }
}

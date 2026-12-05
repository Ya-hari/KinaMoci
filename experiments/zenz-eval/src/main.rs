//! Zenz(ニューラル言語モデル)で変換候補を扱う実験。使い方は README.md。
//!
//! **読み・候補・正解の文字は、標準出力にも、書き出すファイルにも入れない**(自分のテストセットを測っても、中身が残らないように)。
//! 問題は、ファイル名と行の番号と、長さの数字で示す。

#[allow(dead_code)]
#[path = "../../../crates/kinamoci-eval/src/coverage.rs"]
mod coverage;
#[allow(dead_code)]
#[path = "../../../crates/kinamoci-eval/src/metrics.rs"]
mod metrics;
#[allow(dead_code)]
#[path = "../../../crates/kinamoci-eval/src/testset.rs"]
mod testset;
mod zenz;

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::{Args, Parser, Subcommand, ValueEnum};
use kinamoci_core::Converter;
use kinamoci_core::converter::Conversion;
use kinamoci_core::rerank::Rerank;
use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary};
use llama_cpp_2::llama_backend::LlamaBackend;
use serde::{Deserialize, Serialize};

use crate::testset::Case;
use crate::zenz::Zenz;

/// 3-gram の並べ替えで見る候補の数(既存の評価と同じ)。
const LM_CANDIDATES: usize = 50;
/// 何位までを見るか。
const TOP: usize = 10;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Common {
    /// テストセット(.tsv)
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// 辞書(.kmdic)。何度でも指定する
    #[arg(long = "dict", required = true)]
    dictionaries: Vec<PathBuf>,
    /// 連接表(.kmcon)
    #[arg(long)]
    connection: PathBuf,
    /// 3-gram の言語モデル(.kmlm)
    #[arg(long)]
    lm: Option<PathBuf>,
    /// Zenz の重み(.gguf)
    #[arg(long)]
    zenz: Option<PathBuf>,
    /// Zenz の推論のスレッド数
    #[arg(long, default_value_t = 1)]
    threads: i32,
    /// n 問ごとに 1 問を使う
    #[arg(long, default_value_t = 1)]
    every: usize,
}

#[derive(Subcommand)]
enum Command {
    /// 候補ごとの点を計算して、数字だけを JSON に書く(正解率は `report` で出す)
    Score {
        #[command(flatten)]
        common: Common,
        /// Zenz で採点する N-best の数
        #[arg(long, default_value_t = 20)]
        k: usize,
        /// 出力(JSON)
        #[arg(long)]
        out: PathBuf,
    },
    /// `score` の結果から、方式ごとの正解率を出す
    Report {
        /// 重みを決めるのに使う結果(wiki の dev)
        #[arg(long)]
        dev: PathBuf,
        /// 正解率を出す結果
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// 入力ごとの時間を測る(1 つの方式を、1 つのプロセスで)
    Timing {
        #[command(flatten)]
        common: Common,
        #[arg(long)]
        method: Method,
        /// Zenz で採点する候補の数
        #[arg(long, default_value_t = 5)]
        k: usize,
        /// 組み合わせの重み(3-gram、Zenz)
        #[arg(long, default_value_t = 1.0)]
        w_lm: f64,
        #[arg(long, default_value_t = 1.0)]
        w_z: f64,
        /// 暖機の 1 周のほかに測る周の数
        #[arg(long, default_value_t = 1)]
        runs: usize,
    },
    /// 読みの部分の使い回しが、使い回さない計算と同じ点になることを確かめる(公開のテストセットで)
    Selftest {
        #[command(flatten)]
        common: Common,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Method {
    /// N-best だけ
    Plain,
    /// N-best + 3-gram の並べ替え
    Lm,
    /// N-best の上位 k 件を Zenz で並べ替え
    Zenz,
    /// N-best の上位 k 件を、既存のコスト・3-gram・Zenz の組み合わせで並べ替え
    Combo,
    /// Zenz が読みから生成して、辞書で確かめる(通らなければ N-best)
    Greedy,
}

struct Engine {
    converter: Converter,
    lm: Option<NgramModel>,
}

fn open_dictionaries(paths: &[PathBuf]) -> Result<Vec<Dictionary>, Box<dyn Error>> {
    paths
        .iter()
        .map(|p| {
            Dictionary::open(p).map_err(|e| format!("{} を開けません: {e}", p.display()).into())
        })
        .collect()
}

fn engine(common: &Common, need_lm: bool) -> Result<Engine, Box<dyn Error>> {
    let converter = Converter::new(
        open_dictionaries(&common.dictionaries)?,
        Connection::open(&common.connection)?,
    )?;
    let lm = match &common.lm {
        Some(path) if need_lm => Some(NgramModel::open(path)?),
        None if need_lm => return Err("--lm が要ります".into()),
        _ => None,
    };
    Ok(Engine { converter, lm })
}

fn load_cases(common: &Common) -> Result<Vec<Case>, Box<dyn Error>> {
    let mut cases = Vec::new();
    for file in testset::collect_files(&common.inputs)? {
        cases.extend(testset::load(&file)?);
    }
    Ok(cases.into_iter().step_by(common.every.max(1)).collect())
}

fn place(case: &Case) -> String {
    let file = Path::new(&case.file)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{file}:{}", case.line)
}

fn texts(list: &[Conversion]) -> Vec<String> {
    list.iter().map(Conversion::text).collect()
}

/// 生成した表記が、読みと辞書に整合するか(辞書の語と、読みそのままのひらがなだけで組み立てられるか)。
fn verified(index: &coverage::Index<'_>, reading: &str, text: &str) -> bool {
    !text.is_empty() && coverage::analyze(index, reading, text).kind != coverage::Kind::Hole
}

fn rerank(model: &NgramModel) -> Rerank<'_> {
    Rerank {
        model,
        weight: 1.0,
        candidates: LM_CANDIDATES,
    }
}

// ---- score -------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Scored {
    place: String,
    length: usize,
    /// N-best の順の、候補が正解か
    plain: Vec<bool>,
    cost: Vec<i64>,
    lm_log10: Vec<f64>,
    /// Zenz の log P(自然対数)。長すぎて採点できなければ null
    zenz: Vec<Option<f64>>,
    /// 3-gram で並べ替えた順の、上位の候補が正解か
    reranked: Vec<bool>,
    greedy: Greedy,
}

#[derive(Serialize, Deserialize, Default)]
struct Greedy {
    /// 終わりまで生成できた
    finished: bool,
    verified: bool,
    correct: bool,
    /// 生成した表記が、N-best の何番目と同じか
    same_plain: Option<usize>,
    /// 3-gram で並べ替えた順の何番目と同じか
    same_reranked: Option<usize>,
}

#[derive(Serialize, Deserialize)]
struct ScoreFile {
    zenz: String,
    k: usize,
    cases: Vec<Scored>,
}

fn score(common: &Common, k: usize, out: &Path) -> Result<(), Box<dyn Error>> {
    let engine = engine(common, true)?;
    let lm = engine.lm.as_ref().ok_or("--lm が要ります")?;
    let dictionaries = open_dictionaries(&common.dictionaries)?;
    let index = coverage::Index::new(&dictionaries);
    let backend = LlamaBackend::init()?;
    let path = common.zenz.as_ref().ok_or("--zenz が要ります")?;
    let model = zenz::load_model(&backend, path)?;
    let mut zenz = Zenz::new(&backend, &model, common.threads)?;
    let cases = load_cases(common)?;
    let start = Instant::now();
    let mut scored = Vec::with_capacity(cases.len());
    for (number, case) in cases.iter().enumerate() {
        let plain = engine.converter.nbest(&case.reading, k.max(TOP));
        let plain_texts = texts(&plain);
        let lm_rerank = rerank(lm);
        let reranked: Vec<String> = engine
            .converter
            .nbest_reranked(&case.reading, TOP, &lm_rerank)
            .iter()
            .map(|r| r.conversion.text())
            .collect();
        let top: Vec<String> = plain_texts.iter().take(k).cloned().collect();
        let z = zenz.score(&case.reading, &top)?;
        let generated = zenz.greedy(&case.reading)?;
        let greedy = match &generated {
            Some(text) => Greedy {
                finished: true,
                verified: verified(&index, &case.reading, text),
                correct: case.expected.contains(text),
                same_plain: plain_texts.iter().position(|t| t == text),
                same_reranked: reranked.iter().position(|t| t == text),
            },
            None => Greedy::default(),
        };
        scored.push(Scored {
            place: place(case),
            length: case.reading.chars().count(),
            plain: plain_texts
                .iter()
                .map(|t| case.expected.contains(t))
                .collect(),
            cost: plain.iter().map(|c| c.cost).collect(),
            lm_log10: plain.iter().map(|c| lm_rerank.log10(c)).collect(),
            zenz: z,
            reranked: reranked.iter().map(|t| case.expected.contains(t)).collect(),
            greedy,
        });
        if (number + 1) % 100 == 0 {
            eprintln!(
                "  {} / {} 問({:.0} 秒)",
                number + 1,
                cases.len(),
                start.elapsed().as_secs_f64()
            );
        }
    }
    let file = ScoreFile {
        zenz: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        k,
        cases: scored,
    };
    std::fs::write(out, serde_json::to_string(&file)?)?;
    println!(
        "{} 問を採点して {} に書きました({:.0} 秒)",
        file.cases.len(),
        out.display(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

// ---- report ------------------------------------------------------------------

/// 順に並んだ「正解か」の一覧から、(1 位が正解, 10 位以内に正解) を返す。
fn judge(list: impl Iterator<Item = bool>) -> (bool, bool) {
    let list: Vec<bool> = list.take(TOP).collect();
    (list.first() == Some(&true), list.contains(&true))
}

/// N-best の上位 k 件を `key` の小さい順に並べ替え、残りはそのまま続ける。
fn reorder(case: &Scored, k: usize, key: impl Fn(usize) -> f64) -> Vec<bool> {
    let k = k.min(case.zenz.len()).min(case.plain.len());
    let mut head: Vec<usize> = (0..k).collect();
    head.sort_by(|&a, &b| key(a).total_cmp(&key(b)));
    head.into_iter()
        .chain(k..case.plain.len())
        .map(|i| case.plain[i])
        .collect()
}

fn zenz_order(case: &Scored, k: usize) -> Vec<bool> {
    reorder(case, k, |i| -case.zenz[i].unwrap_or(f64::NEG_INFINITY))
}

fn combo_order(case: &Scored, k: usize, w_lm: f64, w_z: f64) -> Vec<bool> {
    reorder(case, k, |i| {
        // 3-gram の並べ替え(変換のコスト + 重み × −log10 P × 1000)に、Zenz の点を同じ尺度で足す
        let z = case.zenz[i].map_or(1e9, |z| -z / std::f64::consts::LN_10 * 1000.0);
        case.cost[i] as f64 - w_lm * case.lm_log10[i] * 1000.0 + w_z * z
    })
}

/// 生成が確かめを通れば先頭にして、残りは `base`(同じ表記は除く)。通らなければ `base` のまま。
fn greedy_order(greedy: &Greedy, base: &[bool], same: Option<usize>) -> Vec<bool> {
    if !greedy.verified {
        return base.to_vec();
    }
    std::iter::once(greedy.correct)
        .chain(
            base.iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != same)
                .map(|(_, &c)| c),
        )
        .collect()
}

fn rates(cases: &[Scored], order: impl Fn(&Scored) -> Vec<bool>) -> (f64, f64) {
    let (mut top1, mut top10) = (0, 0);
    for case in cases {
        let (a, b) = judge(order(case).into_iter());
        top1 += usize::from(a);
        top10 += usize::from(b);
    }
    let n = cases.len().max(1) as f64;
    (top1 as f64 * 100.0 / n, top10 as f64 * 100.0 / n)
}

fn load_scores(path: &Path) -> Result<ScoreFile, Box<dyn Error>> {
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

const CANDIDATE_COUNTS: [usize; 4] = [3, 5, 10, 20];

fn report(dev: &Path, files: &[PathBuf]) -> Result<(), Box<dyn Error>> {
    let dev = load_scores(dev)?;
    // 組み合わせの重みは、dev の 1 位(同じなら 10 位以内)が最も高いものにする
    let mut weights = Vec::new();
    for k in CANDIDATE_COUNTS {
        let mut best = (f64::MIN, f64::MIN, 0.0, 0.0);
        for w_lm in [0.0, 0.5, 1.0] {
            for w_z in [0.1, 0.25, 0.5, 1.0, 2.0, 4.0] {
                let (a, b) = rates(&dev.cases, |c| combo_order(c, k, w_lm, w_z));
                if (a, b) > (best.0, best.1) {
                    best = (a, b, w_lm, w_z);
                }
            }
        }
        println!(
            "組み合わせの重み(dev {} 問、候補 {k}): 3-gram {}、Zenz {}(dev の 1 位 {:.1}%)",
            dev.cases.len(),
            best.2,
            best.3,
            best.0
        );
        weights.push((k, best.2, best.3));
    }
    for path in files {
        let file = load_scores(path)?;
        let cases = &file.cases;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "\n== {}({} 問、{})  1 位 / 10 位以内 (%)",
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            cases.len(),
            file.zenz
        );
        let mut row = |name: String, r: (f64, f64)| {
            let _ = writeln!(out, "  {name:<36} {:5.1} / {:5.1}", r.0, r.1);
        };
        row("N-best だけ".into(), rates(cases, |c| c.plain.clone()));
        row("N-best + 3-gram".into(), rates(cases, |c| c.reranked.clone()));
        for k in CANDIDATE_COUNTS {
            row(format!("Zenz で並べ替え(候補 {k})"), rates(cases, |c| zenz_order(c, k)));
        }
        for &(k, w_lm, w_z) in &weights {
            row(
                format!("組み合わせ(候補 {k}、{w_lm}・{w_z})"),
                rates(cases, |c| combo_order(c, k, w_lm, w_z)),
            );
        }
        row(
            "Zenz の生成 → 確かめ → N-best".into(),
            rates(cases, |c| greedy_order(&c.greedy, &c.plain, c.greedy.same_plain)),
        );
        row(
            "Zenz の生成 → 確かめ → 3-gram".into(),
            rates(cases, |c| greedy_order(&c.greedy, &c.reranked, c.greedy.same_reranked)),
        );
        let n = cases.len().max(1) as f64;
        let count = |f: fn(&Greedy) -> bool| cases.iter().filter(|c| f(&c.greedy)).count();
        let passed = count(|g| g.verified);
        let _ = writeln!(
            out,
            "  生成: 終わりまで {:.1}%、確かめを通過 {:.1}%、生成そのものが正解 {:.1}%、通過したものの正解 {:.1}%、通らなかったが正解 {} 問",
            count(|g| g.finished) as f64 * 100.0 / n,
            passed as f64 * 100.0 / n,
            count(|g| g.correct) as f64 * 100.0 / n,
            count(|g| g.verified && g.correct) as f64 * 100.0 / passed.max(1) as f64,
            count(|g| !g.verified && g.correct)
        );
        print!("{out}");
    }
    Ok(())
}

// ---- timing ------------------------------------------------------------------

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn sorted(values: impl IntoIterator<Item = f64>) -> Vec<f64> {
    let mut v: Vec<f64> = values.into_iter().collect();
    v.sort_by(f64::total_cmp);
    v
}

/// このプロセス(全スレッド)が使った CPU の時間(ms)。Linux だけ。
fn cpu_millis() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = &stat[stat.rfind(')')? + 2..];
    let fields: Vec<&str> = rest.split(' ').collect();
    // utime と stime(100 分の 1 秒単位)
    let ticks: u64 = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    Some(ticks as f64 * 10.0)
}

fn peak_memory_mib() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<f64>().ok()? / 1024.0)
}

struct TimingOptions {
    method: Method,
    k: usize,
    w_lm: f64,
    w_z: f64,
    runs: usize,
}

fn timing(common: &Common, options: &TimingOptions) -> Result<(), Box<dyn Error>> {
    let &TimingOptions {
        method,
        k,
        w_lm,
        w_z,
        runs,
    } = options;
    let load = Instant::now();
    let need_lm = matches!(method, Method::Lm | Method::Combo);
    let engine = engine(common, need_lm)?;
    let engine_load = load.elapsed().as_secs_f64() * 1000.0;
    let dictionaries = open_dictionaries(&common.dictionaries)?;
    let index = (method == Method::Greedy).then(|| coverage::Index::new(&dictionaries));
    let uses_zenz = matches!(method, Method::Zenz | Method::Combo | Method::Greedy);
    let backend = LlamaBackend::init()?;
    let zenz_load = Instant::now();
    let model = match (&common.zenz, uses_zenz) {
        (Some(path), true) => Some(zenz::load_model(&backend, path)?),
        (None, true) => return Err("--zenz が要ります".into()),
        _ => None,
    };
    let mut zenz = match &model {
        Some(model) => Some(Zenz::new(&backend, model, common.threads)?),
        None => None,
    };
    let zenz_load = zenz_load.elapsed().as_secs_f64() * 1000.0;
    let cases = load_cases(common)?;

    let mut convert = |reading: &str| -> Result<usize, Box<dyn Error>> {
        Ok(match method {
            Method::Plain => engine.converter.nbest(reading, TOP).len(),
            Method::Lm => {
                let lm = engine.lm.as_ref().ok_or("--lm が要ります")?;
                engine
                    .converter
                    .nbest_reranked(reading, TOP, &rerank(lm))
                    .len()
            }
            Method::Zenz | Method::Combo => {
                let zenz = zenz.as_mut().ok_or("--zenz が要ります")?;
                let list = engine.converter.nbest(reading, k.max(TOP));
                let head: Vec<String> = list.iter().take(k).map(Conversion::text).collect();
                let z = zenz.score(reading, &head)?;
                let mut order: Vec<(f64, usize)> = z
                    .iter()
                    .enumerate()
                    .map(|(i, z)| {
                        let z = z.map_or(1e9, |z| -z);
                        let key = match (&engine.lm, method) {
                            (Some(lm), Method::Combo) => {
                                list[i].cost as f64 - w_lm * rerank(lm).log10(&list[i]) * 1000.0
                                    + w_z * z / std::f64::consts::LN_10 * 1000.0
                            }
                            _ => z,
                        };
                        (key, i)
                    })
                    .collect();
                order.sort_by(|a, b| a.0.total_cmp(&b.0));
                order.len()
            }
            Method::Greedy => {
                let zenz = zenz.as_mut().ok_or("--zenz が要ります")?;
                let list = engine.converter.nbest(reading, TOP);
                let generated = zenz.greedy(reading)?;
                let ok = match (&generated, &index) {
                    (Some(text), Some(index)) => verified(index, reading, text),
                    _ => false,
                };
                list.len() + usize::from(ok)
            }
        })
    };

    // 暖機
    let warm = Instant::now();
    for case in &cases {
        std::hint::black_box(convert(&case.reading)?);
    }
    let warm = warm.elapsed().as_secs_f64() * 1000.0;
    let mut times: Vec<Vec<f64>> = vec![Vec::new(); cases.len()];
    let cpu_start = cpu_millis();
    for _ in 0..runs {
        for (case, own) in cases.iter().zip(&mut times) {
            let start = Instant::now();
            std::hint::black_box(convert(&case.reading)?);
            own.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let cpu = cpu_start
        .zip(cpu_millis())
        .map(|(a, b)| (b - a) / (runs * cases.len()).max(1) as f64);

    println!(
        "方式 {method:?}、候補 {k}、スレッド {}、問題 {}、暖機 1 周 + 測定 {runs} 周",
        common.threads,
        cases.len()
    );
    println!(
        "読み込み: エンジン {engine_load:.0} ms、Zenz {}、暖機の周の合計 {warm:.0} ms",
        if uses_zenz {
            format!("{zenz_load:.0} ms")
        } else {
            "なし".into()
        }
    );
    for run in 0..runs {
        let v = sorted(times.iter().map(|t| t[run]));
        println!(
            "  周 {}: 平均 {:.1} p50 {:.1} p90 {:.1} p99 {:.1} 最大 {:.1} (ms)",
            run + 1,
            v.iter().sum::<f64>() / v.len().max(1) as f64,
            percentile(&v, 0.5),
            percentile(&v, 0.9),
            percentile(&v, 0.99),
            percentile(&v, 1.0)
        );
    }
    let medians = sorted(times.iter().map(|t| percentile(&sorted(t.iter().copied()), 0.5)));
    let wall = medians.iter().sum::<f64>() / medians.len().max(1) as f64;
    println!(
        "問題ごとの中央値: p50 {:.1} p90 {:.1} p99 {:.1} 最大 {:.1} 平均 {wall:.1} (ms)",
        percentile(&medians, 0.5),
        percentile(&medians, 0.9),
        percentile(&medians, 0.99),
        percentile(&medians, 1.0)
    );
    match cpu {
        Some(cpu) => println!("CPU 時間: 1 問あたり平均 {cpu:.1} ms"),
        None => println!("CPU 時間: この OS では取れません"),
    }
    if let Some(mib) = peak_memory_mib() {
        println!("メモリの最大使用量(VmHWM): {mib:.0} MiB");
    }
    let mut slow: Vec<(f64, usize)> = times
        .iter()
        .enumerate()
        .map(|(i, t)| (percentile(&sorted(t.iter().copied()), 0.5), i))
        .collect();
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("遅い順の上位 5 件(長さと時間 ms)");
    for (time, i) in slow.iter().take(5) {
        println!("  長さ {:>4}  {time:.1}", cases[*i].reading.chars().count());
    }
    Ok(())
}

fn selftest(common: &Common) -> Result<(), Box<dyn Error>> {
    let engine = engine(common, false)?;
    let backend = LlamaBackend::init()?;
    let model = zenz::load_model(&backend, common.zenz.as_ref().ok_or("--zenz が要ります")?)?;
    let mut zenz = Zenz::new(&backend, &model, common.threads)?;
    // 使い回さない計算との差の最大: [候補をまとめた(列 0)、まとめた(コピーした列)、1 件ずつ]
    let mut max_diff = [0.0_f64; 3];
    let mut count = 0;
    let mut order_changes = 0;
    // 使い回しのあり・なしで、Zenz だけで並べ替えたときの 1 位が正解の問題数
    let mut correct = [0usize; 2];
    // 生成が終わりまで出た問題と、正解の問題
    let mut generated = [0usize; 2];
    let cases = load_cases(common)?;
    for case in &cases {
        if let Some(text) = zenz.greedy(&case.reading)? {
            generated[0] += 1;
            generated[1] += usize::from(case.expected.contains(&text));
        }
        let candidates = texts(&engine.converter.nbest(&case.reading, 20));
        let shared = zenz.score(&case.reading, &candidates)?;
        let mut naive = Vec::new();
        for (i, (candidate, shared)) in candidates.iter().zip(&shared).enumerate() {
            let value = zenz.score_naive(&case.reading, candidate)?;
            let single = zenz.score(&case.reading, std::slice::from_ref(candidate))?[0];
            let diff = |v: Option<f64>| (value - v.unwrap_or(f64::INFINITY)).abs();
            let slot = usize::from(i > 0);
            max_diff[slot] = max_diff[slot].max(diff(*shared));
            max_diff[2] = max_diff[2].max(diff(single));
            naive.push(value);
            count += 1;
        }
        let best = |v: &[f64]| (0..v.len()).max_by(|&a, &b| v[a].total_cmp(&v[b]));
        let shared: Vec<f64> = shared.iter().map(|s| s.unwrap_or(f64::MIN)).collect();
        order_changes += usize::from(best(&shared) != best(&naive));
        for (slot, values) in [&shared, &naive].into_iter().enumerate() {
            correct[slot] += usize::from(
                best(values).is_some_and(|i| case.expected.contains(&candidates[i])),
            );
        }
    }
    println!(
        "候補 {count} 件: 使い回さない計算との点の差の最大: まとめた列 0 {:.5}、まとめたほかの列 {:.5}、1 件ずつ {:.5}。1 位が変わった問題 {order_changes}",
        max_diff[0], max_diff[1], max_diff[2]
    );
    println!(
        "Zenz だけで並べ替えた 1 位が正解: 使い回しあり {}、なし {}({} 問)",
        correct[0],
        correct[1],
        cases.len()
    );
    println!(
        "生成: 終わりまで {}、正解 {}({} 問)",
        generated[0],
        generated[1],
        cases.len()
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    match Cli::parse().command {
        Command::Score { common, k, out } => score(&common, k.min(zenz::MAX_CANDIDATES), &out),
        Command::Report { dev, files } => report(&dev, &files),
        Command::Timing {
            common,
            method,
            k,
            w_lm,
            w_z,
            runs,
        } => timing(
            &common,
            &TimingOptions {
                method,
                k,
                w_lm,
                w_z,
                runs: runs.max(1),
            },
        ),
        Command::Selftest { common } => selftest(&common),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scored(plain: &[bool], zenz: &[f64]) -> Scored {
        Scored {
            place: "x:1".into(),
            length: 3,
            plain: plain.to_vec(),
            cost: (0..plain.len() as i64).map(|i| i * 100).collect(),
            lm_log10: vec![-1.0; plain.len()],
            zenz: zenz.iter().map(|&z| Some(z)).collect(),
            reranked: plain.to_vec(),
            greedy: Greedy::default(),
        }
    }

    #[test]
    fn zenz_reorders_only_the_top_k() {
        let case = scored(&[false, false, true], &[-9.0, -5.0, -1.0]);
        assert_eq!(zenz_order(&case, 3), vec![true, false, false]);
        assert_eq!(zenz_order(&case, 2), vec![false, false, true]);
    }

    #[test]
    fn combo_with_zero_zenz_weight_keeps_the_cost_order() {
        let case = scored(&[true, false], &[-9.0, -1.0]);
        assert_eq!(combo_order(&case, 2, 1.0, 0.0), vec![true, false]);
        assert_eq!(combo_order(&case, 2, 0.0, 1.0), vec![false, true]);
    }

    #[test]
    fn a_verified_generation_goes_first_without_duplicates() {
        let greedy = Greedy {
            finished: true,
            verified: true,
            correct: true,
            same_plain: Some(1),
            same_reranked: None,
        };
        assert_eq!(
            greedy_order(&greedy, &[false, true, false], greedy.same_plain),
            vec![true, false, false]
        );
        let rejected = Greedy::default();
        assert_eq!(greedy_order(&rejected, &[false, true], None), vec![false, true]);
    }
}

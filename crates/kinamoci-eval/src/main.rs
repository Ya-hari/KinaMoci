//! 評価ツール。テストセットを変換して、正解率を測る。
//!
//! ```text
//! kinamoci-eval                                          # data/eval の .tsv を評価
//! kinamoci-eval data/eval work/eval-private --failures   # 自分のテストセットも。1位が違った問題も出す
//! kinamoci-eval --save work/eval-result.json             # 結果を JSON に書く
//! kinamoci-eval --compare data/eval/baseline/mozc.json   # 基準と比べる
//! ```
//!
//! テストセットの形式と指標は data/eval/README.md にある。

mod metrics;
mod testset;

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::path::{Path, PathBuf};

use clap::Parser;
use kinamoci_core::Converter;
use kinamoci_core::penalty::Penalties;
use kinamoci_core::rerank::Rerank;
use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary};
use serde::{Deserialize, Serialize};

use crate::metrics::{CaseResult, Summary, summarize};

/// KinaMoci の変換の正解率を測る
#[derive(Parser)]
#[command(name = "kinamoci-eval", version)]
struct Cli {
    /// テストセット(.tsv)か、それを置いたディレクトリ
    #[arg(default_value = "data/eval")]
    inputs: Vec<PathBuf>,

    /// 辞書(.kmdic)。何度でも指定できる
    #[arg(long = "dict", default_value = "build/base-mozc.kmdic")]
    dictionaries: Vec<PathBuf>,

    /// 連接表(.kmcon)
    #[arg(long, default_value = "build/mozc.kmcon")]
    connection: PathBuf,

    /// 何位までの候補を見るか
    #[arg(short = 'n', long, default_value_t = 10)]
    nbest: usize,

    /// 1位が正解でなかった問題を出す
    #[arg(long)]
    failures: bool,

    /// 結果を JSON に書く。自分のテストセットの結果は work/ の下に書くこと(文章がそのまま入るため)
    #[arg(long)]
    save: Option<PathBuf>,

    /// 前に保存した結果(JSON)と比べる
    #[arg(long)]
    compare: Option<PathBuf>,

    /// ペナルティ(記号・ひらがなとカタカナの混ざり・文の終わりの接頭詞)を使わない
    #[arg(long)]
    no_penalties: bool,

    /// 記号だけの語を、読みの一部に使うときのペナルティ
    #[arg(long)]
    symbol_penalty: Option<i16>,

    /// ひらがな1文字の語とカタカナの語が隣り合うときのペナルティ
    #[arg(long)]
    mixed_script_penalty: Option<i16>,

    /// 接頭詞で文が終わるときのペナルティ
    #[arg(long)]
    prefix_at_end_penalty: Option<i16>,

    /// 語のつながりの統計(.kmlm)。渡すと、N-best をこれで並べ替える
    #[arg(long)]
    lm: Option<PathBuf>,

    /// 言語モデルの重み。カンマで区切って複数渡すと、それぞれで評価する(dev で重みを決めるとき)。
    /// 最後の重みだけは、`言語モデルの重み` の行ではなく、そのあとの表(`全体` の行)に出る。
    /// 全部を同じ形の行で見たいときは、最後の重みをもう一度渡す
    #[arg(long, value_delimiter = ',', default_value = "1.0")]
    lm_weight: Vec<f64>,

    /// 並べ替える候補の数
    #[arg(long, default_value_t = 50)]
    lm_candidates: usize,
}

impl Cli {
    /// 引数から、使うペナルティを決める。
    fn penalties(&self) -> Penalties {
        let mut p = if self.no_penalties {
            Penalties::none()
        } else {
            Penalties::default()
        };
        // if let Some(v) = .. で、引数があったものだけ上書きする
        if let Some(v) = self.symbol_penalty {
            p.symbol = v;
        }
        if let Some(v) = self.mixed_script_penalty {
            p.mixed_script = v;
        }
        if let Some(v) = self.prefix_at_end_penalty {
            p.prefix_at_end = v;
        }
        p
    }
}

/// 保存する結果。
#[derive(Serialize, Deserialize)]
struct Report {
    format: String,
    version: u32,
    /// 何位までの候補を見たか
    n: usize,
    /// 使った辞書と連接表
    data: Vec<DataInfo>,
    /// 使ったペナルティの大きさ(名前 → 値)。古い結果にはない
    #[serde(default)]
    penalties: BTreeMap<String, i16>,
    /// 使った言語モデルと重み(使わなければ None)
    #[serde(default)]
    lm: Option<LmInfo>,
    summary: Summary,
    tags: BTreeMap<String, Summary>,
    cases: Vec<CaseResult>,
}

/// 使った言語モデルの情報。
#[derive(Serialize, Deserialize)]
struct LmInfo {
    path: String,
    weight: f64,
    candidates: usize,
}

/// 辞書か連接表の情報(META から)。
#[derive(Serialize, Deserialize)]
struct DataInfo {
    path: String,
    name: String,
    /// 元データのリビジョン(出典の ID → リビジョン)
    revisions: BTreeMap<String, String>,
}

impl DataInfo {
    fn from_meta(path: &Path, meta_json: &str) -> DataInfo {
        let meta: serde_json::Value = serde_json::from_str(meta_json).unwrap_or_default();
        let mut revisions = BTreeMap::new();
        if let Some(sources) = meta["sources"].as_array() {
            for source in sources {
                // `if let (Some(a), Some(b)) = (..)` で、2つとも取り出せたときだけ使う
                if let (Some(id), Some(revision)) =
                    (source["id"].as_str(), source["revision"].as_str())
                {
                    revisions.insert(id.to_string(), revision.to_string());
                }
            }
        }
        DataInfo {
            path: path.to_string_lossy().replace('\\', "/"),
            name: meta["name"].as_str().unwrap_or("").to_string(),
            revisions,
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();

    let mut cases = Vec::new();
    let files = testset::collect_files(&cli.inputs)?;
    if files.is_empty() {
        return Err("テストセット(.tsv)が見つかりません".into());
    }
    for file in &files {
        let loaded = testset::load(file)?;
        println!("{}  {} 問", testset::display_path(file), loaded.len());
        cases.extend(loaded);
    }

    let mut dictionaries = Vec::new();
    let mut data = Vec::new();
    for path in &cli.dictionaries {
        let dict =
            Dictionary::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?;
        data.push(DataInfo::from_meta(path, dict.meta_json()));
        dictionaries.push(dict);
    }
    let connection = Connection::open(&cli.connection)
        .map_err(|e| format!("{} を開けません: {e}", cli.connection.display()))?;
    data.push(DataInfo::from_meta(&cli.connection, connection.meta_json()));
    let mut converter = Converter::new(dictionaries, connection)?;
    converter.set_penalties(cli.penalties());
    let p = converter.penalties();
    println!(
        "ペナルティ: 記号 {}、ひらがなとカタカナの混ざり {}、文の終わりの接頭詞 {}",
        p.symbol, p.mixed_script, p.prefix_at_end
    );

    let model = match &cli.lm {
        Some(path) => Some(
            NgramModel::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?,
        ),
        None => None,
    };
    // 重みを複数渡されたら、最後以外は表だけを出す(dev で重みを比べるため)
    let weights: Vec<Option<f64>> = match &model {
        Some(_) => cli.lm_weight.iter().copied().map(Some).collect(),
        None => vec![None],
    };
    let (last_weight, other_weights) = weights.split_last().expect("重みが1つもありません");
    for &weight in other_weights {
        let results = evaluate(
            &converter,
            &cases,
            cli.nbest,
            model.as_ref(),
            weight,
            cli.lm_candidates,
        );
        let (summary, _) = summarize(&results);
        println!(
            "言語モデルの重み {:>5}: 1位 {}、{}位以内 {}、文字単位 {}",
            weight.unwrap_or(0.0),
            percent(summary.top1),
            cli.nbest,
            percent(summary.top_n),
            percent(summary.char_accuracy)
        );
    }
    let weight = *last_weight;
    if let Some(w) = weight {
        println!(
            "言語モデル: {}(重み {w}、候補 {} 件を並べ替え)",
            cli.lm
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            cli.lm_candidates
        );
    }

    let start = std::time::Instant::now();
    let results = evaluate(
        &converter,
        &cases,
        cli.nbest,
        model.as_ref(),
        weight,
        cli.lm_candidates,
    );
    let elapsed = start.elapsed();

    let (summary, tags) = summarize(&results);
    println!();
    print_table(&summary, &tags, cli.nbest);
    println!(
        "\n変換にかかった時間: 合計 {:.2} 秒、1問あたり {:.2} ミリ秒",
        elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1000.0 / results.len().max(1) as f64
    );

    if cli.failures {
        print_failures(&results);
    }

    let report = Report {
        format: "kinamoci-eval".to_string(),
        version: 0,
        n: cli.nbest,
        data,
        lm: cli.lm.as_ref().zip(weight).map(|(path, weight)| LmInfo {
            path: testset::display_path(path),
            weight,
            candidates: cli.lm_candidates,
        }),
        penalties: BTreeMap::from([
            ("symbol".to_string(), p.symbol),
            ("mixed_script".to_string(), p.mixed_script),
            ("prefix_at_end".to_string(), p.prefix_at_end),
        ]),
        summary,
        tags,
        cases: results,
    };

    if let Some(path) = &cli.compare {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
        let baseline: Report =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        print_comparison(path, &baseline, &report);
    }

    if let Some(path) = &cli.save {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // 最後に改行を付けて書く(Git で差分を見やすくするため)
        std::fs::write(path, serde_json::to_string_pretty(&report)? + "\n")?;
        println!("\n結果を {} に書きました", path.display());
    }
    Ok(())
}

/// テストセットを変換して採点する。`model` を渡すと、N-best をそれで並べ替える。
fn evaluate(
    converter: &Converter,
    cases: &[testset::Case],
    nbest: usize,
    model: Option<&NgramModel>,
    weight: Option<f64>,
    candidates: usize,
) -> Vec<CaseResult> {
    let rerank = model.zip(weight).map(|(model, weight)| Rerank {
        model,
        weight,
        candidates,
    });
    cases
        .iter()
        .map(|case| {
            let texts: Vec<String> = match &rerank {
                Some(r) => converter
                    .nbest_reranked(&case.reading, nbest, r)
                    .iter()
                    .map(|c| c.conversion.text())
                    .collect(),
                None => converter
                    .nbest(&case.reading, nbest)
                    .iter()
                    .map(|c| c.text())
                    .collect(),
            };
            CaseResult::score(case, &texts)
        })
        .collect()
}

fn percent(ratio: f64) -> String {
    format!("{:.1}%", ratio * 100.0)
}

/// 端末での表示の幅(全角の文字は2、半角は1と数える)。
fn display_width(text: &str) -> usize {
    text.chars()
        .map(|c| if (c as u32) < 0x1100 { 1 } else { 2 })
        .sum()
}

/// 表示の幅が `width` になるよう空白を足す。`left` なら左に寄せる。
// `format!("{:>8}")` の幅は文字の数で数えるので、全角の文字があると列がずれる。そのため自分で数える
fn pad(text: &str, width: usize, left: bool) -> String {
    let space = " ".repeat(width.saturating_sub(display_width(text)));
    if left {
        format!("{text}{space}")
    } else {
        format!("{space}{text}")
    }
}

fn print_table(summary: &Summary, tags: &BTreeMap<String, Summary>, n: usize) {
    let columns = [
        "問題数".to_string(),
        "1位".to_string(),
        format!("{n}位以内"),
        "文字単位".to_string(),
        "平均順位".to_string(),
        "不要な候補".to_string(),
    ];
    let print_row = |name: &str, cells: &[String]| {
        let cells: Vec<String> = cells.iter().map(|c| pad(c, 12, false)).collect();
        println!("{}{}", pad(name, 12, true), cells.join(""));
    };
    print_row("", &columns);
    let row = |name: &str, s: &Summary| {
        let rank = s.mean_rank.map_or("-".to_string(), |r| format!("{r:.2}"));
        // unwanted を書いた問題がなければ「-」
        let unwanted = if s.unwanted_cases == 0 {
            "-".to_string()
        } else {
            s.unwanted_hits.to_string()
        };
        print_row(
            name,
            &[
                s.cases.to_string(),
                percent(s.top1),
                percent(s.top_n),
                percent(s.char_accuracy),
                rank,
                unwanted,
            ],
        );
    };
    row("全体", summary);
    for (tag, s) in tags {
        row(tag, s);
    }
}

fn print_failures(results: &[CaseResult]) {
    // `filter` で、1位が正解でない問題だけを残す
    let failures: Vec<&CaseResult> = results.iter().filter(|r| !r.is_top1()).collect();
    println!("\n1位が正解でなかった問題({} 問)", failures.len());
    for r in failures {
        let rank = r
            .rank
            .map_or("圏外".to_string(), |rank| format!("{rank}位"));
        println!("  {}:{}  {}", r.file, r.line, r.reading);
        println!("    正解 {}({rank})", r.expected.join(" | "));
        println!("    1位  {}", r.top1);
    }

    let unwanted: Vec<&CaseResult> = results
        .iter()
        .filter(|r| !r.unwanted_hits.is_empty())
        .collect();
    println!("\n出てほしくない候補が出た問題({} 問)", unwanted.len());
    for r in unwanted {
        println!("  {}:{}  {}", r.file, r.line, r.reading);
        println!("    {}", r.unwanted_hits.join(" | "));
    }
}

/// 問題を見分けるためのキー(読みと正解)。
fn key(result: &CaseResult) -> (String, String) {
    (result.reading.clone(), result.expected.join("|"))
}

/// 順位の比べやすい値(小さいほどよい。圏外は一番大きい)。
fn rank_value(rank: Option<usize>) -> usize {
    rank.unwrap_or(usize::MAX)
}

fn print_comparison(path: &Path, baseline: &Report, current: &Report) {
    println!("\n{} との比較", path.display());
    if baseline.n != current.n {
        println!(
            "  (基準は {} 位まで、今回は {} 位までを見ています)",
            baseline.n, current.n
        );
    }
    let delta = |name: &str, before: f64, after: f64| {
        println!(
            "  {} {:>7} → {:>7}  ({:+.1})",
            pad(name, 10, true),
            percent(before),
            percent(after),
            (after - before) * 100.0
        );
    };
    delta("1位", baseline.summary.top1, current.summary.top1);
    delta("N位以内", baseline.summary.top_n, current.summary.top_n);
    delta(
        "文字単位",
        baseline.summary.char_accuracy,
        current.summary.char_accuracy,
    );
    println!(
        "  {} {:>7} → {:>7}  ({:+})",
        pad("不要な候補", 10, true),
        baseline.summary.unwanted_hits,
        current.summary.unwanted_hits,
        current.summary.unwanted_hits as i64 - baseline.summary.unwanted_hits as i64
    );

    let before: HashMap<(String, String), &CaseResult> =
        baseline.cases.iter().map(|r| (key(r), r)).collect();
    let mut better = Vec::new();
    let mut worse = Vec::new();
    let mut new = 0;
    for result in &current.cases {
        // `match` で、基準にあったかどうかと、順位の比べた結果で分ける
        match before.get(&key(result)) {
            None => new += 1,
            Some(old) => match rank_value(result.rank).cmp(&rank_value(old.rank)) {
                std::cmp::Ordering::Less => better.push((*old, result)),
                std::cmp::Ordering::Greater => worse.push((*old, result)),
                std::cmp::Ordering::Equal => {}
            },
        }
    }
    let show = |title: &str, list: &[(&CaseResult, &CaseResult)]| {
        println!("  {title}({} 問)", list.len());
        for (old, now) in list {
            let rank = |r: Option<usize>| r.map_or("圏外".to_string(), |r| format!("{r}位"));
            println!(
                "    {}  {} → {}  1位: {} → {}",
                now.reading,
                rank(old.rank),
                rank(now.rank),
                old.top1,
                now.top1
            );
        }
    };
    show("順位がよくなった問題", &better);
    show("順位が悪くなった問題", &worse);

    // 出てほしくない候補の数が変わった問題
    let changed: Vec<(&CaseResult, &CaseResult)> = current
        .cases
        .iter()
        .filter_map(|now| before.get(&key(now)).map(|old| (*old, now)))
        .filter(|(old, now)| old.unwanted_hits.len() != now.unwanted_hits.len())
        .collect();
    println!("  不要な候補の数が変わった問題({} 問)", changed.len());
    for (old, now) in changed {
        println!(
            "    {}  {} → {}",
            now.reading,
            old.unwanted_hits.len(),
            now.unwanted_hits.len()
        );
    }
    if new > 0 {
        println!("  基準にない問題 {new} 問");
    }
}

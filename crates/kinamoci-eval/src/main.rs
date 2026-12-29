//! 評価ツール。テストセットを変換して、正解率を測る。
//!
//! ```text
//! kinamoci-eval                                          # data/eval の .tsv を評価
//! kinamoci-eval data/eval work/eval-private --failures   # 自分のテストセットも。1位が違った問題も出す
//! kinamoci-eval --save work/eval-result.json             # 結果を JSON に書く
//! kinamoci-eval --compare data/eval/baseline/mozc.json   # 基準と比べる
//! kinamoci-eval data/eval work/eval-private --coverage   # 語彙の穴(辞書だけで作れる問題・穴がある問題)を測る
//! kinamoci-eval work/eval-private --lm work/lm/wiki.kmlm --lm-search --timing   # 入力ごとの変換時間(1 スレッド。文字は出さない)
//! kinamoci-eval --oov work/corpus/wiki/aligned/oov-*.tsv  # コーパス全体の、辞書にない語を種類と字種で数える
//! kinamoci-eval work/eval-private --lm work/lm/L4.kmlm --lm-weight 0.5 --learn   # 学習の効果と害(数字だけを出す)
//! kinamoci-eval data/eval/english --dict ... --lm lm.kmlm --lm-weight 0.5 --english-check --single-n --miss-kinds   # 英語まじりと偽の英語
//! kinamoci-eval work/eval-private --dict ... --lm lm.kmlm --lm-weight 0.5 --zenz kinamoci-zenz --zenz-model zenz.gguf --miss-kinds   # Zenz の補正の前後
//! kinamoci-eval data/eval/tatoeba/english.tsv --english-only --dict ...   # 英語だけの文が、英語のまま出るか
//! kinamoci-eval --export-typo-log typo-log.tsv --typo-out work/eval-private/typos/from-log.tsv   # 打ち間違いの記録から、テストセットの材料を書き出す
//! ```
//!
//! テストセットの形式と指標は data/eval/README.md にある。

mod coverage;
mod english_check;
mod english_only;
mod keystroke;
mod learn;
mod live_matrix;
mod memory;
mod metrics;
mod misses;
mod predicting;
mod review_check;
mod testset;
mod timing;
mod typed_keys;
mod typing;
mod typo_absorb;
mod typo_log;
mod typo_noise;
mod typos;
mod zenz_check;

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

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

    /// 評価を並列に行うスレッド数(既定は利用可能な論理コア数。`--english-check` だけは 1)
    #[arg(long)]
    eval_threads: Option<usize>,

    /// 辞書(.kmdic)。何度でも指定できる
    #[arg(long = "dict", default_value = "build/base-mozc.kmdic")]
    dictionaries: Vec<PathBuf>,

    /// `--dict` で渡した辞書パックを使わない(アプリで、設定 `packs.<ID>` がオフのときと同じ)。何度でも指定できる
    #[arg(long = "pack-off", value_name = "ID")]
    packs_off: Vec<String>,

    /// 利用者が取り込む辞書(ほかの IME のテキストの書き出し)を、アプリと同じように取り込んで使う。何度でも指定できる
    #[arg(long = "import", value_name = "FILE")]
    imports: Vec<PathBuf>,

    /// `--import` の語のコスト(4 文字以上の読みの語の値, 1 文字短いごとに足す値)
    #[arg(long, value_delimiter = ',', value_name = "BASE,SHORT")]
    import_cost: Option<Vec<i16>>,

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

    /// 打ったキーが英語か日本語かを見分ける表(data/english/typed-lang.tsv)。渡すと、英語の文を見分ける
    #[arg(long)]
    typed_lang: Option<PathBuf>,

    /// Wikipedia から作った英語のつづりの表(data/english/wikipedia-spellings.tsv)。渡すと、候補に足す
    #[arg(long)]
    spellings: Option<PathBuf>,

    /// 言語モデルの重み。カンマで区切って複数渡すと、それぞれで評価する(dev で重みを決めるとき)。
    /// 最後の重みだけは、`言語モデルの重み` の行ではなく、そのあとの表(`全体` の行)に出る。
    /// 全部を同じ形の行で見たいときは、最後の重みをもう一度渡す
    #[arg(long, value_delimiter = ',', default_value = "1.0")]
    lm_weight: Vec<f64>,

    /// 並べ替える候補の数
    #[arg(long, default_value_t = 50)]
    lm_candidates: usize,

    /// N-best の後からでなく、3-gram をラティス探索に組み込む
    #[arg(long, requires = "lm")]
    lm_search: bool,

    /// ラティス上で展開する部分経路の上限
    #[arg(long, default_value_t = kinamoci_core::lm_search::DEFAULT_MAX_EXPANSIONS)]
    lm_search_max_expansions: usize,

    /// 各読み位置から残す部分経路数
    #[arg(long, default_value_t = kinamoci_core::lm_search::DEFAULT_BEAM_WIDTH)]
    lm_search_beam_width: usize,

    /// 入力ごとの変換時間を測る(1 スレッド。暖機の 1 周を除いて `--timing-runs` 周)。正解率の表は出さない。
    /// 読みや候補の文字は出さない(自分のテストセットでも、中身が残らないように)
    #[arg(long)]
    timing: bool,

    /// `--timing` で測る周の数(暖機の 1 周は、このほかに行う)
    #[arg(long, default_value_t = 5)]
    timing_runs: usize,

    /// `--timing` で、遅い順に出す件数
    #[arg(long, default_value_t = 10)]
    timing_slowest: usize,

    /// 読みをローマ字で 1 文字ずつ打ったことにして、`Session` の 1 打鍵ごとの時間を測る(ライブ変換・予測変換のオンとオフの組ごと)。
    /// `--lm` が要る(予測は、言語モデルがあるときだけ出る)。正解率の表は出さない。読みや表記も出さない
    #[arg(long)]
    keystroke: bool,

    /// `--keystroke` で、数える周の数(暖機の 1 周は、このほかに行う)
    #[arg(long, default_value_t = 3)]
    keystroke_rounds: usize,

    /// 日本語と英語の自動の見分けを測る。読みをローマ字にして `Session` に打ち、Enter で確定した文字列を正解と比べる。
    /// 正解に英字がない問題で、英字が出た数(偽の英語)を数える。数だけを出す
    #[arg(long)]
    english_check: bool,

    /// 英語だけの文(`data/eval/tatoeba/english.tsv`)を、空白や大文字も含めてそのまま打って、英語のまま出るかを測る。
    /// `--english-only-lowercase` を足すと、全部小文字にして打つ
    #[arg(long)]
    english_only: bool,

    /// `--english-only` で、全部小文字にして打つ
    #[arg(long, requires = "english_only")]
    english_only_lowercase: bool,

    /// `--english-check` と `--zenz` で、ヘボン式(`cha`)でなく、訓令式(`tya`)で打つ
    #[arg(long, alias = "english-kunrei")]
    kunrei: bool,

    /// `--english-check` と `--zenz` で、「ん」を `nn` でなく、なるべく `n` 1 つで打つ(`kakuninplease`)
    #[arg(long)]
    single_n: bool,

    /// `--english-check` と `--zenz` で、大文字のある問題も測る(`IMEの`。大文字も、そのまま打つ)
    #[arg(long)]
    uppercase: bool,

    /// 1 位が外れた文を、種類(漢字の選び違い、英単語が崩れた、など)ごとに数える。数だけを出す。
    /// いつもの評価・`--english-check`・`--zenz` で使える
    #[arg(long)]
    miss_kinds: bool,

    /// Zenz の補正の、前と後の 1 位を測る。`kinamoci-zenz` の実行ファイルを渡す(`--zenz-model` も要る)。
    /// 製品と同じ部品で、打って、Space で変換し、補正を当てはめる。数だけを出す
    #[arg(long, value_name = "EXE", requires = "zenz_model")]
    zenz: Option<PathBuf>,

    /// `--zenz` で使うモデル(.gguf。隣に .meta.json が要る)
    #[arg(long, value_name = "GGUF", requires = "zenz")]
    zenz_model: Option<PathBuf>,

    /// `--zenz` で、答えを待つ時間の上限(ミリ秒)。既定は製品と同じ
    #[arg(long, default_value_t = kinamoci_server::zenz::LIMIT.as_millis() as u64)]
    zenz_limit_ms: u64,

    /// `--zenz` で、ライブ変換と Zenz の補正の、オン・オフの 4 通りで、1 文字ずつ打って確定した文字列を比べる。
    /// 値は、ライブ変換の途中で手が止まる所(`every`: 1 打鍵ごと、`each`: 1 か所だけ。全部の所を順に試す)
    #[arg(long, value_enum, value_name = "PAUSE", requires = "zenz")]
    live_matrix: Option<live_matrix::Pause>,

    /// `--zenz` で、何問おきに測るか(問題の多いテストセットで、早く終わらせるとき)
    #[arg(long, default_value_t = 1)]
    zenz_every: usize,

    /// 送る前の誤変換の知らせ(0.6)の印を測る。1 位が正解の文に印が付いた割合(誤報)などを、しきい値ごとに出す。
    /// 数だけを出す
    #[arg(long)]
    review: bool,

    /// `--review` で、1 文に付ける印の数の上限
    #[arg(long, default_value_t = 1)]
    review_max_flags: usize,

    /// `--review` で、このしきい値で付けた印を、文ごとに出す(公開のテストセットで調べるときだけ使う)
    #[arg(long, value_name = "MARGIN")]
    review_show: Option<f64>,

    /// 打ち間違いのテストセット(1 つのファイル)を測る。形と集め方は `docs/dev/typo-eval.md`。
    /// 位置引数のテストセットは、読まない。数だけを出し、打った文字や表記は出さない
    #[arg(long, value_name = "FILE")]
    typos: Option<PathBuf>,

    /// `--typos` で、打ち間違いの吸収を入れた、いまの入力での正解率と、直せなかった打ち間違いの種類も出す
    #[arg(long, requires = "typos")]
    typo_absorb: bool,

    /// 打ち間違いの記録(`%LOCALAPPDATA%\KinaMoci\typo-log\typo-log.tsv`。`docs/dev/typo-record.md`)から、
    /// 打ち間違いのテストセットの材料を `--typo-out` に書き出す。数だけを出し、打った文字や表記は出さない
    #[arg(long, value_name = "FILE", requires = "typo_out")]
    export_typo_log: Option<PathBuf>,

    /// `--export-typo-log` の書き出し先。`eval-private` の下の、まだないファイルだけ(上書きしない)
    #[arg(long, value_name = "FILE", requires = "export_typo_log")]
    typo_out: Option<PathBuf>,

    /// 読みを 1 文字ずつ打ったことにして、ライブ変換の固定(長い入力の前の文節を固定する)を測る。
    /// 正解率の表は出さない。読みや表記も出さない
    #[arg(long)]
    typing: bool,

    /// `--typing` で、固定していない読みがこの文字数を超えたら固定する
    #[arg(long, default_value_t = kinamoci_core::live::FIX_OVER)]
    typing_fix_over: usize,

    /// `--typing` で、固定せずに残す末尾の文節の数
    #[arg(long, default_value_t = kinamoci_core::live::KEEP_CLAUSES)]
    typing_keep: usize,

    /// `--typing` で、続くこの数の問題をつないで、長い入力にする
    #[arg(long, default_value_t = 1)]
    typing_join: usize,

    /// 読みを 1 文字ずつ打ったことにして、予測変換を測る(`--lm` が要る)。
    /// 正解率の表は出さない。読みや表記も出さない
    #[arg(long, requires = "lm")]
    predict: bool,

    /// `--predict` で、一度に出す予測の数
    #[arg(long, default_value_t = 3)]
    predict_limit: usize,

    /// `--predict` で、次の語がこの確率より高ければ、つなげて 1 件にする(1 なら、つなげない)
    #[arg(long, default_value_t = kinamoci_core::predict::CHAIN)]
    predict_chain: f64,

    /// メモリの内訳(ヒープ等・mmap したファイル)を、言語モデルを開く前後と、評価のあとに出す(Linux)
    #[arg(long)]
    memory: bool,

    /// 言語モデルを、mmap でなく、ファイルを全部読んだメモリで持つ(mmap との比較用)
    #[arg(long, requires = "lm")]
    lm_no_mmap: bool,

    /// 語彙の穴を測る。正解を辞書の語だけで作れるかを調べて、足りない語の種類を数える(辞書パックを作る前の調査用)
    #[arg(long)]
    coverage: bool,

    /// `--coverage` で、よく出る穴を何件出すか(0 なら出さない)。自分のテストセットの文字が入るので、PR には貼らないこと
    #[arg(long, default_value_t = 30)]
    coverage_top: usize,

    /// コーパスの全体について、語彙の穴を測る。`kinamoci-corpus realign --oov` が書いた一覧(`oov-NN.tsv`)を渡す。
    /// 渡すと、テストセットの評価はしない。評価セットには、すべての語が辞書の語の文を選ぶなどの偏りがあるので、
    /// 辞書パックを選ぶときは、こちらの数字を使う
    #[arg(long, num_args = 1..)]
    oov: Vec<PathBuf>,

    /// `--oov` の、コーパス全体の語の数(`realign` のログの「語」の合計)。渡すと、穴の割合を出す
    #[arg(long)]
    oov_total_tokens: Option<u64>,

    /// `--oov` で、種類ごとに出す、よく出る語の数
    #[arg(long, default_value_t = 5)]
    oov_examples: usize,

    /// `--oov` の結果の件数だけ(語は入らない)を JSON に書く
    #[arg(long)]
    oov_save: Option<PathBuf>,

    /// `--coverage` の件数だけ(文字は入らない)を JSON に書く。パックの前後の比べ方に使う
    #[arg(long)]
    coverage_save: Option<PathBuf>,

    /// 学習の効果と害を測る(docs/dev/learning.md の「評価」)。言語モデルは、最後の重みで使う。数字だけを出す
    #[arg(long, conflicts_with_all = ["timing", "lm_search"])]
    learn: bool,

    /// `--learn` で、順に使うときの並びを変える回数(元の並びのほかに)
    #[arg(long, default_value_t = 5)]
    learn_shuffles: usize,

    /// `--learn` で、並びを変える乱数の種
    #[arg(long, default_value_t = 20261208)]
    learn_seed: u64,
}

impl Cli {
    /// `--english-check` と `--zenz` の、ローマ字の打ち方。
    fn typing_style(&self) -> typed_keys::Style {
        typed_keys::Style {
            kunrei: self.kunrei,
            single_n: self.single_n,
            uppercase: self.uppercase,
        }
    }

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
    #[serde(default)]
    search: bool,
    #[serde(default)]
    max_expansions: usize,
    #[serde(default)]
    beam_width: usize,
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

/// `--import` のファイルを取り込む。数と時間だけを出す。
fn import_dictionaries(cli: &Cli, converter: &Converter) -> Result<(), Box<dyn Error>> {
    use kinamoci_core::{imported, userdict};
    let cost = match cli.import_cost.as_deref() {
        Some(&[base, short]) => imported::Cost { base, short },
        _ => imported::Cost::default(),
    };
    let mut dictionaries = Vec::new();
    for path in &cli.imports {
        let started = std::time::Instant::now();
        let read = userdict::read_export(&std::fs::read(path)?, 0)
            .ok_or_else(|| format!("{} は、文字として読めません", path.display()))?;
        let (bytes, count) =
            imported::build(&read.words, converter.connection(), "{}".into(), cost)?;
        println!(
            "取り込んだ辞書: {count} 語({} KB、{:.1} 秒。読めない行 {}、活用する語 {})",
            bytes.len() / 1000,
            started.elapsed().as_secs_f64(),
            read.skipped,
            read.conjugated
        );
        dictionaries.push(std::sync::Arc::new(Dictionary::from_bytes(bytes)?));
    }
    if !converter.set_imported(dictionaries) {
        return Err("取り込んだ辞書の品詞体系が、連接表と違います".into());
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    if let (Some(log), Some(out)) = (&cli.export_typo_log, &cli.typo_out) {
        return run_export_typo_log(log, out);
    }
    if !cli.oov.is_empty() {
        return run_oov(&cli);
    }

    let mut cases = Vec::new();
    let mut typo_cases = Vec::new();
    if let Some(file) = &cli.typos {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("{} を読めません: {e}", file.display()))?;
        typo_cases = typos::parse(&text, &testset::display_path(file))?;
        println!("{}  {} 問", testset::display_path(file), typo_cases.len());
    } else {
        let files = testset::collect_files(&cli.inputs)?;
        if files.is_empty() {
            return Err("テストセット(.tsv)が見つかりません".into());
        }
        for file in &files {
            let loaded = testset::load(file)?;
            println!("{}  {} 問", testset::display_path(file), loaded.len());
            cases.extend(loaded);
        }
    }

    let load_start = std::time::Instant::now();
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
    if let Some(path) = &cli.typed_lang {
        let table = kinamoci_core::typed_lang::TypedLang::parse(&std::fs::read_to_string(path)?)?;
        converter.attach_typed_lang(table);
    }
    converter.set_penalties(cli.penalties());
    converter.use_candidate_data();
    if let Some(path) = &cli.spellings {
        converter.attach_spellings(std::fs::read_to_string(path)?);
    }
    // 渡したパックは、既定がオフのものも使う(アプリでは、設定がオンのときだけ)。`--pack-off` で、設定がオフのときと同じにする
    for (name, _) in kinamoci_core::converter::SWITCHABLE_PACKS {
        converter.set_pack_enabled(name, true);
    }
    for id in &cli.packs_off {
        if !converter.set_pack_enabled(id, false) {
            return Err(format!("オンオフできない辞書パックです: {id}").into());
        }
    }
    import_dictionaries(&cli, &converter)?;
    let p = converter.penalties();
    println!(
        "ペナルティ: 記号 {}、ひらがなとカタカナの混ざり {}、文の終わりの接頭詞 {}",
        p.symbol, p.mixed_script, p.prefix_at_end
    );

    let dictionary_load = load_start.elapsed();
    let model_start = std::time::Instant::now();
    if cli.memory {
        memory::print("言語モデルを開く前");
    }
    let model = match &cli.lm {
        Some(path) => Some(if cli.lm_no_mmap {
            let bytes =
                std::fs::read(path).map_err(|e| format!("{} を読めません: {e}", path.display()))?;
            NgramModel::from_bytes(bytes)
                .map_err(|e| format!("{} を開けません: {e}", path.display()))?
        } else {
            NgramModel::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?
        }),
        None => None,
    };
    if cli.memory {
        memory::print("言語モデルを開いた直後");
    }
    if cli.typos.is_some() {
        let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
        let rerank = model.as_ref().map(|model| Rerank {
            model,
            weight,
            candidates: cli.lm_candidates,
        });
        let nbest = cli.nbest;
        let candidates = |reading: &str| -> Vec<String> {
            match &rerank {
                Some(r) => converter
                    .nbest_reranked(reading, nbest, r)
                    .iter()
                    .map(|c| c.conversion.text())
                    .collect(),
                None => converter
                    .nbest(reading, nbest)
                    .iter()
                    .map(|c| c.text())
                    .collect(),
            }
        };
        print!("{}", typos::report(&typo_cases, &candidates, nbest));
        if cli.typo_absorb {
            let intended: Vec<Option<bool>> = typo_cases
                .iter()
                .map(|c| {
                    c.reading.as_ref().map(|r| {
                        candidates(r)
                            .first()
                            .is_some_and(|top| c.expected.contains(top))
                    })
                })
                .collect();
            if let Some(model) = model
                && !converter.attach_language_model(model, weight)
            {
                return Err("言語モデルを使えません".into());
            }
            print!(
                "{}",
                typo_absorb::report(&converter, &typo_cases, &intended)
            );
        }
        return Ok(());
    }
    if cli.learn {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            converter.attach_language_model(model, weight);
            println!("言語モデル: 重み {weight}");
        }
        learn::run(
            &converter,
            &cases,
            &learn::Options {
                shuffles: cli.learn_shuffles,
                seed: cli.learn_seed,
            },
        );
        return Ok(());
    }
    if cli.timing {
        println!(
            "読み込み: 辞書と連接表 {:.0} ms、言語モデル {}",
            dictionary_load.as_secs_f64() * 1000.0,
            match &model {
                Some(_) => format!("{:.0} ms", model_start.elapsed().as_secs_f64() * 1000.0),
                None => "なし".to_string(),
            }
        );
        run_timing(&cli, &converter, model.as_ref(), &cases);
        return Ok(());
    }
    if cli.review {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        print!(
            "{}",
            review_check::report(&converter, &cases, cli.review_max_flags, cli.review_show)
        );
        return Ok(());
    }
    if cli.english_check {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        print!(
            "{}",
            english_check::report(
                &converter,
                &cases,
                cli.typing_style(),
                // 1 打鍵の時間も出すので、指定がなければ 1 本
                cli.eval_threads.unwrap_or(1),
                cli.failures,
                cli.miss_kinds
            )
        );
        return Ok(());
    }
    if cli.english_only {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        print!(
            "{}",
            english_only::report(
                &converter,
                &cases,
                cli.english_only_lowercase,
                cli.eval_threads.unwrap_or_else(default_eval_threads)
            )
        );
        return Ok(());
    }
    if let (Some(exe), Some(zenz_model)) = (&cli.zenz, &cli.zenz_model) {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        let options = zenz_check::Options {
            exe: exe.clone(),
            model: zenz_model.clone(),
            limit: std::time::Duration::from_millis(cli.zenz_limit_ms),
            every: cli.zenz_every,
            style: cli.typing_style(),
            failures: cli.failures,
            miss_kinds: cli.miss_kinds,
        };
        let report = match cli.live_matrix {
            Some(pause) => live_matrix::run(&converter, &cases, &options, pause)?,
            None => zenz_check::run(&converter, &cases, &options)?,
        };
        print!("{report}");
        return Ok(());
    }
    if cli.keystroke {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        converter.prepare_prediction();
        print!(
            "{}",
            keystroke::report(&converter, &cases, cli.keystroke_rounds.max(1))
        );
        return Ok(());
    }
    if cli.typing {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        let cases = typing::join(&cases, cli.typing_join);
        print!(
            "{}",
            typing::report(&converter, &cases, cli.typing_fix_over, cli.typing_keep)
        );
        return Ok(());
    }
    if cli.predict {
        if let Some(model) = model {
            let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
            if !converter.attach_language_model(model, weight) {
                return Err("言語モデルを使えません".into());
            }
        }
        print!(
            "{}",
            predicting::report(&converter, &cases, cli.predict_limit, cli.predict_chain)
        );
        return Ok(());
    }
    // 重みを複数渡されたら、最後以外は表だけを出す(dev で重みを比べるため)
    let weights: Vec<Option<f64>> = match &model {
        Some(_) => cli.lm_weight.iter().copied().map(Some).collect(),
        None => vec![None],
    };
    let (last_weight, other_weights) = weights.split_last().expect("重みが1つもありません");
    let eval_threads = cli.eval_threads.unwrap_or_else(default_eval_threads).max(1);
    println!("評価スレッド数: {eval_threads}");
    for &weight in other_weights {
        let (results, search_limit_hits) = evaluate(
            &converter,
            &cases,
            cli.nbest,
            model.as_ref(),
            weight,
            cli.lm_candidates,
            cli.lm_search,
            cli.lm_search_max_expansions,
            cli.lm_search_beam_width,
            eval_threads,
        );
        if cli.lm_search {
            println!("探索上限に達した問題: {search_limit_hits}/{}", cases.len());
        }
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
            "{}",
            if cli.lm_search {
                format!(
                    "言語モデル: {}(重み {w}、ラティス探索、最大 {} 展開、位置ごとに {} 経路)",
                    cli.lm.as_ref().unwrap().display(),
                    cli.lm_search_max_expansions,
                    cli.lm_search_beam_width
                )
            } else {
                format!(
                    "言語モデル: {}(重み {w}、候補 {} 件を並べ替え)",
                    cli.lm.as_ref().unwrap().display(),
                    cli.lm_candidates
                )
            }
        );
    }

    let start = std::time::Instant::now();
    let (results, search_limit_hits) = evaluate(
        &converter,
        &cases,
        cli.nbest,
        model.as_ref(),
        weight,
        cli.lm_candidates,
        cli.lm_search,
        cli.lm_search_max_expansions,
        cli.lm_search_beam_width,
        eval_threads,
    );
    let elapsed = start.elapsed();

    if cli.lm_search {
        println!("探索上限に達した問題: {search_limit_hits}/{}", cases.len());
    }

    let (summary, tags) = summarize(&results);
    println!();
    print_table(&summary, &tags, cli.nbest);
    println!(
        "\n変換にかかった時間: 合計 {:.2} 秒、1問あたり {:.2} ミリ秒",
        elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1000.0 / results.len().max(1) as f64
    );

    if cli.memory {
        memory::print("評価のあと");
    }

    if cli.failures {
        print_failures(&results);
    }
    if cli.miss_kinds {
        let mut tally = misses::Tally::default();
        for r in &results {
            tally.add(&r.top1, &r.expected, Some(r.rank.is_some()));
        }
        print!("\n{}", tally.render());
    }

    if cli.coverage {
        run_coverage(&cli, &cases, &results)?;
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
            search: cli.lm_search,
            max_expansions: cli.lm_search_max_expansions,
            beam_width: cli.lm_search_beam_width,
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

/// 打ち間違いの記録から、テストセットの材料を書き出す(数だけを出す)。
fn run_export_typo_log(log: &Path, out: &Path) -> Result<(), Box<dyn Error>> {
    // 自分の打った文字が入るので、リポジトリの管理下に書かないように、`eval-private` の下だけにする
    if !out.components().any(|c| c.as_os_str() == "eval-private") {
        return Err("書き出し先は、`work/eval-private/` の下(例: work/eval-private/typos/from-log.tsv)にしてください".into());
    }
    if out.exists() {
        return Err(format!(
            "{} がもうあります。上書きしません(別の名前にしてください)",
            out.display()
        )
        .into());
    }
    let text =
        std::fs::read_to_string(log).map_err(|e| format!("{} を読めません: {e}", log.display()))?;
    let export = typo_log::export(&text)?;
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, &export.text)
        .map_err(|e| format!("{} に書けません: {e}", out.display()))?;
    println!(
        "記録 {} 件 → テストの行 {}、見直してから使う行 {}(読めなかった行 {})",
        export.records, export.rows, export.to_review, export.skipped
    );
    println!("書き出し先: {}", testset::display_path(out));
    println!(
        "見直す: `要確認` の行は、正解(expected)が IME の出した表記です。打ちたかった文と違えば、直してください"
    );
    Ok(())
}

/// コーパス全体の、辞書にない語を測って、表を出す。
fn run_oov(cli: &Cli) -> Result<(), Box<dyn Error>> {
    let mut dictionaries = Vec::new();
    for path in &cli.dictionaries {
        dictionaries.push(
            Dictionary::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?,
        );
    }
    let mut words = Vec::new();
    for path in &cli.oov {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
        let (mut list, bad) = coverage::parse_oov(&text);
        if bad > 0 {
            eprintln!(
                "{}: 形の合わない行を {bad} 行、読み飛ばしました",
                path.display()
            );
        }
        words.append(&mut list);
    }
    println!(
        "{} 個のファイル、{} 行を読みました",
        cli.oov.len(),
        words.len()
    );
    let index = coverage::Index::new(&dictionaries);
    let report = coverage::analyze_oov(&index, words, cli.oov_examples);
    print!("{}", coverage::render_oov(&report, cli.oov_total_tokens));
    if let Some(path) = &cli.oov_save {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(&report)? + "\n")?;
        println!("\n件数を {} に書きました", path.display());
    }
    Ok(())
}

/// 入力ごとの変換時間を測って、表を出す。
fn run_timing(
    cli: &Cli,
    converter: &Converter,
    model: Option<&NgramModel>,
    cases: &[testset::Case],
) {
    let weight = cli.lm_weight.last().copied().unwrap_or(1.0);
    let method = match model {
        Some(model) => {
            let rerank = Rerank {
                model,
                weight,
                candidates: cli.lm_candidates,
            };
            if cli.lm_search {
                println!(
                    "方法: ラティス探索(重み {weight}、ビーム幅 {}、展開の上限 {})",
                    cli.lm_search_beam_width, cli.lm_search_max_expansions
                );
                timing::Method::LmSearch {
                    rerank,
                    max_expansions: cli.lm_search_max_expansions,
                    beam_width: cli.lm_search_beam_width,
                }
            } else {
                println!(
                    "方法: N-best の並べ替え(重み {weight}、候補 {} 件)",
                    cli.lm_candidates
                );
                timing::Method::Rerank(rerank)
            }
        }
        None => {
            println!("方法: 言語モデルなしの N-best");
            timing::Method::Plain
        }
    };
    let measured = timing::measure(converter, &method, cases, cli.nbest, cli.timing_runs.max(1));
    print!("{}", timing::render(&measured, cli.timing_slowest));
    match timing::peak_memory_mib() {
        Some(mib) => println!(
            "
メモリの最大使用量(VmHWM): {mib:.0} MiB"
        ),
        None => println!(
            "
メモリの最大使用量: この OS では取れません"
        ),
    }
}

/// 語彙の穴を測って、表を出す。
fn run_coverage(
    cli: &Cli,
    cases: &[testset::Case],
    results: &[CaseResult],
) -> Result<(), Box<dyn Error>> {
    // 変換器は辞書を持っていってしまうので、測定用に開き直す(mmap なので軽い)
    let mut dictionaries = Vec::new();
    for path in &cli.dictionaries {
        dictionaries.push(
            Dictionary::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?,
        );
    }
    let index = coverage::Index::new(&dictionaries);
    let mut summary = coverage::Summary::default();
    for (case, result) in cases.iter().zip(results) {
        // 正解が複数あるときは、いちばん穴の少ない(辞書で作れる)ものを使う
        let analysis = case
            .expected
            .iter()
            .map(|expected| coverage::analyze(&index, &case.reading, expected))
            .min_by_key(|a| (a.kind, a.gaps.len()))
            .unwrap_or(coverage::Analysis {
                kind: coverage::Kind::Hole,
                gaps: Vec::new(),
                kana: Vec::new(),
            });
        let file = Path::new(&case.file)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| case.file.clone());
        coverage::add(
            &mut summary,
            &index,
            &file,
            &analysis,
            result.rank == Some(1),
        );
    }
    println!();
    print!("{}", coverage::render(&summary, cli.coverage_top));
    if let Some(path) = &cli.coverage_save {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            serde_json::to_string_pretty(&summary)?
                + "
",
        )?;
        println!(
            "
穴の件数を {} に書きました",
            path.display()
        );
    }
    Ok(())
}

/// テストセットを変換して採点する。`model` を渡すと、N-best をそれで並べ替える。
/// テストセットを採点する。言語モデルは N-best の並べ替えかラティス探索で使える。
// 引数をまとめる整理は、測定とは別の変更にする(CI の clippy を通すための指定)
#[allow(clippy::too_many_arguments)]
fn evaluate(
    converter: &Converter,
    cases: &[testset::Case],
    nbest: usize,
    model: Option<&NgramModel>,
    weight: Option<f64>,
    candidates: usize,
    lm_search: bool,
    lm_search_max_expansions: usize,
    lm_search_beam_width: usize,
    threads: usize,
) -> (Vec<CaseResult>, usize) {
    let rerank = model.zip(weight).map(|(model, weight)| Rerank {
        model,
        weight,
        candidates,
    });
    let next_case = AtomicUsize::new(0);
    let search_limit_hits = AtomicUsize::new(0);
    let results = Mutex::new(
        (0..cases.len())
            .map(|_| None)
            .collect::<Vec<Option<CaseResult>>>(),
    );
    let workers = threads.max(1).min(cases.len().max(1));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next_case.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(index) else {
                        break;
                    };
                    let texts: Vec<String> = match &rerank {
                        Some(r) if lm_search => {
                            let search = converter.nbest_lm_search(
                                &case.reading,
                                nbest,
                                r.model,
                                r.weight,
                                lm_search_max_expansions,
                                lm_search_beam_width,
                            );
                            search_limit_hits
                                .fetch_add(usize::from(search.hit_limit), Ordering::Relaxed);
                            search
                                .candidates
                                .iter()
                                .map(|c| c.conversion.text())
                                .collect()
                        }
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
                    results.lock().expect("評価結果のロックに失敗")[index] =
                        Some(CaseResult::score(case, &texts));
                }
            });
        }
    });

    let results = results
        .into_inner()
        .expect("評価結果のロックに失敗")
        .into_iter()
        .map(|result| result.expect("評価結果がありません"))
        .collect();
    (results, search_limit_hits.load(Ordering::Relaxed))
}

fn default_eval_threads() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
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

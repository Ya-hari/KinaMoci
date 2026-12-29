//! KinaMoci の CLI。
//!
//! ```text
//! kinamoci romaji kyouha konnnichiha     # 引数を変換
//! echo kyouha | kinamoci romaji          # 標準入力から1行ずつ変換
//! kinamoci romaji --chunks gakkou        # ローマ字とかなの対応も表示
//! kinamoci romaji --live kyouha          # 1文字ずつ入力したときの表示を順に表示
//!
//! kinamoci convert kyouhaiitenkidesune   # ローマ字(かなでもよい)を変換
//! kinamoci convert --segments きょうは    # 語の区切り・品詞・コストも表示
//! kinamoci convert -n 5 kisya            # 上位5件の候補を出す
//! kinamoci interactive                   # 対話モード(1行ずつ入れて候補を見る。i でもよい)
//! ```
//!
//! convert と interactive は、既定で build/base-mozc.kmdic と build/mozc.kmcon を使う(docs/dev/build.md の「辞書を作る」で作る)。

use std::error::Error;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use kinamoci_core::lattice::Origin;
use kinamoci_core::rerank::Rerank;
use kinamoci_core::romaji::{Composer, RomajiTable};
use kinamoci_core::{Conversion, Converter};
use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary};

// clap の derive 機能を使うと、構造体の定義からコマンドライン引数の解析処理が自動で作られる。
// `///` のドキュメントコメントは、そのまま `--help` の説明文になる
/// KinaMoci(自作の日本語入力)をターミナルで試す
#[derive(Parser)]
#[command(name = "kinamoci", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// サブコマンドの一覧
// enum(列挙型)は「このうちのどれか1つ」を表す型。各バリアントが中身(ここでは引数)を持てる
#[derive(Subcommand)]
enum Command {
    /// ローマ字をひらがなに変換する
    Romaji(RomajiArgs),
    /// ローマ字かひらがなを変換する
    Convert(ConvertArgs),
    /// 対話モード。1行ずつ入れて、変換の候補を見る
    #[command(visible_alias = "i")]
    Interactive(InteractiveArgs),
}

/// 変換に使う辞書と連接表。
#[derive(Args)]
struct EngineArgs {
    /// 辞書(.kmdic)。何度でも指定できる
    #[arg(long = "dict", default_value = "build/base-mozc.kmdic")]
    dictionaries: Vec<PathBuf>,

    /// 連接表(.kmcon)
    #[arg(long, default_value = "build/mozc.kmcon")]
    connection: PathBuf,

    /// 語のつながりの統計(.kmlm)。渡すと、候補をこれで並べ替える
    #[arg(long)]
    lm: Option<PathBuf>,

    /// 言語モデルの重み(既定の 1 は、自分のテストセットが言語モデルなしより下がらない値。docs/dev/corpus.md を参照)
    #[arg(long, default_value_t = 1.0)]
    lm_weight: f64,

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
}

/// 変換器と、(渡されたときは)言語モデル。
struct Engine {
    converter: Converter,
    model: Option<NgramModel>,
    weight: f64,
    candidates: usize,
    lm_search: bool,
    lm_search_max_expansions: usize,
    lm_search_beam_width: usize,
}

impl Engine {
    /// 上位 `n` 件の候補。言語モデルがあれば、それで並べ替える。
    fn candidates(&self, reading: &str, n: usize) -> Vec<Conversion> {
        match &self.model {
            Some(model) => {
                if self.lm_search {
                    return self
                        .converter
                        .nbest_lm_search(
                            reading,
                            n,
                            model,
                            self.weight,
                            self.lm_search_max_expansions,
                            self.lm_search_beam_width,
                        )
                        .candidates
                        .into_iter()
                        .map(|r| r.conversion)
                        .collect();
                }
                let rerank = Rerank {
                    model,
                    weight: self.weight,
                    candidates: self.candidates,
                };
                self.converter
                    .nbest_reranked(reading, n, &rerank)
                    .into_iter()
                    .map(|r| r.conversion)
                    .collect()
            }
            None => self.converter.nbest(reading, n),
        }
    }
}

#[derive(Args)]
struct ConvertArgs {
    /// 変換する読み(ローマ字かひらがな)。省略すると標準入力から1行ずつ読む
    inputs: Vec<String>,

    // `flatten` で、EngineArgs の引数(--dict・--connection)をこのコマンドの引数として並べる
    #[command(flatten)]
    engine: EngineArgs,

    /// 候補の数。2以上なら、番号とコストを付けて並べる
    #[arg(short = 'n', long, default_value_t = 1)]
    nbest: usize,

    /// 入力をローマ字として読まず、そのまま読みとして使う
    #[arg(long)]
    kana: bool,

    /// 語の区切り・品詞・コストも表示する
    #[arg(long)]
    segments: bool,
}

#[derive(Args)]
struct InteractiveArgs {
    #[command(flatten)]
    engine: EngineArgs,

    /// 候補の数
    #[arg(short = 'n', long, default_value_t = 10)]
    nbest: usize,
}

#[derive(Args)]
struct RomajiArgs {
    /// 変換するローマ字。省略すると標準入力から1行ずつ読む
    inputs: Vec<String>,

    /// ローマ字表(TSV)のパス。省略すると組み込みの表を使う
    #[arg(long)]
    table: Option<PathBuf>,

    /// ローマ字とかなの対応を表示する
    #[arg(long)]
    chunks: bool,

    /// 1文字ずつ入力したときの表示を順に表示する
    #[arg(long)]
    live: bool,
}

// `main` が `Result` を返すと、`Err` のときにエラーを表示して終了コード 1 で終わる。
// `Box<dyn Error>` は「Error を実装していればどんな型のエラーでも入る箱」
fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    // `match` で、どのサブコマンドが指定されたかによって処理を分ける
    match cli.command {
        Command::Romaji(args) => run_romaji(&args),
        Command::Convert(args) => run_convert(&args),
        Command::Interactive(args) => run_interactive(&args),
    }
}

fn run_romaji(args: &RomajiArgs) -> Result<(), Box<dyn Error>> {
    let table = match &args.table {
        // `?` は「Err ならその場で関数から Err を返す、Ok なら中身を取り出す」演算子
        Some(path) => RomajiTable::parse(&std::fs::read_to_string(path)?)?,
        None => RomajiTable::builtin(),
    };
    let table = Arc::new(table);

    if args.inputs.is_empty() {
        // 標準入力を1行ずつ読む。`lock()` で標準入力を占有すると、行単位で読めるようになる
        for line in std::io::stdin().lock().lines() {
            print_romaji(&table, line?.trim(), args);
        }
    } else {
        for input in &args.inputs {
            print_romaji(&table, input, args);
        }
    }
    Ok(())
}

fn print_romaji(table: &Arc<RomajiTable>, input: &str, args: &RomajiArgs) {
    // `Arc::clone` は中身を複製せず、参照カウントを1増やすだけ
    let mut composer = Composer::new(Arc::clone(table));

    if args.live {
        let mut typed = String::new();
        for c in input.chars() {
            typed.push(c);
            composer.push(c);
            println!("{typed}\t{}", composer.preedit());
        }
        composer.flush();
        println!("(確定)\t{}", composer.kana());
    } else {
        composer.push_str(input);
        composer.flush();
        println!("{}", composer.kana());
    }

    if args.chunks {
        let parts: Vec<String> = composer
            .chunks()
            .iter()
            .map(|chunk| format!("{}→{}", chunk.romaji, chunk.kana))
            .collect();
        println!("  {}", parts.join(" "));
    }
}

fn run_convert(args: &ConvertArgs) -> Result<(), Box<dyn Error>> {
    let engine = open_engine(&args.engine)?;
    let converter = &engine.converter;
    let table = Arc::new(RomajiTable::builtin());

    // `|input: &str| { ... }` はクロージャ(その場で作る小さな関数)。外の変数を使える
    let run = |input: &str| {
        let reading = if args.kana {
            input.to_string()
        } else {
            to_kana(&table, input)
        };
        if args.nbest <= 1 {
            let result = engine
                .candidates(&reading, 1)
                .into_iter()
                .next()
                .unwrap_or_else(|| converter.convert(&reading));
            println!("{}", result.text());
            if args.segments {
                print_segments(converter, &result);
            }
        } else {
            for (rank, candidate) in engine.candidates(&reading, args.nbest).iter().enumerate() {
                println!("{}\t{}\t{}", rank + 1, candidate.text(), candidate.cost);
                if args.segments {
                    print_segments(converter, candidate);
                }
            }
        }
    };

    if args.inputs.is_empty() {
        for line in std::io::stdin().lock().lines() {
            run(line?.trim());
        }
    } else {
        for input in &args.inputs {
            run(input);
        }
    }
    Ok(())
}

const INTERACTIVE_HELP: &str = "\
ローマ字かひらがなを入れて Enter で、変換の候補を出します。
  :s 番号   その候補の語の区切り・品詞・コストを出す
  :n 数     候補の数を変える
  :q        終わる(Ctrl+D、Windows では Ctrl+Z → Enter でも終わる)
  :help     この説明";

fn run_interactive(args: &InteractiveArgs) -> Result<(), Box<dyn Error>> {
    let engine = open_engine(&args.engine)?;
    let converter = &engine.converter;
    let table = Arc::new(RomajiTable::builtin());
    let mut nbest = args.nbest.max(1);
    // 直前の変換の候補(:s で使う)
    let mut last: Vec<Conversion> = Vec::new();

    println!("KinaMoci 対話モード(:help で使い方、:q で終わる)");
    let stdin = std::io::stdin();
    let mut line = String::new();
    loop {
        print!("> ");
        // `print!` は改行しないので、すぐ表示されるよう手で書き出す
        std::io::stdout().flush()?;
        line.clear();
        // 読んだバイト数が 0 なら入力の終わり(Ctrl+D など)
        if stdin.lock().read_line(&mut line)? == 0 {
            println!();
            break;
        }
        let input = line.trim();
        if input.is_empty() {
            continue;
        }

        // `strip_prefix` は、先頭が ':' なら残りを Some で返す
        if let Some(command) = input.strip_prefix(':') {
            // `split_whitespace` で空白で区切り、1つ目をコマンド名、2つ目を引数にする
            let mut words = command.split_whitespace();
            // 組(タプル)に対して match すると、2つの値の組み合わせで分けられる
            match (words.next(), words.next()) {
                (Some("q" | "quit"), _) => break,
                (Some("help" | "h"), _) => println!("{INTERACTIVE_HELP}"),
                (Some("n"), Some(value)) => match value.parse::<usize>() {
                    // `Ok(value) if value > 0` のように、パターンに条件(ガード)を付けられる
                    Ok(value) if value > 0 => {
                        nbest = value;
                        println!("候補の数を {nbest} にしました");
                    }
                    _ => println!("1 以上の数を入れてください"),
                },
                (Some("s"), Some(value)) => {
                    // `checked_sub(1)` は、0 から引いたときに None になる
                    let picked = value
                        .parse::<usize>()
                        .ok()
                        .and_then(|rank| rank.checked_sub(1))
                        .and_then(|index| last.get(index));
                    match picked {
                        Some(candidate) => print_segments(converter, candidate),
                        None => println!("その番号の候補はありません"),
                    }
                }
                _ => println!("わからないコマンドです(:help で使い方)"),
            }
            continue;
        }

        let reading = to_kana(&table, input);
        let start = std::time::Instant::now();
        last = engine.candidates(&reading, nbest);
        let elapsed = start.elapsed();
        println!(
            "  {reading}  ({:.1} ミリ秒)",
            elapsed.as_secs_f64() * 1000.0
        );
        for (rank, candidate) in last.iter().enumerate() {
            println!(
                "  {:>2}. {}  ({})",
                rank + 1,
                candidate.text(),
                candidate.cost
            );
        }
    }
    Ok(())
}

/// ローマ字をひらがなにする。ローマ字表にない文字(ひらがななど)はそのまま通るので、かなを渡してもよい。
fn to_kana(table: &Arc<RomajiTable>, input: &str) -> String {
    let mut composer = Composer::new(Arc::clone(table));
    composer.push_str(input);
    composer.flush();
    composer.kana().to_string()
}

fn open_engine(args: &EngineArgs) -> Result<Engine, Box<dyn Error>> {
    let converter = open_converter(args)?;
    let model = match &args.lm {
        Some(path) => Some(
            NgramModel::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?,
        ),
        None => None,
    };
    Ok(Engine {
        converter,
        model,
        weight: args.lm_weight,
        candidates: args.lm_candidates,
        lm_search: args.lm_search,
        lm_search_max_expansions: args.lm_search_max_expansions,
        lm_search_beam_width: args.lm_search_beam_width,
    })
}

fn open_converter(engine: &EngineArgs) -> Result<Converter, Box<dyn Error>> {
    // 開けないときは、どのファイルかがわかるようにする
    let open_error = |path: &Path, e: &dyn Error| {
        format!(
            "{} を開けません: {e}\n(辞書の作り方は docs/dev/build.md の「辞書を作る」を見てください)",
            path.display()
        )
    };
    let mut dicts = Vec::new();
    for path in &engine.dictionaries {
        dicts.push(Dictionary::open(path).map_err(|e| open_error(path, &e))?);
    }
    let conn =
        Connection::open(&engine.connection).map_err(|e| open_error(&engine.connection, &e))?;
    let converter = Converter::new(dicts, conn)?;
    // 渡したパックは、既定がオフのものも使う(アプリでは、設定がオンのときだけ)
    for (name, _) in kinamoci_core::converter::SWITCHABLE_PACKS {
        converter.set_pack_enabled(name, true);
    }
    Ok(converter)
}

/// 変換結果の語ごとに、読み・表記・語のコスト・出どころ・左 ID・品詞を出す。
fn print_segments(converter: &Converter, conversion: &Conversion) {
    let conn = converter.connection();
    for s in &conversion.segments {
        let origin = match s.origin {
            Origin::Dictionary { dictionary, .. } => format!("辞書{}", dictionary + 1),
            Origin::Unknown => "未知語".to_string(),
            Origin::Imported => "取り込んだ辞書".to_string(),
            Origin::User => "ユーザー辞書".to_string(),
            Origin::Ranked => "順位を決めた語".to_string(),
            Origin::Typed => "打ったキー".to_string(),
        };
        println!(
            "      {}\t{}\t{}{}\t{}\t{}\t{}",
            s.reading,
            s.surface,
            s.word_cost,
            // ペナルティがあれば「+5000」のように続けて出す
            if s.penalty != 0 {
                format!("+{}", s.penalty)
            } else {
                String::new()
            },
            origin,
            s.left_id,
            conn.pos_name(s.left_id).unwrap_or("?")
        );
    }
    println!("      (コストの合計 {})", conversion.cost);
}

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
//! ```
//!
//! convert は、既定で build/base-mozc.kmdic と build/mozc.kmcon を使う(README の「辞書を作る」で作る)。

use std::error::Error;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use kinamoci_core::Converter;
use kinamoci_core::lattice::Origin;
use kinamoci_core::romaji::{Composer, RomajiTable};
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

/// サブコマンドの一覧。PR5 で対話モードを足す
// enum(列挙型)は「このうちのどれか1つ」を表す型。各バリアントが中身(ここでは引数)を持てる
#[derive(Subcommand)]
enum Command {
    /// ローマ字をひらがなに変換する
    Romaji(RomajiArgs),
    /// ローマ字かひらがなを変換する(1位の結果)
    Convert(ConvertArgs),
}

#[derive(Args)]
struct ConvertArgs {
    /// 変換する読み(ローマ字かひらがな)。省略すると標準入力から1行ずつ読む
    inputs: Vec<String>,

    /// 辞書(.kmdic)。何度でも指定できる
    #[arg(long = "dict", default_value = "build/base-mozc.kmdic")]
    dictionaries: Vec<PathBuf>,

    /// 連接表(.kmcon)
    #[arg(long, default_value = "build/mozc.kmcon")]
    connection: PathBuf,

    /// 入力をローマ字として読まず、そのまま読みとして使う
    #[arg(long)]
    kana: bool,

    /// 語の区切り・品詞・コストも表示する
    #[arg(long)]
    segments: bool,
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
    let converter = open_converter(&args.dictionaries, &args.connection)?;
    let table = Arc::new(RomajiTable::builtin());

    // `|input: &str| { ... }` はクロージャ(その場で作る小さな関数)。外の変数を使える
    let run = |input: &str| {
        let reading = if args.kana {
            input.to_string()
        } else {
            // ローマ字表にない文字(ひらがななど)はそのまま通るので、かなを渡してもよい
            let mut composer = Composer::new(Arc::clone(&table));
            composer.push_str(input);
            composer.flush();
            composer.kana().to_string()
        };
        print_conversion(&converter, &reading, args.segments);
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

fn open_converter(
    dictionaries: &[PathBuf],
    connection: &Path,
) -> Result<Converter, Box<dyn Error>> {
    // 開けないときは、どのファイルかがわかるようにする
    let open_error = |path: &Path, e: &dyn Error| {
        format!(
            "{} を開けません: {e}
(辞書の作り方は README の「辞書を作る」を見てください)",
            path.display()
        )
    };
    let mut dicts = Vec::new();
    for path in dictionaries {
        dicts.push(Dictionary::open(path).map_err(|e| open_error(path, &e))?);
    }
    let conn = Connection::open(connection).map_err(|e| open_error(connection, &e))?;
    Ok(Converter::new(dicts, conn)?)
}

fn print_conversion(converter: &Converter, reading: &str, segments: bool) {
    let result = converter.convert(reading);
    println!("{}", result.text());
    if !segments {
        return;
    }
    let conn = converter.connection();
    for s in &result.segments {
        let origin = match s.origin {
            Origin::Dictionary { dictionary, .. } => format!("辞書{}", dictionary + 1),
            Origin::Unknown => "未知語".to_string(),
        };
        println!(
            "  {}	{}	{}	{}	{}	{}",
            s.reading,
            s.surface,
            s.word_cost,
            origin,
            s.left_id,
            conn.pos_name(s.left_id).unwrap_or("?")
        );
    }
    println!("  (コストの合計 {})", result.cost);
}

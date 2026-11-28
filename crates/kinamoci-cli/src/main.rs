//! KinaMoci の CLI。
//!
//! ```text
//! kinamoci romaji kyouha konnnichiha     # 引数を変換
//! echo kyouha | kinamoci romaji          # 標準入力から1行ずつ変換
//! kinamoci romaji --chunks gakkou        # ローマ字とかなの対応も表示
//! kinamoci romaji --live kyouha          # 1文字ずつ入力したときの表示を順に表示
//! ```

use std::error::Error;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use kinamoci_core::romaji::{Composer, RomajiTable};

// clap の derive 機能を使うと、構造体の定義からコマンドライン引数の解析処理が自動で作られる。
// `///` のドキュメントコメントは、そのまま `--help` の説明文になる
/// KinaMoci(自作の日本語入力)をターミナルで試す
#[derive(Parser)]
#[command(name = "kinamoci", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// サブコマンドの一覧。PR4 で convert、PR5 で対話モードを足す
// enum(列挙型)は「このうちのどれか1つ」を表す型。各バリアントが中身(ここでは引数)を持てる
#[derive(Subcommand)]
enum Command {
    /// ローマ字をひらがなに変換する
    Romaji(RomajiArgs),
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

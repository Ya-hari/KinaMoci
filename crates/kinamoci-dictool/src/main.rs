//! 辞書を作るツール。
//!
//! ```text
//! kinamoci-dictool build data/testdict/mini.tsv -o build/mini.kmdic --name mini
//! kinamoci-dictool lookup build/mini.kmdic きょう
//! kinamoci-dictool lookup build/mini.kmdic きょうはいいてんき --prefix
//! kinamoci-dictool info build/mini.kmdic
//! ```
//!
//! Mozc の辞書の取り込みは PR3、SudachiDict は PR7 で足す。

use std::error::Error;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use kinamoci_dict::{Dictionary, DictionaryBuilder, Entry, kana};

/// KinaMoci の辞書を作る・調べる
#[derive(Parser)]
#[command(name = "kinamoci-dictool", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// TSV(読み・左ID・右ID・コスト・表記)から辞書を作る
    Build {
        /// 入力の TSV。列の並びは Mozc の辞書と同じ
        input: PathBuf,
        /// 出力する辞書(.kmdic)
        #[arg(short, long)]
        output: PathBuf,
        /// 辞書パックの名前
        #[arg(long, default_value = "unnamed")]
        name: String,
        /// 品詞体系の ID(組み合わせる連接表と同じ値にする)
        #[arg(long, default_value_t = 0)]
        pos_system_id: u64,
    },
    /// 読みで辞書を引く
    Lookup {
        dictionary: PathBuf,
        reading: String,
        /// 読みの先頭部分に一致する語をすべて出す
        #[arg(long)]
        prefix: bool,
    },
    /// 辞書の情報を表示する
    Info { dictionary: PathBuf },
}

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    // enum のバリアントが名前付きのフィールドを持つときは、`{ a, b }` の形で中身を取り出せる
    match cli.command {
        Command::Build {
            input,
            output,
            name,
            pos_system_id,
        } => build(&input, &output, &name, pos_system_id),
        Command::Lookup {
            dictionary,
            reading,
            prefix,
        } => lookup(&dictionary, &reading, prefix),
        Command::Info { dictionary } => info(&dictionary),
    }
}

fn build(
    input: &Path,
    output: &Path,
    name: &str,
    pos_system_id: u64,
) -> Result<(), Box<dyn Error>> {
    let text = std::fs::read_to_string(input)?;
    let mut builder = DictionaryBuilder::new(pos_system_id);
    builder.set_meta_json(
        serde_json::json!({
            "name": name,
            "sources": [],
        })
        .to_string(),
    );

    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // `format!` でエラーの文言を作り、`.into()` で `Box<dyn Error>` に変換する
        let err = |message: &str| -> Box<dyn Error> {
            format!("{} の {} 行目: {message}", input.display(), index + 1).into()
        };
        let fields: Vec<&str> = line.split('\t').collect();
        let [reading, left, right, cost, surface] = fields.as_slice() else {
            return Err(err("列は5つ(読み・左ID・右ID・コスト・表記)にしてください"));
        };
        // `parse::<u16>()` は文字列を数値にする。失敗したら `map_err` でエラーの文言に変える
        let left = left
            .parse::<u16>()
            .map_err(|_| err("左ID が数値ではありません"))?;
        let right = right
            .parse::<u16>()
            .map_err(|_| err("右ID が数値ではありません"))?;
        let cost = cost
            .parse::<i16>()
            .map_err(|_| err("コストが数値ではありません"))?;
        builder
            .add(reading, Entry::new(surface, left, right, cost))
            .map_err(|e| err(&e.to_string()))?;
    }

    let count = builder.len();
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.write_to(output)?;
    println!("{count} 語を {} に書きました", output.display());
    Ok(())
}

fn lookup(path: &Path, reading: &str, prefix: bool) -> Result<(), Box<dyn Error>> {
    let dict = Dictionary::open(path)?;
    let codes =
        kana::encode(reading).map_err(|c| format!("読みに使えない文字「{c}」があります"))?;

    let hits = if prefix {
        dict.trie().common_prefix(&codes)
    } else {
        // `into_iter().collect()` で `Option` を、0個か1個の要素の Vec にする
        dict.trie()
            .exact(&codes)
            .map(|group| (codes.len(), group))
            .into_iter()
            .collect()
    };
    if hits.is_empty() {
        println!("(見つかりません)");
    }
    for (len, group) in hits {
        // 符号の数 = 文字の数なので、先頭から len 文字が一致した読み
        let matched: String = reading.chars().take(len).collect();
        for entry in dict.entries(group) {
            println!(
                "{matched}\t{}\t{}\t{}\t{}",
                entry.surface, entry.left_id, entry.right_id, entry.cost
            );
        }
    }
    Ok(())
}

fn info(path: &Path) -> Result<(), Box<dyn Error>> {
    let dict = Dictionary::open(path)?;
    println!("語の数        {}", dict.entry_count());
    println!("読みの種類    {}", dict.group_count());
    println!("トライ        {} ユニット", dict.trie().unit_count());
    println!("品詞体系の ID {:#018x}", dict.pos_system_id());
    println!("META          {}", dict.meta_json());
    Ok(())
}

//! 辞書を作るツール。
//!
//! ```text
//! scripts/fetch/mozc.sh                                  # Mozc の辞書を work/sources/mozc に取得
//! kinamoci-dictool import-mozc                           # build/base-mozc.kmdic と build/mozc.kmcon を作る
//! scripts/fetch/sudachi.sh                               # SudachiDict を work/sources/sudachi に取得
//! kinamoci-dictool import-sudachi                        # build/sudachi.kmdic を作る(import-mozc のあとで)
//! kinamoci-dictool build-connection data/testdict/mini-connection.tsv -o build/mini.kmcon
//! kinamoci-dictool build data/testdict/mini.tsv -o build/mini.kmdic --name mini --connection build/mini.kmcon
//! kinamoci-dictool lookup build/base-mozc.kmdic きょう
//! kinamoci-dictool lookup build/base-mozc.kmdic きょうはいいてんき --prefix
//! kinamoci-dictool info build/base-mozc.kmdic
//! kinamoci-dictool info build/mozc.kmcon
//! ```
//!

mod mozc;
mod sources;
mod sudachi;

use std::error::Error;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use kinamoci_dict::{Connection, ConnectionBuilder, Dictionary, DictionaryBuilder, Entry, kana};

/// KinaMoci の辞書を作る・調べる
#[derive(Parser)]
#[command(name = "kinamoci-dictool", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Mozc の辞書から、基本の辞書(base-mozc.kmdic)と連接表(mozc.kmcon)を作る
    ImportMozc {
        /// scripts/fetch/mozc.sh で取得した場所
        #[arg(long, default_value = "work/sources/mozc")]
        source: PathBuf,
        /// 元データの一覧
        #[arg(long, default_value = "sources.toml")]
        sources: PathBuf,
        /// 出力するディレクトリ
        #[arg(long, default_value = "build")]
        out_dir: PathBuf,
    },
    /// SudachiDict の名詞から、基本の辞書にない語の辞書パック(sudachi.kmdic)を作る
    ImportSudachi {
        /// scripts/fetch/sudachi.sh で取得した場所
        #[arg(long, default_value = "work/sources/sudachi")]
        source: PathBuf,
        /// 元データの一覧
        #[arg(long, default_value = "sources.toml")]
        sources: PathBuf,
        /// 基本の辞書(読みと表記が同じ語は取り込まない。コストを合わせるのにも使う)
        #[arg(long, default_value = "build/base-mozc.kmdic")]
        base: PathBuf,
        /// 連接表(品詞の ID を引くのに使う)
        #[arg(long, default_value = "build/mozc.kmcon")]
        connection: PathBuf,
        /// 出力するディレクトリ
        #[arg(long, default_value = "build")]
        out_dir: PathBuf,
        /// Sudachi にだけある語のコストに足す値
        // 負の数も渡せるように allow_hyphen_values を付ける
        #[arg(long, default_value_t = sudachi::Options::default().extra_cost, allow_hyphen_values = true)]
        extra_cost: i16,
    },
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
        /// 組み合わせる連接表(.kmcon)。品詞体系の ID をここから取る。省略すると ID は 0
        #[arg(long)]
        connection: Option<PathBuf>,
    },
    /// 手書き用のテキスト形式(data/testdict/mini-connection.tsv)から連接表を作る
    BuildConnection {
        input: PathBuf,
        /// 出力する連接表(.kmcon)
        #[arg(short, long)]
        output: PathBuf,
    },
    /// 読みで辞書を引く
    Lookup {
        dictionary: PathBuf,
        reading: String,
        /// 読みの先頭部分に一致する語をすべて出す
        #[arg(long)]
        prefix: bool,
        /// 連接表を渡すと、品詞の名前も出す
        #[arg(long)]
        connection: Option<PathBuf>,
    },
    /// 辞書(.kmdic)か連接表(.kmcon)の情報を表示する
    Info { file: PathBuf },
}

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    // enum のバリアントが名前付きのフィールドを持つときは、`{ a, b }` の形で中身を取り出せる
    match cli.command {
        Command::ImportMozc {
            source,
            sources,
            out_dir,
        } => import_mozc(&source, &sources, &out_dir),
        Command::ImportSudachi {
            source,
            sources,
            base,
            connection,
            out_dir,
            extra_cost,
        } => import_sudachi(
            &source,
            &sources,
            &base,
            &connection,
            &out_dir,
            sudachi::Options { extra_cost },
        ),
        Command::Build {
            input,
            output,
            name,
            connection,
        } => build(&input, &output, &name, connection.as_deref()),
        Command::BuildConnection { input, output } => build_connection(&input, &output),
        Command::Lookup {
            dictionary,
            reading,
            prefix,
            connection,
        } => lookup(&dictionary, &reading, prefix, connection.as_deref()),
        Command::Info { file } => info(&file),
    }
}

fn import_mozc(source: &Path, sources: &Path, out_dir: &Path) -> Result<(), Box<dyn Error>> {
    let start = std::time::Instant::now();
    let sources = sources::SourcesFile::load(sources)?;
    let report = mozc::import(source, &sources, out_dir)?;

    println!("品詞(文脈 ID)      {}", report.pos_count);
    println!("品詞体系の ID      {:#018x}", report.pos_system_id);
    println!("読んだ語           {}", report.read);
    println!("aux で足した語     {}", report.aux_added);
    for missing in &report.aux_missing {
        println!("  元の語がない     {missing}");
    }
    println!("属性つきで除いた語 {}", report.with_attribute);
    println!("filter で除いた語  {}", report.filtered);
    println!("重複をまとめた数   {}", report.duplicates);
    println!("読みが使えない語   {}", report.unencodable);
    for example in &report.unencodable_examples {
        println!("  例               {example}");
    }
    println!("辞書に書いた語     {}", report.written);
    println!(
        "{} と {} を {} に書きました({:.1} 秒)",
        mozc::DICTIONARY_FILE,
        mozc::CONNECTION_FILE,
        out_dir.display(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn import_sudachi(
    source: &Path,
    sources: &Path,
    base: &Path,
    connection: &Path,
    out_dir: &Path,
    options: sudachi::Options,
) -> Result<(), Box<dyn Error>> {
    let start = std::time::Instant::now();
    let sources = sources::SourcesFile::load(sources)?;
    let report = sudachi::import(source, &sources, base, connection, out_dir, options)?;

    println!("読んだ行             {}", report.read);
    println!("名詞の12種類以外     {}", report.other_pos);
    println!("ラテン文字の語       {}", report.latin);
    println!("記号だけの語         {}", report.symbol);
    println!("読みが使えない語     {}", report.unencodable);
    println!("基本の辞書にある語   {}", report.in_base);
    println!("重複をまとめた数     {}", report.duplicates);
    println!("辞書に書いた語       {}", report.written);
    println!("品詞ごと(Mozc の ID、コスト、語の数、Sudachi の品詞)");
    for (pos, id, cost, count) in &report.per_pos {
        println!("  {id:>5} {cost:>6} {count:>8}  {pos}");
    }
    println!(
        "{} を {} に書きました({:.1} 秒)",
        sudachi::DICTIONARY_FILE,
        out_dir.display(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn build(
    input: &Path,
    output: &Path,
    name: &str,
    connection: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let pos_system_id = match connection {
        Some(path) => Connection::open(path)?.pos_system_id(),
        None => 0,
    };
    let text = std::fs::read_to_string(input)?;
    let entries = mozc::parse_dictionary(&text, &input.display().to_string(), None)?;

    let mut builder = DictionaryBuilder::new(pos_system_id);
    builder.set_meta_json(
        serde_json::json!({
            "format": "kinamoci-meta",
            "version": 0,
            "name": name,
            "sources": [],
        })
        .to_string(),
    );
    for entry in &entries {
        builder.add(
            &entry.reading,
            Entry::new(&entry.surface, entry.left_id, entry.right_id, entry.cost),
        )?;
    }

    let count = builder.len();
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.write_to(output)?;
    println!("{count} 語を {} に書きました", output.display());
    Ok(())
}

fn build_connection(input: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    let text = std::fs::read_to_string(input)?;
    let mut builder = ConnectionBuilder::from_text(&text)?;
    builder.set_meta_json(
        serde_json::json!({
            "format": "kinamoci-meta",
            "version": 0,
            "name": output.file_stem().map(|s| s.to_string_lossy()),
            "sources": [],
        })
        .to_string(),
    );
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.write_to(output)?;
    println!("連接表を {} に書きました", output.display());
    Ok(())
}

fn lookup(
    path: &Path,
    reading: &str,
    prefix: bool,
    connection: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let dict = Dictionary::open(path)?;
    // `transpose` は `Option<Result<T, E>>` を `Result<Option<T>, E>` に入れ替える。
    // 連接表が渡されたときだけ開き、開けなければ `?` でエラーにする
    let connection = connection.map(Connection::open).transpose()?;
    if let Some(conn) = &connection {
        if conn.pos_system_id() != dict.pos_system_id() {
            return Err("辞書と連接表の品詞体系の ID が違います".into());
        }
    }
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
            print!(
                "{matched}\t{}\t{}\t{}\t{}",
                entry.surface, entry.left_id, entry.right_id, entry.cost
            );
            if let Some(conn) = &connection {
                print!("\t{}", conn.pos_name(entry.left_id).unwrap_or("?"));
            }
            println!();
        }
    }
    Ok(())
}

fn info(path: &Path) -> Result<(), Box<dyn Error>> {
    // 拡張子で、辞書か連接表かを決める
    if path.extension().is_some_and(|ext| ext == "kmcon") {
        let conn = Connection::open(path)?;
        println!("大きさ        {} × {}", conn.rows(), conn.cols());
        println!("品詞の名前    {} 個", conn.pos_name_count());
        println!("品詞体系の ID {:#018x}", conn.pos_system_id());
        println!("META          {}", summarize_meta(conn.meta_json()));
    } else {
        let dict = Dictionary::open(path)?;
        println!("語の数        {}", dict.entry_count());
        println!("読みの種類    {}", dict.group_count());
        println!("トライ        {} ユニット", dict.trie().unit_count());
        println!("品詞体系の ID {:#018x}", dict.pos_system_id());
        println!("META          {}", summarize_meta(dict.meta_json()));
    }
    Ok(())
}

/// META の JSON を、同梱の文書の本文を省いて表示用にする(本文は長いため)。
fn summarize_meta(json: &str) -> String {
    let Ok(mut meta) = serde_json::from_str::<serde_json::Value>(json) else {
        return json.to_string();
    };
    if let Some(sources) = meta.get_mut("sources").and_then(|s| s.as_array_mut()) {
        for source in sources {
            if let Some(notices) = source.get_mut("notices").and_then(|n| n.as_array_mut()) {
                for notice in notices {
                    if let Some(text) = notice.get_mut("text") {
                        let len = text.as_str().map_or(0, str::len);
                        *text = serde_json::json!(format!("({len} バイト)"));
                    }
                }
            }
        }
    }
    serde_json::to_string_pretty(&meta).unwrap_or_else(|_| json.to_string())
}

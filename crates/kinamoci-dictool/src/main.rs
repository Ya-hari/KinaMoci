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
//! kinamoci-dictool build-pack work/packs/x.tsv --source x --name x -o build/x.kmdic   # 元データごとのパック(docs/dev/packs.md)
//! kinamoci-dictool import-zipcode                                                        # 郵便番号データから地名の TSV(work/packs/zipcode.tsv)を作る
//! kinamoci-dictool licenses build/*.kmdic build/mozc.kmcon                              # パックのライセンスの一覧
//! kinamoci-dictool pack-model --source zenz-xsmall -o build/zenz.gguf                    # zenz のモデルに META を付ける(docs/dev/packs.md)
//! ```
//!

mod candidates;
mod ejdict;
mod licenses;
mod loanwords;
mod model;
mod mozc;
mod pack;
mod pack_entries;
mod sources;
mod sudachi;
mod zipcode;

use std::error::Error;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, ConnectionBuilder, Dictionary, DictionaryBuilder, Entry, kana};

/// KinaMoci の辞書を作る・調べる
#[derive(Parser)]
#[command(name = "kinamoci-dictool", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
// 1 回だけ作る値なので、大きさはそのままにする
#[allow(clippy::large_enum_variant)]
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
    /// EJDict-hand(英和辞書)の見出しから、英単語の辞書パックの TSV を作る(`build-pack` に渡す)。
    /// 読み(英字が全角で残る形。入力と同じ作り方)→ 英単語。かなとして読めてしまう綴りは入れない
    ImportEjdict {
        /// scripts/fetch/ejdict.sh で取得した場所
        #[arg(long, default_value = "work/sources/ejdict")]
        source: PathBuf,
        /// 自作の技術用語の一覧(`docs/dev/english-pack.md`)。`--no-terms` で使わない
        #[arg(long, default_value = "data/english/terms.txt")]
        terms: PathBuf,
        /// 自作の技術用語の一覧を使わない
        #[arg(long)]
        no_terms: bool,
        /// EJDict-hand と自作の一覧の代わりに、この一覧の語だけを書く(`data/english/wikipedia-words.tsv`。形は `--terms` と同じ)
        #[arg(long, conflicts_with_all = ["terms", "no_terms", "source"])]
        words: Option<PathBuf>,
        /// 連接表(品詞の ID を引く)
        #[arg(long, default_value = "build/mozc.kmcon")]
        connection: PathBuf,
        /// 出力する TSV
        #[arg(short, long, default_value = "work/packs/ejdict.tsv")]
        output: PathBuf,
        /// コストの上限(1 字のときの値の基準)。コストは `max(最小, 基準 - 1 字あたり × 長さ)`
        #[arg(long, default_value_t = 9000)]
        cost_base: i32,
        /// 1 字長いごとに、コストから引く値
        #[arg(long, default_value_t = 500)]
        cost_per_letter: i32,
        /// コストの下限
        #[arg(long, default_value_t = 3500)]
        cost_min: i32,
    },
    /// Mozc の記号・絵文字・顔文字・単漢字・異体字から、候補に足す表(data/candidates)を作る
    ImportCandidates {
        /// scripts/fetch/mozc.sh で取得した場所
        #[arg(long, default_value = "work/sources/mozc")]
        source: PathBuf,
        /// 出力するディレクトリ
        #[arg(long, default_value = "data/candidates")]
        out_dir: PathBuf,
    },
    /// SudachiDict の同義語辞書・EJDict-hand・自作の一覧から、カタカナ語の英語のつづりの表(data/candidates/loanwords.tsv)を作る
    ImportLoanwords {
        /// scripts/fetch/sudachi.sh で取得した場所
        #[arg(long, default_value = "work/sources/sudachi")]
        sudachi: PathBuf,
        /// scripts/fetch/ejdict.sh で取得した場所
        #[arg(long, default_value = "work/sources/ejdict")]
        ejdict: PathBuf,
        /// 自作の一覧
        #[arg(long, default_value = "data/english/loanwords.txt")]
        terms: PathBuf,
        /// 出力する TSV
        #[arg(short, long, default_value = "data/candidates/loanwords.tsv")]
        output: PathBuf,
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
    /// 日本郵便の郵便番号データ(utf_ken_all.csv)から、地名パックの TSV を作る(`build-pack` に渡す)
    ImportZipcode {
        /// scripts/fetch/zipcode.sh で取得した場所
        #[arg(long, default_value = "work/sources/zipcode")]
        source: PathBuf,
        /// 基本の辞書(コストの中央値を出すのに使う)
        #[arg(long, default_value = "build/base-mozc.kmdic")]
        base: PathBuf,
        /// 連接表(品詞の ID を引く)
        #[arg(long, default_value = "build/mozc.kmcon")]
        connection: PathBuf,
        /// 出力する TSV
        #[arg(short, long, default_value = "work/packs/zipcode.tsv")]
        output: PathBuf,
    },
    /// 元データごとのパックを、TSV(読み・左ID・右ID・コスト・表記)から作る。基本の辞書にある語は除き、META にライセンスを入れる
    BuildPack {
        /// 入力の TSV(`docs/dev/packs.md`)
        input: PathBuf,
        /// 出力する辞書(.kmdic)
        #[arg(short, long)]
        output: PathBuf,
        /// 元データの ID(`sources.toml` の `[sources.<ID>]`)。複数のときは、何度でも指定する(エントリの出典の番号は、この並び順)
        #[arg(long = "source", required = true)]
        source_ids: Vec<String>,
        /// 元データの一覧
        #[arg(long, default_value = "sources.toml")]
        sources: PathBuf,
        /// 元データを取得した場所の親(`<この場所>/<ID>/` の中の、`notices` の文書を META に入れる)
        #[arg(long, default_value = "work/sources")]
        sources_dir: PathBuf,
        /// パックの版の一覧(`data/packs/versions.toml`)。`--name` のパックがあれば、META の `pack_version` に入れる
        #[arg(long, default_value = "data/packs/versions.toml")]
        versions: PathBuf,
        /// パックの名前(META の `name`)
        #[arg(long)]
        name: String,
        /// パックの分野(META の `domain`)
        #[arg(long, default_value = "general")]
        domain: String,
        /// パックの説明(META の `description`)
        #[arg(long, default_value = "")]
        description: String,
        /// パック全体のライセンス(SPDX の式)。省くと、元データのライセンスを `AND` でつないだもの。
        /// ライセンスの違う元データを混ぜて、1 つのライセンスで配るときに使う(分野のパック。`docs/dev/packs.md`)
        #[arg(long)]
        license: Option<String>,
        /// 人の記事の題の一覧(1 行に 1 つ)。`--people-words` の言語モデルにある語のうち、題にあるものを、
        /// META の `people` に入れる。予測は、この人名を出さない(固有名詞パックで使う)
        #[arg(long, value_name = "FILE", requires = "people_words")]
        people: Option<PathBuf>,
        /// `--people` と突き合わせる言語モデル(.kmlm)
        #[arg(long, value_name = "FILE")]
        people_words: Option<PathBuf>,
        /// 基本の辞書。ここにある語(読みと表記が同じ)は、パックに入れない。何度でも指定できる
        #[arg(long = "base", default_value = "build/base-mozc.kmdic")]
        bases: Vec<PathBuf>,
        /// 連接表(品詞体系の ID を取る)
        #[arg(long, default_value = "build/mozc.kmcon")]
        connection: PathBuf,
        /// すべての語のコストに足す値(出にくくする量)。`docs/dev/packs.md` の決め方を見ること
        // 負の数も渡せるように allow_hyphen_values を付ける
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        extra_cost: i16,
        /// 入力が、手で書いた「読み・表記・印(省略できる)」の表(`data/packs/otaku.tsv` の形)。品詞の ID とコストは、自動で決める
        #[arg(long)]
        words: bool,
        /// パックに書いた語を、入力と同じ TSV の形で、このファイルにも書く(コストは底上げする前の値)。
        /// 基本の辞書にない語だけの小さな TSV を作って、リポジトリに入れるために使う
        #[arg(long, value_name = "FILE")]
        write_tsv: Option<PathBuf>,
    },
    /// かな漢字変換のモデル(.gguf)を写して、隣に META(ライセンス・大きさ・SHA-256)を書く。モデルの中身は変えない
    PackModel {
        /// 元データの ID(`sources.toml` の `[sources.<ID>]`)
        #[arg(long = "source")]
        source_id: String,
        /// 元データの一覧
        #[arg(long, default_value = "sources.toml")]
        sources: PathBuf,
        /// 元データを取得した場所の親(`<この場所>/<ID>/` の中の、モデルと `notices` の文書を使う)
        #[arg(long, default_value = "work/sources")]
        sources_dir: PathBuf,
        /// モデルのファイルの名前
        #[arg(long, default_value = "model.gguf")]
        file: String,
        /// 出力するモデル(.gguf)。META は、この名前に `.meta.json` を足したファイル
        #[arg(short, long)]
        output: PathBuf,
    },
    /// 辞書・連接表・語のつながりの統計・モデルのライセンスの一覧を出す
    Licenses {
        /// パックのファイル(.kmdic・.kmcon・.kmlm・.gguf)
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// 出力の形
        #[arg(long, value_enum, default_value = "text")]
        format: licenses::Format,
        /// 同梱が必要な文書を、このフォルダに書き出す(`<フォルダ>/<パック>/<出典の ID>/<文書>`)
        #[arg(long)]
        notices_dir: Option<PathBuf>,
    },
    /// pkg.kinamoci.app の一覧に書く、パックごとの項目を、JSON で出す(一覧にするのは scripts/packs/index.py)
    PackEntries {
        /// パックのファイル(.kmdic)。catalog にあるもの全部
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(long, default_value = "data/packs/catalog.toml")]
        catalog: PathBuf,
        #[arg(long, default_value = "build/mozc.kmcon")]
        connection: PathBuf,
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
        Command::ImportCandidates { source, out_dir } => {
            for (name, keys, items) in candidates::import(&source, &out_dir)? {
                println!("{name}: 見出し {keys}、候補 {items}");
            }
            Ok(())
        }
        Command::ImportLoanwords {
            sudachi,
            ejdict,
            terms,
            output,
        } => {
            let r = loanwords::import(&sudachi, &ejdict, &terms, &output)?;
            println!(
                "見出し: 自作 {}、Sudachi {}、EJDict {}、語尾の「ー」 {}({} バイト)",
                r.terms, r.sudachi, r.ejdict, r.long_marks, r.bytes
            );
            Ok(())
        }
        Command::ImportEjdict {
            source,
            terms,
            no_terms,
            words,
            connection,
            output,
            cost_base,
            cost_per_letter,
            cost_min,
        } => {
            let report = ejdict::import(
                words.is_none().then_some(source.as_path()),
                words.as_deref().or((!no_terms).then_some(terms.as_path())),
                &connection,
                &output,
                ejdict::CostRule {
                    base: cost_base,
                    per_letter: cost_per_letter,
                    min: cost_min,
                },
            )?;
            println!("読んだ行                         {}", report.lines);
            println!("取り込める形の見出し             {}", report.headwords);
            println!("かなとして読めるので入れない     {}", report.readable);
            println!("読みに使えない文字がある         {}", report.unencodable);
            println!("書いた語                         {}", report.written);
            println!("  うち、規則で足した活用形       {}", report.forms);
            println!("  うち、自作の技術用語の一覧から {}", report.terms);
            println!("  うち、打ったキーで引く語     {}", report.keyed);
            println!("{} に書きました", output.display());
            Ok(())
        }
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
        Command::BuildPack {
            input,
            output,
            source_ids,
            sources,
            sources_dir,
            versions,
            name,
            domain,
            description,
            license,
            people,
            people_words,
            bases,
            connection,
            extra_cost,
            words,
            write_tsv,
        } => build_pack(&BuildPackArgs {
            input: &input,
            output: &output,
            source_ids: &source_ids,
            sources: &sources,
            sources_dir: &sources_dir,
            versions: &versions,
            name: &name,
            domain: &domain,
            description: &description,
            license: license.as_deref(),
            people: people.as_deref().zip(people_words.as_deref()),
            bases: &bases,
            connection: &connection,
            extra_cost,
            words,
            write_tsv: write_tsv.as_deref(),
        }),
        Command::ImportZipcode {
            source,
            base,
            connection,
            output,
        } => {
            let report = zipcode::import(&source, &base, &connection, &output)?;
            println!("読んだ行   {}", report.rows);
            println!("書いた語   {}(コスト {})", report.names, report.cost);
            println!("{} に書きました", output.display());
            Ok(())
        }
        Command::PackModel {
            source_id,
            sources,
            sources_dir,
            file,
            output,
        } => {
            let sources = sources::SourcesFile::load(&sources)?;
            let source_dir = sources_dir.join(&source_id);
            let report = model::pack(&source_id, &sources, &source_dir, &file, &output)?;
            println!("モデル    {}({} バイト)", output.display(), report.size);
            println!("SHA-256   {}", report.sha256);
            println!("META      {}", report.meta_path.display());
            Ok(())
        }
        Command::Licenses {
            files,
            format,
            notices_dir,
        } => print_licenses(&files, format, notices_dir.as_deref()),
        Command::PackEntries {
            files,
            catalog,
            connection,
        } => {
            let entries = pack_entries::entries(&catalog, &connection, &files)?;
            println!("{}", serde_json::to_string_pretty(&entries)?);
            Ok(())
        }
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

struct BuildPackArgs<'a> {
    input: &'a Path,
    output: &'a Path,
    source_ids: &'a [String],
    sources: &'a Path,
    sources_dir: &'a Path,
    versions: &'a Path,
    name: &'a str,
    domain: &'a str,
    description: &'a str,
    license: Option<&'a str>,
    people: Option<(&'a Path, &'a Path)>,
    bases: &'a [PathBuf],
    connection: &'a Path,
    extra_cost: i16,
    words: bool,
    write_tsv: Option<&'a Path>,
}

fn build_pack(args: &BuildPackArgs) -> Result<(), Box<dyn Error>> {
    let start = std::time::Instant::now();
    let file = sources::SourcesFile::load(args.sources)?;
    let dirs: Vec<PathBuf> = args
        .source_ids
        .iter()
        .map(|id| args.sources_dir.join(id))
        .collect();
    let mut chosen = Vec::new();
    for (id, dir) in args.source_ids.iter().zip(&dirs) {
        chosen.push((id.as_str(), file.get(id)?, dir.as_path()));
    }
    let meta = sources::meta_json(args.name, args.domain, args.description, &chosen)?;

    let connection = Connection::open(args.connection)
        .map_err(|e| format!("{} を開けません: {e}", args.connection.display()))?;
    let mut base = Vec::new();
    for path in args.bases {
        base.push(
            Dictionary::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?,
        );
    }
    let text = std::fs::read_to_string(args.input)
        .map_err(|e| format!("{} を読めません: {e}", args.input.display()))?;
    let origin = args.input.display().to_string();
    let mut meta = meta;
    if let Some(license) = args.license {
        let mut value: serde_json::Value = serde_json::from_str(&meta)?;
        value["license"] = license.into();
        meta = value.to_string();
    }
    if let Some((titles, model)) = args.people {
        let titles = std::fs::read_to_string(titles)
            .map_err(|e| format!("{} を読めません: {e}", titles.display()))?;
        let model = NgramModel::open(model)
            .map_err(|e| format!("{} を開けません: {e}", model.display()))?;
        let people = pack::people_in(&titles.lines().collect(), &model);
        println!("予測に出さない人名     {}", people.len());
        let mut value: serde_json::Value = serde_json::from_str(&meta)?;
        value["people"] = people.into();
        meta = value.to_string();
    }
    if let Some(version) = pack::version_of(args.versions, args.name)? {
        let mut value: serde_json::Value = serde_json::from_str(&meta)?;
        value["pack_version"] = version.into();
        meta = value.to_string();
        println!("パックの版             {version}");
    }
    let entries = if args.words {
        let words = pack::parse_words(&text, &origin, &connection)?;
        let mut value: serde_json::Value = serde_json::from_str(&meta)?;
        kinamoci_core::ranked::write_meta(&mut value, &words.ranked);
        meta = value.to_string();
        println!("順位を決めた語         {}", words.ranked.len());
        words.entries
    } else {
        pack::parse_tsv(&text, &origin)?
    };
    let ids: Vec<&str> = args.source_ids.iter().map(String::as_str).collect();
    let report = pack::build(
        &entries,
        &base,
        connection.pos_system_id(),
        meta,
        &ids,
        pack::Options {
            extra_cost: args.extra_cost,
        },
        args.output,
    )?;
    println!("読んだ語               {}", report.read);
    println!("読みが使えない語       {}", report.unencodable);
    println!("基本の辞書にある語     {}", report.in_base);
    println!("パックの中で重なった語 {}", report.duplicates);
    println!("辞書に書いた語         {}", report.written);
    if let Some(path) = args.write_tsv {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &report.written_tsv)?;
        println!("書いた語の TSV         {}", path.display());
    }
    println!(
        "{} に書きました({:.1} 秒。コストの底上げ {})",
        args.output.display(),
        start.elapsed().as_secs_f64(),
        args.extra_cost
    );
    Ok(())
}

fn print_licenses(
    files: &[PathBuf],
    format: licenses::Format,
    notices_dir: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let mut packs = Vec::new();
    for file in files {
        packs.push(licenses::read_pack(file)?);
    }
    let output = match format {
        licenses::Format::Text => licenses::render_text(&packs),
        licenses::Format::Markdown => licenses::render_markdown(&packs),
        licenses::Format::Json => licenses::render_json(&packs),
    };
    println!("{output}");
    if let Some(dir) = notices_dir {
        let written = licenses::write_notices(dir, &packs)?;
        eprintln!(
            "同梱する文書を {} 個、{} に書きました",
            written.len(),
            dir.display()
        );
    }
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
    if let Some(conn) = &connection
        && conn.pos_system_id() != dict.pos_system_id()
    {
        return Err("辞書と連接表の品詞体系の ID が違います".into());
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

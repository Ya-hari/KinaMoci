//! コーパス(Wikipedia など)から、KinaMoci の語の単位に区切り直した文を作るツール。
//!
//! ```text
//! kinamoci-corpus extract jawiki-…-cirrussearch-content.json.gz --out-dir work/corpus/sentences
//! cut -f3 sentences-00.tsv | sudachi -a -m C --split-sentences no \
//!   | kinamoci-corpus realign --sentences sentences-00.tsv -o aligned-00.tsv.gz --oov oov-00.tsv
//! kinamoci-corpus make-eval work/corpus/aligned/aligned-*.tsv.gz --out-dir work/corpus/eval
//! kinamoci-corpus count-ngrams work/corpus/aligned/aligned-*.tsv.gz -o work/lm/wiki.kmlm --work-dir work/lm/tmp
//! ```
//!
//! まとめて動かすときは `scripts/corpus/wiki.sh` を使う。重い処理なので、Linux の VM で動かす想定。
//! **Wikipedia から作ったものは CC BY-SA になる。出力は `work/` に置き、リポジトリには入れない。**

mod connection_count;
mod eval_set;
mod extract;
mod ngram_count;
mod realign;
mod record;
mod sudachi;

use std::error::Error;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use kinamoci_core::Converter;
use kinamoci_dict::{Connection, Dictionary};

/// コーパスから、KinaMoci の語の単位に区切り直した文を作る
#[derive(Parser)]
#[command(name = "kinamoci-corpus", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Wikipedia の CirrusSearch のダンプから文を取り出す
    Extract {
        /// `*-cirrussearch-content.json.gz`
        dump: PathBuf,
        /// 出力するディレクトリ(sentences-NN.tsv を書く)
        #[arg(long)]
        out_dir: PathBuf,
        /// 出力を何個のファイルに分けるか
        #[arg(long, default_value_t = extract::Options::default().shards)]
        shards: usize,
        /// 記事の ID がこの数で割り切れる記事を、評価用に取り置く
        #[arg(long, default_value_t = extract::Options::default().held_out_modulo)]
        held_out_modulo: u64,
    },
    /// 文と、それを Sudachi に通した出力(標準入力)から、KinaMoci の語の単位に区切り直す
    Realign {
        /// extract で作った文のファイル
        #[arg(long)]
        sentences: PathBuf,
        /// 出力(gzip)
        #[arg(short, long)]
        output: PathBuf,
        /// 辞書になかった語の一覧を書くファイル
        #[arg(long)]
        oov: Option<PathBuf>,
        /// 辞書(.kmdic)。何度でも指定できる
        #[arg(long = "dict", default_values = ["build/base-mozc.kmdic", "build/sudachi.kmdic"])]
        dictionaries: Vec<PathBuf>,
        /// 連接表(.kmcon)
        #[arg(long, default_value = "build/mozc.kmcon")]
        connection: PathBuf,
    },
    /// 区切り直した文から、単語の 3-gram 言語モデル(.kmlm)を作る
    CountNgrams {
        /// realign の出力(gzip)
        inputs: Vec<PathBuf>,
        /// 出力する言語モデル(Wikipedia から作るので CC BY-SA。work/ の下に置くこと)
        #[arg(short, long)]
        output: PathBuf,
        /// 途中のファイル(語の ID の並び)を置くディレクトリ。終わったら消してよい
        #[arg(long)]
        work_dir: PathBuf,
        /// この回数より少ない語は <unk> にする
        #[arg(long, default_value_t = ngram_count::Options::default().min_count)]
        min_count: u64,
        /// 続き方の数がこれより少ない 2-gram は捨てる
        #[arg(long, default_value_t = ngram_count::Options::default().min_bigram)]
        min_bigram: u32,
        /// この回数より少ない 3-gram は捨てる
        #[arg(long, default_value_t = ngram_count::Options::default().min_trigram)]
        min_trigram: u32,
        /// 3-gram を何個に分けて数えるか(多いほどメモリが少なくて済む)
        #[arg(long, default_value_t = ngram_count::Options::default().partitions)]
        partitions: u32,
        /// 同時に動かす数
        #[arg(long, default_value_t = ngram_count::Options::default().threads)]
        threads: usize,
    },
    /// 学習用 aligned レコードから品詞間の連接表(.kmcon)を作る
    CountConnections {
        /// realign の出力(gzip)。held レコードは自動で除外
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// 既存の品詞体系を持つ連接表(.kmcon)
        #[arg(long, default_value = "build/mozc.kmcon")]
        base_connection: PathBuf,
        /// 出力する連接表(.kmcon)
        #[arg(short, long)]
        output: PathBuf,
        /// コーパスによる補正の強さ(コスト単位/nat)。0 なら Mozc の表をそのまま使う
        #[arg(long, default_value_t = 100.0)]
        scale: f64,
    },
    /// 取り置いた記事の文から、評価用のテストセットを作る
    MakeEval {
        /// realign の出力(gzip)
        inputs: Vec<PathBuf>,
        /// 出力するディレクトリ(wiki-dev.tsv と wiki-test.tsv を書く。work/ の下に置くこと)
        #[arg(long)]
        out_dir: PathBuf,
        /// dev と test の、それぞれの文の数
        #[arg(long, default_value_t = eval_set::Options::default().count)]
        count: usize,
    },
    /// 辞書にない語を含む文から、辞書に偏らない評価セットを作る(wiki-open-dev.tsv と wiki-open-test.tsv)
    MakeEvalOpen {
        /// realign の出力(gzip)
        inputs: Vec<PathBuf>,
        /// 出力するディレクトリ(work/ の下に置くこと)
        #[arg(long)]
        out_dir: PathBuf,
        /// dev と test の、それぞれの文の数(カタカナ・漢字(表記が足りない)・漢字(語が足りない)を 2:2:1 で選ぶ)
        #[arg(long, default_value_t = 1000)]
        count: usize,
        /// 辞書(.kmdic)。`realign` に使ったものと同じにする。何度でも指定できる
        #[arg(long = "dict", default_values = ["build/base-mozc.kmdic", "build/sudachi.kmdic"])]
        dictionaries: Vec<PathBuf>,
    },
}

fn main() -> Result<(), Box<dyn Error>> {
    match Cli::parse().command {
        Command::Extract {
            dump,
            out_dir,
            shards,
            held_out_modulo,
        } => {
            let options = extract::Options {
                shards,
                held_out_modulo,
                ..extract::Options::default()
            };
            let start = std::time::Instant::now();
            let r = extract::extract(&dump, &out_dir, options)?;
            println!("記事               {}", r.pages);
            println!(
                "書いた文           {}(うち取り置き {})",
                r.sentences, r.held_out
            );
            println!("長さが範囲の外     {}", r.too_short_or_long);
            println!("ひらがながない     {}", r.no_hiragana);
            println!("表などの残り       {}", r.markup);
            println!("{:.0} 秒", start.elapsed().as_secs_f64());
        }
        Command::Realign {
            sentences,
            output,
            oov,
            dictionaries,
            connection,
        } => {
            let mut dicts = Vec::new();
            for path in &dictionaries {
                dicts.push(
                    Dictionary::open(path)
                        .map_err(|e| format!("{} を開けません: {e}", path.display()))?,
                );
            }
            let conn = Connection::open(&connection)
                .map_err(|e| format!("{} を開けません: {e}", connection.display()))?;
            let converter = Converter::new(dicts, conn)?;
            let start = std::time::Instant::now();
            let stdin = std::io::stdin().lock();
            let r = realign::realign(&sentences, stdin, &converter, &output, oov.as_deref())?;
            println!("文                 {}", r.sentences);
            println!(
                "書いた文           {}(すべて辞書の語 {})",
                r.written, r.all_known
            );
            println!("空白を除いた文     {}", r.spaces_removed);
            println!("読みが使えない文   {}", r.rejected_reading);
            println!("数字が混ざった語   {}", r.rejected_mixed_digits);
            println!("かっこを含む語     {}", r.rejected_bracket);
            println!(
                "語                 {}(辞書になかった語 {})",
                r.words, r.unknown_words
            );
            println!("{:.0} 秒", start.elapsed().as_secs_f64());
        }
        Command::CountNgrams {
            inputs,
            output,
            work_dir,
            min_count,
            min_bigram,
            min_trigram,
            partitions,
            threads,
        } => {
            let options = ngram_count::Options {
                min_count,
                min_bigram,
                min_trigram,
                partitions,
                threads,
            };
            let meta = serde_json::json!({
                "format": "kinamoci-meta",
                "version": 0,
                "name": output.file_stem().map(|s| s.to_string_lossy()),
                "domain": "ngram",
                "description": "Wikipedia 日本語版から作った単語の 3-gram 言語モデル(補間した Modified Kneser-Ney)",
                "sources": [{
                    "id": "wikipedia-ja",
                    "name": "Wikipedia 日本語版(CirrusSearch のダンプ、content)",
                    "license": "CC-BY-SA-4.0",
                    "attribution": "Wikipedia 日本語版の執筆者(https://ja.wikipedia.org/)",
                }],
                "options": {
                    "min_count": min_count,
                    "min_bigram": min_bigram,
                    "min_trigram": min_trigram,
                },
            });
            let r =
                ngram_count::count_ngrams(&inputs, &work_dir, &output, meta.to_string(), options)?;
            println!("文                 {}", r.sentences);
            println!("語                 {}(<unk> {})", r.tokens, r.unk_tokens);
            println!("語彙               {}", r.vocab);
            println!("<unk> にした語     {} 種類", r.unk_types);
            println!("3-gram の種類      {}", r.distinct_trigrams);
            println!("割引(3-gram)      {:?}", r.trigram_discounts);
            println!("割引(2-gram)      {:?}", r.bigram_discounts);
            println!("割引(1-gram)      {:?}", r.unigram_discounts);
            println!("残した数(語彙・2-gram・3-gram の文脈・3-gram) {:?}", r.kept);
        }
        Command::CountConnections {
            inputs,
            base_connection,
            output,
            scale,
        } => {
            let base = Connection::open(&base_connection)
                .map_err(|e| format!("{} を開けません: {e}", base_connection.display()))?;
            let report = connection_count::count_connections(&inputs, &base, &output, scale)?;
            println!("学習レコード       {}", report.records);
            println!("連接の総数         {}", report.transitions);
            println!("連接の種類         {}", report.distinct_transitions);
            println!("出力               {}", output.display());
        }
        Command::MakeEval {
            inputs,
            out_dir,
            count,
        } => {
            let options = eval_set::Options {
                count,
                ..eval_set::Options::default()
            };
            let (dev, test) = eval_set::make_eval(&inputs, &out_dir, options)?;
            println!(
                "使える文 dev {dev}・test {test} から、それぞれ最大 {count} 文を選び、{} に書きました",
                out_dir.display()
            );
        }
        Command::MakeEvalOpen {
            inputs,
            out_dir,
            count,
            dictionaries,
        } => {
            let mut dicts = Vec::new();
            for path in &dictionaries {
                dicts.push(
                    kinamoci_dict::Dictionary::open(path)
                        .map_err(|e| format!("{} を開けません: {e}", path.display()))?,
                );
            }
            let options = eval_set::Options {
                count,
                ..eval_set::Options::default()
            };
            let report = eval_set::make_eval_open(&inputs, &dicts, &out_dir, options)?;
            let names = ["カタカナ", "漢字(表記が足りない)", "漢字(語が足りない)"];
            for (split, label) in ["dev", "test"].iter().enumerate() {
                for (i, name) in names.iter().enumerate() {
                    println!(
                        "{label:<4} {name:<20} 使える文 {:>8}、選んだ文 {:>5}",
                        report.eligible[split][i], report.selected[split][i]
                    );
                }
            }
            println!("{} に書きました", out_dir.display());
        }
    }
    Ok(())
}

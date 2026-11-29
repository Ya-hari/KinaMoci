//! Wikipedia の CirrusSearch のダンプ(`*-cirrussearch-content.json.gz`)から、文を取り出す。
//!
//! ダンプは gzip で圧縮した JSON Lines で、1記事が2行(`{"index":…}` の行と、記事の行)になっている。
//! 記事の行の `text` は、wikitext からテンプレートなどを除いたプレーンテキストで、段落は空白でつながっている。
//!
//! - ファイル全体は読み込まず、1行ずつ流し読みする(メモリが少ない VM でも動くように)
//! - 記事は標準の名前空間(0)だけを使う
//! - 文は「。」「！」「？」(とその直後の閉じかっこ)と、日本語の文字に接する空白で区切る

use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use flate2::read::MultiGzDecoder;
use serde::Deserialize;

/// 記事の行のうち、使う項目だけ。ほかの項目は serde が読み飛ばす。
#[derive(Deserialize)]
struct Page {
    page_id: Option<u64>,
    namespace: Option<i64>,
    text: Option<String>,
}

/// 文の取り出しの設定。
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// 文の文字の数の下限と上限
    pub min_chars: usize,
    pub max_chars: usize,
    /// 記事の ID がこの数で割り切れる記事を、評価用に取っておく(学習には使わない)
    pub held_out_modulo: u64,
    /// 出力を何個のファイルに分けるか(並べて処理するため)
    pub shards: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            min_chars: 6,
            max_chars: 150,
            held_out_modulo: 100,
            shards: 8,
        }
    }
}

/// 取り出しの結果の数。
#[derive(Debug, Default)]
pub struct Report {
    pub pages: usize,
    pub sentences: usize,
    pub held_out: usize,
    /// 長さが範囲の外の文
    pub too_short_or_long: usize,
    /// ひらがなを含まない文(英文・表の残りなど)
    pub no_hiragana: usize,
    /// 表やテンプレートの残りらしい文字({ } | = [ ])を含む文
    pub markup: usize,
}

fn is_terminator(c: char) -> bool {
    matches!(c, '。' | '！' | '？')
}

fn is_closing(c: char) -> bool {
    matches!(c, '」' | '』' | '）' | ')' | '】' | '〉' | '》')
}

/// 本文を文に区切る。
pub fn split_sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut sentences = Vec::new();
    let mut current = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            // 両側が日本語の文字(ASCII でない文字)の空白は、段落の区切りとして文を区切る。
            // 英語の単語の間や、英語と日本語の間の空白(「Trebuchet MS など」)は残す
            let prev = current.chars().next_back();
            let next = chars.get(i + 1).copied();
            let paragraph =
                prev.is_none_or(|p| !p.is_ascii()) && next.is_none_or(|n| !n.is_ascii());
            if paragraph {
                push_sentence(&mut sentences, &mut current);
            } else if !current.is_empty() && !current.ends_with(' ') {
                // 空白が続いても1つにする
                current.push(' ');
            }
            i += 1;
            continue;
        }
        current.push(c);
        if is_terminator(c) {
            // 「。」のあとに続く閉じかっこと、続けて並んだ「！？」も、同じ文に入れる
            while let Some(&next) = chars.get(i + 1) {
                if is_closing(next) || is_terminator(next) {
                    current.push(next);
                    i += 1;
                } else {
                    break;
                }
            }
            push_sentence(&mut sentences, &mut current);
        }
        i += 1;
    }
    push_sentence(&mut sentences, &mut current);
    sentences
}

/// 作りかけの文を、後ろの空白を除いて一覧に足す(空なら足さない)。
fn push_sentence(sentences: &mut Vec<String>, current: &mut String) {
    let sentence = current.trim_end();
    if !sentence.is_empty() {
        sentences.push(sentence.to_string());
    }
    current.clear();
}

/// 文を使うかどうか。使わないなら、その理由を `Report` に数える。
fn accept(sentence: &str, options: &Options, report: &mut Report) -> bool {
    let len = sentence.chars().count();
    if len < options.min_chars || len > options.max_chars {
        report.too_short_or_long += 1;
        return false;
    }
    if !sentence.chars().any(|c| matches!(c, 'ぁ'..='ゖ')) {
        report.no_hiragana += 1;
        return false;
    }
    if sentence
        .chars()
        .any(|c| matches!(c, '{' | '}' | '|' | '=' | '[' | ']' | '\t'))
    {
        report.markup += 1;
        return false;
    }
    true
}

/// ダンプから文を取り出し、`out_dir/sentences-NN.tsv` に書く。
///
/// 各行は `記事の ID<TAB>train か held<TAB>文`。文は、文の通し番号で `shards` 個のファイルに振り分ける。
pub fn extract(dump: &Path, out_dir: &Path, options: Options) -> Result<Report, Box<dyn Error>> {
    let file = File::open(dump).map_err(|e| format!("{} を開けません: {e}", dump.display()))?;
    // `MultiGzDecoder` は、gzip のかたまりがいくつつながっていても続けて読める
    let reader = BufReader::with_capacity(1 << 20, MultiGzDecoder::new(file));

    std::fs::create_dir_all(out_dir)?;
    let mut outputs = Vec::new();
    for i in 0..options.shards.max(1) {
        let path = out_dir.join(format!("sentences-{i:02}.tsv"));
        outputs.push(BufWriter::new(File::create(&path)?));
    }

    let mut report = Report::default();
    for line in reader.lines() {
        let line = line?;
        // `{"index":…}` の行は、`text` がないので読み飛ばされる
        let Ok(page) = serde_json::from_str::<Page>(&line) else {
            continue;
        };
        let (Some(id), Some(0), Some(text)) = (page.page_id, page.namespace, page.text) else {
            continue;
        };
        report.pages += 1;
        let split = if id % options.held_out_modulo == 0 {
            "held"
        } else {
            "train"
        };
        for sentence in split_sentences(&text) {
            if !accept(&sentence, &options, &mut report) {
                continue;
            }
            let shard = report.sentences % outputs.len();
            writeln!(outputs[shard], "{id}\t{split}\t{sentence}")?;
            report.sentences += 1;
            if split == "held" {
                report.held_out += 1;
            }
        }
        if report.pages % 100_000 == 0 {
            eprintln!("  {} 記事、{} 文", report.pages, report.sentences);
        }
    }
    for mut output in outputs {
        output.flush()?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_terminators_and_paragraphs() {
        let text = "言語は記号の体系である。 広義には「言葉」も含む。」と書いた。本当？ はい！！ Trebuchet MS などのフォント";
        assert_eq!(
            split_sentences(text),
            [
                "言語は記号の体系である。",
                "広義には「言葉」も含む。」",
                "と書いた。",
                "本当？",
                "はい！！",
                "Trebuchet MS などのフォント",
            ]
        );
    }

    #[test]
    fn spaces_between_japanese_split() {
        // 「。」がなくても、両側が日本語の文字の空白は段落の区切りとみなす
        assert_eq!(split_sentences("見出し 本文です"), ["見出し", "本文です"]);
        // 英語と日本語の間の空白は区切らない
        assert_eq!(split_sentences("GitHub にある"), ["GitHub にある"]);
        assert_eq!(split_sentences("  "), Vec::<String>::new());
    }

    #[test]
    fn filters_sentences() {
        let options = Options::default();
        let mut report = Report::default();
        assert!(accept("今日はいい天気です。", &options, &mut report));
        assert!(!accept("短い。", &options, &mut report));
        assert!(!accept("English only sentence.", &options, &mut report));
        assert!(!accept("名前 = 値 のような表の残り", &options, &mut report));
        assert_eq!(
            (report.too_short_or_long, report.no_hiragana, report.markup),
            (1, 1, 1)
        );
    }
}

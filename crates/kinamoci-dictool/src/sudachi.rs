//! SudachiDict の取り込み(名詞だけ)。
//!
//! 読むファイル(どれも `scripts/fetch/sudachi.sh` で取得する):
//! - `small_lex.csv`・`core_lex.csv` … 語の一覧(SudachiDict の core は small と core の2つを合わせたもの)。
//!   CSV の列は `見出し(トライ用), 左ID, 右ID, コスト, 見出し, 品詞1〜6, 読み(カタカナ), 正規化表記, …`
//!
//! Sudachi の品詞と連接 ID は Mozc と違う体系なので、そのままでは使えない。次のように取り込む。
//!
//! - **品詞:** 名詞のうち [`POS_MAP`] の 12 種類だけを、Mozc の品詞の ID に対応させる
//!   (数詞・助動詞語幹は取り込まない)
//! - **コスト:** Sudachi のコストは、同じ語の Mozc のコストとほとんど相関がない(相関係数は品詞ごとに −0.3〜0.2)。
//!   そのため、品詞ごとに「Mozc にもある語の、Mozc のコストの中央値」に [`Options::extra_cost`] を足した値にする
//! - **Mozc にある語:** 読みと表記が同じ語が基本の辞書にあれば、取り込まない(基本の辞書を優先する)
//! - **ラテン文字の語:** 「ぬる → null」「あるばいと → Arbeit」のように、カタカナ語の読みに綴りを当てた語が多い。
//!   表記がラテン文字だけの語は、略語(大文字と数字だけ。「IE」「RF」など)を除いて取り込まない。
//!   人名・地名は、ラテン文字を含む語(「ENDO」「AFRIKA」など、ローマ字書き)をすべて取り込まない

use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::path::Path;

use kinamoci_dict::{Connection, Dictionary, DictionaryBuilder, Entry, kana};

use crate::sources::{self, SourcesFile};

/// 出力するファイルの名前。
pub const DICTIONARY_FILE: &str = "sudachi.kmdic";

/// 読む語の一覧(この順に読む)。
pub const LEXICON_FILES: [&str; 2] = ["small_lex.csv", "core_lex.csv"];

/// Sudachi の品詞(品詞1〜4)と、Mozc の品詞の名前(`id.def`)の対応。
pub const POS_MAP: [(&str, &str); 12] = [
    ("名詞,普通名詞,一般,*", "名詞,一般,*,*,*,*,*"),
    ("名詞,普通名詞,サ変可能,*", "名詞,サ変接続,*,*,*,*,*"),
    ("名詞,普通名詞,形状詞可能,*", "名詞,形容動詞語幹,*,*,*,*,*"),
    ("名詞,普通名詞,サ変形状詞可能,*", "名詞,サ変接続,*,*,*,*,*"),
    ("名詞,普通名詞,副詞可能,*", "名詞,副詞可能,*,*,*,*,*"),
    // 「ドル」「パーセント」など。単独でも使うので、一般の名詞にする
    ("名詞,普通名詞,助数詞可能,*", "名詞,一般,*,*,*,*,*"),
    ("名詞,固有名詞,一般,*", "名詞,固有名詞,一般,*,*,*,*"),
    ("名詞,固有名詞,人名,一般", "名詞,固有名詞,人名,一般,*,*,*"),
    ("名詞,固有名詞,人名,姓", "名詞,固有名詞,人名,姓,*,*,*"),
    ("名詞,固有名詞,人名,名", "名詞,固有名詞,人名,名,*,*,*"),
    ("名詞,固有名詞,地名,一般", "名詞,固有名詞,地域,一般,*,*,*"),
    ("名詞,固有名詞,地名,国", "名詞,固有名詞,地域,国,*,*,*"),
];

/// 取り込みの設定。
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Sudachi にだけある語のコストに足す値。Mozc にない語はあまり使われない語が多いため
    pub extra_cost: i16,
}

impl Default for Options {
    fn default() -> Options {
        // 評価(data/eval)で 1000〜5000 を比べて決めた。1000 では、Sudachi にだけある珍しいサ変名詞
        // (「寄捨」「揮洒」など)が上に来て、「記者が汽車で帰社した」が10位から落ちた
        Options { extra_cost: 2000 }
    }
}

/// CSV の1行から取り出した語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SudachiEntry {
    /// 読み(ひらがな)
    pub reading: String,
    pub surface: String,
    /// [`POS_MAP`] の何番目の品詞か
    pub pos: usize,
}

/// 1行を取り込まなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// 名詞の 12 種類のどれでもない
    OtherPos,
    /// ラテン文字の語(略語を除く)か、ローマ字書きの人名・地名
    Latin,
    /// 表記が記号だけ
    Symbol,
    /// 読みに使えない文字がある、または読みがない
    Unencodable,
}

/// 取り込みの結果の数。
#[derive(Debug, Default)]
pub struct Report {
    pub read: usize,
    pub other_pos: usize,
    pub latin: usize,
    pub symbol: usize,
    pub unencodable: usize,
    /// 基本の辞書に、読みと表記が同じ語があったもの
    pub in_base: usize,
    /// Sudachi の中で、読み・表記・品詞が同じだったもの
    pub duplicates: usize,
    pub written: usize,
    /// 品詞ごとの (Sudachi の品詞, Mozc の品詞の ID, 決めたコスト, 書いた語の数)
    pub per_pos: Vec<(String, u16, i16, usize)>,
}

/// カタカナをひらがなにする(「ヴ」は「ゔ」、「ヵ」「ヶ」は「ゕ」「ゖ」)。ひらがなに当たる字がない文字はそのまま。
pub fn katakana_to_hiragana(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            // ァ(U+30A1)〜ヶ(U+30F6) は、ぁ(U+3041)〜ゖ(U+3096) から 0x60 だけ後ろにある
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 表記が略語か(ASCII の大文字・数字・`&` `-` `.` だけで、大文字を1つ以上含む)。
fn is_acronym(surface: &str) -> bool {
    surface.chars().any(|c| c.is_ascii_uppercase())
        && surface
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '&' | '-' | '.'))
}

/// 表記がラテン文字の語か(ASCII の英字を含み、かな・漢字を含まない)。
fn is_latin_word(surface: &str) -> bool {
    surface.chars().any(|c| c.is_ascii_alphabetic()) && surface.is_ascii()
}

/// CSV の1行を読む。取り込む語なら `Ok(entry)`、取り込まないなら `Err(理由)`。
pub fn parse_record(record: &csv::StringRecord) -> Result<SudachiEntry, Skip> {
    // 列が足りない行は、取り込まない品詞の扱いにする(Sudachi の CSV では起きない)
    let (Some(surface), Some(reading)) = (record.get(4), record.get(11)) else {
        return Err(Skip::OtherPos);
    };
    let pos_key = (5..9)
        .map(|i| record.get(i).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(",");
    let pos = POS_MAP
        .iter()
        .position(|(sudachi, _)| *sudachi == pos_key)
        .ok_or(Skip::OtherPos)?;

    let has_latin = surface.chars().any(|c| c.is_ascii_alphabetic());
    let is_name = pos_key.contains("人名") || pos_key.contains("地名");
    if (is_name && has_latin) || (is_latin_word(surface) && !is_acronym(surface)) {
        return Err(Skip::Latin);
    }
    // 文字(かな・漢字・英数字)を1つも含まない表記は記号
    if !surface.chars().any(char::is_alphanumeric) {
        return Err(Skip::Symbol);
    }
    let reading = katakana_to_hiragana(reading);
    if reading.is_empty() || kana::encode(&reading).is_err() {
        return Err(Skip::Unencodable);
    }
    Ok(SudachiEntry {
        reading,
        surface: surface.to_string(),
        pos,
    })
}

/// 数の並びの中央値(空なら None)。
fn median(values: &mut [i16]) -> Option<i16> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

/// SudachiDict を取り込み、`out_dir` に [`DICTIONARY_FILE`] を書く。
///
/// `base` は基本の辞書(Mozc から作ったもの)、`connection` は連接表。
/// 品詞の ID は連接表の品詞の名前から引き、品詞体系の ID も連接表に合わせる。
pub fn import(
    source_dir: &Path,
    sources: &SourcesFile,
    base: &Path,
    connection: &Path,
    out_dir: &Path,
    options: Options,
) -> Result<Report, Box<dyn Error>> {
    let connection = Connection::open(connection)
        .map_err(|e| format!("{} を開けません: {e}", connection.display()))?;
    let base =
        Dictionary::open(base).map_err(|e| format!("{} を開けません: {e}", base.display()))?;
    if base.pos_system_id() != connection.pos_system_id() {
        return Err("基本の辞書と連接表の品詞体系の ID が違います".into());
    }

    // Mozc の品詞の名前 → ID
    let mut ids = Vec::new();
    for (sudachi, mozc) in POS_MAP {
        let id = (0..connection.pos_name_count())
            .find(|&id| connection.pos_name(id as u16) == Some(mozc))
            .ok_or(format!(
                "連接表に品詞「{mozc}」がありません(Sudachi の「{sudachi}」に対応させる品詞)"
            ))?;
        ids.push(id as u16);
    }

    let mut report = Report::default();
    let mut entries = Vec::new();
    // 品詞ごとの、基本の辞書にもある語の Mozc のコスト(コストを決めるのに使う)
    let mut base_costs: Vec<Vec<i16>> = vec![Vec::new(); POS_MAP.len()];

    for file in LEXICON_FILES {
        let path = source_dir.join(file);
        // `has_headers(false)`: 1行目も語として読む。`flexible(true)`: 列の数が行ごとに違ってもよい
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_path(&path)
            .map_err(|e| {
                format!(
                    "{} を読めません({e})。先に scripts/fetch/sudachi.sh を実行してください",
                    path.display()
                )
            })?;
        // 1行ずつ読む(ファイル全体をメモリに読み込まない)
        for record in reader.records() {
            let record = record.map_err(|e| format!("{}: {e}", path.display()))?;
            report.read += 1;
            let entry = match parse_record(&record) {
                Ok(entry) => entry,
                Err(skip) => {
                    match skip {
                        Skip::OtherPos => report.other_pos += 1,
                        Skip::Latin => report.latin += 1,
                        Skip::Symbol => report.symbol += 1,
                        Skip::Unencodable => report.unencodable += 1,
                    }
                    continue;
                }
            };
            // 基本の辞書に同じ読み・表記の語があれば、そのコストを覚えて、取り込まない
            let in_base = base
                .lookup(&entry.reading)
                .iter()
                .filter(|e| e.surface == entry.surface)
                .map(|e| e.cost)
                .min();
            if let Some(cost) = in_base {
                base_costs[entry.pos].push(cost);
                report.in_base += 1;
                continue;
            }
            entries.push(entry);
        }
    }

    // 品詞ごとのコスト。基本の辞書と重なる語がない品詞は、全体の中央値にする
    let mut all: Vec<i16> = base_costs.iter().flatten().copied().collect();
    let overall = median(&mut all).unwrap_or(7000);
    let costs: Vec<i16> = base_costs
        .iter_mut()
        .map(|list| {
            median(list)
                .unwrap_or(overall)
                .saturating_add(options.extra_cost)
        })
        .collect();

    // 同じ読み・表記・品詞の語は1つにする(辞書の中の並びは DictionaryBuilder が決めるので、毎回同じになる)
    let mut seen = HashSet::new();
    let mut per_pos_count: BTreeMap<usize, usize> = BTreeMap::new();
    let source = sources.get("sudachi")?;
    let mut builder = DictionaryBuilder::new(connection.pos_system_id());
    builder.set_meta_json(sources::meta_json(
        "sudachi",
        "nouns",
        "SudachiDict(core)の名詞のうち、基本の辞書にない語",
        &[("sudachi", source, source_dir)],
    )?);
    for entry in &entries {
        if !seen.insert((&entry.reading, &entry.surface, entry.pos)) {
            report.duplicates += 1;
            continue;
        }
        let id = ids[entry.pos];
        builder.add(
            &entry.reading,
            Entry::new(&entry.surface, id, id, costs[entry.pos]),
        )?;
        *per_pos_count.entry(entry.pos).or_default() += 1;
    }
    report.written = builder.len();
    report.per_pos = POS_MAP
        .iter()
        .enumerate()
        .map(|(i, (sudachi, _))| {
            (
                sudachi.to_string(),
                ids[i],
                costs[i],
                per_pos_count.get(&i).copied().unwrap_or(0),
            )
        })
        .collect();

    std::fs::create_dir_all(out_dir)?;
    builder.write_to(&out_dir.join(DICTIONARY_FILE))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(line: &str) -> csv::StringRecord {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(line.as_bytes());
        reader.records().next().unwrap().unwrap()
    }

    fn parse(line: &str) -> Result<SudachiEntry, Skip> {
        parse_record(&record(line))
    }

    #[test]
    fn converts_katakana() {
        assert_eq!(katakana_to_hiragana("トウキョウ"), "とうきょう");
        assert_eq!(katakana_to_hiragana("ヴァイオリン"), "ゔぁいおりん");
        assert_eq!(katakana_to_hiragana("ケーキ・ヶ"), "けーき・ゖ");
    }

    #[test]
    fn parses_nouns() {
        let entry = parse(
            "黙食,5146,5146,8000,黙食,名詞,普通名詞,サ変可能,*,*,*,モクショク,黙食,*,A,*,*,*,*",
        )
        .unwrap();
        assert_eq!(entry.reading, "もくしょく");
        assert_eq!(entry.surface, "黙食");
        assert_eq!(POS_MAP[entry.pos].1, "名詞,サ変接続,*,*,*,*,*");
        // 引用符で囲んだ欄(中に , がある)も読める
        let entry = parse(
            "\"東京,大阪\",1,1,1,\"東京,大阪\",名詞,固有名詞,一般,*,*,*,トウキョウオオサカ,\"東京,大阪\",*,A,*,*,*,*",
        )
        .unwrap();
        assert_eq!(entry.surface, "東京,大阪");
        assert_eq!(entry.reading, "とうきょうおおさか");
    }

    #[test]
    fn skips_other_pos_and_latin() {
        // 動詞は取り込まない
        let verb = "走る,1,1,1,走る,動詞,一般,*,*,五段-ラ行,終止形-一般,ハシル,走る,*,A,*,*,*,*";
        assert_eq!(parse(verb), Err(Skip::OtherPos));
        // 数詞も取り込まない
        let number = "三,1,1,1,三,名詞,数詞,*,*,*,*,サン,三,*,A,*,*,*,*";
        assert_eq!(parse(number), Err(Skip::OtherPos));
        // カタカナ語の読みに綴りを当てた語
        let null = "null,1,1,1,null,名詞,普通名詞,一般,*,*,*,ヌル,null,*,A,*,*,*,*";
        assert_eq!(parse(null), Err(Skip::Latin));
        // 略語は取り込む
        let ie = "IE,1,1,1,IE,名詞,固有名詞,一般,*,*,*,アイイー,IE,*,A,*,*,*,*";
        assert_eq!(parse(ie).unwrap().reading, "あいいー");
        // ラテン文字とほかの文字が混ざった語は取り込む
        let e = "E型,1,1,1,E型,名詞,普通名詞,一般,*,*,*,イーガタ,E型,*,A,*,*,*,*";
        assert!(parse(e).is_ok());
        // ローマ字書きの人名は取り込まない(大文字だけでも)
        let endo = "ENDO,1,1,1,ENDO,名詞,固有名詞,人名,姓,*,*,エンドウ,ENDO,*,A,*,*,*,*";
        assert_eq!(parse(endo), Err(Skip::Latin));
    }

    #[test]
    fn skips_symbols_and_bad_readings() {
        let amp = "&,1,1,1,&,名詞,普通名詞,一般,*,*,*,アンド,&,*,A,*,*,*,*";
        assert_eq!(parse(amp), Err(Skip::Symbol));
        let empty = "木,1,1,1,木,名詞,普通名詞,一般,*,*,*,,木,*,A,*,*,*,*";
        assert_eq!(parse(empty), Err(Skip::Unencodable));
        // ひらがなに当たる字がないカタカナ(ヷ)
        let va = "ヷ,1,1,1,ヷ,名詞,普通名詞,一般,*,*,*,ヷ,ヷ,*,A,*,*,*,*";
        assert_eq!(parse(va), Err(Skip::Unencodable));
    }

    #[test]
    fn repository_pos_map_matches_mozc_names() {
        // 対応させる Mozc の品詞の名前は、どれも7つの欄からなる
        for (_, mozc) in POS_MAP {
            assert_eq!(mozc.split(',').count(), 7, "{mozc}");
        }
    }
}

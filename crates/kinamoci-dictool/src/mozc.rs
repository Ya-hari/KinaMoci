//! Mozc の辞書(`src/data/dictionary_oss`)の取り込み。
//!
//! 読むファイル(どれも `scripts/fetch/mozc.sh` で取得する):
//! - `id.def` … 文脈 ID と品詞の名前(`ID 名前`)
//! - `connection_single_column.txt` … 連接表。1行目が ID の数 N で、続く N×N 行が
//!   `[前の語の右文脈 ID][次の語の左文脈 ID]` の順のコスト
//! - `dictionary00.txt`〜`dictionary09.txt` … 語(`読み 左ID 右ID コスト 表記 [属性]`、タブ区切り)。
//!   6列目の属性は、いまは `SPELLING_CORRECTION`(読みが綴りの誤りの語)だけで、取り込まない
//! - `aux_dictionary.tsv` … 足す語。既存の語の ID とコストを借りる
//! - `dictionary_filter.tsv` … 取り除く語(読みと表記の正規表現)
//!
//! Mozc の連接表の向きは、実データで確かめた(動詞の連用形 →「ます」が、その逆より小さい)。

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;

use kinamoci_dict::{ConnectionBuilder, DictionaryBuilder, Entry, kana, pos_system_id};
use regex::Regex;

use crate::sources::{self, SourcesFile};

/// Mozc の辞書のファイルがある場所(取得したディレクトリからの相対パス)。
const DATA_DIR: &str = "src/data/dictionary_oss";

/// 出力するファイルの名前。
pub const DICTIONARY_FILE: &str = "base-mozc.kmdic";
pub const CONNECTION_FILE: &str = "mozc.kmcon";

/// Mozc の辞書の1語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MozcEntry {
    pub reading: String,
    pub left_id: u16,
    pub right_id: u16,
    pub cost: i16,
    pub surface: String,
    /// 6列目の属性(`SPELLING_CORRECTION` など)。なければ空
    pub attribute: String,
}

/// `id.def` を読む。戻り値の i 番目が ID i の品詞の名前。
pub fn parse_id_def(text: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let mut names = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        // `split_once(' ')` は最初の空白で2つに分ける。空白がなければ `None`
        let Some((id, name)) = line.split_once(' ') else {
            return Err(format!("id.def の {} 行目の形式が違います", index + 1).into());
        };
        if id.parse::<usize>().ok() != Some(names.len()) {
            return Err(format!(
                "id.def の {} 行目: ID が 0 から順に並んでいません",
                index + 1
            )
            .into());
        }
        names.push(name.to_string());
    }
    Ok(names)
}

/// `connection_single_column.txt` を読む。`size` は ID の数(`id.def` の行数)。
pub fn parse_connection(text: &str, size: usize) -> Result<Vec<i16>, Box<dyn Error>> {
    let mut lines = text.lines();
    let first = lines.next().ok_or("連接表が空です")?;
    if first.trim().parse::<usize>().ok() != Some(size) {
        return Err(format!("連接表の1行目「{first}」が ID の数 {size} と合いません").into());
    }
    let mut costs = Vec::with_capacity(size * size);
    for (index, line) in lines.enumerate() {
        let cost = line.trim().parse::<i16>().map_err(|_| {
            format!(
                "連接表の {} 行目「{line}」が i16 の数値ではありません",
                index + 2
            )
        })?;
        costs.push(cost);
    }
    if costs.len() != size * size {
        return Err(format!(
            "連接表のコストの数が {} です({size}×{size} = {} 個必要です)",
            costs.len(),
            size * size
        )
        .into());
    }
    Ok(costs)
}

/// 語の TSV(`読み 左ID 右ID コスト 表記 [属性]`)を読む。`#` で始まる行と空行は飛ばす。
/// `pos_count` を渡すと、ID がその範囲に収まっているかも確かめる。
pub fn parse_dictionary(
    text: &str,
    file_name: &str,
    pos_count: Option<usize>,
) -> Result<Vec<MozcEntry>, Box<dyn Error>> {
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let err = |message: &str| -> Box<dyn Error> {
            format!("{file_name} の {} 行目: {message}", index + 1).into()
        };
        let fields: Vec<&str> = line.split('\t').collect();
        // 5列か6列。6列目(属性)はあってもなくてもよい
        let (reading, left, right, cost, surface, attribute) = match fields.as_slice() {
            [r, l, ri, c, s] => (*r, *l, *ri, *c, *s, ""),
            [r, l, ri, c, s, a] => (*r, *l, *ri, *c, *s, *a),
            _ => {
                return Err(err(
                    "列は5つか6つ(読み・左ID・右ID・コスト・表記・属性)にしてください",
                ));
            }
        };
        let left_id = left
            .parse::<u16>()
            .map_err(|_| err("左ID が数値ではありません"))?;
        let right_id = right
            .parse::<u16>()
            .map_err(|_| err("右ID が数値ではありません"))?;
        let cost = cost
            .parse::<i16>()
            .map_err(|_| err("コストが i16 の数値ではありません"))?;
        // `if let Some(n) = pos_count` で、pos_count が渡されたときだけ確かめる
        if let Some(count) = pos_count {
            if left_id as usize >= count || right_id as usize >= count {
                return Err(err("ID が id.def の範囲の外です"));
            }
        }
        entries.push(MozcEntry {
            reading: reading.to_string(),
            left_id,
            right_id,
            cost,
            surface: surface.to_string(),
            attribute: attribute.to_string(),
        });
    }
    Ok(entries)
}

/// `dictionary_filter.tsv` の規則。読みと表記の両方が一致した語を取り除く。
pub struct Filter {
    rules: Vec<(Regex, Regex)>,
}

impl Filter {
    pub fn parse(text: &str) -> Result<Filter, Box<dyn Error>> {
        let mut rules = Vec::new();
        for (index, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('\t') else {
                return Err(format!(
                    "dictionary_filter.tsv の {} 行目の形式が違います",
                    index + 1
                )
                .into());
            };
            // Mozc と同じく、読み・表記の全体に一致したときだけ当てはまるようにする(^ と $ で囲む)
            let key = Regex::new(&format!("^(?:{key})$"))?;
            let value = Regex::new(&format!("^(?:{value})$"))?;
            rules.push((key, value));
        }
        Ok(Filter { rules })
    }

    pub fn matches(&self, entry: &MozcEntry) -> bool {
        self.rules
            .iter()
            .any(|(key, value)| key.is_match(&entry.reading) && value.is_match(&entry.surface))
    }
}

/// `aux_dictionary.tsv` の語を足す。足せた数と、元の語が見つからなかった行を返す。
///
/// 各行は `読み 表記 元の読み 元の表記 コストの差`。元の語の ID を借り、コストに差を足した語を作る。
pub fn apply_aux(
    entries: &mut Vec<MozcEntry>,
    text: &str,
) -> Result<(usize, Vec<String>), Box<dyn Error>> {
    let mut added = Vec::new();
    let mut missing = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [key, value, base_key, base_value, offset] = fields.as_slice() else {
            return Err(format!("aux_dictionary.tsv の {} 行目の形式が違います", index + 1).into());
        };
        let offset: i16 = offset.parse().map_err(|_| {
            format!(
                "aux_dictionary.tsv の {} 行目: コストの差が数値ではありません",
                index + 1
            )
        })?;

        let before = added.len();
        for base in entries.iter() {
            if base.reading == *base_key && base.surface == *base_value {
                added.push(MozcEntry {
                    reading: key.to_string(),
                    surface: value.to_string(),
                    left_id: base.left_id,
                    right_id: base.right_id,
                    // `saturating_add` は、i16 の範囲を超えたら最大値・最小値で止める
                    cost: base.cost.saturating_add(offset),
                    attribute: String::new(),
                });
            }
        }
        if added.len() == before {
            missing.push(format!("{base_key}/{base_value}"));
        }
    }
    let count = added.len();
    entries.extend(added);
    Ok((count, missing))
}

/// 取り込みの結果。
#[derive(Debug, Default)]
pub struct Report {
    /// 辞書ファイルから読んだ語の数
    pub read: usize,
    /// aux で足した語の数と、元の語が見つからなかった行
    pub aux_added: usize,
    pub aux_missing: Vec<String>,
    /// 属性(`SPELLING_CORRECTION` など)が付いていて取り込まなかった語の数
    pub with_attribute: usize,
    /// filter で取り除いた語の数
    pub filtered: usize,
    /// (読み, 表記, 左ID, 右ID) が同じ語をまとめて減った数
    pub duplicates: usize,
    /// 読みに使えない文字があって飛ばした語の数と、その例
    pub unencodable: usize,
    pub unencodable_examples: Vec<String>,
    /// 辞書に書いた語の数
    pub written: usize,
    pub pos_count: usize,
    pub pos_system_id: u64,
}

/// 読んだ語を filter・重複の除去・読みの検査にかけ、辞書に入れる語を返す。
pub fn clean(entries: Vec<MozcEntry>, filter: &Filter, report: &mut Report) -> Vec<MozcEntry> {
    // (読み, 表記, 左ID, 右ID) → 一番小さいコスト。
    // 最初に出てきた順を保つため、番号の Vec と HashMap を組み合わせる
    let mut kept: Vec<MozcEntry> = Vec::new();
    let mut index: HashMap<(String, String, u16, u16), usize> = HashMap::new();

    for entry in entries {
        if !entry.attribute.is_empty() {
            report.with_attribute += 1;
            continue;
        }
        if filter.matches(&entry) {
            report.filtered += 1;
            continue;
        }
        if let Err(c) = kana::encode(&entry.reading) {
            report.unencodable += 1;
            if report.unencodable_examples.len() < 10 {
                report
                    .unencodable_examples
                    .push(format!("{}/{}(「{c}」)", entry.reading, entry.surface));
            }
            continue;
        }
        let key = (
            entry.reading.clone(),
            entry.surface.clone(),
            entry.left_id,
            entry.right_id,
        );
        // `entry` API: キーがあれば `Occupied`、なければ `Vacant` が返る。パターンマッチで場合分けする
        match index.entry(key) {
            std::collections::hash_map::Entry::Occupied(slot) => {
                report.duplicates += 1;
                let existing = &mut kept[*slot.get()];
                existing.cost = existing.cost.min(entry.cost);
            }
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(kept.len());
                kept.push(entry);
            }
        }
    }
    kept
}

/// 取得した Mozc の辞書(`source_dir`)から、`out_dir` に辞書と連接表を作る。
pub fn import(
    source_dir: &Path,
    sources: &SourcesFile,
    out_dir: &Path,
) -> Result<Report, Box<dyn Error>> {
    let data = source_dir.join(DATA_DIR);
    let read = |name: &str| -> Result<String, Box<dyn Error>> {
        let path = data.join(name);
        std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "{} を読めません({e})。先に scripts/fetch/mozc.sh を実行してください",
                path.display()
            )
            .into()
        })
    };

    let mut report = Report::default();
    let pos_names = parse_id_def(&read("id.def")?)?;
    let pos_count = pos_names.len();
    let costs = parse_connection(&read("connection_single_column.txt")?, pos_count)?;
    let system_id = pos_system_id(&pos_names);
    report.pos_count = pos_count;
    report.pos_system_id = system_id;

    let mut entries = Vec::new();
    for i in 0..10 {
        let name = format!("dictionary0{i}.txt");
        entries.extend(parse_dictionary(&read(&name)?, &name, Some(pos_count))?);
    }
    report.read = entries.len();

    let (aux_added, aux_missing) = apply_aux(&mut entries, &read("aux_dictionary.tsv")?)?;
    report.aux_added = aux_added;
    report.aux_missing = aux_missing;

    let filter = Filter::parse(&read("dictionary_filter.tsv")?)?;
    let entries = clean(entries, &filter, &mut report);

    let source = sources.get("mozc")?;
    let source_list = [("mozc", source, source_dir)];
    std::fs::create_dir_all(out_dir)?;

    // 辞書。出典は mozc の1つだけなので、どの語も出典の番号は 0
    let mut builder = DictionaryBuilder::new(system_id);
    builder.set_meta_json(sources::meta_json(
        "base-mozc",
        "base",
        "Mozc の辞書(dictionary_oss)から作った基本の辞書",
        &source_list,
    )?);
    for entry in &entries {
        builder.add(
            &entry.reading,
            Entry::new(&entry.surface, entry.left_id, entry.right_id, entry.cost),
        )?;
    }
    report.written = builder.len();
    builder.write_to(&out_dir.join(DICTIONARY_FILE))?;

    // 連接表
    let mut connection = ConnectionBuilder::new(pos_count, pos_count, system_id);
    for (i, &cost) in costs.iter().enumerate() {
        connection.set(i / pos_count, i % pos_count, cost)?;
    }
    connection.set_pos_names(pos_names);
    connection.set_meta_json(sources::meta_json(
        "mozc",
        "connection",
        "Mozc の連接表",
        &source_list,
    )?);
    connection.write_to(&out_dir.join(CONNECTION_FILE))?;

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(reading: &str, surface: &str, id: u16, cost: i16) -> MozcEntry {
        MozcEntry {
            reading: reading.to_string(),
            left_id: id,
            right_id: id,
            cost,
            surface: surface.to_string(),
            attribute: String::new(),
        }
    }

    #[test]
    fn parses_id_def_and_connection() {
        let names = parse_id_def("0 BOS/EOS,*,*\n1 名詞,一般,*\n2 助詞,格助詞,*\n").unwrap();
        assert_eq!(names, vec!["BOS/EOS,*,*", "名詞,一般,*", "助詞,格助詞,*"]);
        assert!(parse_id_def("0 a\n2 b\n").is_err());

        let costs = parse_connection("2\n0\n10\n-5\n7\n", 2).unwrap();
        assert_eq!(costs, vec![0, 10, -5, 7]);
        assert!(parse_connection("3\n0\n", 2).is_err()); // 1行目が合わない
        assert!(parse_connection("2\n0\n1\n2\n", 2).is_err()); // 数が足りない
        assert!(parse_connection("1\n40000\n", 1).is_err()); // i16 に収まらない
    }

    #[test]
    fn parses_dictionary_lines() {
        let text = "きょう\t1\t1\t3000\t今日\n\nは\t2\t2\t100\tは\n";
        let entries = parse_dictionary(text, "test", Some(3)).unwrap();
        assert_eq!(
            entries,
            vec![entry("きょう", "今日", 1, 3000), entry("は", "は", 2, 100)]
        );
        assert!(parse_dictionary("き\t1\t1\t1\n", "test", None).is_err()); // 列が足りない
        assert!(parse_dictionary("き\t5\t1\t1\t木\n", "test", Some(3)).is_err()); // ID が範囲外
        let line = "あばんしあ\t1\t1\t9281\tアヴァンシア\tSPELLING_CORRECTION\n";
        assert_eq!(
            parse_dictionary(line, "test", None).unwrap()[0].attribute,
            "SPELLING_CORRECTION"
        );
    }

    #[test]
    fn aux_borrows_ids_and_cost() {
        let mut entries = vec![entry("かぴばら", "カピバラ", 7, 5000)];
        let (added, missing) = apply_aux(
            &mut entries,
            "# key\tvalue\tbase_key\tbase_value\tcost_offset\nあるぱか\tアルパカ\tかぴばら\tカピバラ\t-1\nない\t無い\tなし\tなし\t0\n",
        )
        .unwrap();
        assert_eq!(added, 1);
        assert_eq!(missing, vec!["なし/なし"]);
        assert_eq!(entries[1], entry("あるぱか", "アルパカ", 7, 4999));
    }

    #[test]
    fn clean_filters_dedupes_and_skips() {
        let filter =
            Filter::parse("# key\tvalue\nおみ\tお見\nみいだ[さ-そ].*\t見い出[さ-そ].*\n").unwrap();
        let entries = vec![
            entry("おみ", "お見", 1, 100),                 // filter で消える
            entry("おみ", "お見え", 1, 100),               // 表記の全体が一致しないので残る
            entry("みいださない", "見い出さない", 1, 100), // 正規表現で消える
            entry("きょう", "今日", 1, 3000),
            entry("きょう", "今日", 1, 2500), // 重複。小さいコストが残る
            entry("きょう", "今日", 2, 2000), // ID が違うので別の語
            entry("ヴぁ", "ヴァ", 1, 100),    // 読みにカタカナがあるので飛ばす
            // `..entry(...)` は「残りのフィールドは entry(...) の値を使う」という書き方
            MozcEntry {
                attribute: "SPELLING_CORRECTION".to_string(),
                ..entry("あばんしあ", "アヴァンシア", 1, 9000) // 属性つきは取り込まない
            },
        ];
        let mut report = Report::default();
        let kept = clean(entries, &filter, &mut report);
        assert_eq!(
            kept,
            vec![
                entry("おみ", "お見え", 1, 100),
                entry("きょう", "今日", 1, 2500),
                entry("きょう", "今日", 2, 2000),
            ]
        );
        assert_eq!(report.filtered, 2);
        assert_eq!(report.duplicates, 1);
        assert_eq!(report.unencodable, 1);
        assert_eq!(report.with_attribute, 1);
    }
}

//! 辞書パックの共通の作り方(`build-pack`)。
//!
//! 辞書パックは、元データごとに別のファイルにする(ライセンスが違うため)。元データから、次の形の TSV を作る
//! 変換のところだけが、パックごとに違う。そのあとの、基本の辞書にある語の除外・コストの底上げ・META(ライセンス)・
//! 書き出しは、ここで共通にする(手順は `docs/packs.md`)。
//!
//! ```text
//! # 読み(ひらがな) <TAB> 左ID <TAB> 右ID <TAB> コスト <TAB> 表記 [<TAB> 出典の ID]
//! ぎっとはぶ  1843  1843  7000  GitHub
//! ```
//!
//! 列の並びは、Mozc の辞書と同じ。6 列目の「出典の ID」は、出典を 2 つ以上指定したときの、その語の出典
//! (省略すると、最初の出典)。`#` で始まる行と、空の行は読み飛ばす。

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;

use kinamoci_dict::{Dictionary, DictionaryBuilder, Entry, kana};

/// TSV の 1 行から取り出した語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackEntry {
    pub reading: String,
    pub surface: String,
    pub left_id: u16,
    pub right_id: u16,
    pub cost: i16,
    /// 出典の ID(`sources.toml` の ID)。省略されていれば `None`
    pub source: Option<String>,
}

/// 作り方の設定。
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// すべての語のコストに足す値(出にくくする量)。パックの語が、普通の語より上に出て変換を壊さないよう、パックごとに決める
    pub extra_cost: i16,
}

/// 作った結果の数え上げ。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// TSV から読んだ語の数
    pub read: usize,
    /// 読みに使えない文字があって、取り込まなかった語
    pub unencodable: usize,
    /// 基本の辞書に、読みと表記が同じ語があって、取り込まなかった語
    pub in_base: usize,
    /// パックの中で、読みと表記が重なった語(コストの小さいほうを残した)
    pub duplicates: usize,
    /// 書いた語
    pub written: usize,
}

/// TSV を読む。`origin` は、エラーの表示に使うファイル名。
pub fn parse_tsv(text: &str, origin: &str) -> Result<Vec<PackEntry>, Box<dyn Error>> {
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let err = |message: &str| format!("{origin}:{}: {message}", index + 1);
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 5 {
            return Err(
                err("列が足りません(読み・左ID・右ID・コスト・表記の 5 列が要ります)").into(),
            );
        }
        let left_id = fields[1]
            .parse::<u16>()
            .map_err(|_| err("左 ID が数値ではありません"))?;
        let right_id = fields[2]
            .parse::<u16>()
            .map_err(|_| err("右 ID が数値ではありません"))?;
        let cost = fields[3]
            .parse::<i16>()
            .map_err(|_| err("コストが i16 の数値ではありません"))?;
        if fields[0].is_empty() || fields[4].is_empty() {
            return Err(err("読みか表記が空です").into());
        }
        entries.push(PackEntry {
            reading: fields[0].to_string(),
            surface: fields[4].to_string(),
            left_id,
            right_id,
            cost,
            source: fields
                .get(5)
                .filter(|s| !s.is_empty())
                .map(|s| (*s).to_string()),
        });
    }
    Ok(entries)
}

/// 基本の辞書のどれかに、読みと表記が同じ語があるか。
fn in_base(base: &[Dictionary], reading: &str, surface: &str) -> bool {
    base.iter()
        .any(|dict| dict.lookup(reading).iter().any(|e| e.surface == surface))
}

/// 語から辞書を作って、書き出す。
///
/// - `base` にある (読み, 表記) の語は、取り込まない(基本の辞書を優先する)
/// - 読みに使えない文字がある語は、取り込まずに数える
/// - パックの中で重なった語は、コストの小さいほうを残す
/// - `source_ids` の並びの何番目かが、エントリの出典の番号になる(META の `sources` の並びと同じ)
pub fn build(
    entries: &[PackEntry],
    base: &[Dictionary],
    pos_system_id: u64,
    meta_json: String,
    source_ids: &[&str],
    options: Options,
    output: &Path,
) -> Result<Report, Box<dyn Error>> {
    let source_index: HashMap<&str, u8> = source_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i as u8))
        .collect();

    let mut report = Report {
        read: entries.len(),
        ..Report::default()
    };
    // (読み, 表記) → 残す語。重なったらコストの小さいほうを残す
    let mut kept: HashMap<(String, String), (Entry, i32)> = HashMap::new();
    for entry in entries {
        if kana::encode(&entry.reading).is_err() {
            report.unencodable += 1;
            continue;
        }
        let key = (entry.reading.clone(), entry.surface.clone());
        if in_base(base, &entry.reading, &entry.surface) {
            report.in_base += 1;
            continue;
        }
        let source = match &entry.source {
            Some(id) => *source_index
                .get(id.as_str())
                .ok_or_else(|| format!("出典「{id}」が、--source に指定されていません"))?,
            None => 0,
        };
        let cost = (i32::from(entry.cost) + i32::from(options.extra_cost))
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        let mut item = Entry::new(&entry.surface, entry.left_id, entry.right_id, cost as i16);
        item.source = source;
        match kept.get(&key) {
            Some((_, old_cost)) if *old_cost <= cost => report.duplicates += 1,
            Some(_) => {
                report.duplicates += 1;
                kept.insert(key, (item, cost));
            }
            None => {
                kept.insert(key, (item, cost));
            }
        }
    }

    // 出力の順番を、毎回同じにする(同じ入力から、同じファイルができるように)
    let mut sorted: Vec<((String, String), (Entry, i32))> = kept.into_iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));

    let mut builder = DictionaryBuilder::new(pos_system_id);
    builder.set_meta_json(meta_json);
    for ((reading, _), (entry, _)) in sorted {
        builder.add(&reading, entry)?;
    }
    report.written = builder.len();
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.write_to(output)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-pack-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(reading: &str, surface: &str, cost: i16) -> PackEntry {
        PackEntry {
            reading: reading.into(),
            surface: surface.into(),
            left_id: 10,
            right_id: 10,
            cost,
            source: None,
        }
    }

    #[test]
    fn tsv_is_parsed_with_comments_and_the_optional_source_column() {
        let text = "# コメント\n\nきょう\t1\t2\t3000\t今日\nあす\t1\t2\t-5\t明日\tother\r\n";
        let entries = parse_tsv(text, "x.tsv").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], entry_with(1, 2, "きょう", "今日", 3000, None));
        assert_eq!(entries[1].cost, -5);
        assert_eq!(entries[1].source.as_deref(), Some("other"));
    }

    fn entry_with(
        l: u16,
        r: u16,
        reading: &str,
        surface: &str,
        cost: i16,
        source: Option<&str>,
    ) -> PackEntry {
        PackEntry {
            reading: reading.into(),
            surface: surface.into(),
            left_id: l,
            right_id: r,
            cost,
            source: source.map(str::to_string),
        }
    }

    #[test]
    fn bad_lines_report_the_line_number() {
        let e = parse_tsv("きょう\t1\t2\n", "x.tsv")
            .unwrap_err()
            .to_string();
        assert!(e.contains("x.tsv:1") && e.contains("列が足りません"), "{e}");
        let e = parse_tsv("ok\t1\t2\t3\ta\nきょう\tx\t2\t3\t今日\n", "x.tsv")
            .unwrap_err()
            .to_string();
        assert!(e.contains("x.tsv:2") && e.contains("左 ID"), "{e}");
    }

    fn base_dictionary(dir: &Path) -> Dictionary {
        let mut builder = DictionaryBuilder::new(7);
        builder
            .add("きょう", Entry::new("今日", 10, 10, 3000))
            .unwrap();
        builder
            .add("きょう", Entry::new("京", 10, 10, 6000))
            .unwrap();
        let path = dir.join("base.kmdic");
        builder.write_to(&path).unwrap();
        Dictionary::open(&path).unwrap()
    }

    #[test]
    fn existing_words_are_skipped_costs_are_raised_and_duplicates_are_merged() {
        let dir = temp_dir("build");
        let base = base_dictionary(&dir);
        let entries = vec![
            entry("きょう", "今日", 100), // 基本の辞書にある → 取り込まない
            entry("きょう", "凶", 4000),
            entry("きょう", "凶", 3500), // 重なる → 小さいほうを残す
            entry("ＡＢＣ", "全角", 1),  // 読みに使えない文字
            entry("ぎっとはぶ", "GitHub", 7000),
        ];
        let output = dir.join("pack.kmdic");
        let report = build(
            &entries,
            std::slice::from_ref(&base),
            7,
            r#"{"name":"t"}"#.to_string(),
            &["src"],
            Options { extra_cost: 1000 },
            &output,
        )
        .unwrap();
        assert_eq!(
            report,
            Report {
                read: 5,
                unencodable: 1,
                in_base: 1,
                duplicates: 1,
                written: 2
            }
        );
        let pack = Dictionary::open(&output).unwrap();
        assert_eq!(pack.pos_system_id(), 7);
        let hit = pack.lookup("きょう");
        assert_eq!(hit.len(), 1);
        assert_eq!((hit[0].surface, hit[0].cost), ("凶", 4500));
        assert_eq!(pack.lookup("ぎっとはぶ")[0].cost, 8000);
        // 基本の辞書の語は、パックには入らない
        assert!(pack.lookup("きょう").iter().all(|e| e.surface != "今日"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_input_gives_the_same_file() {
        let dir = temp_dir("deterministic");
        let entries: Vec<PackEntry> = (0..50)
            .map(|i| entry("あ", &format!("語{i}"), i as i16))
            .collect();
        let build_to = |name: &str| {
            let output = dir.join(name);
            build(
                &entries,
                &[],
                0,
                "{}".into(),
                &["s"],
                Options::default(),
                &output,
            )
            .unwrap();
            std::fs::read(&output).unwrap()
        };
        assert_eq!(build_to("a.kmdic"), build_to("b.kmdic"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_source_ids_are_errors_and_costs_do_not_overflow() {
        let dir = temp_dir("source");
        let mut e = entry("あ", "亜", i16::MAX);
        e.source = Some("nope".into());
        let r = build(
            &[e],
            &[],
            0,
            "{}".into(),
            &["s"],
            Options::default(),
            &dir.join("x.kmdic"),
        );
        assert!(r.unwrap_err().to_string().contains("nope"));
        let e = entry("あ", "亜", i16::MAX);
        build(
            &[e],
            &[],
            0,
            "{}".into(),
            &["s"],
            Options { extra_cost: 1000 },
            &dir.join("y.kmdic"),
        )
        .unwrap();
        let pack = Dictionary::open(&dir.join("y.kmdic")).unwrap();
        assert_eq!(pack.lookup("あ")[0].cost, i16::MAX);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

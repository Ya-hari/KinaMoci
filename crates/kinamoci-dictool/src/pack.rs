//! 辞書パックの共通の作り方(`build-pack`)。
//!
//! 辞書パックは、元データごとに別のファイルにする(ライセンスが違うため)。元データから、次の形の TSV を作る
//! 変換のところだけが、パックごとに違う。そのあとの、基本の辞書にある語の除外・コストの底上げ・META(ライセンス)・
//! 書き出しは、ここで共通にする(手順は `docs/dev/packs.md`)。
//!
//! ```text
//! # 読み(ひらがな) <TAB> 左ID <TAB> 右ID <TAB> コスト <TAB> 表記 [<TAB> 出典の ID]
//! ぎっとはぶ  1843  1843  7000  GitHub
//! ```
//!
//! 手で書くパック(オタクパック)は、読みと表記だけの表から作る([`parse_words`])。
//!
//! 列の並びは、Mozc の辞書と同じ。6 列目の「出典の ID」は、出典を 2 つ以上指定したときの、その語の出典
//! (省略すると、最初の出典)。`#` で始まる行と、空の行は読み飛ばす。

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;

use kinamoci_core::imported::{Cost, MAX_READING_CHARS, MAX_SURFACE_CHARS};
use kinamoci_core::ranked::RankedWord;
use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary, DictionaryBuilder, Entry, kana};

/// パックの版の一覧(`data/packs/versions.toml`)から、`name` の版を読む。書かれていなければ `None`。
pub fn version_of(versions: &Path, name: &str) -> Result<Option<u32>, Box<dyn Error>> {
    let text = std::fs::read_to_string(versions)
        .map_err(|e| format!("{} を読めません: {e}", versions.display()))?;
    let versions: HashMap<String, std::num::NonZeroU32> =
        toml::from_str(&text).map_err(|e| format!("{}: {e}", versions.display()))?;
    Ok(versions.get(name).map(|v| v.get()))
}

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
    /// 書いた語を、入力と同じ TSV の形にしたもの(コストは、底上げする前の値)。基本の辞書にない語だけの、小さな TSV を、リポジトリに入れるために使う
    pub written_tsv: String,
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

/// 手で書いた表の、種類の印と、Mozc の品詞の名前の頭。省略すると、最初のもの。
const WORD_KINDS: [(&str, &str); 4] = [
    ("名詞", "名詞,一般,"),
    ("人名", "名詞,固有名詞,人名,一般"),
    ("地名", "名詞,固有名詞,地域,一般"),
    ("組織", "名詞,固有名詞,組織"),
];

/// 手で書いた表から読んだもの。
#[derive(Debug, Default)]
pub struct Words {
    /// 普通に引く語
    pub entries: Vec<PackEntry>,
    /// 順位を決めた語(META に入れる)。変換の順位を決めた語は、`entries` には入らない
    pub ranked: Vec<RankedWord>,
}

/// 手で書いた表(`読み<TAB>表記[<TAB>印]`)を読む。品詞の ID とコストは、ここで決める。
///
/// 印は、種類([`WORD_KINDS`])と、順位(`予測1`〜`予測3`、`変換1`〜`変換9`)と、
/// 出し始める所(`から:読みの頭`)を、空白で区切って並べたもの。
/// コストは、利用者が取り込んだ辞書の語と同じ(読みの長さだけで決まる)。
/// 書き間違いは飛ばさずに、行の番号を付けて、まとめてエラーにする。
pub fn parse_words(
    text: &str,
    origin: &str,
    connection: &Connection,
) -> Result<Words, Box<dyn Error>> {
    let mut words = Words::default();
    let mut seen: HashMap<String, Vec<RankedWord>> = HashMap::new();
    let mut errors = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_word(line, &seen, connection) {
            Ok((word, entry)) => {
                if word.convert.is_none() {
                    words.entries.push(entry);
                }
                if word.convert.is_some() || word.predict.is_some() {
                    words.ranked.push(word.clone());
                }
                seen.entry(word.reading.clone()).or_default().push(word);
            }
            Err(message) => errors.push(format!("{origin}:{}: {message}", index + 1)),
        }
    }
    if errors.is_empty() {
        Ok(words)
    } else {
        Err(errors.join("\n").into())
    }
}

/// 1 行を読む。`seen` は、前の行までの語(読みごと)。
fn parse_word(
    line: &str,
    seen: &HashMap<String, Vec<RankedWord>>,
    connection: &Connection,
) -> Result<(RankedWord, PackEntry), String> {
    let fields: Vec<&str> = line.split('\t').collect();
    let (reading, surface, marks) = match fields[..] {
        [reading, surface] => (reading, surface, ""),
        [reading, surface, marks] if !marks.is_empty() => (reading, surface, marks),
        _ => return Err("「読み<Tab>表記」か「読み<Tab>表記<Tab>印」の形にしてください".into()),
    };
    if reading.is_empty() || surface.is_empty() || fields.iter().any(|f| f.trim() != *f) {
        return Err("空の列か、列の前後に余分な空白があります".into());
    }
    if let Some(c) = reading
        .chars()
        .find(|c| !matches!(c, 'ぁ'..='ゖ' | 'ー') || kana::code_of(*c).is_none())
    {
        return Err(format!(
            "読みに使えない文字があります: 「{c}」(ひらがなと「ー」だけ)"
        ));
    }
    let chars = reading.chars().count();
    if chars > MAX_READING_CHARS || surface.chars().count() > MAX_SURFACE_CHARS {
        return Err(format!(
            "長すぎます(読みは {MAX_READING_CHARS} 文字、表記は {MAX_SURFACE_CHARS} 文字まで)"
        ));
    }
    let (mut kind, mut predict, mut convert, mut from) = (None, None, None, None);
    for mark in marks.split_whitespace() {
        let twice = if let Some(found) = WORD_KINDS.iter().find(|(name, _)| *name == mark) {
            kind.replace(found).is_some()
        } else if let Some(rank) = rank(mark, "予測", 3) {
            predict.replace(rank).is_some()
        } else if let Some(rank) = rank(mark, "変換", 9) {
            convert.replace(rank).is_some()
        } else if let Some(head) = mark.strip_prefix("から:") {
            if head.is_empty() || head == reading || !reading.starts_with(head) {
                return Err(format!("「{mark}」は、読みの頭の部分にしてください"));
            }
            from.replace(head).is_some()
        } else {
            let names = WORD_KINDS.map(|(name, _)| name).join("・");
            return Err(format!(
                "知らない印です: 「{mark}」({names}・予測1〜予測3・変換1〜変換9・から:読みの頭 のどれか)"
            ));
        };
        if twice {
            return Err(format!("同じ種類の印が 2 つあります: 「{mark}」"));
        }
    }
    if (predict.is_some() || convert.is_some()) && chars < 2 {
        return Err("順位を決める語の読みは、2 文字以上にしてください".into());
    }
    if from.is_some() && (convert == Some(1) || (predict.is_none() && convert.is_none())) {
        return Err("「から:」は、予測か、変換2〜変換9 の印と一緒に使います".into());
    }
    let same = seen.get(reading).map_or(&[][..], Vec::as_slice);
    if same.iter().any(|w| w.surface == surface) {
        return Err(format!("同じ語が、前の行にもあります: {reading} {surface}"));
    }
    if same.iter().any(|w| {
        (predict.is_some() && w.predict == predict) || (convert.is_some() && w.convert == convert)
    }) {
        return Err(format!(
            "同じ読みで、同じ順位の語が、前の行にもあります: {reading}"
        ));
    }
    let (_, pos) = kind.unwrap_or(&WORD_KINDS[0]);
    let id = (0..connection.pos_name_count())
        .map(|id| id as u16)
        .find(|&id| connection.pos_name(id).is_some_and(|n| n.starts_with(pos)))
        .ok_or_else(|| format!("連接表に、品詞「{pos}」がありません"))?;
    let word = RankedWord {
        reading: reading.into(),
        surface: surface.into(),
        predict,
        convert,
        from: from.map(str::to_string),
    };
    let entry = PackEntry {
        reading: reading.into(),
        surface: surface.into(),
        left_id: id,
        right_id: id,
        cost: Cost::default().of(chars, same.len()),
        source: None,
    };
    Ok((word, entry))
}

/// `予測1` のような印の、順位(1〜`max`)。
fn rank(mark: &str, name: &str, max: u8) -> Option<u8> {
    let rank = mark.strip_prefix(name)?.parse().ok()?;
    (1..=max).contains(&rank).then_some(rank)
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
    for ((reading, _), (entry, cost)) in sorted {
        report.written_tsv.push_str(&format!(
            "{reading}\t{}\t{}\t{}\t{}\n",
            entry.left_id,
            entry.right_id,
            cost - i32::from(options.extra_cost),
            entry.surface
        ));
        builder.add(&reading, entry)?;
    }
    report.written = builder.len();
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.write_to(output)?;
    Ok(report)
}

/// `titles`(人の記事の題)にある表記の、言語モデルの語。`読み<TAB>表記` の形で、順番を固定して返す。
pub fn people_in(titles: &std::collections::HashSet<&str>, model: &NgramModel) -> Vec<String> {
    model.prepare_reading_index();
    let mut found: Vec<String> = model
        .words_with_reading_prefix("")
        .filter(|w| titles.contains(w.surface))
        .map(|w| format!("{}\t{}", w.reading, w.surface))
        .collect();
    found.sort();
    found.dedup();
    found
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

    #[test]
    fn people_are_the_words_with_a_person_title() {
        let words = [("架空太郎", "かくうたろう"), ("天気", "てんき")];
        let mut vocab = ["<unk>", "<s>", "</s>"].map(String::from).to_vec();
        vocab.extend(
            words
                .iter()
                .map(|(s, r)| kinamoci_dict::ngram::vocab_key(s, r)),
        );
        let builder = kinamoci_dict::ngram::NgramBuilder::new(vocab).unwrap();
        let model = NgramModel::from_bytes(builder.build().unwrap()).unwrap();
        let titles = ["架空太郎", "架空花子"].into_iter().collect();
        assert_eq!(people_in(&titles, &model), ["かくうたろう\t架空太郎"]);
    }

    #[test]
    fn pack_versions_are_read_from_the_list() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/packs/versions.toml");
        for name in ["names", "literature", "otaku", "law", "it", "medical"] {
            assert!(version_of(&path, name).unwrap().is_some(), "{name}");
        }
        assert_eq!(version_of(&path, "english").unwrap(), None);
        let dir = temp_dir("versions");
        let bad = dir.join("versions.toml");
        std::fs::write(&bad, "otaku = 0").unwrap();
        assert!(version_of(&bad, "otaku").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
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

    fn connection_with_names() -> Connection {
        let mut text = String::from("default\t0\n");
        for (id, (_, pos)) in WORD_KINDS.iter().enumerate() {
            text.push_str(&format!("pos\t{id}\t{pos}*,*\n"));
        }
        let builder = kinamoci_dict::ConnectionBuilder::from_text(&text).unwrap();
        Connection::from_bytes(builder.build().unwrap()).unwrap()
    }

    /// リポジトリの `data/packs/otaku.tsv` に、書き間違いがない(持ち主が手で書くので、CI で見つける)。
    #[test]
    fn otaku_words_in_the_repository_are_valid() {
        let text = include_str!("../../../data/packs/otaku.tsv");
        match parse_words(text, "data/packs/otaku.tsv", &connection_with_names()) {
            Ok(words) => assert!(words.entries.len() + words.ranked.len() > 0),
            Err(e) => panic!("\n{e}"),
        }
    }

    #[test]
    fn otaku_words_have_kinds_and_ranks() {
        let text = "# 見出し\n\nあだな\t正式＊名\t人名\r\nあだな\t別の名\nらーめん\t拉麺\t予測1\nくうふく\t腹ぺこ\t地名 予測2 変換3 から:くう\n";
        let words = parse_words(text, "x.tsv", &connection_with_names()).unwrap();
        // 変換の順位を決めた語は、普通に引く語には入れない
        let surfaces: Vec<&str> = words.entries.iter().map(|e| e.surface.as_str()).collect();
        assert_eq!(surfaces, ["正式＊名", "別の名", "拉麺"]);
        assert_eq!((words.entries[0].left_id, words.entries[1].left_id), (1, 0));
        // 同じ読みは、書いた順
        assert!(words.entries[0].cost < words.entries[1].cost);
        let ranks: Vec<_> = words
            .ranked
            .iter()
            .map(|w| (w.predict, w.convert))
            .collect();
        assert_eq!(ranks, [(Some(1), None), (Some(2), Some(3))]);
        assert_eq!(words.ranked[1].from.as_deref(), Some("くう"));
    }

    #[test]
    fn otaku_word_mistakes_are_reported_with_line_numbers() {
        let lines = [
            "ア\t亜",
            "ねこ 猫",
            "ねこ\t猫\t動物",
            "ねこ\t 猫",
            "いぬ\t犬\t変換1",
            "いぬ\t犬",
            "いぬ\t戌\t変換1",
            "いぬ\t狗\t予測4",
            "いぬ\t狗\t予測1 予測2",
            "い\t胃\t変換1",
            "いぬごや\t犬小屋\t予測1 から:ねこ",
            "いぬごや\t犬小屋\t変換1 から:いぬ",
            "いぬごや\t犬小屋\tから:いぬ",
        ];
        let error = parse_words(&lines.join("\n"), "x.tsv", &connection_with_names())
            .unwrap_err()
            .to_string();
        let numbers: Vec<&str> = error.lines().filter_map(|l| l.split(':').nth(1)).collect();
        assert_eq!(
            numbers,
            [
                "1", "2", "3", "4", "6", "7", "8", "9", "10", "11", "12", "13"
            ],
            "{error}"
        );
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
            entry("１２３", "全角", 1),  // 読みに使えない文字(全角の数字。全角の英字は、使える)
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
            (
                report.read,
                report.unencodable,
                report.in_base,
                report.duplicates,
                report.written
            ),
            (5, 1, 1, 1, 2)
        );
        // 書いた語の TSV は、底上げする前のコストで出る(入力と同じ形で、読み直せる)
        let again = parse_tsv(&report.written_tsv, "written").unwrap();
        assert_eq!(again.len(), 2);
        assert!(again.iter().any(|e| e.surface == "凶" && e.cost == 3500));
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

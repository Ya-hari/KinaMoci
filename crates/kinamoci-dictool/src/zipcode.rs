//! 日本郵便の郵便番号データ(`utf_ken_all.csv`。UTF-8 版)から、地名の語の TSV を作る(`import-zipcode`)。
//!
//! 辞書パックの共通の作り方(`build-pack`。`docs/dev/packs.md`)に渡す TSV(読み・左ID・右ID・コスト・表記)を書く。
//!
//! CSV の列(1 始まり): 3 郵便番号(7 桁)、4〜6 都道府県・市区町村・町域のフリガナ(半角カタカナ)、7〜9 都道府県・市区町村・町域(漢字)。
//!
//! 取り込む語:
//! - 都道府県名・市区町村名(「札幌市中央区」「足柄上郡中井町」は、そのまま 1 語)
//! - 町域名。次のように整える
//!   - 「以下に掲載がない場合」「…の次に番地がくる場合」「…一円」は、地名ではないので捨てる
//!   - 括弧書き(「神田(1〜3丁目)」「(その他)」など)は、括弧の前までにする
//!   - 「大字」で始まる町域は、「大字」のある形と、ない形の両方を入れる
//!   - 「神田神保町一丁目」は、そのままの形と、丁目を除いた「神田神保町」の両方を入れる
//! - フリガナは、半角カタカナをひらがなにする(濁点・半濁点をつなげる)
//!
//! 品詞は、どれも Mozc の「名詞,固有名詞,地域,一般」。コストは、基本の辞書にある、その品詞の語のコストの中央値
//! (`build-pack --extra-cost` で、さらに出にくくする)。

use std::collections::{BTreeSet, HashSet};
use std::error::Error;
use std::path::Path;

use kinamoci_dict::{Connection, Dictionary};
use regex::Regex;

/// 取り込む語の品詞(Mozc の `id.def` の名前)。
pub const POS_NAME: &str = "名詞,固有名詞,地域,一般,*,*,*";

/// 半角カタカナ(U+FF61〜U+FF9F)を、全角カタカナにする対応表(濁点・半濁点は、別に扱う)。
const HALF_TO_FULL: &str = "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン゛゜";

/// 半角カタカナの文字列を、ひらがなにする。濁点・半濁点は、前の文字とつなげる。
/// 半角カタカナでない文字は、そのまま残す。
pub fn half_kana_to_hiragana(text: &str) -> String {
    let table: Vec<char> = HALF_TO_FULL.chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let code = c as u32;
        let mut full = if (0xFF61..=0xFF9F).contains(&code) {
            table[(code - 0xFF61) as usize]
        } else {
            c
        };
        // 濁点(ﾞ)・半濁点(ﾟ)が続くなら、つなげる
        let joined = match chars.get(i + 1) {
            Some('ﾞ') => voice(full),
            Some('ﾟ') => semivoice(full),
            _ => None,
        };
        if let Some(v) = joined {
            full = v;
            i += 1;
        }
        out.push(katakana_to_hiragana_char(full));
        i += 1;
    }
    out
}

/// 清音に濁点をつけた文字。つけられなければ `None`。
fn voice(c: char) -> Option<char> {
    match c {
        'ウ' => Some('ヴ'),
        // カ行・サ行・タ行(ツ以外も、チ・テ・ト・タ。ツは ッ(小さい)と別なので、そのまま +1)
        'カ' | 'キ' | 'ク' | 'ケ' | 'コ' | 'サ' | 'シ' | 'ス' | 'セ' | 'ソ' | 'タ' | 'チ'
        | 'ツ' | 'テ' | 'ト' | 'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => {
            char::from_u32(c as u32 + 1)
        }
        _ => None,
    }
}

/// ハ行に半濁点をつけた文字。
fn semivoice(c: char) -> Option<char> {
    match c {
        'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => char::from_u32(c as u32 + 2),
        _ => None,
    }
}

/// 全角カタカナ 1 文字をひらがなにする(カタカナ以外は、そのまま)。
fn katakana_to_hiragana_char(c: char) -> char {
    match c {
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// 町域名として取り込まない(地名ではない)ものか。
fn is_not_a_place(name: &str) -> bool {
    name.contains("以下に掲載がない場合")
        || name.contains("次に番地がくる場合")
        || name.ends_with("一円")
        || name.is_empty()
}

/// 括弧(漢字は全角「（」、フリガナは半角「(」)の前までにする。括弧が先頭にあるものは、空になる。
fn strip_paren(text: &str) -> &str {
    match text.find(['（', '(']) {
        Some(i) => &text[..i],
        None => text,
    }
}

/// 1 つの名前(表記と読み)。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name {
    pub reading: String,
    pub surface: String,
}

/// 町域の表記と読みから、取り込む語を作る(「大字」の有無・丁目の有無の組み合わせ)。
pub fn town_names(kanji: &str, kana: &str) -> Vec<Name> {
    let (kanji_has, kana_has) = (kanji.contains(['（', '(']), kana.contains(['(', '（']));
    if kanji_has != kana_has {
        // 括弧の有無が、表記と読みで食い違うものは、対応が分からないので捨てる
        return Vec::new();
    }
    let surface = strip_paren(kanji).trim();
    let reading = half_kana_to_hiragana(strip_paren(kana).trim());
    if is_not_a_place(surface) || reading.is_empty() || is_not_a_place(kanji) {
        return Vec::new();
    }
    let mut pairs = vec![(surface.to_string(), reading.clone())];

    // 「大字」のない形(読みは、「おおあざ」が付いていれば、取り除く)
    if let Some(rest) = surface.strip_prefix("大字") {
        let rest_reading = reading.strip_prefix("おおあざ").unwrap_or(&reading);
        if !rest.is_empty() && !rest_reading.is_empty() && rest_reading != reading {
            pairs.push((rest.to_string(), rest_reading.to_string()));
        }
    }

    // 丁目を除いた形
    let kanji_cho = Regex::new(r"^(.+?)[一二三四五六七八九十]+丁目$").expect("正規表現");
    let kana_cho = Regex::new(
        r"^(.+?)(?:じゅっ|じゅう(?:いっ|に|さん|よん|ご|ろく|なな|はち|きゅう)?|いっ|に|さん|よん|ご|ろく|なな|はち|きゅう)ちょうめ$",
    )
    .expect("正規表現");
    let extra: Vec<(String, String)> = pairs
        .iter()
        .filter_map(|(s, r)| {
            let base_s = kanji_cho.captures(s)?.get(1)?.as_str().to_string();
            let base_r = kana_cho.captures(r)?.get(1)?.as_str().to_string();
            Some((base_s, base_r))
        })
        .collect();
    pairs.extend(extra);

    pairs
        .into_iter()
        .map(|(surface, reading)| Name { reading, surface })
        .collect()
}

/// 都道府県・市区町村の、表記と読みから語を作る。
pub fn area_name(kanji: &str, kana: &str) -> Option<Name> {
    let reading = half_kana_to_hiragana(kana.trim());
    let surface = kanji.trim();
    if surface.is_empty() || reading.is_empty() || is_not_a_place(surface) {
        return None;
    }
    Some(Name {
        reading,
        surface: surface.to_string(),
    })
}

/// 取り込みの結果の数え上げ。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub rows: usize,
    pub names: usize,
    pub cost: i16,
}

/// `utf_ken_all.csv` を読んで、TSV(`output`)を書く。
///
/// `base` は基本の辞書(コストの中央値を出すのに使う)、`connection` は連接表(品詞の ID を引く)。
pub fn import(
    source_dir: &Path,
    base: &Path,
    connection: &Path,
    output: &Path,
) -> Result<Report, Box<dyn Error>> {
    let connection = Connection::open(connection)
        .map_err(|e| format!("{} を開けません: {e}", connection.display()))?;
    let base =
        Dictionary::open(base).map_err(|e| format!("{} を開けません: {e}", base.display()))?;
    if base.pos_system_id() != connection.pos_system_id() {
        return Err("基本の辞書と連接表の品詞体系の ID が違います".into());
    }
    let pos = (0..connection.pos_name_count())
        .find(|&id| connection.pos_name(id as u16) == Some(POS_NAME))
        .ok_or(format!("連接表に品詞「{POS_NAME}」がありません"))? as u16;

    // 基本の辞書の、この品詞の語のコストの中央値
    let mut costs: Vec<i16> = Vec::new();
    for group in 0..base.group_count() as u32 {
        for entry in base.entries(group) {
            if entry.left_id == pos && entry.right_id == pos {
                costs.push(entry.cost);
            }
        }
    }
    costs.sort_unstable();
    let cost = costs.get(costs.len() / 2).copied().unwrap_or(7000);

    let path = source_dir.join("utf_ken_all.csv");
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_path(&path)
        .map_err(|e| {
            format!(
                "{} を読めません({e})。先に scripts/fetch/zipcode.sh を実行してください",
                path.display()
            )
        })?;
    let mut names: BTreeSet<Name> = BTreeSet::new();
    let mut rows = 0;
    let mut seen_area: HashSet<(String, String)> = HashSet::new();
    for record in reader.records() {
        let record = record.map_err(|e| format!("{}: {e}", path.display()))?;
        if record.len() < 9 {
            continue;
        }
        rows += 1;
        for (kanji, kana) in [(&record[6], &record[3]), (&record[7], &record[4])] {
            if seen_area.insert((kanji.to_string(), kana.to_string())) {
                names.extend(area_name(kanji, kana));
            }
        }
        names.extend(town_names(&record[8], &record[5]));
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = String::from(
        "# 日本郵便の郵便番号データ(utf_ken_all.csv)から作った地名。`kinamoci-dictool import-zipcode` が書く(docs/dev/packs.md)\n# 読み\t左ID\t右ID\tコスト\t表記\n",
    );
    for name in &names {
        text.push_str(&format!(
            "{}\t{pos}\t{pos}\t{cost}\t{}\n",
            name.reading, name.surface
        ));
    }
    std::fs::write(output, text)?;
    Ok(Report {
        rows,
        names: names.len(),
        cost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_width_katakana_become_hiragana_with_voiced_marks() {
        assert_eq!(half_kana_to_hiragana("ﾄｳｷｮｳﾄ"), "とうきょうと");
        assert_eq!(
            half_kana_to_hiragana("ｻｯﾎﾟﾛｼﾁｭｳｵｳｸ"),
            "さっぽろしちゅうおうく"
        );
        assert_eq!(half_kana_to_hiragana("ｶﾝﾀﾞｼﾞﾝﾎﾞｳﾁｮｳ"), "かんだじんぼうちょう");
        assert_eq!(half_kana_to_hiragana("ﾊﾞﾝﾁ ﾌﾟﾚ"), "ばんち ぷれ");
        assert_eq!(half_kana_to_hiragana("ｳﾞｧ"), "ゔぁ");
        assert_eq!(half_kana_to_hiragana("ﾁﾖﾀﾞｸ･ｰ"), "ちよだく・ー");
        // 半角でない文字は、そのまま
        assert_eq!(half_kana_to_hiragana("ひらがな漢字"), "ひらがな漢字");
    }

    #[test]
    fn non_places_and_parentheses_are_handled() {
        assert!(town_names("以下に掲載がない場合", "ｲｶﾆｹｲｻｲｶﾞﾅｲﾊﾞｱｲ").is_empty());
        assert!(town_names("池田市一円", "ｲｹﾀﾞｼｲﾁｴﾝ").is_empty());
        // 括弧の前までを取る
        assert_eq!(
            town_names("神田（その他）", "ｶﾝﾀﾞ(ｿﾉﾀ)"),
            vec![Name {
                reading: "かんだ".into(),
                surface: "神田".into()
            }]
        );
        // 括弧の有無が食い違うときは、捨てる
        assert!(town_names("神田（その他）", "ｶﾝﾀﾞ").is_empty());
        // 括弧が先頭なら、空になるので捨てる
        assert!(town_names("（その他）", "(ｿﾉﾀ)").is_empty());
    }

    #[test]
    fn oaza_and_chome_make_extra_forms() {
        let names: Vec<(String, String)> = town_names("大字神田", "ｵｵｱｻﾞｶﾝﾀﾞ")
            .into_iter()
            .map(|n| (n.surface, n.reading))
            .collect();
        assert_eq!(
            names,
            vec![
                ("大字神田".to_string(), "おおあざかんだ".to_string()),
                ("神田".to_string(), "かんだ".to_string())
            ]
        );
        let chome: Vec<(String, String)> = town_names("神田神保町一丁目", "ｶﾝﾀﾞｼﾞﾝﾎﾞｳﾁｮｳｲｯﾁｮｳﾒ")
            .into_iter()
            .map(|n| (n.surface, n.reading))
            .collect();
        assert_eq!(
            chome,
            vec![
                (
                    "神田神保町一丁目".to_string(),
                    "かんだじんぼうちょういっちょうめ".to_string()
                ),
                ("神田神保町".to_string(), "かんだじんぼうちょう".to_string())
            ]
        );
        // 十丁目・十一丁目
        let ten: Vec<String> = town_names("西新宿十丁目", "ﾆｼｼﾝｼﾞｭｸｼﾞｭｯﾁｮｳﾒ")
            .into_iter()
            .map(|n| n.surface)
            .collect();
        assert_eq!(ten, vec!["西新宿十丁目".to_string(), "西新宿".to_string()]);
        let eleven: Vec<String> = town_names("西新宿十一丁目", "ﾆｼｼﾝｼﾞｭｸｼﾞｭｳｲｯﾁｮｳﾒ")
            .into_iter()
            .map(|n| n.surface)
            .collect();
        assert_eq!(
            eleven,
            vec!["西新宿十一丁目".to_string(), "西新宿".to_string()]
        );
    }

    #[test]
    fn area_names_are_kept_whole() {
        assert_eq!(
            area_name("札幌市中央区", "ｻｯﾎﾟﾛｼﾁｭｳｵｳｸ"),
            Some(Name {
                reading: "さっぽろしちゅうおうく".into(),
                surface: "札幌市中央区".into()
            })
        );
        assert_eq!(area_name("", "ｱ"), None);
    }

    #[test]
    fn import_writes_a_sorted_deduplicated_tsv() {
        use kinamoci_dict::{ConnectionBuilder, DictionaryBuilder, Entry};
        let dir = std::env::temp_dir().join(format!("kinamoci-zip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 連接表と辞書(品詞の名前を 1 つ持たせる)
        let mut cb = ConnectionBuilder::new(1, 1, 0);
        cb.set_pos_names(vec![POS_NAME.to_string()]);
        let conn_path = dir.join("c.kmcon");
        cb.write_to(&conn_path).unwrap();
        let pos_system_id = Connection::open(&conn_path).unwrap().pos_system_id();
        let mut db = DictionaryBuilder::new(pos_system_id);
        db.add("あ", Entry::new("亜", 0, 0, 6000)).unwrap();
        db.add("い", Entry::new("井", 0, 0, 8000)).unwrap();
        let dict_path = dir.join("d.kmdic");
        db.write_to(&dict_path).unwrap();
        let csv = "13101,\"100  \",\"1000001\",\"ﾄｳｷｮｳﾄ\",\"ﾁﾖﾀﾞｸ\",\"ﾁﾖﾀﾞ\",\"東京都\",\"千代田区\",\"千代田\",0,0,0,0,0,0\n\
                   13101,\"101  \",\"1010041\",\"ﾄｳｷｮｳﾄ\",\"ﾁﾖﾀﾞｸ\",\"ｶﾝﾀﾞｼﾞﾝﾎﾞｳﾁｮｳ\",\"東京都\",\"千代田区\",\"神田神保町\",0,0,0,0,0,0\n\
                   13101,\"100  \",\"1000000\",\"ﾄｳｷｮｳﾄ\",\"ﾁﾖﾀﾞｸ\",\"ｲｶﾆｹｲｻｲｶﾞﾅｲﾊﾞｱｲ\",\"東京都\",\"千代田区\",\"以下に掲載がない場合\",0,0,0,0,0,0\n";
        std::fs::write(dir.join("utf_ken_all.csv"), csv).unwrap();
        let out = dir.join("zip.tsv");
        let report = import(&dir, &dict_path, &conn_path, &out).unwrap();
        assert_eq!(report.rows, 3);
        assert_eq!(report.cost, 8000); // 6000 と 8000 の中央値(大きいほう)
        let text = std::fs::read_to_string(&out).unwrap();
        let body: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(body.len(), 4, "{text}"); // 東京都・千代田区・千代田・神田神保町
        assert!(
            body.iter()
                .any(|l| l.ends_with("\t東京都") && l.starts_with("とうきょうと\t0\t0\t8000"))
        );
        assert!(!text.contains("以下に掲載"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

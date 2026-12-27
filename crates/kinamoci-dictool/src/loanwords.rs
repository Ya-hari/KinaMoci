//! カタカナ語の読みから、英語のつづりを引く表(`data/candidates/loanwords.tsv`)を作る(`import-loanwords`)。
//!
//! できる表は `kinamoci-core` に埋め込む(`candidate_data`)。形は、ほかの候補の表と同じ(見出しのバイト順)。
//!
//! 元のデータ(同じ語が重なったら、この順に先):
//! 1. 自作の一覧(`data/english/loanwords.txt`)
//! 2. Sudachi の同義語辞書(`synonyms.txt`。Apache-2.0)。同じ語彙素の、カタカナと英字の表記の組
//! 3. EJDict-hand(CC0)。意味の欄が、見出しの英単語と音の近いカタカナ語になっているもの
//!
//! 取り込まないもの: 略語(`AP` など)・旧称・誤用・誤表記と、数字や記号を含むつづり。
//! 最後に、英語が `-er` `-or` `-y` などで終わる語は、語尾の「ー」がある形とない形の、ない方を足す(`コンピュータ`・`コンピューター`)。

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fs;
use std::path::Path;

use kinamoci_dict::kana;

/// 1 つの語に、つづりを多くても何個入れるか。
pub const MAX_SPELLINGS: usize = 3;

/// 見出し(ひらがなの読み)→ つづり(出す順)。
type Table = BTreeMap<String, Vec<String>>;

/// 元のデータごとの、新しく増えた見出しの数と、できた表の大きさ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub terms: usize,
    pub sudachi: usize,
    pub ejdict: usize,
    /// 語尾の「ー」の有無で足した見出し
    pub long_marks: usize,
    pub bytes: usize,
}

/// `sudachi`・`ejdict`(取得した場所)と、自作の一覧 `terms` から、表を `output` に書く。
pub fn import(
    sudachi: &Path,
    ejdict: &Path,
    terms: &Path,
    output: &Path,
) -> Result<Report, Box<dyn Error>> {
    let read =
        |path: &Path| fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
    let mut table = Table::new();
    add_terms(&mut table, &read(terms)?)?;
    let terms = table.len();
    add_synonyms(&mut table, &read(&sudachi.join("synonyms.txt"))?);
    let with_sudachi = table.len();
    for letter in 'a'..='z' {
        add_ejdict(&mut table, &read(&ejdict.join(format!("{letter}.txt")))?);
    }
    let with_ejdict = table.len();
    add_long_marks(&mut table);
    let text = render(&table);
    fs::write(output, &text)?;
    Ok(Report {
        terms,
        sudachi: with_sudachi - terms,
        ejdict: with_ejdict - with_sudachi,
        long_marks: table.len() - with_ejdict,
        bytes: text.len(),
    })
}

fn render(table: &Table) -> String {
    let mut out = String::from(
        "# kinamoci-dictool import-loanwords が作った(手で直さない。直すのは data/english/loanwords.txt)。SudachiDict の同義語辞書(Apache-2.0)と EJDict-hand(CC0)と自作の一覧(THIRD-PARTY-NOTICES.md)\n",
    );
    for (key, spellings) in table {
        out.push_str(key);
        for spelling in spellings {
            out.push('\t');
            out.push_str(spelling);
        }
        out.push('\n');
    }
    out
}

/// カタカナ語 `word`(中黒は除く)の見出しに、つづりを足す。読みに使えない語は足さない。
fn add(table: &mut Table, word: &str, spelling: &str) {
    let Some(key) = reading(word) else { return };
    let spellings = table.entry(key).or_default();
    if spellings.len() < MAX_SPELLINGS && !spellings.iter().any(|s| s == spelling) {
        spellings.push(spelling.to_string());
    }
}

/// カタカナ(と `ー・`)だけの 2 字以上の語の、読み。
fn reading(word: &str) -> Option<String> {
    let word: String = word.chars().filter(|&c| c != '・').collect();
    let katakana = word.chars().all(|c| matches!(c, 'ァ'..='ヴ' | 'ー'));
    (katakana && word.chars().count() >= 2).then(|| kana::katakana_to_hiragana(&word))
}

/// 英字で始まって英字で終わる、英字・空白・`'`・`-` だけの、2 字以上のつづり。
fn is_spelling(text: &str) -> bool {
    text.len() >= 2
        && text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text.ends_with(|c: char| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '\'' | '-'))
}

/// 大文字だけの短い語(略語とみなす)。
fn is_acronym(text: &str) -> bool {
    text.len() <= 5 && text.chars().all(|c| c.is_ascii_uppercase())
}

fn add_terms(table: &mut Table, text: &str) -> Result<(), Box<dyn Error>> {
    for (n, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        let word = fields.next().unwrap_or("");
        let spellings: Vec<&str> = fields.collect();
        if reading(word).is_none()
            || spellings.is_empty()
            || !spellings.iter().all(|s| is_spelling(s))
        {
            return Err(format!("自作の一覧の {} 行目を読めません: {line}", n + 1).into());
        }
        for spelling in spellings {
            add(table, word, spelling);
        }
    }
    Ok(())
}

/// `synonyms.txt`: グループ・体言か用言か・展開の制御・語彙素の番号・語形の種別・略語・表記揺れ・分野・見出し…(1 行 1 語)。
///
/// 同じ語彙素の中で、カタカナの語と、次のどちらかのつづりを組にする。
/// - 同じ語形(種別の欄が同じで、国名のほかは、どちらも略語でない)の「アルファベット表記」
/// - そうでなくても、音が近いつづり
fn add_synonyms(table: &mut Table, text: &str) {
    let mut words: HashMap<(&str, &str), Vec<Vec<&str>>> = HashMap::new();
    let mut order: Vec<(&str, &str)> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split(',').collect();
        // 展開しない語(2)、旧称(3)・誤用(4)、英字の略語(1)、誤表記(3)は使わない
        if f.len() < 9 || f[2] == "2" || matches!(f[4], "3" | "4") || f[5] == "1" || f[6] == "3" {
            continue;
        }
        let key = (f[0], f[3]);
        let group = words.entry(key).or_default();
        if group.is_empty() {
            order.push(key);
        }
        group.push(f);
    }
    for key in order {
        let group = &words[&key];
        for word in group.iter().filter(|w| reading(w[8]).is_some()) {
            for other in group {
                let spelling = other[8];
                if !is_spelling(spelling) || is_acronym(spelling) {
                    continue;
                }
                // 国名のふだんの書き方は、正式な名前の略として載っている(`スイス`・`Switzerland`)
                let full = word[5] == "0" || word[7] == "(国名)";
                let same_form = other[6] == "1" && full && word[4..6] == other[4..6];
                if same_form || sounds_alike(word[8], spelling) {
                    add(table, word[8], spelling);
                }
            }
        }
    }
}

/// EJDict-hand(見出し・タブ・意味)。まだ表にない語だけを足す(意味の欄は、つづりの組として作られたものではないため)。
fn add_ejdict(table: &mut Table, text: &str) {
    for line in text.lines() {
        let Some((spelling, meaning)) = line.split_once('\t') else {
            continue;
        };
        if !is_spelling(spelling) || is_acronym(spelling) {
            continue;
        }
        for word in katakana_words(meaning) {
            if reading(word).is_some_and(|r| !table.contains_key(&r))
                && sounds_alike(word, spelling)
            {
                add(table, word, spelling);
            }
        }
    }
}

/// 文の中の、3 字以上のカタカナ語。前後に漢字・かなが続くもの(`アクセス権` など、別の語の一部)は除く。
fn katakana_words(text: &str) -> Vec<&str> {
    let is_katakana = |c: char| matches!(c, 'ァ'..='ヴ' | 'ー' | '・');
    let is_kanji = |c: char| matches!(c, '一'..='龥');
    let mut out = Vec::new();
    let mut before = None;
    let mut rest = text;
    while let Some(start) = rest.find(is_katakana) {
        before = rest[..start].chars().last().or(before);
        let run = &rest[start..];
        let end = run.find(|c| !is_katakana(c)).unwrap_or(run.len());
        let (word, after) = run.split_at(end);
        let joined = before.is_some_and(is_kanji)
            || after.starts_with(|c: char| is_kanji(c) || matches!(c, 'ぁ'..='ん'));
        if !joined && word.chars().count() >= 3 {
            out.push(word);
        }
        before = word.chars().last();
        rest = after;
    }
    out
}

/// カタカナ語と英語のつづりの、子音の並びが近いか(意味だけが同じ訳語を除くための、大まかな目安)。
fn sounds_alike(word: &str, spelling: &str) -> bool {
    let kana = squeeze(kana_consonants(word).into_iter());
    let english = squeeze(english_consonants(spelling).chars());
    let without_r = |s: &[char]| -> Vec<char> { s.iter().copied().filter(|&c| c != 'r').collect() };
    // 英語の r は、日本語では読まないことが多い
    let distance = f64::min(
        distance(&kana, &english),
        distance(&without_r(&kana), &without_r(&english)) + 0.3,
    );
    distance / kana.len().max(english.len()).max(1) as f64 <= 0.3
}

/// 続いた同じ字を 1 つにする。
fn squeeze(chars: impl Iterator<Item = char>) -> Vec<char> {
    let mut out: Vec<char> = chars.collect();
    out.dedup();
    out
}

/// カタカナ語の子音。パ行・バ行・マ行の前の「ン」は、m にする(`カンボジア`・`Cambodia`)。
fn kana_consonants(word: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    let mut after_n = false;
    for c in word.chars() {
        let Some(consonant) = kana_consonant(c) else {
            after_n = false;
            continue;
        };
        if after_n && matches!(consonant, 'b' | 'p' | 'm') {
            out.pop();
            out.push('m');
        }
        out.push(consonant);
        after_n = c == 'ン';
    }
    out
}

fn kana_consonant(c: char) -> Option<char> {
    Some(match c {
        'カ' | 'キ' | 'ク' | 'ケ' | 'コ' | 'ガ' | 'ギ' | 'グ' | 'ゲ' | 'ゴ' => 'k',
        'サ' | 'シ' | 'ス' | 'セ' | 'ソ' | 'ザ' | 'ジ' | 'ズ' | 'ゼ' | 'ゾ' => 's',
        'タ' | 'ツ' | 'テ' | 'ト' | 'ダ' | 'ヅ' | 'デ' | 'ド' => 't',
        'チ' | 'ヂ' => 'c',
        'ナ' | 'ニ' | 'ヌ' | 'ネ' | 'ノ' | 'ン' => 'n',
        'ハ' | 'ヒ' | 'ヘ' | 'ホ' => 'h',
        'フ' => 'f',
        'バ' | 'ビ' | 'ブ' | 'ベ' | 'ボ' | 'ヴ' => 'b',
        'パ' | 'ピ' | 'プ' | 'ペ' | 'ポ' => 'p',
        'マ' | 'ミ' | 'ム' | 'メ' | 'モ' => 'm',
        'ラ' | 'リ' | 'ル' | 'レ' | 'ロ' => 'r',
        _ => return None,
    })
}

fn english_consonants(spelling: &str) -> String {
    let mut s: String = spelling
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    for (from, to) in [
        ("tion", "sn"),
        ("sion", "sn"),
        ("ture", "c"),
        ("ph", "f"),
        ("th", "s"),
        ("sh", "s"),
        ("tch", "c"),
        ("ch", "c"),
        ("ck", "k"),
        ("qu", "k"),
        ("x", "ks"),
        ("ce", "s"),
        ("ci", "s"),
        ("cy", "s"),
        ("ge", "s"),
        ("gi", "s"),
        ("wh", ""),
    ] {
        s = s.replace(from, to);
    }
    s.chars()
        .filter_map(|c| {
            Some(match c {
                'g' | 'k' | 'q' => 'k',
                'l' | 'r' => 'r',
                'v' | 'b' => 'b',
                'd' | 't' => 't',
                'z' | 'j' | 's' => 's',
                'c' | 'n' | 'm' | 'p' | 'f' | 'h' => c,
                _ => return None,
            })
        })
        .collect()
}

/// 編集距離。`c`・`k`・`s`・`t` どうしの置き換えは、半分に数える(`c` の読み方や、チ・ティなどの揺れ)。
fn distance(a: &[char], b: &[char]) -> f64 {
    let close = |c: char| matches!(c, 'c' | 'k' | 's' | 't');
    let mut row: Vec<f64> = (0..=b.len()).map(|n| n as f64).collect();
    for (i, &x) in a.iter().enumerate() {
        let mut next = vec![(i + 1) as f64];
        for (j, &y) in b.iter().enumerate() {
            let replaced = match (x == y, close(x) && close(y)) {
                (true, _) => 0.0,
                (false, true) => 0.5,
                (false, false) => 1.0,
            };
            next.push((row[j + 1] + 1.0).min(next[j] + 1.0).min(row[j] + replaced));
        }
        row = next;
    }
    row[b.len()]
}

/// 語尾の「ー」がある形とない形の、表にない方を足す。英語が、語尾を伸ばして書くことの多い形で終わる語だけ。
fn add_long_marks(table: &mut Table) {
    const ENDINGS: [&str; 5] = ["er", "or", "ar", "re", "y"];
    let mut more = Table::new();
    for (key, spellings) in &*table {
        let spellings: Vec<String> = spellings
            .iter()
            .filter(|s| ENDINGS.iter().any(|e| s.ends_with(e)))
            .cloned()
            .collect();
        if spellings.is_empty() {
            continue;
        }
        let other = match key.strip_suffix('ー') {
            // 短い語の「ー」(キー・バー など)は、取ると別の語になる
            Some(short) if short.chars().count() >= 3 => short.to_string(),
            None if key.chars().count() >= 3 && key.ends_with(is_a_or_i_row) => format!("{key}ー"),
            _ => continue,
        };
        if !table.contains_key(&other) {
            more.insert(other, spellings);
        }
    }
    table.extend(more);
}

/// ア段・イ段のかな(「ー」で伸ばすと `-er`・`-y` の音になる)。
fn is_a_or_i_row(c: char) -> bool {
    "あかがさざただなはばぱまやゃらわぁいきぎしじちぢにひびぴみりぃ".contains(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items<'a>(table: &'a Table, key: &str) -> Vec<&'a str> {
        table
            .get(key)
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    #[test]
    fn synonyms_give_spellings_of_the_same_word_only() {
        let mut t = Table::new();
        add_synonyms(
            &mut t,
            "000003,1,0,8,0,0,0,(),概要,,\n\
             000003,1,0,9,0,0,0,(),サマリー,,\n\
             000003,1,0,9,0,0,1,(),summary,,\n\
             000003,1,0,10,0,0,0,(),レジュメ,,\n\
             000003,1,1,10,0,0,1,(),resume,,\n\
             \n\
             006202,1,0,1,0,0,0,(IT),アクセス・ポイント,,\n\
             006202,1,0,1,0,0,1,(IT),access point,,\n\
             006202,1,0,1,0,1,0,(IT),AP,,\n\
             000009,1,0,1,0,0,0,(IT),ピーアール,,\n\
             000009,1,0,1,1,0,0,(IT),public relations,,\n\
             000010,1,0,1,0,0,0,(IT),ファイアーフォックス,,\n\
             000010,1,0,1,1,0,0,(IT),Firefox,,\n\
             000011,1,0,1,0,2,0,(国名),スイス,,\n\
             000011,1,0,1,0,2,1,(国名),Switzerland,,\n\
             000012,1,0,1,0,2,0,(),ヤクルト,,\n\
             000012,1,0,1,0,2,1,(),Swallows,,\n",
        );
        assert_eq!(items(&t, "さまりー"), ["summary"]);
        assert_eq!(items(&t, "れじゅめ"), ["resume"]);
        assert_eq!(items(&t, "あくせすぽいんと"), ["access point"]);
        // 語形が違っても、音が近ければ入れる。訳語は入れない
        assert_eq!(items(&t, "ふぁいあーふぉっくす"), ["Firefox"]);
        assert!(items(&t, "ぴーあーる").is_empty());
        // 略した語は、音も近いときだけ。国名は、そのまま入れる
        assert_eq!(items(&t, "すいす"), ["Switzerland"]);
        assert!(items(&t, "やくると").is_empty());
        assert_eq!(t.len(), 5);
    }

    #[test]
    fn ejdict_meanings_are_used_only_when_they_sound_like_the_headword() {
        let mut t = Table::new();
        add(&mut t, "スツール", "stool");
        add_ejdict(
            &mut t,
            "planter\t植える人 / プランター\n\
             mignonette\tモクセイソウ\n\
             accessory\tアクセサリー的な物\n\
             stools\tスツール\n",
        );
        assert_eq!(items(&t, "ぷらんたー"), ["planter"]);
        assert_eq!(items(&t, "すつーる"), ["stool"]);
        assert_eq!(t.len(), 2);
    }

    #[test]
    fn similar_sounds_are_told_from_translations() {
        for (word, spelling) in [
            ("カンボジア", "Cambodia"),
            ("コミュニケーション", "communication"),
            ("マネージャー", "manager"),
        ] {
            assert!(sounds_alike(word, spelling), "{word} {spelling}");
        }
        for (word, spelling) in [("クラゲ", "jellyfish"), ("モクセイソウ", "mignonette")] {
            assert!(!sounds_alike(word, spelling), "{word} {spelling}");
        }
    }

    #[test]
    fn long_marks_at_the_end_are_filled_in_both_ways() {
        let mut t = Table::new();
        for (word, spelling) in [
            ("コントリビュータ", "contributor"),
            ("サーバー", "server"),
            ("メモリ", "memory"),
            ("バー", "bar"),
            ("カメラ", "camera"),
        ] {
            add(&mut t, word, spelling);
        }
        add_long_marks(&mut t);
        assert_eq!(items(&t, "こんとりびゅーたー"), ["contributor"]);
        assert_eq!(items(&t, "さーば"), ["server"]);
        assert_eq!(items(&t, "めもりー"), ["memory"]);
        assert_eq!(t.len(), 8);
    }

    #[test]
    fn our_own_list_is_readable_and_comes_first() {
        let mut t = Table::new();
        add_terms(&mut t, include_str!("../../../data/english/loanwords.txt")).unwrap();
        assert_eq!(items(&t, "ぷるりくえすと"), ["pull request"]);
        assert!(add_terms(&mut t, "コミット").is_err());
        assert!(add_terms(&mut t, "commit\tcommit").is_err());
    }
}

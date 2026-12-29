//! EJDict-hand(英和辞書。CC0)の見出しから、英単語の辞書パックの TSV を作る(`import-ejdict`)。
//!
//! 日本語と英語の自動の見分け(`docs/plans/english-detect-plan.md`)に使う。**見出しは、英単語を、いまのローマ字の表で打ったときの
//! 読み**(かなにならない英字が全角で残る。`github` → `ぎてゅｂ` のような形)。その読みから引くと、表記は、英単語そのもの(半角)。
//!
//! - 取り込む見出し: 小文字の英字だけの語(3 字以上)。カンマで区切った異表記は、別の見出しとして扱う。大文字を含む語・句・
//!   略語・アポストロフィや数字を含む語は、取り込まない
//! - **全部かなとして読めてしまう綴り(`name` → `なめ`)は、取り込まない。** 日本語の読みとぶつかるので、日本語のまま
//!   (候補に出すだけ。計画の B 段)
//! - 読みは、入力と同じ `Session` に、1 字ずつ打って、できた入力中の文字列にする(読みの作り方が、入力とずれないように)
//! - 品詞は Mozc の「名詞,一般」。コストは、長いほど低くする(短い語は、日本語の打ち間違いと偶然ぶつかりやすい)
//!
//! - **活用した形**(複数形・三人称の `s`、過去形の `ed`、`ing`)を、規則で足す([`forms`])。品詞は、意味の文の印
//!   (`《名》` `《C》` `《U》` は名詞、`《他》` `《自》` `《動》` は動詞)で見分ける。不規則な過去形が見出しにある動詞
//!   (`ran` が「runの過去」)には、`ed` を足さない。足した形のコストは、見出しより [`FORM_EXTRA_COST`] 高い
//! - **自作の技術用語の一覧**(`data/english/terms.txt`。`github` `rust` など)も、同じ作り方で足す(出典は 2 番目)
//!
//! 辞書の読みの符号は、全角の英字も、半角の英字と同じ符号にする(`kinamoci_dict::kana`)。

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, Session};
use kinamoci_dict::{Connection, kana};

/// 取り込む語の品詞(Mozc の `id.def` の名前)。
pub const POS_NAME: &str = "名詞,一般,*,*,*,*,*";

/// 動詞の英単語(活用形でないものと、`ing` の形)の品詞。後ろに「する」が付きやすい(`pushした` を `push下` にしない)。
pub const POS_VERB_NAME: &str = "名詞,サ変接続,*,*,*,*,*";

/// 取り込む語の、最小の長さ(文字数)。
pub const MIN_LEN: usize = 3;

/// 規則で足した活用形の、コストの上乗せ(見出しの語より、少し出にくくする)。
pub const FORM_EXTRA_COST: i16 = 500;

/// 自作の技術用語の一覧の、出典の ID(`sources.toml`)。`build-pack` には `--source ejdict --source kinamoci-terms` と渡す。
pub const TERMS_SOURCE: &str = "kinamoci-terms";

/// コストの決め方。`cost = max(min, base - per_letter * 長さ)`。
#[derive(Debug, Clone, Copy)]
pub struct CostRule {
    pub base: i32,
    pub per_letter: i32,
    pub min: i32,
}

impl Default for CostRule {
    fn default() -> CostRule {
        // 仮の値。英語まじりの評価セットで、決め直す(計画の PR 4)
        CostRule {
            base: 9000,
            per_letter: 500,
            min: 3500,
        }
    }
}

impl CostRule {
    pub fn cost(&self, len: usize) -> i16 {
        (self.base - self.per_letter * len as i32).max(self.min) as i16
    }
}

/// 数え上げ。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// 読んだ行
    pub lines: usize,
    /// 取り込める形の見出し(小文字の英字だけで、3 字以上。重なりを除く)
    pub headwords: usize,
    /// かなとして読めてしまうので、取り込まなかった見出し
    pub readable: usize,
    /// 読みに使えない文字があって、取り込まなかった見出し
    pub unencodable: usize,
    /// 書いた語(全部)
    pub written: usize,
    /// 書いた語のうち、規則で足した活用形
    pub forms: usize,
    /// 書いた語のうち、自作の技術用語の一覧から(その活用形も含む)
    pub terms: usize,
    /// 書いた語のうち、打ったキーで引く語(一覧の印 `k`)
    pub keyed: usize,
}

/// 語の品詞(活用形を作るため)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kind {
    pub noun: bool,
    pub verb: bool,
}

impl Kind {
    /// 意味の文の印から。
    pub fn of_meaning(meaning: &str) -> Kind {
        Kind {
            noun: ["《名》", "《C》", "《U》"]
                .iter()
                .any(|m| meaning.contains(m)),
            verb: ["《他》", "《自》"].iter().any(|m| meaning.contains(m))
                || (meaning.contains("《動》") && !meaning.contains("の過去")),
        }
    }

    /// 一覧の印(`n`・`v`・`nv`)から。
    pub fn of_tag(tag: &str) -> Kind {
        Kind {
            noun: tag.contains('n'),
            verb: tag.contains('v'),
        }
    }

    fn merge(self, other: Kind) -> Kind {
        Kind {
            noun: self.noun || other.noun,
            verb: self.verb || other.verb,
        }
    }
}

fn is_vowel(c: u8) -> bool {
    b"aeiou".contains(&c)
}

/// 子音・母音・子音で終わる 1 音節の語か(`stop` `run`。最後の子音を重ねて `stopped` `running`)。
fn doubles_last(word: &str) -> bool {
    let b = word.as_bytes();
    let n = b.len();
    if n < 3 || b"wxy".contains(&b[n - 1]) {
        return false;
    }
    let cvc = !is_vowel(b[n - 1]) && is_vowel(b[n - 2]) && !is_vowel(b[n - 3]);
    // 母音のまとまりが 1 つだけ(1 音節)
    let groups = b
        .iter()
        .enumerate()
        .filter(|&(i, &c)| is_vowel(c) && (i == 0 || !is_vowel(b[i - 1])))
        .count();
    cvc && groups == 1
}

fn ends_consonant_y(word: &str) -> bool {
    let b = word.as_bytes();
    b.len() >= 2 && b[b.len() - 1] == b'y' && !is_vowel(b[b.len() - 2])
}

/// 複数形・三人称単数の `s`。
pub fn plural(word: &str) -> String {
    if ["s", "x", "z", "ch", "sh"]
        .iter()
        .any(|e| word.ends_with(e))
    {
        format!("{word}es")
    } else if ends_consonant_y(word) {
        format!("{}ies", &word[..word.len() - 1])
    } else {
        format!("{word}s")
    }
}

/// 過去形・過去分詞の `ed`。
pub fn past(word: &str) -> String {
    if word.ends_with('e') {
        format!("{word}d")
    } else if ends_consonant_y(word) {
        format!("{}ied", &word[..word.len() - 1])
    } else if doubles_last(word) {
        format!("{word}{}ed", &word[word.len() - 1..])
    } else {
        format!("{word}ed")
    }
}

/// 現在分詞・動名詞の `ing`。
pub fn ing(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ie") {
        format!("{stem}ying")
    } else if word.ends_with('e') && !["ee", "ye", "oe"].iter().any(|e| word.ends_with(e)) {
        format!("{}ing", &word[..word.len() - 1])
    } else if doubles_last(word) {
        format!("{word}{}ing", &word[word.len() - 1..])
    } else {
        format!("{word}ing")
    }
}

/// 語の活用形。`irregular` は、不規則な過去形が見出しにある動詞(`ed` を作らない)。
pub fn forms(word: &str, kind: Kind, irregular: bool) -> Vec<String> {
    let mut out = Vec::new();
    if kind.noun || kind.verb {
        out.push(plural(word));
    }
    if kind.verb {
        if !irregular {
            out.push(past(word));
        }
        out.push(ing(word));
    }
    out.dedup();
    out
}

/// 意味の文の「《動》runの過去」から、不規則な過去形を持つ動詞(`run`)を取り出す。
fn irregular_base(meaning: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in meaning.split("《動》").skip(1) {
        let base: String = part
            .chars()
            .take_while(|c| c.is_ascii_lowercase())
            .collect();
        if !base.is_empty() && part[base.len()..].starts_with("の過去") {
            out.push(base);
        }
    }
    out
}

/// 自作の一覧の 1 語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// 打つ綴り(小文字の英字)
    pub word: String,
    pub kind: Kind,
    /// 表記(`Netflix` のように、大文字を含むとき)。なければ、打つ綴りのまま
    pub surface: Option<String>,
    /// 打ったキーで引く語(印 `k`)。全部かなとして読める綴りでも、その綴りを打ったときだけ英語にする(`youtube`)
    pub keyed: bool,
}

/// 打ったキーで引く語の、コスト(かなの読みの語より上に出す)。
pub const KEYED_TERM_COST: i16 = 1500;

/// 打ったキーで引く語の見出し: 綴りを全角の英字にしたもの(`ｙｏｕｔｕｂｅ`)。打って出る読みとは、ぶつからない
/// (変換器は、打ったキーの並びで、この見出しを引く。`kinamoci_core::romaji_word`)。
pub fn keyed_reading(word: &str) -> String {
    word.chars()
        .map(|c| char::from_u32(c as u32 + 0xFEE0).unwrap_or(c))
        .collect()
}

/// 表記のある語(サービス名など)の、コストの割り引き(同じ綴りの、小文字の語より上に出す)。
pub const NAMED_TERM_DISCOUNT: i16 = 500;

/// 自作の技術用語の一覧(`語`、`語<TAB>印`、`語<TAB>印<TAB>表記`。印は `n`・`v`・`nv` か空。
/// 表記は、英字だけで、小文字にすると語と同じもの(`netflix<TAB><TAB>Netflix`)。`#` で始まる行と空の行は読み飛ばす)。
pub fn parse_terms(text: &str) -> Result<Vec<Term>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let word = cols.next().unwrap_or("");
        if word.chars().count() < MIN_LEN || !word.chars().all(|c| c.is_ascii_lowercase()) {
            return Err(format!(
                "{} 行目: 語は、小文字の英字だけで {MIN_LEN} 字以上にしてください",
                i + 1
            ));
        }
        let tag = cols.next().unwrap_or("");
        let kind = Kind::of_tag(tag);
        let keyed = tag.contains('k');
        let surface = cols.next().filter(|s| !s.is_empty()).map(str::to_string);
        if let Some(surface) = &surface
            && surface.to_ascii_lowercase() != word
        {
            return Err(format!(
                "{} 行目: 表記「{surface}」は、小文字にすると語「{word}」と同じにしてください",
                i + 1
            ));
        }
        out.push(Term {
            word: word.to_string(),
            kind,
            surface,
            keyed,
        });
    }
    Ok(out)
}

/// 1 行(`見出し<TAB>意味`)から、取り込める形の見出しを取り出す。カンマで区切った異表記も、別々に返す。
pub fn headwords(line: &str) -> Vec<String> {
    let head = line.split('\t').next().unwrap_or("");
    head.split(',')
        .map(str::trim)
        .filter(|w| w.chars().count() >= MIN_LEN && w.chars().all(|c| c.is_ascii_lowercase()))
        .map(str::to_string)
        .collect()
}

/// 英単語を打ったときの、変換に使う読み(かなにならない英字は、全角で残る。末尾の `n` は `ん`)。
pub fn typed_reading(table: &Arc<RomajiTable>, word: &str) -> String {
    let mut session = Session::new(Arc::clone(table));
    session.set_prediction(false);
    let mut text = String::new();
    for c in word.chars() {
        let out = session.send_key(&KeyEvent::new(Key::Char(c)), None);
        if let Some(preedit) = out.preedit {
            text = preedit.text;
        }
    }
    // 変換のとき、保留中の `n` は `ん` になる(確定のときの読みに合わせる)
    if text.ends_with('ｎ') {
        text.pop();
        text.push('ん');
    }
    text
}

/// 読みに、全角の英字が 1 つでもあるか(なければ、全部かなとして読めている)。
fn has_fullwidth_letter(reading: &str) -> bool {
    reading.chars().any(|c| matches!(c, 'ａ'..='ｚ'))
}

/// 1 語を、取り込む語(読み・表記)にする。取り込まないなら、理由。
pub fn entry_of(table: &Arc<RomajiTable>, word: &str) -> Result<(String, String), Skip> {
    let reading = typed_reading(table, word);
    if !has_fullwidth_letter(&reading) {
        return Err(Skip::Readable);
    }
    if kana::encode(&reading).is_err() {
        return Err(Skip::Unencodable);
    }
    Ok((reading, word.to_string()))
}

/// 取り込まなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    Readable,
    Unencodable,
}

/// `dir` の `*.txt`(EJDict-hand の `src/`)。
fn ejdict_files(dir: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{} を読めません: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!(
            "{} に .txt がありません(scripts/fetch/ejdict.sh で取得してください)",
            dir.display()
        )
        .into());
    }
    Ok(files)
}

/// `source_dir` の `*.txt`(EJDict-hand の `src/`)から、TSV を `output` に書く。
/// `source_dir` が `None` なら、`terms` の一覧の語だけを書く(出典の列は付けない)。
pub fn import(
    source_dir: Option<&Path>,
    terms: Option<&Path>,
    connection: &Path,
    output: &Path,
    cost: CostRule,
) -> Result<Report, Box<dyn Error>> {
    let connection = Connection::open(connection)
        .map_err(|e| format!("{} を開けません: {e}", connection.display()))?;
    let pos = (0..connection.pos_name_count())
        .find(|&id| connection.pos_name(id as u16) == Some(POS_NAME))
        .ok_or(format!("連接表に品詞「{POS_NAME}」がありません"))? as u16;
    let verb_pos = (0..connection.pos_name_count())
        .find(|&id| connection.pos_name(id as u16) == Some(POS_VERB_NAME))
        .ok_or(format!("連接表に品詞「{POS_VERB_NAME}」がありません"))? as u16;

    let files = match source_dir {
        Some(dir) => ejdict_files(dir)?,
        None => Vec::new(),
    };
    // 一覧の語の、出典の列(一覧だけのときは、出典が 1 つなので書かない)
    let terms_source = if source_dir.is_some() {
        format!("\t{TERMS_SOURCE}")
    } else {
        String::new()
    };

    let table = Arc::new(RomajiTable::builtin());
    let mut report = Report::default();
    let mut kinds: BTreeMap<String, Kind> = BTreeMap::new();
    let mut irregular = BTreeSet::new();
    for file in &files {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("{} を読めません: {e}", file.display()))?;
        for line in text.lines() {
            report.lines += 1;
            let meaning = line.split_once('\t').map_or("", |(_, m)| m);
            let kind = Kind::of_meaning(meaning);
            for word in headwords(line) {
                let k = kinds.entry(word).or_default();
                *k = k.merge(kind);
            }
            irregular.extend(irregular_base(meaning));
        }
    }
    report.headwords = kinds.len();

    // 書く語: (語, 表記, コストの上乗せ, 出典の番号。0 は EJDict-hand、1 は自作の一覧, 活用形か)
    let mut queue: Vec<(String, Option<String>, i16, u8, bool)> = Vec::new();
    let mut queued: BTreeSet<String> = kinds.keys().cloned().collect();
    // 動詞の語(活用形でない形を、サ変接続の名詞にする)
    let mut verbs: BTreeSet<String> = kinds
        .iter()
        .filter(|(_, k)| k.verb)
        .map(|(w, _)| w.clone())
        .collect();
    for word in kinds.keys() {
        queue.push((word.clone(), None, 0, 0, false));
    }
    for (word, kind) in &kinds {
        for form in forms(word, *kind, irregular.contains(word)) {
            if queued.insert(form.clone()) {
                queue.push((form, None, FORM_EXTRA_COST, 0, true));
            }
        }
    }
    // 打ったキーで引く語(見出しは全角の英字の綴り。表記, 綴り)
    let mut keyed: Vec<(String, String)> = Vec::new();
    if let Some(path) = terms {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
        let list = parse_terms(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        for term in list {
            let word = term.word;
            if term.keyed {
                keyed.push((term.surface.clone().unwrap_or(word.clone()), word.clone()));
            }
            if term.kind.verb {
                verbs.insert(word.clone());
            }
            if let Some(surface) = term.surface {
                // 表記のある語は、同じ綴りの語が見出しにあっても足す(表記が違う)
                if queued.insert(surface.clone()) {
                    queue.push((word.clone(), Some(surface), -NAMED_TERM_DISCOUNT, 1, false));
                }
            } else if queued.insert(word.clone()) {
                queue.push((word.clone(), None, 0, 1, false));
            }
            for form in forms(&word, term.kind, irregular.contains(&word)) {
                if queued.insert(form.clone()) {
                    queue.push((form, None, FORM_EXTRA_COST, 1, true));
                }
            }
        }
    }

    let mut out = String::from(if source_dir.is_none() {
        "# 語の一覧から作った英単語。読み(英字が全角で残る形)→ 英単語\n\
         # 読み<TAB>左ID<TAB>右ID<TAB>コスト<TAB>表記\n"
    } else {
        "# EJDict-hand(CC0)の見出しと、その活用形、自作の技術用語の一覧から作った英単語。読み(英字が全角で残る形)→ 英単語\n\
         # 読み<TAB>左ID<TAB>右ID<TAB>コスト<TAB>表記<TAB>出典(kinamoci-terms は自作の一覧。省略は EJDict-hand)\n"
    });
    for (word, named, extra, source, form) in &queue {
        match entry_of(&table, word) {
            Ok((reading, typed)) => {
                let surface = named.clone().unwrap_or(typed);
                let c = cost.cost(word.chars().count()).saturating_add(*extra);
                // 動詞と、規則で足した `ing` の形(動詞からしか作らない)は、サ変接続(`pushした`、`askingした`)
                let p = if (!*form && verbs.contains(word)) || (*form && word.ends_with("ing")) {
                    verb_pos
                } else {
                    pos
                };
                out.push_str(&format!("{reading}\t{p}\t{p}\t{c}\t{surface}"));
                if *source > 0 {
                    out.push_str(&terms_source);
                }
                out.push('\n');
                report.written += 1;
                report.forms += usize::from(*form);
                report.terms += usize::from(*source == 1);
            }
            Err(Skip::Readable) => report.readable += 1,
            Err(Skip::Unencodable) => report.unencodable += 1,
        }
    }
    for (surface, word) in &keyed {
        let reading = keyed_reading(word);
        out.push_str(&format!(
            "{reading}\t{pos}\t{pos}\t{KEYED_TERM_COST}\t{surface}{terms_source}\n"
        ));
        report.written += 1;
        report.terms += 1;
        report.keyed += 1;
    }
    if let Some(dir) = output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(output, out)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Arc<RomajiTable> {
        Arc::new(RomajiTable::builtin())
    }

    #[test]
    fn takes_lowercase_words_of_three_or_more_letters_and_splits_variants() {
        assert_eq!(headwords("github\t意味"), ["github"]);
        assert_eq!(headwords("color, colour\t色"), ["color", "colour"]);
        // 大文字・句・アポストロフィ・数字・短い語は取り込まない
        assert!(headwords("Japan\t日本").is_empty());
        assert!(headwords("ice cream\t氷菓").is_empty());
        assert!(headwords("'em\t=them").is_empty());
        assert!(headwords("a1\t").is_empty());
        assert!(headwords("go\t行く").is_empty());
    }

    #[test]
    fn a_word_that_cannot_be_read_as_kana_gets_a_reading_with_fullwidth_letters() {
        let (reading, surface) = entry_of(&table(), "test").unwrap();
        assert_eq!(surface, "test");
        assert!(
            reading.contains('ｔ') || reading.contains('ｓ'),
            "{reading}"
        );
        assert!(kana::encode(&reading).is_ok());
        // 全角の英字は、半角と同じ符号なので、半角の綴りと同じ見出しになる
        let half: String = reading
            .chars()
            .map(|c| match c {
                'ａ'..='ｚ' => char::from_u32(c as u32 - 0xFEE0).unwrap(),
                _ => c,
            })
            .collect();
        assert_eq!(kana::encode(&reading), kana::encode(&half));
    }

    #[test]
    fn a_word_that_reads_as_kana_is_left_to_japanese() {
        // `name` は `なめ`、`make` は `まけ` と読めてしまう
        assert_eq!(entry_of(&table(), "name"), Err(Skip::Readable));
        assert_eq!(entry_of(&table(), "make"), Err(Skip::Readable));
        // 末尾の `n` は、確定のとき `ん` になるので、`abandon`(あばんどん)も読める
        assert_eq!(entry_of(&table(), "abandon"), Err(Skip::Readable));
    }

    #[test]
    fn a_final_n_becomes_kana_n_like_when_committing() {
        // `abdomen` は、打っている途中は `あｂどめｎ`、確定のときの読みは `あｂどめん`
        let (reading, surface) = entry_of(&table(), "abdomen").unwrap();
        assert_eq!(surface, "abdomen");
        assert!(
            reading.ends_with('ん') && reading.contains('ｂ'),
            "{reading}"
        );
    }

    #[test]
    fn inflected_forms_follow_the_spelling_rules() {
        assert_eq!(plural("status"), "statuses");
        assert_eq!(plural("branch"), "branches");
        assert_eq!(plural("study"), "studies");
        assert_eq!(plural("day"), "days");
        assert_eq!(past("allow"), "allowed");
        assert_eq!(past("merge"), "merged");
        assert_eq!(past("stop"), "stopped");
        assert_eq!(past("visit"), "visited");
        assert_eq!(past("study"), "studied");
        assert_eq!(ing("run"), "running");
        assert_eq!(ing("merge"), "merging");
        assert_eq!(ing("see"), "seeing");
        assert_eq!(ing("lie"), "lying");
        assert_eq!(ing("push"), "pushing");
    }

    #[test]
    fn forms_depend_on_the_kind_and_irregular_pasts() {
        let verb = Kind::of_meaning("《他》…を許す / 《自》");
        assert!(verb.verb && !verb.noun);
        assert_eq!(
            forms("allow", verb, false),
            ["allows", "allowed", "allowing"]
        );
        // 不規則な過去形が見出しにあれば、ed を作らない
        assert_eq!(forms("run", verb, true), ["runs", "running"]);
        let noun = Kind::of_meaning("《C》『地位』 / 《U》");
        assert_eq!(forms("status", noun, false), ["statuses"]);
        // 過去形の見出しそのもの(「eatの過去」)は、動詞として活用しない
        assert!(!Kind::of_meaning("《動》eatの過去形").verb);
        assert_eq!(irregular_base("《動》eatの過去形"), ["eat"]);
        assert_eq!(
            irregular_base("《C》住所 / 《動》abideの過去・過去分詞"),
            ["abide"]
        );
    }

    #[test]
    fn the_terms_list_has_lowercase_words_tags_and_surfaces() {
        let list = parse_terms("# メモ\n\ngithub\ncommit\tnv\nnetflix\t\tNetflix\n").unwrap();
        assert_eq!(list[0].word, "github");
        assert_eq!(list[0].kind, Kind::default());
        assert_eq!(
            list[1].kind,
            Kind {
                noun: true,
                verb: true
            }
        );
        assert_eq!(list[2].surface.as_deref(), Some("Netflix"));
        assert!(parse_terms("GitHub\n").is_err());
        assert!(parse_terms("go\n").is_err());
        // 表記は、小文字にすると語と同じもの
        assert!(parse_terms("netflix\t\tHulu\n").is_err());
        // リポジトリの一覧も読める
        let ours = parse_terms(include_str!("../../../data/english/terms.txt")).unwrap();
        assert!(ours.iter().any(|t| t.word == "github"));
        assert!(ours.iter().any(|t| t.surface.as_deref() == Some("Netflix")));
        // 同じ語を、2 回書いていない
        let words: BTreeSet<&str> = ours.iter().map(|t| t.word.as_str()).collect();
        assert_eq!(words.len(), ours.len());
    }

    /// 配る一覧(英語版 Wiktionary の語)が、形のとおりで、ほかの一覧と重ならない。
    #[test]
    fn the_wiktionary_word_list_parses_and_does_not_repeat_the_others() {
        let list = |text| -> Vec<String> {
            let terms = parse_terms(text).unwrap();
            terms.into_iter().map(|t| t.word).collect()
        };
        let words = list(include_str!("../../../data/english/wiktionary-words.tsv"));
        assert!(words.len() > 10_000);
        let words: BTreeSet<String> = words.into_iter().collect();
        for other in [
            include_str!("../../../data/english/wikipedia-words.tsv"),
            include_str!("../../../data/english/terms.txt"),
        ] {
            assert!(list(other).iter().all(|w| !words.contains(w)));
        }
        assert!(words.contains("codec") && words.contains("rescheduling"));
    }

    /// 配る一覧(英語版 Wikipedia の語)が、形のとおりで、英単語の辞書と重ならない。
    #[test]
    fn the_wikipedia_word_list_parses_and_does_not_repeat_the_terms() {
        let wiki = parse_terms(include_str!("../../../data/english/wikipedia-words.tsv")).unwrap();
        let terms = parse_terms(include_str!("../../../data/english/terms.txt")).unwrap();
        assert!(wiki.len() > 10_000);
        let words: BTreeSet<&str> = wiki.iter().map(|t| t.word.as_str()).collect();
        assert_eq!(words.len(), wiki.len());
        assert!(terms.iter().all(|t| !words.contains(t.word.as_str())));
        // 知っている語を打つ途中や、助詞をつけたときに、切る所がずれる語は入れない(`cat|ha`、`kubernetes|ha`)
        for bad in [
            "cath",
            "kubernete",
            "architec",
            "singha",
            "claudette",
            "liam",
        ] {
            assert!(!words.contains(bad), "{bad}");
        }
    }

    #[test]
    fn longer_words_cost_less_down_to_the_minimum() {
        let rule = CostRule::default();
        assert!(rule.cost(3) > rule.cost(6));
        assert_eq!(rule.cost(30), 3500);
    }
}

//! ローマ字 → ひらがな の変換。
//!
//! 2つの部品からなる。
//! - [`RomajiTable`] … ローマ字表(`入力 → 出力 + 残り` のルールの集まり)
//! - [`Composer`] … 1文字ずつ入力を受け取り、確定したかなと、まだ確定していないローマ字を持つ
//!
//! # 変換の決まり
//! 入力のうち、まだかなになっていない部分を「保留中のローマ字」(pending)と呼ぶ。
//! 1文字入るたびに次のように処理する。
//!
//! 1. 保留中のローマ字が、表のどれかのルールの「途中」なら(例: `ky` は `kya` の途中)、次の文字を待つ
//! 2. そうでなければ、保留中のローマ字の先頭から、表にある一番長いものを確定させる
//!    (例: `nk` は `nk` で始まるルールがないので、`n` → `ん` を確定し、`k` を保留に戻す)
//! 3. 先頭がどのルールにも当てはまらなければ、先頭の1文字をそのまま出す(数字・大文字など)
//!
//! 入力を終えるとき([`Composer::flush`])は 1 を飛ばして、保留中のものをすべて確定させる。
//! このため `n` は、次の文字が来るか flush するまで「ん」にならない。

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// 組み込みのローマ字表。
// `include_str!` はコンパイル時にファイルの中身を `&'static str`(プログラムに埋め込まれた文字列)として取り込む。
// パスはこのソースファイルからの相対パス。実行時にファイルを探さなくて済む
const BUILTIN_TABLE: &str = include_str!("../../../data/romaji/default.tsv");

/// ローマ字表の1つのルール。
// `#[derive(...)]` は、よく使う機能(表示・複製・比較)を自動で実装させる指定
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// 確定する文字列(例: `kk` なら `っ`)
    pub output: String,
    /// 確定したあと保留に戻すローマ字(例: `kk` なら `k`)。ないときは空文字列
    pub rest: String,
}

/// ローマ字表。
#[derive(Debug, Clone)]
pub struct RomajiTable {
    /// 入力 → ルール
    rules: HashMap<String, Rule>,
    /// どれかのルールの入力の「途中」になっている文字列の集合。
    /// 例: ルール `kya` があれば `k` と `ky` が入る(`kya` 自身は入らない)
    prefixes: HashSet<String>,
}

/// ローマ字表の読み込みに失敗したときのエラー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    /// 何行目か(1始まり)
    pub line: usize,
    pub message: String,
}

// `Display` を実装すると `println!("{}", err)` や `err.to_string()` で表示できるようになる
impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ローマ字表の {} 行目: {}", self.line, self.message)
    }
}

// `std::error::Error` を実装しておくと、`Box<dyn Error>` などの汎用のエラー型に入れられる。
// 中身は `Display` と `Debug` があれば空でよい
impl std::error::Error for TableError {}

impl RomajiTable {
    /// 組み込みのローマ字表を読み込む。
    pub fn builtin() -> RomajiTable {
        // `expect` は `Err` のときにメッセージ付きでプログラムを止める(パニック)。
        // 組み込みの表が壊れていたらテストで必ず気づくので、ここでは止めてよい
        RomajiTable::parse(BUILTIN_TABLE).expect("組み込みのローマ字表が壊れている")
    }

    /// TSV 形式のローマ字表を読み込む。形式は `data/romaji/default.tsv` の先頭のコメントを参照。
    // 戻り値の `Result<T, E>` は「成功なら `Ok(T)`、失敗なら `Err(E)`」のどちらかを表す型
    pub fn parse(text: &str) -> Result<RomajiTable, TableError> {
        let mut rules = HashMap::new();
        let mut prefixes = HashSet::new();

        // `lines()` は改行で区切る。行末の `\r\n` の `\r` も取り除いてくれる。
        // `enumerate()` は (番号, 要素) の組を順に返す。番号は 0 始まり
        for (index, line) in text.lines().enumerate() {
            let line_no = index + 1;
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let fields: Vec<&str> = line.split('\t').collect();
            // スライスのパターンマッチ。要素が2つか3つかで場合分けし、中身を変数に取り出す。
            // `&str` の要素を `*` で取り出している(`fields.as_slice()` の要素は `&&str` になるため)
            let (input, output, rest) = match fields.as_slice() {
                [input, output] => (*input, *output, ""),
                [input, output, rest] => (*input, *output, *rest),
                _ => {
                    return Err(TableError {
                        line: line_no,
                        message: format!(
                            "列の数が {} 個です(2個か3個にしてください)",
                            fields.len()
                        ),
                    });
                }
            };

            if input.is_empty() || output.is_empty() {
                return Err(TableError {
                    line: line_no,
                    message: "入力と出力は空にできません".to_string(),
                });
            }
            // 残りは入力の末尾と一致し、入力より短くなければならない。
            // こうしておくと、確定するたびに保留中のローマ字が必ず短くなるので、処理が無限に続かない
            let rest_is_valid =
                rest.is_empty() || (input.ends_with(rest) && rest.len() < input.len());
            if !rest_is_valid {
                return Err(TableError {
                    line: line_no,
                    message: format!(
                        "残り「{rest}」は、入力「{input}」の末尾と一致し、入力より短くしてください"
                    ),
                });
            }
            if rules.contains_key(input) {
                return Err(TableError {
                    line: line_no,
                    message: format!("入力「{input}」が重複しています"),
                });
            }

            // 入力の「途中」をすべて登録する。
            // `char_indices()` は (バイト位置, 文字) を返す。日本語などは1文字が複数バイトなので、
            // 文字列を切るときは文字の境目のバイト位置を使う必要がある(途中で切るとパニックになる)。
            // `skip(1)` で位置 0(空文字列になる)を飛ばす
            for (end, _) in input.char_indices().skip(1) {
                prefixes.insert(input[..end].to_string());
            }

            rules.insert(
                input.to_string(),
                Rule {
                    output: output.to_string(),
                    rest: rest.to_string(),
                },
            );
        }

        Ok(RomajiTable { rules, prefixes })
    }

    /// 入力にぴったり一致するルールを返す。
    // `Option<&Rule>` は「あれば `Some(&Rule)`、なければ `None`」
    pub fn get(&self, input: &str) -> Option<&Rule> {
        self.rules.get(input)
    }

    /// `input` に文字を足すと、まだどれかのルールになりうるか。
    pub fn can_extend(&self, input: &str) -> bool {
        self.prefixes.contains(input)
    }

    /// ルールの数。
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// ルールが1つもないか。
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// すべてのルールを (入力, ルール) の組で返す。順番は決まっていない。
    // `impl Iterator<Item = ...>` は「具体的な型は書かないが、こういう要素を返すイテレーター」という意味
    pub fn rules(&self) -> impl Iterator<Item = (&str, &Rule)> {
        self.rules
            .iter()
            .map(|(input, rule)| (input.as_str(), rule))
    }
}

/// ローマ字とかなの対応の1つ分。
///
/// すべての `Chunk` の `romaji` を順につなぎ、最後に保留中のローマ字を足すと、入力した文字列と同じになる。
/// これを使うと、かなの何文字目が入力の何文字目にあたるかがわかる(カーソル移動や Backspace に使う)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// このかなを作るのに使った入力(例: `kyo`)。促音なら `kk` のうちの最初の `k` だけ
    pub romaji: String,
    /// 確定したかな(例: `きょ`)。表にない文字はそのまま入る
    pub kana: String,
}

/// 1文字ずつローマ字を受け取って、ひらがなにしていく。
#[derive(Debug, Clone)]
pub struct Composer {
    // `Arc` は参照カウント付きのポインタ。中身を複製せずに、複数の Composer で同じ表を共有できる。
    // 借用(`&RomajiTable`)で持つとライフタイム注釈が必要になるので、ここでは Arc を使う
    table: Arc<RomajiTable>,
    chunks: Vec<Chunk>,
    pending: String,
}

impl Composer {
    pub fn new(table: Arc<RomajiTable>) -> Composer {
        Composer {
            table,
            chunks: Vec::new(),
            pending: String::new(),
        }
    }

    /// 1文字入力する。
    pub fn push(&mut self, c: char) {
        self.pending.push(c);
        self.settle(false);
    }

    /// 文字列を1文字ずつ入力する。
    pub fn push_str(&mut self, s: &str) {
        for c in s.chars() {
            self.push(c);
        }
    }

    /// 保留中のローマ字をすべて確定させる(入力を終えたとき)。
    /// 表にない並び(例: `ky`)は、そのままの文字で確定する。
    pub fn flush(&mut self) {
        self.settle(true);
    }

    /// 確定したかな。
    pub fn kana(&self) -> String {
        // `collect()` はイテレーターの要素を集めて1つの値にする。ここでは `&str` を連結して `String` にする
        self.chunks
            .iter()
            .map(|chunk| chunk.kana.as_str())
            .collect()
    }

    /// まだかなになっていないローマ字(例: `kyouh` を入力したあとの `h`)。
    pub fn pending(&self) -> &str {
        &self.pending
    }

    /// 画面に出す文字列。確定したかなのあとに、保留中のローマ字をそのまま付ける(例: `きょうh`)。
    pub fn preedit(&self) -> String {
        let mut text = self.kana();
        text.push_str(&self.pending);
        text
    }

    /// ローマ字とかなの対応。
    // `&[Chunk]` はスライス(Vec の中身を借りて見るもの)。呼び出し側は中身を書き換えられない
    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    /// 何も入力していない状態に戻す。
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.pending.clear();
    }

    /// 何も入力していないか。
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty() && self.pending.is_empty()
    }

    /// 保留中のローマ字を、これ以上待てないところまで確定させる。
    /// `flush` が true なら、続きがありうる場合でも待たずに確定させる。
    fn settle(&mut self, flush: bool) {
        while !self.pending.is_empty() {
            if !flush && self.table.can_extend(&self.pending) {
                // まだ続きの文字でルールになりうるので待つ
                break;
            }
            // `std::mem::take` は中身を取り出し、元の場所を空(String なら "")にする。
            // `self.pending` を借りたまま `self` を書き換えることはできないので、いったん外に出す
            let pending = std::mem::take(&mut self.pending);
            self.pending = self.resolve_front(&pending);
        }
    }

    /// `pending` の先頭を1つ確定させて chunks に足し、確定しなかった残りを返す。
    /// 返す文字列は必ず `pending` より短い(だから `settle` のループは必ず終わる)。
    fn resolve_front(&mut self, pending: &str) -> String {
        // 先頭からの長さの候補(文字の境目のバイト位置)を、長い順に試す。
        // `pending.len()`(全体)も含め、0(空)は含めない
        let mut ends: Vec<usize> = pending.char_indices().map(|(i, _)| i).skip(1).collect();
        ends.push(pending.len());

        // `.iter().rev()` は逆順にたどる。`&end` は要素(`&usize`)の中身を取り出すパターン
        for &end in ends.iter().rev() {
            let head = &pending[..end];
            // `if let Some(x) = ...` は「Some のときだけ中身を x に取り出して実行する」書き方
            if let Some(rule) = self.table.get(head) {
                // 残りは入力の末尾なので、それを除いた部分がこのかなに使った入力になる
                let used = &head[..head.len() - rule.rest.len()];
                let mut next = rule.rest.clone();
                next.push_str(&pending[end..]);
                self.chunks.push(Chunk {
                    romaji: used.to_string(),
                    kana: rule.output.clone(),
                });
                return next;
            }
        }

        // どの長さでもルールがない → 先頭の1文字をそのまま確定させる。
        // `pending` は空でない(呼び出し元で確認済み)ので、`ends[0]` は先頭の1文字の終わりの位置
        let first_end = ends[0];
        self.chunks.push(Chunk {
            romaji: pending[..first_end].to_string(),
            kana: pending[..first_end].to_string(),
        });
        pending[first_end..].to_string()
    }
}

/// ローマ字の文字列をまとめてひらがなにする(組み込みの表を使う)。
///
/// 呼ぶたびに表を読み込むので、何度も呼ぶなら [`Composer`] を使うこと。
pub fn romaji_to_hiragana(input: &str) -> String {
    let mut composer = Composer::new(Arc::new(RomajiTable::builtin()));
    composer.push_str(input);
    composer.flush();
    composer.kana()
}

// `#[cfg(test)]` を付けたモジュールは `cargo test` のときだけコンパイルされる
#[cfg(test)]
mod tests {
    // `super::*` で、親モジュール(このファイルの上の部分)の名前をすべて使えるようにする
    use super::*;

    fn conv(input: &str) -> String {
        romaji_to_hiragana(input)
    }

    #[test]
    fn basic_words() {
        assert_eq!(conv("kyouha"), "きょうは");
        assert_eq!(conv("watashihagakuseidesu"), "わたしはがくせいです");
        assert_eq!(conv("tsukue"), "つくえ");
        assert_eq!(conv("fairu"), "ふぁいる");
        assert_eq!(conv("vaiorin"), "ゔぁいおりん");
        assert_eq!(conv("thi-mu"), "てぃーむ");
    }

    #[test]
    fn n_handling() {
        // 子音の前の n は「ん」
        assert_eq!(conv("kanji"), "かんじ");
        assert_eq!(conv("shinbun"), "しんぶん");
        // 最後の n は flush で「ん」になる
        assert_eq!(conv("hon"), "ほん");
        // 母音の前で「ん」にしたいときは nn か n'
        assert_eq!(conv("kani"), "かに");
        assert_eq!(conv("kanni"), "かんい");
        assert_eq!(conv("kan'i"), "かんい");
        assert_eq!(conv("konnnichiha"), "こんにちは");
        // nn は2つで「ん」になるので、n を2つだけ打つと次の i は「い」になる
        assert_eq!(conv("konnichiha"), "こんいちは");
        // ny は「にゃ」などの途中なので待つ
        assert_eq!(conv("konnyaku"), "こんやく");
        assert_eq!(conv("konnnyaku"), "こんにゃく");
    }

    #[test]
    fn sokuon() {
        assert_eq!(conv("gakkou"), "がっこう");
        assert_eq!(conv("kitte"), "きって");
        assert_eq!(conv("zasshi"), "ざっし");
        assert_eq!(conv("matcha"), "まっちゃ");
        assert_eq!(conv("macchi"), "まっち");
        assert_eq!(conv("ltu"), "っ");
        assert_eq!(conv("xtsu"), "っ");
    }

    #[test]
    fn small_kana() {
        assert_eq!(conv("xa"), "ぁ");
        assert_eq!(conv("lyu"), "ゅ");
        assert_eq!(conv("xwa"), "ゎ");
    }

    #[test]
    fn symbols() {
        assert_eq!(conv("ra-men"), "らーめん");
        assert_eq!(conv("hai,soudesu."), "はい、そうです。");
        assert_eq!(conv("[kagi]"), "「かぎ」");
        assert_eq!(conv("hontou?"), "ほんとう？");
        assert_eq!(conv("z/"), "・");
    }

    #[test]
    fn characters_not_in_table_pass_through() {
        assert_eq!(conv("2026nen"), "2026ねん");
        // 大文字は表にないのでそのまま出る(あとに続く小文字は変換される)
        assert_eq!(conv("Abc"), "Abc");
        // 途中までしかない並びは、flush でそのまま出る
        assert_eq!(conv("ky"), "ky");
        // 日本語の文字もそのまま
        assert_eq!(conv("あka"), "あか");
    }

    #[test]
    fn pending_and_preedit() {
        let mut composer = Composer::new(Arc::new(RomajiTable::builtin()));
        composer.push_str("kyouh");
        assert_eq!(composer.kana(), "きょう");
        assert_eq!(composer.pending(), "h");
        assert_eq!(composer.preedit(), "きょうh");

        composer.push('a');
        assert_eq!(composer.preedit(), "きょうは");
        assert_eq!(composer.pending(), "");

        // n は次の文字が来るまで保留される
        composer.push('n');
        assert_eq!(composer.preedit(), "きょうはn");
        composer.flush();
        assert_eq!(composer.preedit(), "きょうはん");

        composer.clear();
        assert!(composer.is_empty());
    }

    #[test]
    fn chunks_map_romaji_to_kana() {
        let mut composer = Composer::new(Arc::new(RomajiTable::builtin()));
        composer.push_str("gakkou");
        composer.flush();
        // `Chunk` を作る手間を減らすための小さな関数(クロージャ)
        let chunk = |romaji: &str, kana: &str| Chunk {
            romaji: romaji.to_string(),
            kana: kana.to_string(),
        };
        assert_eq!(
            composer.chunks(),
            &[
                chunk("ga", "が"),
                chunk("k", "っ"),
                chunk("ko", "こ"),
                chunk("u", "う"),
            ]
        );
    }

    #[test]
    fn chunks_always_cover_the_input() {
        let table = Arc::new(RomajiTable::builtin());
        let inputs = [
            "kyouhaiitenkidesune",
            "konnnichiha",
            "matcha",
            "kan'i",
            "2026nen12gatu",
            "ky",
            "xyzzy",
            "GitHubnipusshusuru",
            "tchi",
            "n",
        ];
        for input in inputs {
            let mut composer = Composer::new(Arc::clone(&table));
            for c in input.chars() {
                composer.push(c);
                // 入力の途中でも、chunks の romaji + 保留中のローマ字 = ここまでの入力 になっている
                let romaji: String = composer
                    .chunks()
                    .iter()
                    .map(|c| c.romaji.as_str())
                    .collect();
                let typed = format!("{romaji}{}", composer.pending());
                assert!(input.starts_with(&typed), "{input}: {typed}");
            }
            composer.flush();
            let romaji: String = composer
                .chunks()
                .iter()
                .map(|c| c.romaji.as_str())
                .collect();
            assert_eq!(romaji, input);
            assert_eq!(composer.pending(), "");
        }
    }

    #[test]
    fn every_rule_without_rest_converts_on_its_own() {
        // 「残り」のないルールは、その入力だけを打てば出力になるはず(表の書き間違いの検出)
        let table = Arc::new(RomajiTable::builtin());
        for (input, rule) in table.rules() {
            if !rule.rest.is_empty() {
                continue;
            }
            let mut composer = Composer::new(Arc::clone(&table));
            composer.push_str(input);
            composer.flush();
            assert_eq!(composer.kana(), rule.output, "入力: {input}");
        }
    }

    #[test]
    fn parse_accepts_crlf_and_comments() {
        let table = RomajiTable::parse("# コメント\r\n\r\nka\tか\r\nkk\tっ\tk\r\n").unwrap();
        assert_eq!(table.len(), 2);
        assert_eq!(table.get("kk").unwrap().rest, "k");
        assert!(table.can_extend("k"));
        assert!(!table.can_extend("ka"));
    }

    #[test]
    fn parse_rejects_bad_tables() {
        // `unwrap_err` は Err の中身を取り出す(Ok ならパニック)
        let err = RomajiTable::parse("ka\tか\nka\tカ\n").unwrap_err();
        assert_eq!(err.line, 2);

        // 残りが入力の末尾でない
        assert!(RomajiTable::parse("kk\tっ\tt\n").is_err());
        // 残りが入力と同じ長さ(これを許すと無限ループになる)
        assert!(RomajiTable::parse("k\tっ\tk\n").is_err());
        // 列が多すぎる
        assert!(RomajiTable::parse("ka\tか\t\tx\n").is_err());
        // 出力が空
        assert!(RomajiTable::parse("ka\t\n").is_err());
    }
}

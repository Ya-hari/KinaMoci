//! 変換(読み → 漢字かな混じり)。ラティスを作り、ビタビ探索で1位の並び方を選ぶ。
//!
//! 並び方のコストは、語のコストと、隣り合う語の連接コスト(前の語の右 ID と次の語の左 ID の組で決まる)の合計。
//! 文の始め(BOS)と終わり(EOS)も、品詞 ID 0 の語として連接コストに入れる。
//! コストの合計が一番小さい並び方が1位。
//! 不自然な並び方には、ペナルティ([`crate::penalty`])も足す。

use std::fmt;

use kinamoci_dict::{Connection, Dictionary};

use crate::lattice::{Lattice, Node, Origin, UnknownWord};
use crate::penalty::{Penalties, PosKinds};

/// 文の始め・終わり(BOS/EOS)の品詞 ID。Mozc の id.def でも 0。
pub const BOS_EOS_ID: u16 = 0;

/// 辞書にない読みに使う品詞の名前(連接表の品詞の一覧から探す)。
pub const UNKNOWN_POS_NAME: &str = "名詞,一般,*,*,*,*,*";

/// 辞書にない読みの、1文字あたりのコスト。
pub const UNKNOWN_COST: i16 = 10000;

/// 変換器を作るときのエラー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// `index` 番目の辞書の品詞体系の ID が、連接表と違う
    PosSystemMismatch { index: usize },
    /// 連接表の品詞の一覧に [`UNKNOWN_POS_NAME`] がない
    UnknownPosNotFound,
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConvertError::PosSystemMismatch { index } => write!(
                f,
                "{} 番目の辞書と連接表の品詞体系の ID が違います(組み合わせが正しくありません)",
                index + 1
            ),
            ConvertError::UnknownPosNotFound => write!(
                f,
                "連接表の品詞の一覧に「{UNKNOWN_POS_NAME}」がありません(辞書にない読みに使う品詞)"
            ),
        }
    }
}

impl std::error::Error for ConvertError {}

/// 変換結果の1語。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub reading: String,
    pub surface: String,
    pub left_id: u16,
    pub right_id: u16,
    /// 語のコスト(連接コストは含まない)
    pub word_cost: i16,
    /// 語に足したペナルティ(記号など。語と語の間のペナルティは含まない)
    pub penalty: i16,
    pub origin: Origin,
}

/// 変換結果(1つの並び方)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversion {
    pub segments: Vec<Segment>,
    /// 語のコスト・連接コスト(BOS・EOS を含む)・ペナルティの合計
    pub cost: i64,
}

impl Conversion {
    /// 変換結果の文字列(各語の表記をつなげたもの)。
    pub fn text(&self) -> String {
        self.segments.iter().map(|s| s.surface.as_str()).collect()
    }
}

/// 変換器。辞書と連接表を持つ。
pub struct Converter {
    dictionaries: Vec<Dictionary>,
    connection: Connection,
    unknown: UnknownWord,
    penalties: Penalties,
    pos_kinds: PosKinds,
}

impl Converter {
    /// 辞書と連接表から変換器を作る。辞書と連接表の品詞体系の ID が同じか確かめる。
    /// 辞書にない読みには、連接表の [`UNKNOWN_POS_NAME`] の品詞と [`UNKNOWN_COST`] を使う。
    pub fn new(
        dictionaries: Vec<Dictionary>,
        connection: Connection,
    ) -> Result<Converter, ConvertError> {
        let id = (0..connection.pos_name_count())
            .find(|&id| connection.pos_name(id as u16) == Some(UNKNOWN_POS_NAME))
            .ok_or(ConvertError::UnknownPosNotFound)? as u16;
        let unknown = UnknownWord {
            left_id: id,
            right_id: id,
            cost: UNKNOWN_COST,
        };
        Converter::with_unknown_word(dictionaries, connection, unknown)
    }

    /// 辞書にない読みの品詞とコストを指定して、変換器を作る。
    pub fn with_unknown_word(
        dictionaries: Vec<Dictionary>,
        connection: Connection,
        unknown: UnknownWord,
    ) -> Result<Converter, ConvertError> {
        // `position` は条件に合う最初の要素の添字を返す
        if let Some(index) = dictionaries
            .iter()
            .position(|d| d.pos_system_id() != connection.pos_system_id())
        {
            return Err(ConvertError::PosSystemMismatch { index });
        }
        Ok(Converter {
            pos_kinds: PosKinds::from_connection(&connection),
            dictionaries,
            connection,
            unknown,
            penalties: Penalties::default(),
        })
    }

    /// 辞書にない読みに使う品詞とコスト。
    pub(crate) fn unknown_word(&self) -> UnknownWord {
        self.unknown
    }

    /// ペナルティの大きさ。
    pub fn penalties(&self) -> Penalties {
        self.penalties
    }

    /// ペナルティの大きさを変える(評価で値を比べるときなど)。
    pub fn set_penalties(&mut self, penalties: Penalties) {
        self.penalties = penalties;
    }

    /// 連接表。
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// 辞書の一覧(渡した順)。
    pub fn dictionaries(&self) -> &[Dictionary] {
        &self.dictionaries
    }

    /// 読みのラティスを作る。節点のペナルティ(記号など)もここで足す。
    pub fn lattice(&self, reading: &str) -> Lattice {
        self.lattice_filtered(reading, &|_| true)
    }

    /// 表記が `keep` に合う辞書の語だけで、読みのラティスを作る([`Lattice::build_filtered`])。
    pub fn lattice_filtered(&self, reading: &str, keep: &dyn Fn(&str) -> bool) -> Lattice {
        let mut lattice = Lattice::build_filtered(reading, &self.dictionaries, self.unknown, keep);
        let len = lattice.len();
        for node in lattice.nodes_mut() {
            let whole = node.start == 0 && node.end == len;
            node.penalty = self.penalties.node(node, whole);
        }
        lattice
    }

    /// 読み(ひらがな)を変換し、1位の並び方を返す。
    pub fn convert(&self, reading: &str) -> Conversion {
        let lattice = self.lattice(reading);
        self.best_path(&lattice)
    }

    /// 前の語の右 ID と次の語の左 ID の連接コスト。
    pub(crate) fn link(&self, right_id: u16, left_id: u16) -> i64 {
        // 表の外の ID は INVALID_COST(とても大きい値)になり、選ばれにくくなる
        i64::from(self.connection.cost(right_id, left_id))
    }

    /// 文の始めから、最初の節点 `first` へつなぐコスト。
    pub(crate) fn bos_cost(&self, first: &Node) -> i64 {
        self.link(BOS_EOS_ID, first.left_id)
    }

    /// 節点 `prev` から `next` へつなぐコスト(連接コストと、語と語の間のペナルティ)。
    pub(crate) fn transition_cost(&self, prev: &Node, next: &Node) -> i64 {
        self.link(prev.right_id, next.left_id) + self.penalties.between(&self.pos_kinds, prev, next)
    }

    /// 最後の節点 `last` から、文の終わりへつなぐコスト。
    pub(crate) fn eos_cost(&self, last: &Node) -> i64 {
        self.link(last.right_id, BOS_EOS_ID) + self.penalties.at_end(&self.pos_kinds, last)
    }

    /// ビタビ探索の前向きの計算。節点ごとに、文の始めからその節点まで(その節点の語のコストを含む)の
    /// 一番安いコストと、その道で1つ前の節点の番号を返す。
    ///
    /// 戻り値の `[id]` は、1つ前が文の始め(BOS)なら `Some((コスト, None))`、
    /// どこからもたどり着けない節点なら `None`。N-best([`crate::nbest`])でも使う。
    pub(crate) fn forward(&self, lattice: &Lattice) -> Vec<Option<(i64, Option<usize>)>> {
        let mut best: Vec<Option<(i64, Option<usize>)>> = vec![None; lattice.nodes().len()];
        for start in 0..lattice.len() {
            for &id in lattice.starts_at(start) {
                let node = lattice.node(id);
                let word = node.total_cost();
                best[id] = if start == 0 {
                    Some((self.bos_cost(node) + word, None))
                } else {
                    // 位置 start で終わる節点(=この節点の直前に来られる節点)から、一番安いものを選ぶ
                    let mut found: Option<(i64, Option<usize>)> = None;
                    for &prev in lattice.ends_at(start) {
                        // `let Some(..) = .. else { continue }` で、たどり着けない節点は飛ばす
                        let Some((prev_cost, _)) = best[prev] else {
                            continue;
                        };
                        let total =
                            prev_cost + self.transition_cost(lattice.node(prev), node) + word;
                        // `is_none_or` は「None か、中身が条件を満たす」。同じコストなら先に見つけたほうを残す
                        if found.is_none_or(|(cost, _)| total < cost) {
                            found = Some((total, Some(prev)));
                        }
                    }
                    found
                };
            }
        }
        best
    }

    /// ビタビ探索で、コストの合計が一番小さい並び方を選ぶ。
    ///
    /// 節点を始まりの位置の順に見ていき、各節点について「文の始めからその節点までの一番安い道」の
    /// コストと、その道で1つ前の節点を覚える。節点 X の一番安い道は、X の直前で終わる節点 P のうち
    /// 「P までの一番安い道 + P と X の連接コスト」が一番小さいものを通る。
    /// 最後に文の終わりから1つ前の節点をたどり直すと、一番安い並び方がわかる。
    pub fn best_path(&self, lattice: &Lattice) -> Conversion {
        let n = lattice.len();
        if n == 0 {
            return Conversion {
                segments: Vec::new(),
                cost: self.link(BOS_EOS_ID, BOS_EOS_ID),
            };
        }

        let best = self.forward(lattice);

        // 文の終わり(EOS)につなぐ
        let mut last: Option<(i64, usize)> = None;
        for &id in lattice.ends_at(n) {
            let Some((cost, _)) = best[id] else { continue };
            let total = cost + self.eos_cost(lattice.node(id));
            if last.is_none_or(|(best_total, _)| total < best_total) {
                last = Some((total, id));
            }
        }
        // どの位置にも1文字の語を置いているので、文の終わりには必ずたどり着ける
        let (cost, mut id) = last.expect("ラティスには必ず文の終わりまでの道がある");

        // 1つ前の節点を文の始めまでたどり、逆順に並べ直す
        let mut path = vec![id];
        while let Some((_, Some(prev))) = best[id] {
            path.push(prev);
            id = prev;
        }
        path.reverse();

        Conversion {
            segments: path
                .iter()
                .map(|&id| segment(lattice, lattice.node(id)))
                .collect(),
            cost,
        }
    }
}

pub(crate) fn segment(lattice: &Lattice, node: &Node) -> Segment {
    Segment {
        reading: lattice.reading(node.start, node.end),
        surface: node.surface.clone(),
        left_id: node.left_id,
        right_id: node.right_id,
        word_cost: node.cost,
        penalty: node.penalty,
        origin: node.origin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::penalty::Penalties;
    use crate::testutil::mini;
    use kinamoci_dict::{ConnectionBuilder, DictionaryBuilder};

    fn convert(reading: &str) -> String {
        mini().convert(reading).text()
    }

    #[test]
    fn converts_sentences() {
        assert_eq!(convert("きょうはいいてんきですね"), "今日はいい天気ですね");
        assert_eq!(convert("わたしはがくせいです"), "私は学生です");
        assert_eq!(convert("こどもとあそぶ"), "子供と遊ぶ");
        assert_eq!(convert("きなもち"), "KinaMoci");
    }

    #[test]
    fn connection_cost_changes_the_result() {
        // 「京都」1語のほうが「今日」+「と」より安い(格助詞で文が終わるのはつながりにくい)
        assert_eq!(convert("きょうと"), "京都");
        // 後ろに動詞が来ると、「今日」+「と」+「遊ぶ」のほうが安くなる
        assert_eq!(convert("きょうとあそぶ"), "今日と遊ぶ");
    }

    #[test]
    fn segments_and_cost() {
        let result = mini().convert("きょうは");
        let readings: Vec<&str> = result.segments.iter().map(|s| s.reading.as_str()).collect();
        assert_eq!(readings, ["きょう", "は"]);
        // BOS→今日 200 + 今日 3000 + 今日→は 100 + は 100 + は→EOS 4000
        assert_eq!(result.cost, 7400);
        assert_eq!(
            result.segments[0].origin,
            Origin::Dictionary {
                dictionary: 0,
                source: 0
            }
        );
    }

    #[test]
    fn unknown_reading_falls_back_to_single_chars() {
        // 辞書にない読みは、1文字ずつそのまま出す
        let result = mini().convert("あるぱか");
        assert_eq!(result.text(), "あるぱか");
        assert_eq!(result.segments.len(), 4);
        assert!(result.segments.iter().all(|s| s.origin == Origin::Unknown));
        // 読みに使えない文字(漢字)が混ざっていても変換できる
        assert_eq!(convert("餅きなこ"), "餅きな粉");
    }

    #[test]
    fn empty_reading() {
        let result = mini().convert("");
        assert!(result.segments.is_empty());
        assert_eq!(result.text(), "");
    }

    #[test]
    fn rejects_mismatched_pos_system() {
        let conn_text = include_str!("../../../data/testdict/mini-connection.tsv");
        let connection = Connection::from_bytes(
            ConnectionBuilder::from_text(conn_text)
                .unwrap()
                .build()
                .unwrap(),
        )
        .unwrap();
        let dict = Dictionary::from_bytes(DictionaryBuilder::new(12345).build().unwrap()).unwrap();
        assert_eq!(
            Converter::new(vec![dict], connection).err(),
            Some(ConvertError::PosSystemMismatch { index: 0 })
        );
    }

    #[test]
    fn requires_unknown_pos() {
        let connection = Connection::from_bytes(
            ConnectionBuilder::from_text("pos\t0\tBOS/EOS\n")
                .unwrap()
                .build()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            Converter::new(Vec::new(), connection).err(),
            Some(ConvertError::UnknownPosNotFound)
        );
    }

    /// ラティスから、位置 `start` で始まる、表記が `surface` の辞書の語を探す。
    fn find<'a>(lattice: &'a Lattice, start: usize, surface: &str) -> &'a Node {
        lattice
            .starts_at(start)
            .iter()
            .map(|&id| lattice.node(id))
            .find(|n| n.surface == surface && n.origin != Origin::Unknown)
            .unwrap()
    }

    #[test]
    fn symbol_penalty_only_inside_the_reading() {
        let converter = mini();
        let default = converter.penalties().symbol;
        // 読み全体が記号の語なら足さない
        assert_eq!(find(&converter.lattice("びょう"), 0, "′′").penalty, 0);
        // 読みの一部なら足す。記号でない語には足さない
        let lattice = converter.lattice("びょうびょう");
        assert_eq!(find(&lattice, 0, "′′").penalty, default);
        assert_eq!(find(&lattice, 3, "′′").penalty, default);
        assert_eq!(find(&lattice, 0, "秒").penalty, 0);
        assert_eq!(convert("びょうびょう"), "秒秒");
    }

    #[test]
    fn mixed_script_penalty() {
        let converter = mini();
        let p = i64::from(converter.penalties().mixed_script);
        let extra = |prev: &Node, next: &Node| {
            converter.transition_cost(prev, next) - converter.link(prev.right_id, next.left_id)
        };
        // ひらがな1文字の名詞「こ」と、カタカナの「ロス」
        let lattice = converter.lattice("ころす");
        assert_eq!(extra(find(&lattice, 0, "こ"), find(&lattice, 1, "ロス")), p);
        // 助詞の「は」の後ろのカタカナには足さない
        let lattice = converter.lattice("はろす");
        assert_eq!(extra(find(&lattice, 0, "は"), find(&lattice, 1, "ロス")), 0);
        // 2文字以上のひらがなの語には足さない
        let lattice = converter.lattice("いいろす");
        assert_eq!(
            extra(find(&lattice, 0, "いい"), find(&lattice, 2, "ロス")),
            0
        );
    }

    #[test]
    fn prefix_at_end_penalty() {
        let converter = mini();
        let lattice = converter.lattice("おもち");
        let prefix = find(&lattice, 0, "お");
        let extra = converter.eos_cost(prefix) - converter.link(prefix.right_id, BOS_EOS_ID);
        assert_eq!(extra, i64::from(converter.penalties().prefix_at_end));
        // 接頭詞でない語には足さない
        let noun = find(&lattice, 1, "餅");
        assert_eq!(
            converter.eos_cost(noun),
            converter.link(noun.right_id, BOS_EOS_ID)
        );
    }

    #[test]
    fn penalties_can_be_turned_off() {
        let mut converter = mini();
        let with = converter.nbest("ころす", 10);
        converter.set_penalties(Penalties::none());
        let without = converter.nbest("ころす", 10);
        let cost = |list: &[Conversion], text: &str| {
            list.iter()
                .find(|c| c.text() == text)
                .map(|c| c.cost)
                .unwrap()
        };
        assert_eq!(
            cost(&with, "こロス") - cost(&without, "こロス"),
            i64::from(Penalties::default().mixed_script)
        );
        assert_eq!(cost(&with, "殺す"), cost(&without, "殺す"));
        assert_eq!(with[0].text(), "殺す");
    }
}

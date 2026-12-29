//! 変換(読み → 漢字かな混じり)。ラティスを作り、ビタビ探索で1位の並び方を選ぶ。
//!
//! 並び方のコストは、語のコストと、隣り合う語の連接コスト(前の語の右 ID と次の語の左 ID の組で決まる)の合計。
//! 文の始め(BOS)と終わり(EOS)も、品詞 ID 0 の語として連接コストに入れる。
//! コストの合計が一番小さい並び方が1位。
//! 不自然な並び方には、ペナルティ([`crate::penalty`])も足す。

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary};

use crate::candidate_data::{CandidateData, Table};
use crate::lattice::{Lattice, Node, Origin, UnknownWord};
use crate::penalty::{Penalties, PosKinds};
use crate::ranked::RankedWord;
use crate::typed_lang::TypedLang;
use crate::userdict::{Pos, SharedUserDictionary};

/// 文の始め・終わり(BOS/EOS)の品詞 ID。Mozc の id.def でも 0。
pub const BOS_EOS_ID: u16 = 0;

/// 辞書にない読みに使う品詞の名前(連接表の品詞の一覧から探す)。
pub const UNKNOWN_POS_NAME: &str = "名詞,一般,*,*,*,*,*";

/// 辞書にない読みの、1文字あたりのコスト。
pub const UNKNOWN_COST: i16 = 10000;

/// ユーザー辞書の語を、ラティスに置くときのコスト。辞書の語(2000〜9000 くらい)より、ずっと小さくして、選ばれやすくする。
pub const USER_WORD_COST: i16 = 0;

/// ユーザー辞書の品詞の、連接表での ID。
#[derive(Debug, Clone, Copy)]
pub(crate) struct UserPosIds {
    noun: u16,
    person: u16,
    place: u16,
    org: u16,
}

impl UserPosIds {
    /// 連接表の品詞の一覧から、名前の頭が合う最初のものを探す。なければ名詞(それもなければ `fallback`)。
    pub(crate) fn from_connection(connection: &Connection, fallback: u16) -> UserPosIds {
        let find = |prefix: &str| {
            (0..connection.pos_name_count())
                .map(|id| id as u16)
                .find(|&id| {
                    connection
                        .pos_name(id)
                        .is_some_and(|n| n.starts_with(prefix))
                })
        };
        let noun = find("名詞,一般,").unwrap_or(fallback);
        UserPosIds {
            noun,
            person: find("名詞,固有名詞,人名,一般").unwrap_or(noun),
            place: find("名詞,固有名詞,地域,一般").unwrap_or(noun),
            org: find("名詞,固有名詞,組織").unwrap_or(noun),
        }
    }

    /// 品詞の (左 ID, 右 ID)。
    pub(crate) fn ids(&self, pos: Pos) -> (u16, u16) {
        let id = match pos {
            Pos::Person => self.person,
            Pos::Place => self.place,
            Pos::Org => self.org,
            Pos::Ids { left, right } => return (left, right),
            Pos::Noun | Pos::Short | Pos::Emoticon | Pos::Other => self.noun,
        };
        (id, id)
    }
}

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

/// 英単語の辞書に足す辞書パックの名前。英語版 Wikipedia から作った語(名前など)と、英語版 Wiktionary から作った語。
/// どちらも CC BY-SA なので、英単語の辞書とは分ける。
/// 語が多いので、打っている途中の英単語かどうか([`Converter::english_prefix`])には使わない(打ち間違いの直しが止まるため)。
const ENGLISH_ADDED: [&str; 2] = ["english-wiki", "english-wiktionary"];

/// 続くキーとつながると拗音になるときも、英単語の終わりとみなす読みの長さ(最後の英字を含む)。
/// これより短いと、日本語の一部と重なりやすい(`got` の `ごｔ`、`sir` の `しｒ`、`hiker` の `ひけｒ`)。
const LONG_ENGLISH_READING: usize = 4;

/// 設定(`packs.<名前>`)でオンオフできる辞書パックの名前(META の `name`)と、既定で使うか。
/// 基本の辞書はいつも使い、英単語の辞書は [`Converter::set_english_enabled`] で決める。
pub const SWITCHABLE_PACKS: [(&str, bool); 9] = [
    ("sudachi", true),
    (JMDICT, true),
    ("zipcode", true),
    (NAMES, true),
    (LITERATURE, false),
    (OTAKU, true),
    (LAW, false),
    (IT, false),
    (MEDICAL, false),
];

/// ふつうの言葉のパック(JMdict)の名前。
const JMDICT: &str = "jmdict";

/// 文学パックの名前。
const LITERATURE: &str = "literature";

/// オタクパックの名前。
const OTAKU: &str = "otaku";

/// 固有名詞パックの名前。
const NAMES: &str = "names";

/// 法律のパックの名前。
const LAW: &str = "law";

/// IT のパックの名前。
const IT: &str = "it";

/// 医療のパックの名前。
const MEDICAL: &str = "medical";

/// オンオフできる辞書パックの、辞書の番号(渡されていなければ `None`)と、使うかどうか。
struct PackSwitch {
    index: Option<usize>,
    enabled: AtomicBool,
}

/// 自作の技術用語の一覧の、出典の ID(`sources.toml`)。
const TERMS_SOURCE: &str = "kinamoci-terms";

/// 辞書の META の `sources` の並びで、出典 `id` が何番目か(エントリの出典の番号)。なければ `None`。
fn source_number(meta_json: &str, id: &str) -> Option<u8> {
    let meta = meta_json.replace(' ', "");
    let at = meta.find(&format!(r#""id":"{id}""#))?;
    u8::try_from(meta[..at].matches(r#""id":""#).count()).ok()
}

/// 変換器。辞書と連接表を持つ。
pub struct Converter {
    pub(crate) dictionaries: Vec<Dictionary>,
    pub(crate) connection: Connection,
    unknown: UnknownWord,
    penalties: Penalties,
    pos_kinds: PosKinds,
    /// 算用数字の品詞 ID(品詞の一覧になければ `None`)
    number_id: Option<u16>,
    /// ユーザー辞書の品詞(名詞・人名・地名・組織)の ID
    user_pos: UserPosIds,
    /// 利用者のユーザー辞書。あとから 1 度だけ付ける(中身は、共有していて、登録のたびに変わる)
    user_dictionary: OnceLock<SharedUserDictionary>,
    /// 利用者がファイルから取り込んで、オンにしている辞書(`crate::imported`)。動いている間に、付けたり外したりする
    imported: RwLock<Arc<[Arc<Dictionary>]>>,
    /// 英単語の辞書の番号(辞書パックの名前が `english`)
    english: Option<usize>,
    /// 英単語の辞書に足した辞書の番号([`ENGLISH_ADDED`])。英単語の辞書と一緒にオン・オフする
    english_added: [Option<usize>; ENGLISH_ADDED.len()],
    /// 英単語の辞書を使うか(設定 `conversion.english_detect`。サーバーが切り替える)
    english_enabled: AtomicBool,
    /// 設定でオンオフできる辞書パック([`SWITCHABLE_PACKS`] の順)
    packs: [PackSwitch; SWITCHABLE_PACKS.len()],
    /// オタクパックの、順位を決めた語([`crate::ranked`])
    ranked: Vec<RankedWord>,
    /// 並べ替えに使う言語モデルと重み。あとから 1 度だけ付ける(`crate::rerank`)
    pub(crate) language_model: OnceLock<(NgramModel, f64)>,
    /// 予測に出さない人名(固有名詞パックの META の `people`。`crate::people`)
    pub(crate) people: std::collections::HashSet<String>,
    /// 1 文字の予測に使う語(`crate::predict`)。予測の索引と一緒に作る
    pub(crate) first_words: OnceLock<crate::predict::FirstWords>,
    /// 候補に足す記号・絵文字などの表。付けなければ使わない
    candidate_data: OnceLock<CandidateData>,
    /// Wikipedia から作った英語のつづりの表([`Converter::attach_spellings`])
    spellings: OnceLock<String>,
    /// 打ったキーが英語か日本語かを見分ける表。付けなければ、見分けない
    typed_lang: OnceLock<TypedLang>,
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
        let named = |name: &str| {
            let key = format!(r#""name":"{name}""#);
            dictionaries
                .iter()
                .position(|d| d.meta_json().replace(' ', "").contains(&key))
        };
        // 順位を決められるのは、オタクパックの語だけ
        let ranked = named(OTAKU).map_or_else(Vec::new, |i| {
            crate::ranked::read_meta(dictionaries[i].meta_json())
        });
        let people = named(NAMES).map_or_else(Default::default, |i| {
            crate::people::read_meta(dictionaries[i].meta_json())
        });
        Ok(Converter {
            people,
            ranked,
            pos_kinds: PosKinds::from_connection(&connection),
            number_id: (0..connection.pos_name_count())
                .map(|id| id as u16)
                .find(|&id| {
                    connection
                        .pos_name(id)
                        .is_some_and(|name| name.starts_with("名詞,数,アラビア数字"))
                }),
            user_pos: UserPosIds::from_connection(&connection, unknown.left_id),
            user_dictionary: OnceLock::new(),
            imported: RwLock::new(Arc::new([])),
            english: named("english"),
            english_added: ENGLISH_ADDED.map(named),
            english_enabled: AtomicBool::new(true),
            packs: SWITCHABLE_PACKS.map(|(name, enabled)| PackSwitch {
                index: named(name),
                enabled: AtomicBool::new(enabled),
            }),
            dictionaries,
            connection,
            unknown,
            penalties: Penalties::default(),
            language_model: OnceLock::new(),
            first_words: OnceLock::new(),
            candidate_data: OnceLock::new(),
            spellings: OnceLock::new(),
            typed_lang: OnceLock::new(),
        })
    }

    /// Space で変換したときの候補に、埋め込みの記号・絵文字・顔文字・単漢字・異体字の表を使う。
    pub fn use_candidate_data(&self) {
        self.candidate_data.get_or_init(CandidateData::builtin);
    }

    /// Wikipedia から作った英語のつづりの表(`data/english/wikipedia-spellings.tsv` の中身)を付ける。2 回目からは何もしない。
    pub fn attach_spellings(&self, table: String) -> bool {
        self.spellings.set(table).is_ok()
    }

    /// 付けた、英語のつづりの表。
    pub(crate) fn spellings(&self) -> Option<Table<'_>> {
        self.spellings.get().map(|text| Table::new(text))
    }

    /// 候補に足す記号・絵文字などの表([`Converter::use_candidate_data`] を呼んだときだけ)。
    pub(crate) fn candidate_data(&self) -> Option<&CandidateData> {
        self.candidate_data.get()
    }

    /// 打ったキーが英語か日本語かを見分ける表を付ける(1 度だけ)。付けたら `true`。
    pub fn attach_typed_lang(&self, table: TypedLang) -> bool {
        self.typed_lang.set(table).is_ok()
    }

    /// 打ったキーが英語か日本語かを見分ける表。付けていないときと、英単語を使わない設定のときは `None`。
    pub(crate) fn typed_lang(&self) -> Option<&TypedLang> {
        self.typed_lang
            .get()
            .filter(|_| self.english_enabled.load(Ordering::Relaxed))
    }

    /// `index` 番目が、英単語の辞書か(足した [`ENGLISH_ADDED`] も含む)。
    pub fn is_english_dictionary(&self, index: usize) -> bool {
        self.english == Some(index) || self.english_added.contains(&Some(index))
    }

    /// 英単語の辞書の番号(足したものも含む)。
    fn english_indexes(&self) -> impl Iterator<Item = usize> {
        std::iter::once(self.english)
            .chain(self.english_added)
            .flatten()
    }

    /// 使っている英単語の辞書(足したものも含む)。
    fn english_dictionaries(&self) -> impl Iterator<Item = &Dictionary> {
        let enabled = self.english_enabled.load(Ordering::Relaxed);
        self.english_indexes()
            .filter(move |_| enabled)
            .map(|i| &self.dictionaries[i])
    }

    /// 英単語の辞書(辞書パックの名前が `english`)が、辞書の何番目か。なければ `None`。
    /// 英単語の節点は、打ち間違いの吸収で「怪しい語」にせず、直した語としても作らない。
    pub fn english_dictionary(&self) -> Option<usize> {
        self.english
    }

    /// 英単語の辞書を使うか決める(既定は使う)。オフにすると、変換は、辞書がないときと同じになる。
    pub fn set_english_enabled(&self, enabled: bool) {
        self.english_enabled.store(enabled, Ordering::Relaxed);
    }

    /// 打ち間違いを直した先に使わない辞書か(JMdict・文学・オタク・分野のパック。直した語を、あまり使わない語、古い表記、あだ名の正式名、専門の語にしない)。
    pub(crate) fn never_corrects(&self, index: usize) -> bool {
        [JMDICT, LITERATURE, OTAKU, LAW, IT, MEDICAL]
            .iter()
            .any(|name| self.switch_of(name).and_then(|s| s.index) == Some(index))
    }

    /// 順位を決めた語。オタクパックがオフか、入っていなければ、空。
    pub(crate) fn ranked_words(&self) -> &[RankedWord] {
        if self.predicting_pack().is_some() {
            &self.ranked
        } else {
            &[]
        }
    }

    /// 順位を決めた語。オタクパックがオフでも返す(覚えた語が、オフのあとに出ないようにするため)。
    pub(crate) fn all_ranked_words(&self) -> &[RankedWord] {
        &self.ranked
    }

    /// 読みの続きを、予測に出すパック(オタクパック)。オフか、入っていなければ `None`。
    pub(crate) fn predicting_pack(&self) -> Option<&Dictionary> {
        let index = self.switch_of(OTAKU)?.index?;
        (!self.is_disabled(index)).then(|| &self.dictionaries[index])
    }

    /// 辞書パック `name` を使うか決める(既定は [`SWITCHABLE_PACKS`])。オフなら、変換は、パックがないときと同じになる。
    /// オンオフできないパックの名前なら、何もせずに `false`。
    pub fn set_pack_enabled(&self, name: &str, enabled: bool) -> bool {
        let Some(switch) = self.switch_of(name) else {
            return false;
        };
        switch.enabled.store(enabled, Ordering::Relaxed);
        true
    }

    fn switch_of(&self, name: &str) -> Option<&PackSwitch> {
        let at = SWITCHABLE_PACKS.iter().position(|(n, _)| *n == name)?;
        Some(&self.packs[at])
    }

    /// 読みの末尾が、英単語の辞書の語で終わるか(見出しの読みか、打ったキー `keys` の末尾で引く)。
    /// 英単語の辞書を使わないときは `false`。英単語のすぐあとに日本語を打ったときの、ローマ字の切れ目を探すのに使う。
    ///
    /// `youon` は、続くキーとつながると拗音になるとき(`got|ya` の `tya`)。日本語の拗音と見分けるため、
    /// 読みで引く語は、最後の字のほかにも、かなにならない英字が残るもの(`test` の `てｓｔ`)か、
    /// 読みが [`LONG_ENGLISH_READING`] 字からのもの(`commit` の `こっみｔ`)だけにする。
    pub(crate) fn english_word_ends(&self, reading: &str, keys: &str, youon: bool) -> bool {
        let found = |word: &str| {
            self.english_dictionaries()
                .any(|d| !d.lookup(word).is_empty())
        };
        let chars: Vec<char> = reading.chars().collect();
        let by_reading = (2..=chars.len().min(24)).any(|k| {
            let suffix = &chars[chars.len() - k..];
            if youon
                && k < LONG_ENGLISH_READING
                && !suffix[..k - 1].iter().any(|c| matches!(c, 'ａ'..='ｚ'))
            {
                return false;
            }
            found(&suffix.iter().collect::<String>())
        });
        // 打ったキーは、文字で数える(変換から読みに戻すと、かなが入る。バイトで切ると、かなの途中で切れる)
        let keys: Vec<char> = keys.chars().collect();
        by_reading
            || (3..=keys.len().min(16)).any(|k| {
                let suffix = &keys[keys.len() - k..];
                suffix.iter().all(|c| c.is_ascii_lowercase())
                    && found(
                        &suffix
                            .iter()
                            .map(|&c| char::from_u32(c as u32 + 0xFEE0).unwrap_or(c))
                            .collect::<String>(),
                    )
            })
    }

    /// 読みの末尾が、自作の技術用語の一覧(`data/english/terms.txt`)の語で終わるか(`git` の `ぎｔ`)。
    /// よく打つ語なので、短くても、日本語と重なっただけの語とはみなさない。
    pub(crate) fn technical_term_ends(&self, reading: &str) -> bool {
        let Some((dict, source)) = self
            .english
            .filter(|_| self.english_enabled.load(Ordering::Relaxed))
            .and_then(|i| {
                let dict = &self.dictionaries[i];
                Some((dict, source_number(dict.meta_json(), TERMS_SOURCE)?))
            })
        else {
            return false;
        };
        let chars: Vec<char> = reading.chars().collect();
        (2..=chars.len().min(24)).any(|k| {
            let suffix: String = chars[chars.len() - k..].iter().collect();
            dict.lookup(&suffix).iter().any(|e| e.source == source)
        })
    }

    /// 読み `reading`(かなにならない英字は、そのまま)が、英単語の辞書の語か。使わないときは `false`。
    pub(crate) fn is_english_word(&self, reading: &str) -> bool {
        self.english_dictionaries()
            .any(|d| !d.lookup(reading).is_empty())
    }

    /// 読み `reading` が、`iPhone` のように、小文字の `i` と大文字で始まる表記の、英単語の辞書の語か。
    pub(crate) fn is_small_i_name(&self, reading: &str) -> bool {
        self.english
            .filter(|_| self.english_enabled.load(Ordering::Relaxed))
            .is_some_and(|i| {
                self.dictionaries[i].lookup(reading).iter().any(|e| {
                    let mut chars = e.surface.chars();
                    chars.next() == Some('i')
                        && chars.next().is_some_and(|c| c.is_ascii_uppercase())
                })
            })
    }

    /// 読み `reading` で始まる英単語が、英単語の辞書にあるか(英単語の頭として読めるか)。
    /// 英単語の辞書を使わないときは `false`。
    pub(crate) fn english_prefix(&self, reading: &str) -> bool {
        let Some(dict) = self
            .english
            .filter(|_| self.english_enabled.load(Ordering::Relaxed))
            .map(|i| &self.dictionaries[i])
        else {
            return false;
        };
        has_prefix(dict, reading)
    }

    /// [`Converter::english_prefix`] と同じことを、英単語の辞書すべて(Wikipedia・Wiktionary の語も)で調べる。
    pub(crate) fn english_prefix_of_any(&self, reading: &str) -> bool {
        self.english_dictionaries().any(|d| has_prefix(d, reading))
    }

    /// `index` 番目の辞書を、設定で使わないことにしているか。
    pub(crate) fn is_disabled(&self, index: usize) -> bool {
        (self.is_english_dictionary(index) && !self.english_enabled.load(Ordering::Relaxed))
            || self
                .packs
                .iter()
                .any(|p| p.index == Some(index) && !p.enabled.load(Ordering::Relaxed))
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

    /// mmap しているファイル(連接表、辞書、付いていれば言語モデル)の中身。サーバーが、メモリに固定するために使う。
    /// バイト列から作ったものは、含まない。
    pub fn mapped_regions(&self) -> Vec<&[u8]> {
        let model = self
            .language_model
            .get()
            .and_then(|(m, _)| m.mapped_bytes());
        std::iter::once(self.connection.mapped_bytes())
            .chain(self.dictionaries.iter().map(Dictionary::mapped_bytes))
            .chain(std::iter::once(model))
            .flatten()
            .collect()
    }

    /// 辞書の一覧(渡した順)。
    pub fn dictionaries(&self) -> &[Dictionary] {
        &self.dictionaries
    }

    /// 取り込んだ辞書を、渡したものに入れ替える(次の変換から使う)。空なら、取り込んだ辞書がないときと同じになる。
    /// 品詞体系の ID が連接表と違う辞書があれば、入れ替えずに `false`。
    pub fn set_imported(&self, dictionaries: Vec<Arc<Dictionary>>) -> bool {
        let id = self.connection.pos_system_id();
        if dictionaries.iter().any(|d| d.pos_system_id() != id) {
            return false;
        }
        *self.imported.write().unwrap_or_else(|e| e.into_inner()) = dictionaries.into();
        true
    }

    /// いま使っている、取り込んだ辞書。
    pub(crate) fn imported(&self) -> Arc<[Arc<Dictionary>]> {
        Arc::clone(&self.imported.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// 変換に使う、読みのラティスを作る。英数字・記号のまとまりは 1 語にする。節点のペナルティもここで足す。
    pub fn lattice(&self, reading: &str) -> Lattice {
        let mut lattice =
            Lattice::build_filtered(reading, &self.dictionaries, self.unknown, &|_| true, &|i| {
                self.is_disabled(i)
            });
        lattice.add_imported(&self.imported(), &|_| true);
        lattice.isolate_runs(self.number_id, self.unknown);
        crate::emphatic::add_nodes(&mut lattice, self.unknown);
        // 辞書にない英単語を、かなと英字に分けない(日本語と英語の見分けの一部。オフなら、しない)
        let english = self.english_enabled.load(Ordering::Relaxed);
        if english {
            crate::romaji_word::add_nodes(&mut lattice, self.unknown);
            for index in self.english_indexes() {
                crate::romaji_word::add_keyed_words(&mut lattice, &self.dictionaries[index], index);
            }
        }
        self.add_penalties(&mut lattice);
        if english {
            crate::romaji_word::penalize_touching_runs(&mut lattice);
        }
        self.add_user_words(&mut lattice);
        lattice
    }

    /// ユーザー辞書を付ける(1 度だけ。2 度目以降は `false`)。付けると、`lattice` が、登録した語を節点に足す。
    pub fn set_user_dictionary(&self, shared: SharedUserDictionary) -> bool {
        self.user_dictionary.set(shared).is_ok()
    }

    /// 文節の読みが登録した語と同じなら、その表記を、候補の先頭に出す([`UserDictionary::promote`])。
    pub fn promote_user(&self, reading: &str, candidates: &mut Vec<String>) -> bool {
        let Some(shared) = self.user_dictionary.get() else {
            return false;
        };
        shared
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .promote(reading, candidates)
    }

    /// `reading` と `surface` の組が、ユーザー辞書の語か。
    pub fn is_user_word(&self, reading: &str, surface: &str) -> bool {
        self.user_dictionary.get().is_some_and(|shared| {
            let user = shared.read().unwrap_or_else(|e| e.into_inner());
            user.lookup(reading).any(|w| w.surface == surface)
        })
    }

    /// 文節の読みの一部(か全体)がユーザー辞書の語で、表記にもその語が入っているか。
    pub fn contains_user_word(&self, reading: &str, surface: &str) -> bool {
        self.user_dictionary.get().is_some_and(|shared| {
            let user = shared.read().unwrap_or_else(|e| e.into_inner());
            let chars: Vec<char> = reading.chars().collect();
            (0..chars.len()).any(|start| {
                user.words_at(&chars, start)
                    .into_iter()
                    .any(|(_, word)| surface.contains(&word.surface))
            })
        })
    }

    /// 登録した語を、とても選ばれやすいコスト([`USER_WORD_COST`])で、節点に足す。
    fn add_user_words(&self, lattice: &mut Lattice) {
        let Some(shared) = self.user_dictionary.get() else {
            return;
        };
        let user = shared.read().unwrap_or_else(|e| e.into_inner());
        if user.is_empty() {
            return;
        }
        let chars: Vec<char> = lattice.reading(0, lattice.len()).chars().collect();
        for start in 0..chars.len() {
            for (len, word) in user.words_at(&chars, start) {
                let (left_id, right_id) = self.user_pos.ids(word.pos);
                lattice.add_node(Node {
                    start,
                    end: start + len,
                    surface: word.surface.clone(),
                    left_id,
                    right_id,
                    cost: USER_WORD_COST,
                    penalty: 0,
                    origin: Origin::User,
                });
            }
        }
    }

    /// 表記が `keep` に合う辞書の語だけで、読みのラティスを作る([`Lattice::build_filtered`])。
    pub fn lattice_filtered(&self, reading: &str, keep: &dyn Fn(&str) -> bool) -> Lattice {
        let mut lattice =
            Lattice::build_filtered(reading, &self.dictionaries, self.unknown, keep, &|i| {
                self.is_disabled(i)
            });
        lattice.add_imported(&self.imported(), keep);
        self.add_penalties(&mut lattice);
        lattice
    }

    fn add_penalties(&self, lattice: &mut Lattice) {
        let len = lattice.len();
        for node in lattice.nodes_mut() {
            let whole = node.start == 0 && node.end == len;
            node.penalty = self.penalties.node(node, whole);
        }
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

/// 読みが `reading` で始まる語が、辞書 `dict` にあるか。
fn has_prefix(dict: &Dictionary, reading: &str) -> bool {
    let Ok(codes) = kinamoci_dict::kana::encode(reading) else {
        return false;
    };
    let trie = dict.trie();
    let mut node = trie.root();
    for code in codes {
        match trie.step(node, code) {
            Some(next) => node = next,
            None => return false,
        }
    }
    true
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
    /// 英字のあとの「に」は、助詞のまま(数の「二」にならない)。Google 日本語入力は「core二」にしてくる例。
    #[test]
    fn a_particle_after_letters_stays_a_particle() {
        // 助詞の「に」と、名詞の「二」(実際の辞書のように、助詞のほうが安い)
        let converter =
            crate::testutil::mini_with(&[("に", 8, 8, 200, "に"), ("に", 1, 1, 2000, "二")]);
        for (reading, expected) in [
            ("ｃｏｒｅに", "coreに"),
            ("ｒｕｓｔに", "rustに"),
            ("ａｐｉにしたい", "apiにしたい"),
            ("ｃｏｒｅを", "coreを"),
        ] {
            assert_eq!(converter.convert(reading).text(), expected, "{reading}");
        }
        // 候補にも、「二」が先頭に出ない
        let first = converter.nbest("ｃｏｒｅに", 5)[0].text();
        assert_eq!(first, "coreに");
    }

    fn with_user_words(words: &[(&str, &str)]) -> Converter {
        use crate::userdict::{UserDictionary, UserWord};
        let converter = mini();
        let mut dictionary = UserDictionary::new();
        for &(reading, surface) in words {
            assert!(dictionary.add(UserWord {
                reading: reading.into(),
                surface: surface.into(),
                pos: Pos::Noun,
                memo: String::new(),
                day: 0,
            }));
        }
        let shared = std::sync::Arc::new(std::sync::RwLock::new(dictionary));
        assert!(converter.set_user_dictionary(shared));
        converter
    }

    #[test]
    fn registered_words_come_first_and_enter_the_lattice() {
        // 辞書にない語も、文の中で使われる
        let converter = with_user_words(&[("きなもち", "KinaMoci")]);
        assert_eq!(
            converter.convert("きなもちです").segments[0].surface,
            "KinaMoci"
        );
        // 辞書にある読みでも、登録した語が 1 位
        let converter = with_user_words(&[("きょう", "KYO")]);
        assert_eq!(converter.convert("きょう").text(), "KYO");
        let mut candidates = vec!["今日".to_string(), "京".to_string()];
        assert!(converter.promote_user("きょう", &mut candidates));
        assert_eq!(candidates[0], "KYO");
        assert!(!converter.promote_user("きょうと", &mut candidates));
    }

    #[test]
    fn without_a_user_dictionary_nothing_changes() {
        let converter = mini();
        let mut candidates = vec!["今日".to_string()];
        assert!(!converter.promote_user("きょう", &mut candidates));
        assert_eq!(converter.convert("きょう").text(), "今日");
    }

    /// オフにしたパックは、渡していない変換器と、節点から候補まで、まったく同じになる。
    #[test]
    fn a_pack_changes_nothing_while_it_is_off() {
        use crate::more_candidates::dictionary_words;
        use crate::romaji::RomajiTable;
        use crate::session::{Key, KeyEvent, Session};
        use crate::testutil::mini_with_english;
        use std::sync::Arc;

        let words = [("きょう", "此日"), ("は", "葉端"), ("てんき", "天機")];
        let without = mini();
        let everything = |c: &Converter| -> Vec<String> {
            let mut out = Vec::new();
            for reading in [
                "きょう",
                "きょうは",
                "きょうはいいてんき",
                "てんき",
                "ほげ",
                "",
            ] {
                out.push(format!("{:?}", c.lattice(reading)));
                out.push(format!("{:?}", c.lattice_filtered(reading, &|_| true)));
                out.push(format!("{:?}", c.nbest(reading, 50)));
                out.push(format!("{:?}", c.ranked(reading, 50)));
                out.push(format!("{:?}", dictionary_words(c, reading)));
            }
            // 打ったとおり・打ち間違い(直す処理も通る)を、1 打鍵ずつ
            for keys in ["kyouhaiitenki", "kyouhaiitenkk", "kyuohaiitenki"] {
                let mut session = Session::new(Arc::new(RomajiTable::builtin()));
                for k in keys.chars() {
                    out.push(format!(
                        "{:?}",
                        session.send_key(&KeyEvent::char(k), Some(c))
                    ));
                }
                let space = KeyEvent::new(Key::Space);
                out.push(format!("{:?}", session.send_key(&space, Some(c))));
                out.push(format!("{:?}", session.candidates()));
            }
            out
        };
        let expected = everything(&without);
        for (name, default) in SWITCHABLE_PACKS {
            let with = mini_with_english(name, &words);
            // 何もしなければ、既定のとおり
            assert_eq!(everything(&with) == expected, !default, "{name}");
            assert!(with.set_pack_enabled(name, false));
            assert_eq!(everything(&with), expected);
            // オンにすると、パックの語が候補に出る
            assert!(with.set_pack_enabled(name, true));
            assert!(with.nbest("きょう", 50).iter().any(|c| c.text() == "此日"));
            assert!(dictionary_words(&with, "きょう").contains(&"此日".to_string()));
            // オフに戻すと、元どおり
            with.set_pack_enabled(name, false);
            assert_eq!(everything(&with), expected);
        }
        // 基本の辞書・英単語の辞書・知らないパックは、ここでは切れない
        for name in ["base-mozc", "english", "later"] {
            assert!(!without.set_pack_enabled(name, false));
        }
    }

    /// 英語版 Wikipedia の語は、英単語として切るが、打ち間違いの直しを止める「英単語の頭」には数えない。
    /// 英語の見分けをオフにすると、使わない。
    #[test]
    fn wikipedia_words_are_english_words_but_not_prefixes() {
        use crate::testutil::mini_with_packs;

        let converter = mini_with_packs(&[
            ("english", &[("ぷｓｈ", "push")]),
            ("english-wiki", &[("ぢｓこｒｄ", "discord")]),
            ("english-wiktionary", &[("こでｃ", "codec")]),
        ]);
        for index in 0..converter.dictionaries().len() {
            assert_eq!(converter.is_english_dictionary(index), index > 0);
        }
        assert!(
            ["ぷｓｈ", "ぢｓこｒｄ", "こでｃ"]
                .iter()
                .all(|w| converter.is_english_word(w))
        );
        assert!(converter.english_word_ends("ぢｓこｒｄ", "discord", false));
        assert!(converter.english_prefix("ぷｓ"));
        assert!(!converter.english_prefix("ぢｓ") && !converter.english_prefix("こで"));
        assert_eq!(converter.convert("ぢｓこｒｄ").text(), "discord");
        assert_eq!(converter.convert("こでｃ").text(), "codec");
        converter.set_english_enabled(false);
        assert!(!converter.is_english_word("ぢｓこｒｄ"));
        assert!((1..4).all(|index| converter.is_disabled(index)));
        assert_ne!(converter.convert("ぢｓこｒｄ").text(), "discord");
    }

    /// 打ち間違いを直す処理が、辞書の数で止まらない(配る辞書は 8 つ。これから増えるので、もっと多い数で確かめる)。
    #[test]
    fn many_dictionaries_work_with_typo_absorption() {
        use crate::romaji::RomajiTable;
        use crate::session::{Key, KeyEvent, Session};
        use crate::testutil::mini_with_packs;

        let converter = mini_with_packs(&[
            ("sudachi", &[("ほげ", "保下")]),
            ("jmdict", &[("ほげ", "帆毛")]),
            ("zipcode", &[("ほげ", "保気")]),
            ("english", &[("ぷｓｈ", "push")]),
            ("english-wiki", &[("ぢｓこｒｄ", "discord")]),
            ("english-wiktionary", &[("こでｃ", "codec")]),
            ("names", &[("ほげ", "保毛")]),
            ("literature", &[("ほげ", "帆影")]),
            ("otaku", &[("ほげ", "ホゲ太郎")]),
            ("law", &[("ほげ", "保解")]),
            ("it", &[("ほげ", "保外")]),
            ("medical", &[("ほげ", "歩外")]),
            ("more-1", &[("ほげ", "歩毛")]),
            ("more-2", &[("ほげ", "穂毛")]),
            ("more-3", &[("きょうは", "今日は")]),
        ]);
        for enabled in [false, true] {
            for (name, _) in SWITCHABLE_PACKS {
                converter.set_pack_enabled(name, enabled);
            }
            let mut session = Session::new(std::sync::Arc::new(RomajiTable::builtin()));
            session.set_typo_absorption(true);
            for k in "kyouhaiitenkk".chars() {
                session.send_key(&KeyEvent::char(k), Some(&converter));
            }
            let out = session.send_key(&KeyEvent::new(Key::Space), Some(&converter));
            assert!(out.preedit.is_some());
        }
    }

    #[test]
    fn the_source_number_is_the_position_in_the_meta() {
        let meta = r#"{"name":"english","sources":[{"id":"ejdict","name":"EJDict"},{"id": "kinamoci-terms"}]}"#;
        assert_eq!(source_number(meta, "ejdict"), Some(0));
        assert_eq!(source_number(meta, "kinamoci-terms"), Some(1));
        assert_eq!(source_number(meta, "other"), None);
    }
}

//! 語のつながりの統計(単語の 3-gram 言語モデル、`.kmlm`)の書き込みと読み込み。
//!
//! 語は「表記 + 読み」の組で、KinaMoci のラティスの語と同じ単位(コーパスを強制アラインメントで区切り直したもの)。
//! 確率は、補間した Kneser-Ney の形で持つ。
//!
//! ```text
//! p(w | u v) = α3(u v w) + γ3(u v) × p(w | v)
//! p(w | v)   = α2(v w)   + γ2(v)   × p1(w)
//! ```
//!
//! - α は割り引いたあとの確率(その n-gram がなければ 0)、γ は文脈ごとの残りの重み(その文脈がなければ 1)
//! - γ は「1 − その文脈で残した α の合計」にしてあるので、n-gram を間引いても、確率の合計はちょうど 1 になる
//! - 文の始めには `<s>` を2つ、終わりには `</s>` を1つ置く
//! - `<unk>` は語彙にない語をまとめた1つの語として数えてあるので、その確率は語彙にない語すべての合計になる。
//!   文の確率を求めるときは、語彙にない語1つの確率を「`<unk>` の確率 ÷ 語彙にない語の種類の数(`UNKT`)」とする
//!   (割らないと、語彙にない珍しい語が、語彙にあるよく使う語より出やすくなってしまう)
//!
//! # セクション
//! | タグ | 中身 |
//! |---|---|
//! | `META` | 出典などの情報(UTF-8 の JSON) |
//! | `VOCB` | 語の一覧(`表記<TAB>読み` を改行でつないだもの、ID の順)。ID 0〜2 は `<unk>`・`<s>`・`</s>` |
//! | `UNIG` | ID ごとに `p1`(f32)と `γ2`(f32) |
//! | `BIGR` | 2-gram。鍵(u64、ID を 21 ビットずつ)と `α2`(f32)の 12 バイトを、鍵の順に並べたもの |
//! | `UNKT` | 学習のときに `<unk>` にした語の種類の数(u64、1 以上) |
//! | `TCTX` | 3-gram の文脈(2語)。鍵(u64)と `γ3`(f32)の 12 バイトを、鍵の順に |
//! | `TRIG` | 3-gram。鍵(u64、ID を 21 ビットずつ)と `α3`(f32)の 12 バイトを、鍵の順に |

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use crate::bytes::{u32_at, u64_at};
use crate::container::{ContainerHeader, ContainerWriter};
use crate::error::DictError;
use crate::storage::{Storage, write_atomically};

/// 言語モデルの種類。
pub const KIND_NGRAM: [u8; 4] = *b"NGRM";

/// 言語モデルの形式のバージョン。0 は「まだ固まっていない」の意味。
pub const NGRAM_VERSION: u16 = 0;

/// 語彙にない語の ID。
pub const UNK: u32 = 0;
/// 文の始めの ID。
pub const BOS: u32 = 1;
/// 文の終わりの ID。
pub const EOS: u32 = 2;
/// 語の ID の上限(鍵に 21 ビットずつ入れるため)。
pub const MAX_VOCAB: usize = 1 << 21;

const TAG_META: [u8; 4] = *b"META";
const TAG_VOCAB: [u8; 4] = *b"VOCB";
const TAG_UNIGRAM: [u8; 4] = *b"UNIG";
const TAG_BIGRAM: [u8; 4] = *b"BIGR";
const TAG_CONTEXT: [u8; 4] = *b"TCTX";
const TAG_TRIGRAM: [u8; 4] = *b"TRIG";
const TAG_UNK_TYPES: [u8; 4] = *b"UNKT";

const ENTRY_SIZE: usize = 12;

/// 2語の鍵。
pub fn key2(a: u32, b: u32) -> u64 {
    (u64::from(a) << 21) | u64::from(b)
}

/// 3語の鍵。
pub fn key3(a: u32, b: u32, c: u32) -> u64 {
    (u64::from(a) << 42) | (u64::from(b) << 21) | u64::from(c)
}

/// 語彙の1語を、`VOCB` に入れる形(`表記<TAB>読み`)にする。
pub fn vocab_key(surface: &str, reading: &str) -> String {
    format!("{surface}\t{reading}")
}

/// 言語モデルを作る。
#[derive(Default)]
pub struct NgramBuilder {
    vocab: Vec<String>,
    /// ID ごとの (p1, γ2)
    unigrams: Vec<(f32, f32)>,
    bigrams: Vec<(u64, f32)>,
    contexts: Vec<(u64, f32)>,
    trigrams: Vec<(u64, f32)>,
    /// `<unk>` にした語の種類の数
    unk_types: u64,
    meta_json: String,
}

impl NgramBuilder {
    /// `vocab` は ID の順の語(`vocab_key` の形)。先頭の3つは `<unk>`・`<s>`・`</s>` にすること。
    pub fn new(vocab: Vec<String>) -> Result<NgramBuilder, DictError> {
        if vocab.len() > MAX_VOCAB {
            return Err(DictError::format(format!(
                "語彙が多すぎます({} 語。上限は {MAX_VOCAB})",
                vocab.len()
            )));
        }
        if vocab.iter().any(|w| w.contains('\n')) {
            return Err(DictError::format("語彙に改行は使えません"));
        }
        let size = vocab.len();
        Ok(NgramBuilder {
            vocab,
            unigrams: vec![(0.0, 1.0); size],
            unk_types: 1,
            meta_json: "{}".to_string(),
            ..NgramBuilder::default()
        })
    }

    pub fn set_unigram(&mut self, id: u32, p1: f32, gamma2: f32) {
        self.unigrams[id as usize] = (p1, gamma2);
    }

    /// 2-gram を足す。順番はばらばらでよい(書くときに並べ替える)。
    pub fn add_bigram(&mut self, v: u32, w: u32, alpha: f32) {
        self.bigrams.push((key2(v, w), alpha));
    }

    pub fn add_context(&mut self, u: u32, v: u32, gamma: f32) {
        self.contexts.push((key2(u, v), gamma));
    }

    pub fn add_trigram(&mut self, u: u32, v: u32, w: u32, alpha: f32) {
        self.trigrams.push((key3(u, v, w), alpha));
    }

    pub fn set_meta_json(&mut self, json: String) {
        self.meta_json = json;
    }

    /// `<unk>` にした語の種類の数を決める(0 は 1 として扱う)。
    pub fn set_unk_types(&mut self, n: u64) {
        self.unk_types = n.max(1);
    }

    /// (語彙, 2-gram, 3-gram の文脈, 3-gram) の数。
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        (
            self.vocab.len(),
            self.bigrams.len(),
            self.contexts.len(),
            self.trigrams.len(),
        )
    }

    fn entries(list: &mut [(u64, f32)]) -> Result<Vec<u8>, DictError> {
        list.sort_unstable_by_key(|e| e.0);
        if list.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(DictError::format("同じ n-gram が2回あります"));
        }
        let mut bytes = Vec::with_capacity(list.len() * ENTRY_SIZE);
        for (key, value) in list.iter() {
            bytes.extend_from_slice(&key.to_le_bytes());
            bytes.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        Ok(bytes)
    }

    /// 言語モデルのバイト列を作る。
    pub fn build(mut self) -> Result<Vec<u8>, DictError> {
        let mut unigrams = Vec::with_capacity(self.unigrams.len() * 8);
        for (p1, gamma) in &self.unigrams {
            unigrams.extend_from_slice(&p1.to_bits().to_le_bytes());
            unigrams.extend_from_slice(&gamma.to_bits().to_le_bytes());
        }
        let bigrams = NgramBuilder::entries(&mut self.bigrams)?;
        let contexts = NgramBuilder::entries(&mut self.contexts)?;
        let trigrams = NgramBuilder::entries(&mut self.trigrams)?;

        // 言語モデルは品詞体系に関係しないので、品詞体系の ID は 0
        let mut writer = ContainerWriter::new(KIND_NGRAM, NGRAM_VERSION, 0);
        writer.add_section(TAG_META, self.meta_json.into_bytes());
        writer.add_section(TAG_VOCAB, self.vocab.join("\n").into_bytes());
        writer.add_section(TAG_UNIGRAM, unigrams);
        writer.add_section(TAG_BIGRAM, bigrams);
        writer.add_section(TAG_CONTEXT, contexts);
        writer.add_section(TAG_TRIGRAM, trigrams);
        writer.add_section(TAG_UNK_TYPES, self.unk_types.to_le_bytes().to_vec());
        Ok(writer.to_bytes())
    }

    /// 言語モデルを作ってファイルに書く。
    pub fn write_to(self, path: &Path) -> Result<(), DictError> {
        write_atomically(path, &self.build()?)
    }
}

/// 読み込んだ言語モデル。
pub struct NgramModel {
    storage: Storage,
    meta: Range<usize>,
    unigrams: Range<usize>,
    bigrams: Range<usize>,
    contexts: Range<usize>,
    trigrams: Range<usize>,
    /// `<unk>` にした語の種類の数(1 以上)
    unk_types: u64,
    /// `表記<TAB>読み` → ID
    vocab: HashMap<Box<str>, u32>,
}

impl NgramModel {
    /// 言語モデルのファイルを mmap で開く。語彙の表は、開くときにメモリに作る。
    pub fn open(path: &Path) -> Result<NgramModel, DictError> {
        NgramModel::from_storage(Storage::map(path)?)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<NgramModel, DictError> {
        NgramModel::from_storage(Storage::Owned(bytes))
    }

    fn from_storage(storage: Storage) -> Result<NgramModel, DictError> {
        let bytes = storage.bytes();
        let header = ContainerHeader::parse(bytes)?;
        header.expect(KIND_NGRAM, NGRAM_VERSION)?;
        let meta = header.require(TAG_META)?;
        let vocab_range = header.require(TAG_VOCAB)?;
        let unigrams = header.require(TAG_UNIGRAM)?;
        let bigrams = header.require(TAG_BIGRAM)?;
        let contexts = header.require(TAG_CONTEXT)?;
        let trigrams = header.require(TAG_TRIGRAM)?;
        let unk_range = header.require(TAG_UNK_TYPES)?;
        let unk_types = match u64_at(bytes, unk_range.start) {
            Some(n) if unk_range.len() == 8 && n >= 1 => n,
            _ => {
                return Err(DictError::format(
                    "UNKT は 1 以上の数(8 バイト)にしてください",
                ));
            }
        };

        let vocab_text = std::str::from_utf8(&bytes[vocab_range])
            .map_err(|_| DictError::format("VOCB が UTF-8 ではありません"))?;
        let mut vocab = HashMap::new();
        let mut count = 0;
        for (id, word) in vocab_text.split('\n').enumerate() {
            vocab.insert(Box::from(word), id as u32);
            count += 1;
        }
        if unigrams.len() != count * 8 || count > MAX_VOCAB {
            return Err(DictError::format("UNIG の長さが語彙の数と合いません"));
        }
        for range in [&bigrams, &contexts, &trigrams] {
            if range.len() % ENTRY_SIZE != 0 {
                return Err(DictError::format(
                    "n-gram のセクションの長さが正しくありません",
                ));
            }
        }
        if std::str::from_utf8(&bytes[meta.clone()]).is_err() {
            return Err(DictError::format("META が UTF-8 ではありません"));
        }
        Ok(NgramModel {
            storage,
            meta,
            unigrams,
            bigrams,
            contexts,
            trigrams,
            unk_types,
            vocab,
        })
    }

    /// `<unk>` にした語の種類の数。
    pub fn unk_types(&self) -> u64 {
        self.unk_types
    }

    fn bytes(&self) -> &[u8] {
        self.storage.bytes()
    }

    pub fn meta_json(&self) -> &str {
        std::str::from_utf8(&self.bytes()[self.meta.clone()]).unwrap_or("")
    }

    /// 語彙の数。
    pub fn vocab_len(&self) -> usize {
        self.unigrams.len() / 8
    }

    /// (2-gram, 3-gram の文脈, 3-gram) の数。
    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.bigrams.len() / ENTRY_SIZE,
            self.contexts.len() / ENTRY_SIZE,
            self.trigrams.len() / ENTRY_SIZE,
        )
    }

    /// 語の ID。語彙になければ [`UNK`]。
    pub fn word_id(&self, surface: &str, reading: &str) -> u32 {
        self.vocab
            .get(vocab_key(surface, reading).as_str())
            .copied()
            .unwrap_or(UNK)
    }

    fn f32_at(&self, at: usize) -> Option<f32> {
        u32_at(self.bytes(), at).map(f32::from_bits)
    }

    /// 並べたセクションから、鍵の値を二分探索で探す。
    fn find(&self, range: &Range<usize>, key: u64) -> Option<f32> {
        let bytes = &self.bytes()[range.clone()];
        let (mut lo, mut hi) = (0, bytes.len() / ENTRY_SIZE);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let k = u64_at(bytes, mid * ENTRY_SIZE)?;
            match k.cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    return u32_at(bytes, mid * ENTRY_SIZE + 8).map(f32::from_bits);
                }
            }
        }
        None
    }

    /// p1(w) と γ2(w)。
    fn unigram(&self, id: u32) -> (f64, f64) {
        // 語彙の外の ID は、語彙にない語(<unk>)として扱う(隣のセクションを読まないように)
        let id = if (id as usize) < self.vocab_len() {
            id
        } else {
            UNK
        };
        let at = self.unigrams.start + id as usize * 8;
        let p1 = self.f32_at(at).unwrap_or(0.0);
        let gamma = self.f32_at(at + 4).unwrap_or(1.0);
        (f64::from(p1), f64::from(gamma))
    }

    /// p(w | u v)。
    pub fn prob(&self, u: u32, v: u32, w: u32) -> f64 {
        let (p1, _) = self.unigram(w);
        let (_, gamma2) = self.unigram(v);
        let alpha2 = self.find(&self.bigrams, key2(v, w)).map_or(0.0, f64::from);
        let p2 = alpha2 + gamma2 * p1;
        let gamma3 = self.find(&self.contexts, key2(u, v)).map_or(1.0, f64::from);
        let alpha3 = self
            .find(&self.trigrams, key3(u, v, w))
            .map_or(0.0, f64::from);
        alpha3 + gamma3 * p2
    }

    /// 語の ID の並び(文)の、確率の常用対数(`<s> <s>` で始め、`</s>` で終える)。
    /// 語彙にない語(`<unk>`)は、`<unk>` の確率を [`NgramModel::unk_types`] で割った確率にする。
    pub fn sentence_log10(&self, ids: &[u32]) -> f64 {
        let (mut u, mut v) = (BOS, BOS);
        let mut total = 0.0;
        let unk_log10 = (self.unk_types as f64).log10();
        for &w in ids.iter().chain(std::iter::once(&EOS)) {
            // 0 になると対数が無限大になるので、とても小さい値で止める
            total += self.prob(u, v, w).max(1e-12).log10();
            if w == UNK {
                total -= unk_log10;
            }
            u = v;
            v = w;
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> NgramModel {
        let vocab: Vec<String> = ["<unk>", "<s>", "</s>", "今日\tきょう", "は\tは"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut b = NgramBuilder::new(vocab).unwrap();
        // p1 は合計が 1 になるように
        b.set_unigram(UNK, 0.1, 1.0);
        b.set_unigram(BOS, 0.0, 0.5);
        b.set_unigram(EOS, 0.3, 1.0);
        b.set_unigram(3, 0.3, 0.4);
        b.set_unigram(4, 0.3, 0.2);
        b.add_bigram(3, 4, 0.6);
        b.add_bigram(BOS, 3, 0.5);
        b.add_context(BOS, BOS, 0.7);
        b.add_trigram(BOS, BOS, 3, 0.3);
        b.set_meta_json(r#"{"name":"test"}"#.to_string());
        b.set_unk_types(10);
        NgramModel::from_bytes(b.build().unwrap()).unwrap()
    }

    #[test]
    fn round_trip_and_probabilities() {
        let m = sample();
        assert_eq!(m.vocab_len(), 5);
        assert_eq!(m.counts(), (2, 1, 1));
        assert_eq!(m.word_id("今日", "きょう"), 3);
        assert_eq!(m.word_id("京", "きょう"), UNK);
        assert_eq!(m.meta_json(), r#"{"name":"test"}"#);
        // p(今日 | <s> <s>) = 0.3 + 0.7 × (0.5 + 0.5 × 0.3)
        assert!((m.prob(BOS, BOS, 3) - (0.3 + 0.7 * (0.5 + 0.5 * 0.3))).abs() < 1e-6);
        // 文脈がない 3-gram は γ3 = 1: p(は | <s> 今日) = α2(今日 は) + γ2(今日) p1(は)
        assert!((m.prob(BOS, 3, 4) - (0.6 + 0.4 * 0.3)).abs() < 1e-6);
        // 2-gram もない: p(</s> | 今日 は) = γ2(は) × p1(</s>)
        assert!((m.prob(3, 4, EOS) - 0.2 * 0.3).abs() < 1e-6);
        let total = m.sentence_log10(&[3, 4]);
        let expected =
            m.prob(BOS, BOS, 3).log10() + m.prob(BOS, 3, 4).log10() + m.prob(3, 4, EOS).log10();
        assert!((total - expected).abs() < 1e-9);
    }

    #[test]
    fn unknown_words_share_the_unk_probability() {
        let m = sample();
        assert_eq!(m.unk_types(), 10);
        // <unk> の確率を、語彙にない語の種類の数(10)で割る: log10 で 1 小さくなる
        let total = m.sentence_log10(&[UNK]);
        let class = m.prob(BOS, BOS, UNK).log10() + m.prob(BOS, UNK, EOS).log10();
        assert!((total - (class - 1.0)).abs() < 1e-9);
    }

    #[test]
    fn rejects_duplicates_and_broken_bytes() {
        let vocab = vec!["<unk>".to_string(), "<s>".to_string(), "</s>".to_string()];
        let mut b = NgramBuilder::new(vocab).unwrap();
        b.add_bigram(1, 2, 0.5);
        b.add_bigram(1, 2, 0.4);
        assert!(b.build().is_err());

        let bytes = {
            let m = sample();
            m.bytes().to_vec()
        };
        for len in 0..bytes.len() {
            if let Ok(m) = NgramModel::from_bytes(bytes[..len].to_vec()) {
                let _ = m.prob(1, 1, 3);
            }
        }
    }
}

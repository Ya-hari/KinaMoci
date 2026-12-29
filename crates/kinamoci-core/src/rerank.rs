//! 語のつながりの統計(n-gram 言語モデル)で、N-best の候補を並べ替える。
//!
//! 候補ごとに、語(表記 + 読み)の並びの確率 P を言語モデルで求め、次の値の小さい順に並べ直す。
//!
//! ```text
//! 並べ替えの値 = 変換のコスト + 重み × (−log10 P) × 1000
//! ```
//!
//! 変換のコスト(辞書と連接表、ペナルティ)は、だいたい「−log の確率 × 数百」の大きさなので、
//! 言語モデルの値も 1000 倍してそろえ、重みで割合を決める。重みは評価(dev)で決める。
//! コーパスは KinaMoci の語の単位に区切り直してあるので、候補の語をそのまま言語モデルに渡せる。

use kinamoci_dict::ngram::NgramModel;

use crate::converter::{Conversion, Converter};

/// 対話の変換で使う重み。段階 4 の言語モデルで、自分のテストセットの 1 位が、言語モデルなしより
/// 下がらない重みのうちで選んだ(`docs/dev/corpus.md`)。
pub const DEFAULT_WEIGHT: f64 = 0.5;

/// 対話の変換で、並べ替える候補の数。
pub const CANDIDATES: usize = 50;

/// 言語モデルを引くときだけ、読みを置き換える語(表記、読み、言語モデルでの読み)。
///
/// 言語モデルの語は「表記 + 読み」の組で、読みは Sudachi がコーパスに付けたもの。Sudachi は、いくつかの語に
/// いつも同じ読みを付ける(「私」は、いつも「わたくし」)。そのままだと「私 / わたし」の確率がとても小さくなり、
/// かな書きの「わたし」に負ける。入れるのは、**意味が同じで、読み方だけが違う**語に限る
/// (「市」の「いち」と「し」のような、意味の違う読みは入れない)。
const LM_READINGS: [(&str, &str, &str); 11] = [
    ("私", "わたし", "わたくし"),
    ("何", "なに", "なん"),
    ("明日", "あした", "あす"),
    ("日本", "にほん", "にっぽん"),
    ("昨夜", "ゆうべ", "さくや"),
    ("描か", "かか", "えがか"),
    ("描き", "かき", "えがき"),
    ("描く", "かく", "えがく"),
    ("描け", "かけ", "えがけ"),
    ("描こ", "かこ", "えがこ"),
    ("描い", "かい", "えがい"),
];

/// 言語モデルでの語の番号。読みの付け方の違い([`LM_READINGS`])をそろえてから引く。
pub(crate) fn word_id(model: &NgramModel, surface: &str, reading: &str) -> u32 {
    let reading = LM_READINGS
        .iter()
        .find(|(s, r, _)| *s == surface && *r == reading)
        .map_or(reading, |(_, _, lm)| lm);
    model.word_id(surface, reading)
}

/// 並べ替えの設定。
pub struct Rerank<'a> {
    pub model: &'a NgramModel,
    /// 言語モデルの重み
    pub weight: f64,
    /// 並べ替える候補の数(この数の N-best を作ってから並べ替える)
    pub candidates: usize,
}

/// 並べ替えたあとの1つの候補。
#[derive(Debug, Clone)]
pub struct Reranked {
    pub conversion: Conversion,
    /// 言語モデルによる確率の常用対数
    pub lm_log10: f64,
    /// 並べ替えの値(小さいほど上)
    pub score: f64,
}

impl Rerank<'_> {
    /// 1つの候補の、言語モデルによる確率の常用対数。
    pub fn log10(&self, conversion: &Conversion) -> f64 {
        let ids: Vec<u32> = conversion
            .segments
            .iter()
            .map(|s| word_id(self.model, &s.surface, &s.reading))
            .collect();
        self.model.sentence_log10(&ids)
    }

    /// 候補を並べ替える。
    pub fn apply(&self, candidates: Vec<Conversion>) -> Vec<Reranked> {
        let mut list: Vec<Reranked> = candidates
            .into_iter()
            .map(|conversion| {
                let lm_log10 = self.log10(&conversion);
                let score = conversion.cost as f64 + self.weight * -lm_log10 * 1000.0;
                Reranked {
                    conversion,
                    lm_log10,
                    score,
                }
            })
            .collect();
        // 値が同じなら、元の順(変換のコストの順)を保つ(`sort_by` は安定な並べ替え)
        list.sort_by(|a, b| a.score.total_cmp(&b.score));
        list
    }
}

impl Converter {
    /// N-best を作り、言語モデルで並べ替えて、上から `n` 件を返す。
    pub fn nbest_reranked(&self, reading: &str, n: usize, rerank: &Rerank) -> Vec<Reranked> {
        let candidates = self.nbest(reading, rerank.candidates.max(n));
        let mut list = rerank.apply(candidates);
        list.truncate(n);
        list
    }
}

impl Converter {
    /// 言語モデルを付ける。そのあとの [`Converter::best`] と [`Converter::ranked`] は、並べ替えた順になる。
    /// 付けられるのは 1 度だけ(2 度目は、何もせず `false`)。
    ///
    /// 辞書だけで先に変換を使えるように、変換器を共有したあとでも付けられる。
    pub fn attach_language_model(&self, model: NgramModel, weight: f64) -> bool {
        self.language_model.set((model, weight)).is_ok()
    }

    /// 上位 `n` 件。言語モデルが付いていれば、[`CANDIDATES`] 件を並べ替えた上位、なければ N-best。
    pub fn ranked(&self, reading: &str, n: usize) -> Vec<Conversion> {
        match self.language_model.get() {
            Some((model, weight)) => {
                let rerank = Rerank {
                    model,
                    weight: *weight,
                    candidates: CANDIDATES,
                };
                self.nbest_reranked(reading, n, &rerank)
                    .into_iter()
                    .map(|r| r.conversion)
                    .collect()
            }
            None => self.nbest(reading, n),
        }
    }

    /// 1 位。言語モデルが付いていなければ、[`Converter::convert`] と同じ。
    pub fn best(&self, reading: &str) -> Conversion {
        if self.language_model.get().is_some()
            && let Some(first) = self.ranked(reading, 1).into_iter().next()
        {
            return first;
        }
        self.convert(reading)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testutil::mini;
    use kinamoci_dict::ngram::{BOS, EOS, NgramBuilder, UNK, vocab_key};

    /// 「箸」を出やすくする、小さな言語モデル。
    pub(crate) fn model() -> NgramModel {
        let vocab = vec![
            "<unk>".to_string(),
            "<s>".to_string(),
            "</s>".to_string(),
            vocab_key("箸", "はし"),
            vocab_key("橋", "はし"),
        ];
        let mut b = NgramBuilder::new(vocab).unwrap();
        b.set_unigram(UNK, 0.1, 1.0);
        b.set_unigram(BOS, 0.0, 1.0);
        b.set_unigram(EOS, 0.3, 1.0);
        b.set_unigram(3, 0.5, 1.0);
        b.set_unigram(4, 0.1, 1.0);
        NgramModel::from_bytes(b.build().unwrap()).unwrap()
    }

    #[test]
    fn an_attached_model_changes_best_and_ranked_and_cannot_be_replaced() {
        let converter = mini();
        assert_eq!(converter.best("はし").text(), "橋");
        assert_eq!(converter.ranked("はし", 3), converter.nbest("はし", 3));
        assert!(converter.attach_language_model(model(), 1.0));
        assert_eq!(converter.best("はし").text(), "箸");
        assert_eq!(converter.ranked("はし", 3)[0].text(), "箸");
        // 並べ替えのない変換は、変わらない
        assert_eq!(converter.convert("はし").text(), "橋");
        assert!(!converter.attach_language_model(model(), 0.0));
        assert_eq!(converter.best("はし").text(), "箸");
    }

    #[test]
    fn a_word_is_looked_up_with_the_reading_used_in_the_corpus() {
        let vocab = ["<unk>", "<s>", "</s>"].map(String::from).to_vec();
        let words = [("私", "わたくし"), ("わたし", "わたし"), ("市", "し")];
        let vocab = vocab
            .into_iter()
            .chain(words.map(|(s, r)| vocab_key(s, r)))
            .collect();
        let model =
            NgramModel::from_bytes(NgramBuilder::new(vocab).unwrap().build().unwrap()).unwrap();
        assert_eq!(word_id(&model, "私", "わたし"), 3);
        assert_eq!(word_id(&model, "私", "わたくし"), 3);
        assert_eq!(word_id(&model, "わたし", "わたし"), 4);
        // 意味の違う読みは、そのまま引く
        assert_eq!(word_id(&model, "市", "いち"), UNK);
    }

    #[test]
    fn language_model_can_change_the_order() {
        let converter = mini();
        let model = model();
        // 変換のコストでは「橋」(4000)が「箸」(4100)より上
        assert_eq!(converter.nbest("はし", 3)[0].text(), "橋");
        // 重み 0 なら変わらない
        let off = Rerank {
            model: &model,
            weight: 0.0,
            candidates: 10,
        };
        assert_eq!(
            converter.nbest_reranked("はし", 3, &off)[0]
                .conversion
                .text(),
            "橋"
        );
        // 言語モデルで「箸」のほうが出やすいので、重みを付けると上がる
        let on = Rerank {
            model: &model,
            weight: 1.0,
            candidates: 10,
        };
        let list = converter.nbest_reranked("はし", 3, &on);
        assert_eq!(list[0].conversion.text(), "箸");
        assert_eq!(list.len(), 3);
        assert!(list.windows(2).all(|w| w[0].score <= w[1].score));
    }
}

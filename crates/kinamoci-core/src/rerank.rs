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
            .map(|s| self.model.word_id(&s.surface, &s.reading))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::mini;
    use kinamoci_dict::ngram::{BOS, EOS, NgramBuilder, UNK, vocab_key};

    /// 「箸」を出やすくする、小さな言語モデル。
    fn model() -> NgramModel {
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

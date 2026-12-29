//! 予測変換: 打っている読みの続きを、言語モデルの語彙から補う。案は docs/dev/prediction.md。
//!
//! 打った読みを変換して区切り、**末尾の 1〜3 語の始まり**のどこかから、語を 1 つ補う。
//! 並べる順は、「そこまでの文」と「補う語」を合わせた、言語モデルの確率。
//! 読みが 1 文字のときは、前の語とのつながりでは候補がばらけるので、覚えた語と、よく使う語を出す([`predict_first`])。
//! 言語モデルがないときと、読みの索引([`Converter::prepare_prediction`])ができるまでは、予測は出ない。

use std::collections::HashMap;

use kinamoci_dict::ngram::{BOS, EOS, NgramModel, UNK};

use crate::learning::Learning;
use crate::ranked::prediction_key;
use crate::{Converter, Segment};

/// 読みを区切って続きを補うのに要る、末尾の文字数。1 文字だけの入力は、[`predict_first`] で扱う。
pub const MIN_READING: usize = 2;

/// 読みの最初の文字ごとに、よく使う語をこの数まで、先に選んでおく(打つたびに、何万語も調べないように)。
const FIRST_WORDS: usize = 8;

/// 1 文字の予測のうち、覚えた語はここまで(言語モデルの語を、全部は押し出さない)。
const LEARNED: usize = 2;

/// 読みの最初の文字 → よく使う語の ID(よく使う順)。
pub(crate) type FirstWords = HashMap<char, Vec<u32>>;

/// 読みが 2 文字以上の語を、語だけの確率の高い順に、最初の文字ごとに [`FIRST_WORDS`] 件ずつ選ぶ。
fn first_words(model: &NgramModel) -> FirstWords {
    let mut found: HashMap<char, Vec<(f64, u32)>> = HashMap::new();
    for word in model.words_with_reading_prefix("") {
        let mut chars = word.reading.chars();
        let (Some(first), Some(_)) = (chars.next(), chars.next()) else {
            continue;
        };
        let p = model.unigram_prob(word.id);
        let list = found.entry(first).or_default();
        let at = list.partition_point(|&(q, id)| q > p || (q == p && id < word.id));
        if at < FIRST_WORDS {
            list.insert(at, (p, word.id));
            list.truncate(FIRST_WORDS);
        }
    }
    found
        .into_iter()
        .map(|(first, list)| (first, list.into_iter().map(|(_, id)| id).collect()))
        .collect()
}

/// 補う語の始まりを、末尾の何語まで戻って探すか。
const STARTS: usize = 3;

/// 1 つの予測につなげる語は、ここまで(最初の語を含む)。
const MAX_WORDS: usize = 3;

/// 次の語の確率がこれより高ければ、つなげて 1 つの予測にする。
pub const CHAIN: f64 = 0.7;

/// 打ったままの変換より、確率(常用対数)がこれより多く低い続きは、出さない(2.0 は 100 分の 1)。
/// 「〜がしない」と打ち終えた所で、「しない」を「市内」の始まりと読んだ続きを出さないため。
const MARGIN: f64 = 2.0;

/// 前に選んだ予測を、確率の順の何番目まで探すか。
const PICK_SEARCH: usize = 30;

/// オタクパックの語を予測に出すのは、読みをこの文字数まで打ってから(短いと、関係のない語が出やすい)。
pub(crate) const PACK_PREFIX: usize = 3;

/// 予測の 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prediction {
    /// 予測を選んだときの、全体の読み(打った読みを含み、それより長い)
    pub reading: String,
    /// 予測で置き換え始める位置(打った読みの中の、バイト)
    pub start: usize,
    /// `start` より前の表記(変換した結果)
    pub head: String,
    /// `start` からの表記(予測した語)
    pub word: String,
}

impl Prediction {
    /// 確定する文字列。
    pub fn text(&self) -> String {
        format!("{}{}", self.head, self.word)
    }
}

/// 順位を決める前の候補。
struct Candidate<'a> {
    /// 常用対数の確率(大きいほど上)
    score: f64,
    /// 区切りの何番目から置き換えるか
    segment: usize,
    word: &'a str,
    reading: &'a str,
    id: u32,
}

fn log_prob(model: &NgramModel, u: u32, v: u32, w: u32) -> f64 {
    let mut p = model.prob(u, v, w);
    if w == UNK {
        p /= model.unk_types() as f64;
    }
    p.max(1e-20).log10()
}

/// `ids` の `at` 番目の直前の 2 語。
fn context(ids: &[u32], at: usize) -> (u32, u32) {
    let before = |n: usize| at.checked_sub(n).map_or(BOS, |i| ids[i]);
    (before(2), before(1))
}

impl Converter {
    /// 予測に使う、読みの索引を作る。時間がかかるので、打鍵の処理の外で呼ぶ。言語モデルがなければ、何もしない。
    pub fn prepare_prediction(&self) {
        if let Some((model, _)) = self.language_model.get() {
            model.prepare_reading_index();
            self.first_words.get_or_init(|| first_words(model));
        }
    }

    /// 予測を出せるか(読みの索引ができているか)。
    pub fn prediction_ready(&self) -> bool {
        self.first_words.get().is_some()
    }

    /// 言語モデルが付いているか。
    pub fn has_language_model(&self) -> bool {
        self.language_model.get().is_some()
    }
}

/// `reading`(打った、かなの読み)の続きの予測を、多くて `limit` 件返す。
///
/// `chain` より高い確率で次の語が決まるときは、つなげて 1 件にする(1.0 以上なら、つなげない)。
pub fn predict(converter: &Converter, reading: &str, limit: usize, chain: f64) -> Vec<Prediction> {
    predict_with(converter, reading, None, limit, chain)
}

/// [`predict`] に、覚えたもの(`learned`)を使う。使うのは、順位を決めた語([`crate::ranked`])が当てはまるときだけで、
/// 利用者が前に選んだ予測を、その語より上にする。
pub fn predict_with(
    converter: &Converter,
    reading: &str,
    learned: Option<&Learning>,
    limit: usize,
    chain: f64,
) -> Vec<Prediction> {
    let Some((model, _)) = converter.language_model.get() else {
        return Vec::new();
    };
    if limit == 0 || reading.chars().count() < MIN_READING || !model.reading_index_ready() {
        return Vec::new();
    }
    let segments: Vec<Segment> = converter.best(reading).segments;
    let ids: Vec<u32> = segments
        .iter()
        .map(|s| model.word_id(&s.surface, &s.reading))
        .collect();
    // 区切りの手前までの文の確率
    let mut before = vec![0.0];
    for (i, &id) in ids.iter().enumerate() {
        let (u, v) = context(&ids, i);
        before.push(before[i] + log_prob(model, u, v, id));
    }
    let offsets: Vec<usize> = segments
        .iter()
        .scan(0, |at, s| {
            let start = *at;
            *at += s.reading.len();
            Some(start)
        })
        .collect();

    let floor = before[segments.len()] - MARGIN;
    let mut candidates: Vec<Candidate> = Vec::new();
    for segment in segments.len().saturating_sub(STARTS)..segments.len() {
        let prefix = &reading[offsets[segment]..];
        if prefix.chars().count() < MIN_READING {
            continue;
        }
        let (u, v) = context(&ids, segment);
        candidates.extend(
            model
                .words_with_reading_prefix(prefix)
                .filter(|w| w.reading != prefix)
                .map(|w| Candidate {
                    score: before[segment] + log_prob(model, u, v, w.id),
                    segment,
                    word: w.surface,
                    reading: w.reading,
                    id: w.id,
                })
                .filter(|c| c.score >= floor),
        );
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));

    // 順位を決めた語が当てはまるとき: 前に選んだ予測。件数に入らなくても、見つけたら出す
    let picks: Vec<&str> = learned.map_or_else(Vec::new, |learned| {
        let words = converter.predicted_ranks(reading, &offsets);
        words
            .iter()
            .filter_map(|(_, w)| learned.preferred(None, &prediction_key(&w.reading)))
            .collect()
    });
    let mut picked: Option<Prediction> = None;

    let mut out: Vec<Prediction> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let search = if picks.is_empty() { limit } else { PICK_SEARCH };
    let knows = |reading: &str, word: &str| learned.is_some_and(|l| l.knows(reading, word));
    for c in candidates {
        // 人の名前は、読みを全部打つまで出さない(本人が選んで覚えた名前は出す)
        let before = c.segment.checked_sub(1).map(|i| &segments[i]);
        let hidden = converter.is_hidden_from_prediction(c.reading, c.word)
            || before.is_some_and(|s| {
                converter.is_given_name_after(&s.reading, &s.surface, c.reading, c.word)
            });
        if hidden && !knows(c.reading, c.word) {
            continue;
        }
        let head: String = segments[..c.segment]
            .iter()
            .map(|s| s.surface.as_str())
            .collect();
        let text = format!("{head}{}", c.word);
        if texts.contains(&text) {
            continue;
        }
        texts.push(text);
        let start = offsets[c.segment];
        let mut prediction = Prediction {
            reading: format!("{}{}", &reading[..start], c.reading),
            start,
            head,
            word: c.word.to_string(),
        };
        let (_, v) = context(&ids, c.segment);
        extend(converter, model, (v, c.id), chain, &mut prediction);
        if out.len() < limit {
            out.push(prediction);
        } else if picks.contains(&prediction.word.as_str()) {
            picked = Some(prediction);
            break;
        }
        if texts.len() >= search.max(limit) {
            break;
        }
    }
    if let Some(prediction) = from_pack(converter, reading, &segments, &offsets)
        && !texts.contains(&prediction.text())
    {
        // 言語モデルの語を上に残して、最後の 1 件をパックの語にする
        out.truncate(limit - 1);
        out.push(prediction);
    }
    // 前に選んだ予測は、順位を決めた語より上。先に抜いておく(順位を決めた語を差し込むと、押し出されることがある)
    let is_picked = |p: &Prediction| picks.contains(&p.word.as_str());
    if let Some(at) = out.iter().position(is_picked) {
        picked = Some(out.remove(at));
    }
    place_ranked(
        converter, reading, &segments, &offsets, learned, limit, &mut out,
    );
    if let Some(at) = out.iter().position(is_picked) {
        picked = Some(out.remove(at));
    }
    if let Some(prediction) = picked {
        out.insert(0, prediction);
        out.truncate(limit);
    }
    // 変換の 1 位に決めた語は、予測より前の部分でも、その語にする
    if out.iter().any(|p| !p.head.is_empty()) {
        for p in &mut out {
            let before = offsets.iter().take_while(|&&at| at < p.start).count();
            p.head = converter
                .place_first(segments[..before].to_vec(), learned)
                .iter()
                .map(|s| s.surface.as_str())
                .collect();
        }
    }
    out
}

/// 予測の順位を決めた語([`crate::ranked`])を、その順位に置く。打った読みと同じ読みの語も出す。
/// 利用者が、変換でその読みに別の表記を選んでいれば、最後に置く。
fn place_ranked(
    converter: &Converter,
    reading: &str,
    segments: &[Segment],
    offsets: &[usize],
    learned: Option<&Learning>,
    limit: usize,
    out: &mut Vec<Prediction>,
) {
    let mut found: Vec<(u8, usize, usize, Prediction)> = Vec::new();
    for (i, word) in converter.predicted_ranks(reading, offsets) {
        if let Some(rank) = word.predict {
            let rank = match word.preferred_instead(learned) {
                Some(_) => u8::MAX,
                None => rank,
            };
            let start = offsets[i];
            let prediction = Prediction {
                reading: format!("{}{}", &reading[..start], word.reading),
                start,
                head: segments[..i].iter().map(|s| s.surface.as_str()).collect(),
                word: word.surface.clone(),
            };
            found.push((rank, start, word.reading.len(), prediction));
        }
    }
    // 同じ順位なら、打った部分が長く重なるもの、残りの短いもの、書いた順
    found.sort_by_key(|(rank, start, length, _)| (*rank, *start, *length));
    out.retain(|p| found.iter().all(|(_, _, _, f)| f.word != p.word));
    let mut next = 0;
    for (rank, _, _, prediction) in found {
        let at = (usize::from(rank) - 1)
            .max(next)
            .min(out.len())
            .min(limit - 1);
        if next > at {
            break;
        }
        out.insert(at, prediction);
        next = at + 1;
    }
    out.truncate(limit);
}

/// 予測に出すパック(オタクパック)の語のうち、打った読みの続きになるものを 1 つ選ぶ。パックがオフなら `None`。
///
/// パックの語は言語モデルにないので、確率では比べられない。打った部分が長く重なるもの、次に、残りの短いものを選ぶ。
/// 「動いてないのに」のように何語にもわたる決まり文句があるので、どの区切りからも探す。
fn from_pack(
    converter: &Converter,
    reading: &str,
    segments: &[Segment],
    offsets: &[usize],
) -> Option<Prediction> {
    let pack = converter.predicting_pack()?;
    offsets.iter().enumerate().find_map(|(i, &start)| {
        let typed = &reading[start..];
        if typed.chars().count() < PACK_PREFIX {
            return None;
        }
        let (rest, group) = pack.shortest_completion(typed)?;
        Some(Prediction {
            reading: format!("{reading}{rest}"),
            start,
            head: segments[..i].iter().map(|s| s.surface.as_str()).collect(),
            word: pack.entries(group).next()?.surface.to_string(),
        })
    })
}

/// 読みが 1 文字(`reading`)のときの予測を、多くて `limit` 件返す。
///
/// 覚えた語(`learned`。回数の多い順に [`LEARNED`] 件まで)を先に、残りを、言語モデルのよく使う語にする。
/// 言語モデルがないときと、索引ができるまでは、何も出さない。
pub fn predict_first(
    converter: &Converter,
    reading: &str,
    learned: Option<&Learning>,
    limit: usize,
    chain: f64,
) -> Vec<Prediction> {
    let (Some((model, _)), Some(table)) =
        (converter.language_model.get(), converter.first_words.get())
    else {
        return Vec::new();
    };
    let mut chars = reading.chars();
    let (Some(first), None) = (chars.next(), chars.next()) else {
        return Vec::new();
    };
    let whole = |reading: &str, word: &str| Prediction {
        reading: reading.to_string(),
        start: 0,
        head: String::new(),
        word: word.to_string(),
    };
    let mut out: Vec<Prediction> = learned.map_or_else(Vec::new, |learned| {
        // 覚えていても出さない語(パックがオフのときの、順位を決めた語など)を除く
        let more = converter.all_ranked_words().len();
        learned
            .words_starting_with(reading, LEARNED.min(limit) + more)
            .into_iter()
            .filter(|(reading, surface)| !converter.only_when_chosen(reading, surface))
            .take(LEARNED.min(limit))
            .map(|(reading, surface)| whole(reading, surface))
            .collect()
    });
    for &id in table.get(&first).into_iter().flatten() {
        if out.len() >= limit {
            break;
        }
        let Some(word) = model.word(id) else {
            continue;
        };
        if out.iter().any(|p| p.word == word.surface)
            || converter.is_hidden_from_prediction(word.reading, word.surface)
                && !learned.is_some_and(|l| l.knows(word.reading, word.surface))
        {
            continue;
        }
        let mut prediction = whole(word.reading, word.surface);
        extend(converter, model, (BOS, id), chain, &mut prediction);
        out.push(prediction);
    }
    out
}

/// 次の語がほぼ決まるなら、つなげる。次の語は、2-gram でいちばん多いものを選んで、3-gram の確率で確かめる
/// (後ろに続く語が何十万もある語があるので、全部の確率は計算しない)。
fn extend(
    converter: &Converter,
    model: &NgramModel,
    mut last: (u32, u32),
    chain: f64,
    prediction: &mut Prediction,
) {
    if chain >= 1.0 {
        return;
    }
    for _ in 1..MAX_WORDS {
        let (u, v) = last;
        let best = model
            .successors(v)
            .filter(|&(w, _)| w != UNK && w != BOS && w != EOS)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((w, _)) = best else {
            return;
        };
        let Some(word) = model.word(w).filter(|_| model.prob(u, v, w) > chain) else {
            return;
        };
        // 固有名詞はつなげない(姓のあとに名が続くと、打っていない人の名前になる)
        let previous = model
            .word(v)
            .is_some_and(|w| converter.is_proper(w.reading, w.surface));
        if previous
            || converter.is_proper(word.reading, word.surface)
            || converter.is_hidden_from_prediction(word.reading, word.surface)
            || converter.is_name_suffix(word.reading, word.surface)
        {
            return;
        }
        prediction.word.push_str(word.surface);
        prediction.reading.push_str(word.reading);
        last = (v, w);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use kinamoci_dict::ngram::{NgramBuilder, vocab_key};

    use super::*;
    use crate::testutil;

    /// 「天気」と「天ぷら」を知っていて、「天気」のあとに「予報」が続く言語モデルを付けた変換器。
    fn converter() -> Converter {
        with_model(testutil::mini())
    }

    pub(crate) fn with_model(converter: Converter) -> Converter {
        let words = [
            ("天気", "てんき"),
            ("天ぷら", "てんぷら"),
            ("予報", "よほう"),
        ];
        let mut vocab = ["<unk>", "<s>", "</s>"].map(String::from).to_vec();
        vocab.extend(words.iter().map(|(s, r)| vocab_key(s, r)));
        let mut builder = NgramBuilder::new(vocab).unwrap();
        for (id, p1) in [(3, 0.3), (4, 0.1), (5, 0.05)] {
            builder.set_unigram(id, p1, 0.1);
        }
        builder.add_bigram(3, 5, 0.9);
        let model = NgramModel::from_bytes(builder.build().unwrap()).unwrap();
        assert!(converter.attach_language_model(model, 0.5));
        converter.prepare_prediction();
        converter
    }

    fn words(predictions: &[Prediction]) -> Vec<&str> {
        predictions.iter().map(|p| p.word.as_str()).collect()
    }

    #[test]
    fn completes_the_reading_in_order_of_probability() {
        let converter = converter();
        let found = predict(&converter, "てん", 3, 1.0);
        assert_eq!(words(&found), ["天気", "天ぷら"]);
        assert_eq!(found[0].reading, "てんき");
        assert_eq!(found[0].start, 0);
        assert_eq!(predict(&converter, "てん", 1, 1.0).len(), 1);
    }

    #[test]
    fn keeps_the_converted_head() {
        let converter = converter();
        let reading = "きょうはてん";
        let found = predict(&converter, reading, 3, 1.0);
        let first = &found[0];
        assert_eq!(first.word, "天気");
        assert_eq!(&reading[first.start..], "てん");
        assert_eq!(first.head, converter.best("きょうは").text());
        assert_eq!(first.reading, "きょうはてんき");
    }

    #[test]
    fn leaves_out_words_far_less_likely_than_what_is_typed() {
        // 「きょう」は「今日」で足りている。続きの「京橋」は、確率が近いときだけ出す
        let found = |probability| {
            let mut vocab = ["<unk>", "<s>", "</s>"].map(String::from).to_vec();
            vocab.push(vocab_key("今日", "きょう"));
            vocab.push(vocab_key("京橋", "きょうばし"));
            let mut builder = NgramBuilder::new(vocab).unwrap();
            builder.set_unigram(3, 0.3, 0.1);
            builder.set_unigram(4, probability, 0.1);
            let model = NgramModel::from_bytes(builder.build().unwrap()).unwrap();
            let converter = testutil::mini();
            assert_eq!(converter.best("きょう").text(), "今日");
            assert!(converter.attach_language_model(model, 0.5));
            converter.prepare_prediction();
            predict(&converter, "きょう", 3, 1.0).len()
        };
        assert_eq!(found(0.1), 1);
        assert_eq!(found(0.0001), 0);
    }

    #[test]
    fn chains_a_nearly_certain_next_word() {
        let converter = converter();
        let found = predict(&converter, "てん", 3, 0.5);
        assert_eq!(words(&found), ["天気予報", "天ぷら"]);
        assert_eq!(found[0].reading, "てんきよほう");
    }

    #[test]
    fn hides_a_person_until_it_is_learned() {
        let mut converter = converter();
        let typed = converter.best("てんぷら").text();
        converter.people.insert("てんぷら\t天ぷら".to_string());
        assert_eq!(words(&predict(&converter, "てん", 3, 1.0)), ["天気"]);
        assert_eq!(
            words(&predict_first(&converter, "て", None, 3, 1.0)),
            ["天気"]
        );
        // 読みを全部打ったときの変換は変わらない
        assert_eq!(converter.best("てんぷら").text(), typed);

        let mut learned = Learning::new();
        let used = crate::learning::Committed {
            reading: "てんぷら",
            surface: "天ぷら",
            chosen: false,
        };
        learned.record(None, &[used], 1);
        let found = predict_with(&converter, "てん", Some(&learned), 3, 1.0);
        assert!(words(&found).contains(&"天ぷら"));
    }

    #[test]
    fn does_not_chain_a_person() {
        let mut converter = converter();
        converter.people.insert("よほう\t予報".to_string());
        let found = predict(&converter, "てん", 3, 0.5);
        assert_eq!(words(&found), ["天気", "天ぷら"]);
    }

    #[test]
    fn one_character_shows_frequent_words() {
        let converter = converter();
        let found = predict_first(&converter, "て", None, 3, 1.0);
        assert_eq!(words(&found), ["天気", "天ぷら"]);
        assert_eq!(found[0].reading, "てんき");
        assert!(predict_first(&converter, "てん", None, 3, 1.0).is_empty());
        assert!(predict_first(&testutil::mini(), "て", None, 3, 1.0).is_empty());
    }

    #[test]
    fn learned_words_come_first_for_one_character() {
        let converter = converter();
        let mut learned = Learning::new();
        let used = |reading, surface| crate::learning::Committed {
            reading,
            surface,
            chosen: false,
        };
        learned.record(None, &[used("てがみ", "手紙")], 1);
        learned.record(None, &[used("てんぷら", "天ぷら")], 1);
        learned.record(None, &[used("てんぷら", "天ぷら")], 2);
        learned.record(None, &[used("てちょう", "手帳")], 3);
        // 覚えた語は 2 件まで。同じ語は、2 度は出さない
        let found = predict_first(&converter, "て", Some(&learned), 3, 1.0);
        assert_eq!(words(&found), ["天ぷら", "手帳", "天気"]);
    }

    #[test]
    fn words_of_the_otaku_pack_are_predicted_only_while_it_is_on() {
        let words = [
            ("てんきがよすぎてとける", "天気が良すぎて溶ける〜…"),
            ("てんきがよい", "テンキガ＊ヨイ"),
        ];
        let converter = with_model(testutil::mini_with_packs(&[("otaku", &words)]));
        let shown = |c: &Converter, reading: &str| -> Vec<String> {
            predict(c, reading, 3, 1.0)
                .iter()
                .map(Prediction::text)
                .collect()
        };
        converter.set_pack_enabled("otaku", false);
        assert!(shown(&converter, "てんき").is_empty());
        converter.set_pack_enabled("otaku", true);
        // 短く終わるほうを 1 つだけ。2 文字までと、打ち終えた語は出さない
        assert_eq!(shown(&converter, "てんき"), ["テンキガ＊ヨイ"]);
        assert_eq!(shown(&converter, "てん"), ["天気", "天ぷら"]);
        assert!(shown(&converter, "てんきがよい").is_empty());
        assert_eq!(
            shown(&converter, "てんきがよす"),
            ["天気が良すぎて溶ける〜…"]
        );
        // 文の途中からも。前の部分は、そのまま残る
        let found = predict(&converter, "きょうはてんきが", 3, 1.0);
        let last = found.last().unwrap();
        assert_eq!(last.word, "テンキガ＊ヨイ");
        assert_eq!(last.head, converter.best("きょうは").text());
        assert_eq!(last.reading, "きょうはてんきがよい");
        // 件数の上限は守る
        assert_eq!(predict(&converter, "てんき", 1, 1.0).len(), 1);
    }

    #[test]
    fn nothing_for_one_character_or_without_a_model() {
        let converter = converter();
        assert!(predict(&converter, "て", 3, 1.0).is_empty());
        assert!(predict(&converter, "てんき", 3, 1.0).is_empty());
        assert!(predict(&testutil::mini(), "てん", 3, 1.0).is_empty());
    }
}

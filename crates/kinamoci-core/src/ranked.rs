//! 順位を決めた語(オタクパックだけ)。「予測で 1 位」「変換で 2 位」のように、語ごとに出す順位を決める。
//!
//! - 決めた順位は、最初の並び。ほかの辞書・zenz の補正より優先するが、利用者が別の候補を選んだら、学習のほうを優先する。
//!   ユーザー辞書の語は、いちばん上(自分で登録したものなので)
//! - 変換の順位を決めた語は、ラティスに入れない。変換の結果ができたあとに、決めた場所へ差し込む。
//!   このため、2 位に決めた語がライブ変換に出たり、ほかの語の区切りが変わったりしない
//! - 決めた語を選んだことも、ふつうの語と同じに覚える(別の候補を選んだあとで、決めた語に戻せるように)。
//!   パックをオフにしたら、覚えていても出さない
//! - 予測で何を選んだかは、[`prediction_key`] の読みで覚える(変換の順には効かない)
//!
//! 語は、パックの META の `ranked` に入れる(辞書の引き方のほうには入らない)。

use serde_json::{Value, json};

use crate::lattice::Origin;
use crate::learning::Learning;
use crate::predict::PACK_PREFIX;
use crate::{Converter, Segment};

/// META の中の項目の名前。
const KEY: &str = "ranked";

/// 順位を決めた語。順位は 1 から数える。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedWord {
    pub reading: String,
    pub surface: String,
    /// 予測での順位
    pub predict: Option<u8>,
    /// 変換での順位。1 位なら、文の中でもこの語にする
    pub convert: Option<u8>,
    /// 読みの頭の部分。ここまで打つと予測に出し始め、ちょうどここまでを変換したときも、変換の順位に出す
    /// (`うごいてないのにあついよ` の `うごいて`)
    pub from: Option<String>,
}

/// 語 `reading` が予測に出ているときに、選んだ予測を覚える、学習の読み。
/// かなの読みと重ならない形にして、変換と、ほかの予測には効かないようにする。
pub(crate) fn prediction_key(reading: &str) -> String {
    format!("予測:{reading}")
}

impl RankedWord {
    /// 変換で、利用者がこの語の読みに別の表記を選んでいれば、その表記。
    pub(crate) fn preferred_instead<'a>(&self, learning: Option<&'a Learning>) -> Option<&'a str> {
        learning?
            .preferred(None, &self.reading)
            .filter(|surface| *surface != self.surface)
    }

    /// 文節の読みと表記に、変換の順位を決めたこの語が入っているか。
    pub(crate) fn is_in(&self, reading: &str, surface: &str) -> bool {
        self.convert.is_some()
            && (reading.contains(&self.reading) || self.from.as_deref() == Some(reading))
            && surface.contains(&self.surface)
    }

    /// `typed` まで打ったところで、予測に出すか。
    fn is_predicted_at(&self, typed: &str) -> bool {
        self.predict.is_some()
            && self.reading.starts_with(typed)
            && match &self.from {
                Some(from) => typed.starts_with(from.as_str()),
                None => typed == self.reading || typed.chars().count() >= PACK_PREFIX,
            }
    }
}

/// `meta`(パックの META)に、語を書く。
pub fn write_meta(meta: &mut Value, words: &[RankedWord]) {
    meta[KEY] = words
        .iter()
        .map(|w| json!({"reading": w.reading, "surface": w.surface, "predict": w.predict, "convert": w.convert, "from": w.from}))
        .collect();
}

/// パックの META から、語を読む。形の合わないものは飛ばす。
pub(crate) fn read_meta(meta: &str) -> Vec<RankedWord> {
    let Ok(meta) = serde_json::from_str::<Value>(meta) else {
        return Vec::new();
    };
    let rank = |v: &Value| {
        v.as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n > 0)
    };
    let words = meta[KEY].as_array().into_iter().flatten();
    words
        .filter_map(|w| {
            Some(RankedWord {
                reading: w["reading"].as_str().filter(|r| !r.is_empty())?.to_string(),
                surface: w["surface"].as_str()?.to_string(),
                predict: rank(&w["predict"]),
                convert: rank(&w["convert"]),
                from: w["from"]
                    .as_str()
                    .filter(|f| !f.is_empty())
                    .map(str::to_string),
            })
        })
        .collect()
}

impl Converter {
    /// 変換の結果の語の並びで、変換の 1 位に決めた語の読みに当たる所を、その語にする。
    /// 語の切れ目が合う所だけ(「ふくろこうじ」の「くろこ」は変えない)。ユーザー辞書の語は、そのまま。
    /// 利用者がその読みに別の表記を選んでいれば(`learning`)、決めた語ではなく、選んだ表記にする。
    pub(crate) fn place_first(
        &self,
        segments: Vec<Segment>,
        learning: Option<&Learning>,
    ) -> Vec<Segment> {
        let ranked = self.ranked_words();
        if ranked.iter().all(|w| w.convert != Some(1)) {
            return segments;
        }
        let mut out = Vec::with_capacity(segments.len());
        let mut at = 0;
        while at < segments.len() {
            let found = ranked
                .iter()
                .rev() // 同じ長さなら、先に書いた語(`max_by_key` は、最後のものを選ぶ)
                .filter(|w| w.convert == Some(1))
                .filter_map(|w| Some((w, covering(&segments[at..], &w.reading)?)))
                .max_by_key(|(w, _)| w.reading.len());
            let Some((word, count)) = found else {
                out.push(segments[at].clone());
                at += 1;
                continue;
            };
            let last = &segments[at + count - 1];
            let (surface, origin) = match word
                .preferred_instead(learning)
                .filter(|chosen| !self.only_when_chosen(&word.reading, chosen))
            {
                Some(chosen) => (chosen.to_string(), segments[at].origin),
                None => (word.surface.clone(), Origin::Ranked),
            };
            out.push(Segment {
                reading: word.reading.clone(),
                surface,
                right_id: last.right_id,
                origin,
                ..segments[at].clone()
            });
            at += count;
        }
        out
    }

    /// 文節の候補の一覧で、変換の順位を決めた語を、その順位に置く。先頭の候補は動かさない
    /// (1 位に決めた語は、もう [`Converter::place_first`] が先頭にしている。そうでなければ、学習・ユーザー辞書・補正の語)。
    /// 学習で順位を上げるのは、このあと。
    pub(crate) fn apply_ranks(&self, reading: &str, candidates: &mut Vec<String>) {
        let ranked = self.ranked_words();
        let mut words: Vec<(u8, &str)> = ranked
            .iter()
            .filter(|w| w.reading == reading || w.from.as_deref() == Some(reading))
            .filter_map(|w| Some((w.convert?, w.surface.as_str())))
            .collect();
        words.sort_by_key(|(rank, _)| *rank);
        // 2 位以下に決めた語が先頭にあるときだけは、下げる
        let first = candidates
            .first()
            .filter(|first| words.iter().all(|(rank, s)| s != first || *rank == 1))
            .cloned();
        words.retain(|(_, surface)| first.as_deref() != Some(*surface));
        candidates.retain(|c| words.iter().all(|(_, surface)| c != surface));
        let mut next = usize::from(first.is_some());
        for (rank, surface) in words {
            let at = (usize::from(rank) - 1).max(next).min(candidates.len());
            candidates.insert(at, surface.to_string());
            next = at + 1;
        }
    }

    /// 予測に出す、順位を決めた語と、その語の始まり(`starts` の番号)。
    pub(crate) fn predicted_ranks(
        &self,
        reading: &str,
        starts: &[usize],
    ) -> Vec<(usize, &RankedWord)> {
        let words = self.ranked_words().iter();
        words
            .filter_map(|w| {
                let at = starts
                    .iter()
                    .position(|&s| w.is_predicted_at(&reading[s..]));
                Some((at?, w))
            })
            .collect()
    }

    /// 読みの全体が、変換の 2 位以下に決めた語の読みと、ちょうど同じか。文節に分けると、その語を候補に出せない。
    pub(crate) fn is_ranked_whole(&self, reading: &str) -> bool {
        self.ranked_words()
            .iter()
            .any(|w| w.reading == reading && w.convert.is_some_and(|rank| rank > 1))
    }

    /// 1 つの読みだけを変換するとき、変換の 1 位に決めた語が中にあれば、それを使った変換の結果。
    pub(crate) fn placed_text(&self, reading: &str, learning: Option<&Learning>) -> Option<String> {
        self.ranked_words()
            .iter()
            .any(|w| w.convert == Some(1) && reading.contains(&w.reading))
            .then(|| self.place_first(self.best(reading).segments, learning))
            .filter(|segments| segments.iter().any(|s| s.origin == Origin::Ranked))
            .map(|segments| segments.into_iter().map(|s| s.surface).collect())
    }

    /// 覚えていても、ライブ変換や文の途中には出さない語か: 変換の 2 位以下に決めた語(長い決まり文句など)と、
    /// パックがオフのときの、順位を決めた語。
    pub(crate) fn only_when_chosen(&self, reading: &str, surface: &str) -> bool {
        let on = !self.ranked_words().is_empty();
        self.all_ranked_words()
            .iter()
            .any(|w| w.is_in(reading, surface) && !(on && w.convert == Some(1)))
    }

    /// 文節に、変換の順位を決めた語が入っているか(zenz の補正で変えない)。
    pub(crate) fn holds_ranked(&self, reading: &str, surface: &str) -> bool {
        self.ranked_words()
            .iter()
            .any(|w| w.is_in(reading, surface))
    }
}

/// `segments` の先頭から何語分で、ちょうど `reading` になるか。ユーザー辞書の語が入るなら `None`。
fn covering(segments: &[Segment], reading: &str) -> Option<usize> {
    let mut rest = reading;
    for (i, segment) in segments.iter().enumerate() {
        if segment.origin == Origin::User {
            return None;
        }
        rest = rest.strip_prefix(segment.reading.as_str())?;
        if rest.is_empty() {
            return Some(i + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, RwLock};

    use super::*;
    use crate::learning::{Committed, Learning};
    use crate::predict::predict;
    use crate::romaji::RomajiTable;
    use crate::session::{Key, KeyEvent, LiveOptions, Session};
    use crate::testutil::mini_with_ranked;
    use crate::userdict::{Pos, UserDictionary, UserWord};

    /// 「きょう」は変換でも予測でも 1 位、「てんき」は予測で 1 位・変換で 2 位。
    fn converter() -> Converter {
        mini_with_ranked(&[
            ("きょう", "キョウ＊", Some(1), Some(1)),
            ("てんき", "天気なのに寒い〜…", Some(1), Some(2)),
        ])
    }

    fn session(live: bool) -> Session {
        let mut s = Session::new(Arc::new(RomajiTable::builtin()));
        s.set_live(LiveOptions {
            enabled: live,
            ..LiveOptions::default()
        });
        s
    }

    fn typed(s: &mut Session, c: &Converter, keys: &str) -> String {
        let mut text = String::new();
        for k in keys.chars() {
            let out = s.send_key(&KeyEvent::char(k), Some(c));
            text = out.preedit.map_or_else(String::new, |p| p.text);
        }
        text
    }

    fn press(s: &mut Session, c: &Converter, key: Key) -> Option<String> {
        s.send_key(&KeyEvent::new(key), Some(c)).committed
    }

    /// `keys` を打って変換したときの、いま選ぶ文節の候補。
    fn candidates(s: &mut Session, c: &Converter, keys: &str) -> Vec<String> {
        typed(s, c, keys);
        press(s, c, Key::Space);
        s.candidates().unwrap().0.into_owned()
    }

    #[test]
    fn conversion_ranks_hold_and_off_means_nothing_changes() {
        let c = converter();
        let plain = crate::testutil::mini();
        for live in [false, true] {
            let list = candidates(&mut session(live), &c, "kyou");
            assert_eq!(list[..2], ["キョウ＊", "今日"]);
            let list = candidates(&mut session(live), &c, "tenki");
            assert_eq!(list[..2], ["天気", "天気なのに寒い〜…"]);
            // 文の中でも、1 位に決めた語になる
            let mut s = session(live);
            typed(&mut s, &c, "kyouha");
            press(&mut s, &c, Key::Space);
            assert_eq!(press(&mut s, &c, Key::Enter).unwrap(), "キョウ＊は");
            c.set_pack_enabled("otaku", false);
            for keys in ["kyou", "tenki", "kyouha"] {
                assert_eq!(
                    candidates(&mut session(live), &c, keys),
                    candidates(&mut session(live), &plain, keys)
                );
            }
            c.set_pack_enabled("otaku", true);
        }
    }

    #[test]
    fn live_conversion_shows_the_first_but_never_the_lower_ranked() {
        let c = converter();
        assert_eq!(typed(&mut session(true), &c, "kyou"), "キョウ＊");
        assert_eq!(typed(&mut session(true), &c, "tenki"), "天気");
        // 前に覚えていても、ライブ変換では出さない
        let mut learned = Learning::new();
        let word = Committed {
            reading: "てんき",
            surface: "天気なのに寒い〜…",
            chosen: true,
        };
        for day in 1..5 {
            learned.record(None, &[word], day);
        }
        let mut s = session(true);
        s.set_learning(Some(Arc::new(RwLock::new(learned))));
        assert_eq!(typed(&mut s, &c, "tenki"), "天気");
        // Space を押すと、前に選んだものが先頭
        press(&mut s, &c, Key::Space);
        assert_eq!(
            s.candidates().unwrap().0[..2],
            ["天気なのに寒い〜…", "天気"]
        );
    }

    /// `keys` を打って変換し、`wanted` を選んで確定する。
    fn choose(s: &mut Session, c: &Converter, keys: &str, wanted: &str) {
        let list = candidates(s, c, keys);
        let at = list.iter().position(|x| x == wanted).unwrap();
        for _ in 0..at {
            press(s, c, Key::Space);
        }
        assert_eq!(press(s, c, Key::Enter).unwrap(), wanted);
    }

    fn learning_session(live: bool, shared: &Arc<RwLock<Learning>>) -> Session {
        let mut s = session(live);
        s.set_learning(Some(Arc::clone(shared)));
        s
    }

    #[test]
    fn a_chosen_word_goes_above_the_ranked_word_and_back() {
        for live in [false, true] {
            let c = converter();
            let shared = Arc::new(RwLock::new(Learning::new()));
            let mut s = learning_session(live, &shared);
            choose(&mut s, &c, "kyou", "今日");
            // 次からは、選んだ語が 1 位。決めた語は、その下
            assert_eq!(candidates(&mut s, &c, "kyou")[..2], ["今日", "キョウ＊"]);
            press(&mut s, &c, Key::Enter);
            // 文の途中でも、決めた語を押し込まない
            typed(&mut s, &c, "kyouha");
            press(&mut s, &c, Key::Space);
            assert_eq!(press(&mut s, &c, Key::Enter).unwrap(), "今日は");
            if live {
                assert_eq!(typed(&mut s, &c, "kyou"), "今日");
                press(&mut s, &c, Key::Enter);
            }
            // 決めた語を選び直せば、戻る
            for _ in 0..3 {
                choose(&mut s, &c, "kyou", "キョウ＊");
            }
            assert_eq!(candidates(&mut s, &c, "kyou")[..2], ["キョウ＊", "今日"]);
        }
    }

    #[test]
    fn a_ranked_word_that_is_kept_stays_first() {
        for live in [false, true] {
            let c = converter();
            let shared = Arc::new(RwLock::new(Learning::new()));
            let mut s = learning_session(live, &shared);
            for _ in 0..5 {
                choose(&mut s, &c, "kyou", "キョウ＊");
            }
            // たまに別の語を選んでも、ふつうの語と同じ決まりで、変わらない
            choose(&mut s, &c, "kyou", "今日");
            assert_eq!(candidates(&mut s, &c, "kyou")[0], "キョウ＊");
        }
    }

    #[test]
    fn a_chosen_phrase_comes_first_only_as_the_whole_input() {
        for live in [false, true] {
            let c = converter();
            let shared = Arc::new(RwLock::new(Learning::new()));
            let mut s = learning_session(live, &shared);
            choose(&mut s, &c, "tenki", "天気なのに寒い〜…");
            let list = candidates(&mut s, &c, "tenki");
            assert_eq!(list[..2], ["天気なのに寒い〜…", "天気"]);
            press(&mut s, &c, Key::Enter);
            // 文の途中では、出さない
            typed(&mut s, &c, "kyouhatenki");
            press(&mut s, &c, Key::Space);
            assert_eq!(press(&mut s, &c, Key::Enter).unwrap(), "キョウ＊は天気");
        }
    }

    #[test]
    fn remembered_ranked_words_disappear_when_the_pack_is_off() {
        for live in [false, true] {
            let c = converter();
            let shared = Arc::new(RwLock::new(Learning::new()));
            let mut s = learning_session(live, &shared);
            for _ in 0..3 {
                choose(&mut s, &c, "kyou", "キョウ＊");
                choose(&mut s, &c, "tenki", "天気なのに寒い〜…");
            }
            c.set_pack_enabled("otaku", false);
            for (keys, plain) in [("kyou", "今日"), ("tenki", "天気")] {
                if live {
                    assert_eq!(typed(&mut s, &c, keys), plain);
                    s.reset();
                }
                let list = candidates(&mut s, &c, keys);
                assert_eq!(list[0], plain);
                assert!(!list.iter().any(|x| x.contains(['＊', '〜'])), "{list:?}");
                s.reset();
            }
            // 打ち始めの 1 文字の予測にも、出さない
            let c = crate::predict::tests::with_model(converter());
            c.set_pack_enabled("otaku", false);
            let learned = shared.read().unwrap();
            let found = crate::predict::predict_first(&c, "て", Some(&learned), 3, 1.0);
            assert!(found.iter().all(|p| !p.word.contains('〜')));
        }
    }

    #[test]
    fn a_chosen_prediction_goes_above_the_ranked_one() {
        let c = crate::predict::tests::with_model(crate::testutil::mini_with_ranked_words(&[
            RankedWord {
                reading: "てんのこえ".into(),
                surface: "天の声〜…".into(),
                predict: Some(1),
                convert: Some(2),
                from: Some("てん".into()),
            },
        ]));
        for live in [false, true] {
            let shared = Arc::new(RwLock::new(Learning::new()));
            let mut s = learning_session(live, &shared);
            s.set_prediction(true);
            let mut pick = |wanted: Option<&str>, private: bool| -> Vec<String> {
                s.set_no_learning(private);
                typed(&mut s, &c, "tenn");
                let shown = s.suggestions().unwrap();
                let list = shown.items[shown.prediction_start..].to_vec();
                match wanted {
                    Some(wanted) => {
                        for _ in 0..=list.iter().position(|x| x == wanted).unwrap() {
                            press(&mut s, &c, Key::Tab);
                        }
                        assert_eq!(press(&mut s, &c, Key::Enter).unwrap(), wanted);
                    }
                    None => s.reset(),
                }
                list
            };
            assert_eq!(pick(None, false), ["天の声〜…", "天気予報", "天ぷら"]);
            // 覚えない場所で選んでも、変わらない
            pick(Some("天ぷら"), true);
            assert_eq!(pick(Some("天ぷら"), false)[0], "天の声〜…");
            assert_eq!(pick(None, false), ["天ぷら", "天の声〜…", "天気予報"]);
            // 選び直せば、戻る
            for _ in 0..3 {
                pick(Some("天の声〜…"), false);
            }
            assert_eq!(pick(None, false)[0], "天の声〜…");
            // 変換には効かない
            assert_eq!(shared.read().unwrap().preferred(None, "てん"), None);
        }
    }

    #[test]
    fn a_pick_beyond_the_shown_ones_is_still_found() {
        let c = crate::predict::tests::with_model(crate::testutil::mini_with_ranked_words(&[
            RankedWord {
                reading: "てんのこえ".into(),
                surface: "天の声〜…".into(),
                predict: Some(1),
                convert: None,
                from: Some("てん".into()),
            },
        ]));
        let mut learned = Learning::new();
        let shown = |learned: &Learning, limit| -> Vec<String> {
            let found = crate::predict::predict_with(&c, "てん", Some(learned), limit, 1.0);
            found.iter().map(crate::predict::Prediction::text).collect()
        };
        assert_eq!(shown(&learned, 1), ["天の声〜…"]);
        let key = prediction_key("てんのこえ");
        let pick = Committed {
            reading: &key,
            surface: "天ぷら",
            chosen: true,
        };
        learned.record(None, &[pick], 1);
        assert_eq!(shown(&learned, 1), ["天ぷら"]);
        assert_eq!(shown(&learned, 2), ["天ぷら", "天の声〜…"]);
        // 変換で別の表記を選んでいれば、予測の印も効かない
        let mut learned = Learning::new();
        let word = Committed {
            reading: "てんのこえ",
            surface: "天の声",
            chosen: true,
        };
        learned.record(None, &[word], 1);
        assert_eq!(shown(&learned, 3), ["天気", "天ぷら", "天の声〜…"]);
        // 保存して読み直しても、残る
        let (again, skipped) =
            Learning::from_text(&learned.to_text(), crate::learning::Rule::default()).unwrap();
        assert_eq!((again.word_count(), skipped), (1, 0));
    }

    #[test]
    fn a_correction_keeps_the_ranks() {
        let c = converter();
        let mut s = session(false);
        typed(&mut s, &c, "kyou");
        press(&mut s, &c, Key::Space);
        assert!(s.apply_correction(&c, "きょう", "京").is_none());
        press(&mut s, &c, Key::Enter);
        // 補正が 1 位になっても、2 位に決めた語は 2 位。元の変換は、そのあとに残る
        typed(&mut s, &c, "tenki");
        press(&mut s, &c, Key::Space);
        assert!(s.apply_correction(&c, "てんき", "てんき").is_some());
        assert_eq!(
            s.candidates().unwrap().0[..3],
            ["てんき", "天気なのに寒い〜…", "天気"]
        );
    }

    #[test]
    fn registered_words_stay_above_ranked_words() {
        let c = converter();
        let mut words = UserDictionary::new();
        words.add(UserWord {
            reading: "きょう".into(),
            surface: "巨雨".into(),
            pos: Pos::Noun,
            memo: String::new(),
            day: 0,
        });
        c.set_user_dictionary(Arc::new(RwLock::new(words)));
        for live in [false, true] {
            let list = candidates(&mut session(live), &c, "kyou");
            assert_eq!(list[..2], ["巨雨", "キョウ＊"]);
        }
    }

    #[test]
    fn ranked_words_come_first_in_predictions() {
        let c = crate::predict::tests::with_model(converter());
        let shown = |reading: &str, limit| -> Vec<String> {
            let found = predict(&c, reading, limit, 1.0);
            found.iter().map(crate::predict::Prediction::text).collect()
        };
        // 読みを全部打ったところでも出る。2 文字では、まだ出ない
        assert_eq!(shown("てんき", 3)[0], "天気なのに寒い〜…");
        assert_eq!(shown("てん", 3), ["天気", "天ぷら"]);
        assert_eq!(shown("てんき", 1).len(), 1);
        // 文の途中からも。前の部分も、1 位に決めた語になる
        assert_eq!(shown("きょうはてんき", 3)[0], "キョウ＊は天気なのに寒い〜…");
        c.set_pack_enabled("otaku", false);
        assert!(shown("てんき", 3).is_empty());
    }

    /// 「てんき」まで打つと予測に出て、最後まで打っても出続ける決まり文句。
    fn phrase() -> Converter {
        crate::predict::tests::with_model(crate::testutil::mini_with_ranked_words(&[RankedWord {
            reading: "てんきはいいのに".into(),
            surface: "天気なのに寒い〜…".into(),
            predict: Some(1),
            convert: Some(2),
            from: Some("てんき".into()),
        }]))
    }

    #[test]
    fn a_phrase_is_predicted_from_its_mark_to_the_end() {
        let c = phrase();
        for (live, before) in [
            (false, ""),
            (true, ""),
            (true, "kyouhatenkigaiinokyouhaiitenkidesune"),
        ] {
            let mut s = session(live);
            s.set_prediction(true);
            typed(&mut s, &c, before);
            let mut shown = Vec::new();
            for k in "tenkihaiinoni".chars() {
                let text = typed(&mut s, &c, &k.to_string());
                let first = s.suggestions().map(|x| x.items[x.prediction_start].clone());
                shown.push(first.as_deref() == Some("天気なのに寒い〜…"));
                assert!(!text.contains("寒い"), "ライブ変換では置き換えない: {text}");
            }
            // 「てんき」(5 打目)から、最後まで
            assert_eq!(
                shown,
                (0..13).map(|i| i >= 4).collect::<Vec<_>>(),
                "{live} {before}"
            );
        }
    }

    #[test]
    fn a_phrase_is_second_for_its_mark_and_for_the_whole_reading() {
        let c = phrase();
        for live in [false, true] {
            let list = candidates(&mut session(live), &c, "tenki");
            assert_eq!(list[..2], ["天気", "天気なのに寒い〜…"]);
            // 全部を打って変換しても 2 位。1 位は、見せていた変換のまま
            let mut s = session(live);
            let c0 = crate::testutil::mini();
            typed(&mut s, &c, "tenkihaiinoni");
            press(&mut s, &c, Key::Space);
            let list = s.candidates().unwrap().0.into_owned();
            assert_eq!(list[0], c0.convert("てんきはいいのに").text());
            assert_eq!(list[1], "天気なのに寒い〜…");
            press(&mut s, &c, Key::Space);
            assert_eq!(press(&mut s, &c, Key::Enter).unwrap(), "天気なのに寒い〜…");
        }
    }

    #[test]
    fn broken_or_missing_meta_is_ignored() {
        for meta in [
            "",
            "{",
            "{}",
            r#"{"ranked":1}"#,
            r#"{"ranked":[{"reading":"","surface":"x"},{"reading":"あ"}]}"#,
        ] {
            assert!(read_meta(meta).is_empty(), "{meta}");
        }
        let words =
            read_meta(r#"{"ranked":[{"reading":"ああ","surface":"x","predict":0,"convert":300}]}"#);
        assert_eq!((words[0].predict, words[0].convert), (None, None));
    }
}

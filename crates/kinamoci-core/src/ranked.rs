//! 順位を決めた語(オタクパックだけ)。「予測で 1 位」「変換で 2 位」のように、語ごとに出す順位を決める。
//!
//! - 決めた順位は、学習・ほかの辞書・zenz の補正より優先する。ユーザー辞書の語だけは、もっと上(自分で登録したものなので)
//! - 変換の順位を決めた語は、ラティスに入れない。変換の結果ができたあとに、決めた場所へ差し込む。
//!   このため、2 位に決めた語がライブ変換に出たり、ほかの語の区切りが変わったりしない
//! - 決めた語を含む文節は、学習で覚えない(パックをオフにしたあとに、残らないように)
//!
//! 語は、パックの META の `ranked` に入れる(辞書の引き方のほうには入らない)。

use serde_json::{Value, json};

use crate::lattice::Origin;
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

impl RankedWord {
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
    pub(crate) fn place_first(&self, segments: Vec<Segment>) -> Vec<Segment> {
        let ranked = self.ranked_words();
        if ranked.iter().all(|w| w.convert != Some(1)) {
            return segments;
        }
        let mut out = Vec::with_capacity(segments.len());
        let mut at = 0;
        while at < segments.len() {
            let found = ranked
                .iter()
                .filter(|w| w.convert == Some(1))
                .filter_map(|w| Some((w, covering(&segments[at..], &w.reading)?)))
                .max_by_key(|(w, _)| w.reading.len());
            let Some((word, count)) = found else {
                out.push(segments[at].clone());
                at += 1;
                continue;
            };
            let last = &segments[at + count - 1];
            out.push(Segment {
                reading: word.reading.clone(),
                surface: word.surface.clone(),
                right_id: last.right_id,
                origin: Origin::Ranked,
                ..segments[at].clone()
            });
            at += count;
        }
        out
    }

    /// 文節の候補の一覧で、変換の順位を決めた語を、その順位に置く。
    pub(crate) fn apply_ranks(&self, reading: &str, candidates: &mut Vec<String>) {
        let ranked = self.ranked_words();
        let mut words: Vec<(u8, &str)> = ranked
            .iter()
            .filter(|w| w.reading == reading || w.from.as_deref() == Some(reading))
            .filter_map(|w| Some((w.convert?, w.surface.as_str())))
            .collect();
        words.sort_by_key(|(rank, _)| *rank);
        candidates.retain(|c| words.iter().all(|(_, surface)| c != surface));
        let registered = usize::from(
            candidates
                .first()
                .is_some_and(|first| !words.is_empty() && self.is_user_word(reading, first)),
        );
        let mut next = registered;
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
    pub(crate) fn placed_text(&self, reading: &str) -> Option<String> {
        self.ranked_words()
            .iter()
            .any(|w| w.convert == Some(1) && reading.contains(&w.reading))
            .then(|| self.place_first(self.best(reading).segments))
            .filter(|segments| segments.iter().any(|s| s.origin == Origin::Ranked))
            .map(|segments| segments.into_iter().map(|s| s.surface).collect())
    }

    /// 文節に、変換の順位を決めた語が入っているか(学習で覚えず、zenz の補正でも変えない)。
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
        press(&mut s, &c, Key::Space);
        assert_eq!(
            s.candidates().unwrap().0[..2],
            ["天気", "天気なのに寒い〜…"]
        );
    }

    #[test]
    fn learning_does_not_move_ranked_words_or_remember_them() {
        for live in [false, true] {
            let c = converter();
            let shared = Arc::new(RwLock::new(Learning::new()));
            let mut s = session(live);
            s.set_learning(Some(Arc::clone(&shared)));
            for _ in 0..5 {
                // 2 番目の候補(今日、決まり文句)を選んで確定する
                for keys in ["kyou", "tenki"] {
                    typed(&mut s, &c, keys);
                    press(&mut s, &c, Key::Space);
                    press(&mut s, &c, Key::Space);
                    press(&mut s, &c, Key::Enter);
                }
            }
            assert_eq!(candidates(&mut s, &c, "kyou")[..2], ["キョウ＊", "今日"]);
            press(&mut s, &c, Key::Enter);
            let list = candidates(&mut s, &c, "tenki");
            assert_eq!(list[..2], ["天気", "天気なのに寒い〜…"]);
            press(&mut s, &c, Key::Enter);
            let learned = shared.read().unwrap();
            assert_eq!(learned.preferred(None, "きょう"), Some("今日"));
            assert_eq!(learned.words_starting_with("てん", 9), [("てんき", "天気")]);
        }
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
            // 選んでも覚えない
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

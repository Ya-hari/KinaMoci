//! ライブ変換(打っている途中の読みを、そのまま変換して見せる)の土台。設計は docs/dev/live-conversion.md。
//!
//! 読みから文節ごとの 1 位を作る部分と、**長くなった入力の前の文節を固定する**部分。
//! キーごとの動き(いつ変換して、いつかなに戻すか)は、[`crate::session`] にある。
//!
//! 打鍵ごとに読みの全体を変換し直すと、読みが長いほど遅くなる。そこで、変換し直す部分が
//! [`FIX_OVER`] 文字を超えたら、末尾の [`KEEP_CLAUSES`] 文節を残して、前の文節を固定する。
//! 固定は「変換し直さない」だけで、確定ではない。固定した直後の文節は、左の文脈として
//! 変換に付けるが、見せる表記は固定したものを使う。

use std::ops::Range;

use crate::learning::{self, Learning, SharedLearning};
use crate::{Converter, alnum, bunsetsu, session};

/// 固定していない読みがこの文字数を超えたら、前の文節を固定する。
pub const FIX_OVER: usize = 20;

/// 固定せずに残す、末尾の文節の数。
pub const KEEP_CLAUSES: usize = 3;

/// 後ろの部分を変換するときに、左の文脈として付ける、固定した文節の数。
/// 付けないと、固定の直後の区切りや表記が、文全体の変換と変わることがある。
const CONTEXT_CLAUSES: usize = 2;

/// ライブ変換で見せる文節。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveClause {
    pub reading: String,
    pub surface: String,
}

/// 打ち始めの短い読みは、変換しない: かなが 1 拍までのときと、1 拍に `ー` `〜` `！` `？` が付いただけのとき。
pub(crate) fn too_short(reading: &str) -> bool {
    reading
        .trim_end_matches(['ー', '〜', '！', '？', '!', '?'])
        .chars()
        .filter(|c| !"ぁぃぅぇぉゃゅょゎ".contains(*c))
        .count()
        <= 1
}

/// 読みの全体を、文節ごとの 1 位にする。表記は、Space で変換したときの 1 位と同じ。
pub fn clauses(converter: &Converter, reading: &str) -> Vec<LiveClause> {
    clauses_with(converter, reading, None)
}

/// [`clauses`] に、覚えた表記(`learning`)を使う。文節の区切りは変えず、覚えた表記があれば、それを 1 位にする。
pub fn clauses_with(
    converter: &Converter,
    reading: &str,
    learning: Option<&Learning>,
) -> Vec<LiveClause> {
    if reading.is_empty() {
        return Vec::new();
    }
    let segments = converter.best(reading).segments;
    let segments = bunsetsu::split_adjective_noun(converter, segments);
    let segments = converter.place_first(segments, learning);
    let mut shown: Vec<LiveClause> = Vec::new();
    for range in bunsetsu::group(converter.connection(), &segments) {
        let words = &segments[range];
        let reading: String = words.iter().map(|w| w.reading.as_str()).collect();
        let best: String = words.iter().map(|w| w.surface.as_str()).collect();
        // 英数字と記号で始まる文節は、Space と同じに並べ直す(`100えん` → `100円`)
        let mut surface = if reading.starts_with(alnum::is_run_char) {
            let mut candidates = vec![best];
            // 候補の一覧は時間がかかるので、1 位が決まらないときだけ作る
            if alnum::needs_candidates(&reading, &candidates[0]) {
                candidates.extend(session::candidate_list(converter, &reading));
            }
            alnum::arrange(&reading, candidates).swap_remove(0)
        } else {
            best
        };
        // 2 位より下に決めた語は、覚えていても見せない
        if let Some(learning) = learning {
            let prev = shown
                .last()
                .map(|c| (c.surface.as_str(), c.reading.as_str()));
            if let Some(learned) = learning.preferred(prev, &reading)
                && !converter.only_when_chosen(&reading, learned)
            {
                surface = learned.to_string();
            }
        }
        // 登録した語は、学習より上
        let mut registered = vec![surface.clone()];
        if converter.promote_user(&reading, &mut registered) {
            surface = registered.swap_remove(0);
        }
        shown.push(LiveClause { reading, surface });
    }
    shown
}

/// [`clauses_after_held`] で、かなのまま見せる所の代わりに置く語(続く助詞を、助詞として読ませるため)。
const STAND_IN: &str = "これ";

/// かなのまま見せる所のすぐあとの読みを変換する。先頭が助詞などなら、それはかなの文節 `held` にくっつける。
fn clauses_after_held(
    converter: &Converter,
    held: &mut LiveClause,
    rest: &str,
    learning: Option<&Learning>,
) -> Vec<LiveClause> {
    let mut clauses = clauses_with(converter, &format!("{STAND_IN}{rest}"), learning);
    if let Some(first) = clauses.first()
        && let (Some(reading), Some(surface)) = (
            first.reading.strip_prefix(STAND_IN),
            first.surface.strip_prefix(STAND_IN),
        )
        && reading.is_empty() == surface.is_empty()
    {
        held.reading.push_str(reading);
        held.surface.push_str(surface);
        clauses.remove(0);
        return clauses;
    }
    clauses_with(converter, rest, learning)
}

/// 1 回の入力の間の、固定した文節を持つ。入力を確定・取り消したら、作り直す。
#[derive(Debug, Clone)]
pub struct LiveConversion {
    fix_over: usize,
    keep: usize,
    fixed: Vec<LiveClause>,
    /// 覚えた表記(あれば、文節の 1 位に使う)
    learning: Option<SharedLearning>,
    /// 変換せずに、かなのまま見せる所(読みの中のバイトの範囲。前から順)
    held: Vec<Range<usize>>,
}

impl Default for LiveConversion {
    fn default() -> Self {
        LiveConversion::new(FIX_OVER, KEEP_CLAUSES)
    }
}

impl LiveConversion {
    /// 固定の決まりを指定して作る(評価で比べるため。ふだんは `default`)。
    /// `keep` は 1 以上にする(0 は 1 とみなす)。
    pub fn new(fix_over: usize, keep: usize) -> Self {
        LiveConversion {
            fix_over,
            keep: keep.max(1),
            fixed: Vec::new(),
            learning: None,
            held: Vec::new(),
        }
    }

    /// 覚えた表記を使う(`None` なら使わない)。
    pub fn set_learning(&mut self, learning: Option<SharedLearning>) {
        self.learning = learning;
    }

    /// 変換せずに、かなのまま見せる所を決める(次の [`LiveConversion::update`] に渡す読みの、バイトの範囲)。
    /// 前と違えば、違う所から後ろの固定を外す。
    pub(crate) fn set_held(&mut self, held: Vec<Range<usize>>) {
        let same = self
            .held
            .iter()
            .zip(&held)
            .take_while(|(a, b)| a == b)
            .count();
        let changed = [self.held.get(same), held.get(same)]
            .into_iter()
            .flatten()
            .map(|r| r.start)
            .min();
        if let Some(changed) = changed {
            let mut end = 0;
            let keep = self
                .fixed
                .iter()
                .take_while(|c| {
                    end += c.reading.len();
                    end <= changed
                })
                .count();
            self.fixed.truncate(keep);
        }
        self.held = held;
    }

    /// 固定した文節。
    pub fn fixed(&self) -> &[LiveClause] {
        &self.fixed
    }

    /// 先頭からの文節を `clauses` に決めて、固定する(少し遅れて届く補正を、続きを打っても保つため)。
    /// 読みが変わったら、ほかの固定と同じように外れる。
    pub fn fix(&mut self, clauses: Vec<LiveClause>) {
        self.fixed = clauses;
    }

    /// 固定をすべて外す。
    pub fn clear(&mut self) {
        self.fixed.clear();
        self.held.clear();
    }

    /// `reading` の先頭と読みが合う固定だけを残す。残した固定の読みの長さ(バイト)を返す。
    pub fn release_unmatched(&mut self, reading: &str) -> usize {
        let mut start = 0;
        let mut matched = 0;
        for clause in &self.fixed {
            if !reading[start..].starts_with(&clause.reading) {
                break;
            }
            start += clause.reading.len();
            matched += 1;
        }
        self.fixed.truncate(matched);
        start
    }

    /// `start` から後ろを変換する。固定した最後の [`CONTEXT_CLAUSES`] 文節を左の文脈に付けて変換し、
    /// 区切りが固定と合えば、文脈の分を捨てる。合わなければ、後ろだけを変換する。
    fn convert_tail(&self, converter: &Converter, reading: &str, start: usize) -> Vec<LiveClause> {
        let guard = self.learning.as_ref().map(learning::read);
        let learned = guard.as_deref();
        let context = &self.fixed[self.fixed.len().saturating_sub(CONTEXT_CLAUSES)..];
        let length: usize = context.iter().map(|c| c.reading.len()).sum();
        if length > 0 && start < reading.len() {
            let mut converted = self.clauses_from(converter, reading, start - length, learned);
            let mut seen = 0;
            let cut = converted.iter().position(|c| {
                seen += c.reading.len();
                seen >= length
            });
            if let Some(index) = cut
                && seen == length
            {
                return converted.split_off(index + 1);
            }
        }
        self.clauses_from(converter, reading, start, learned)
    }

    /// `reading` の `from` から後ろを、文節にする。かなのまま見せる所([`LiveConversion::set_held`])は、変換しない。
    fn clauses_from(
        &self,
        converter: &Converter,
        reading: &str,
        from: usize,
        learned: Option<&Learning>,
    ) -> Vec<LiveClause> {
        let held: Vec<&Range<usize>> = self
            .held
            .iter()
            .filter(|h| h.start >= from && h.end <= reading.len())
            .collect();
        let Some(first) = held.first() else {
            return clauses_with(converter, &reading[from..], learned);
        };
        let mut out = clauses_with(converter, &reading[from..first.start], learned);
        for (i, range) in held.iter().enumerate() {
            let kana = reading[(*range).clone()].to_string();
            let mut clause = LiveClause {
                reading: kana.clone(),
                surface: kana,
            };
            let end = held.get(i + 1).map_or(reading.len(), |next| next.start);
            let rest = &reading[range.end..end];
            let after = if rest.is_empty() {
                Vec::new()
            } else {
                clauses_after_held(converter, &mut clause, rest, learned)
            };
            out.push(clause);
            out.extend(after);
        }
        out
    }

    /// 読みが変わるたびに呼ぶ。見せる文節(固定した文節と、その後ろ)を返す。
    ///
    /// 変換するのは、固定していない後ろの部分(と、文脈の文節)だけ。削除や途中の直しで、固定した文節の読みが
    /// 合わなくなったら、そこから後ろの固定を外す。
    pub fn update(&mut self, converter: &Converter, reading: &str) -> Vec<LiveClause> {
        let start = self.release_unmatched(reading);
        let tail = self.convert_tail(converter, reading, start);
        let mut shown = self.fixed.clone();
        shown.extend(tail.iter().cloned());

        // いま変換した結果を、そのまま固定に移す(固定のための変換はしない)
        let mut length: usize = tail.iter().map(|c| c.reading.chars().count()).sum();
        let mut remaining = tail.len();
        for clause in tail {
            if length <= self.fix_over || remaining <= self.keep {
                break;
            }
            length -= clause.reading.chars().count();
            remaining -= 1;
            self.fixed.push(clause);
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil;

    fn text(clauses: &[LiveClause]) -> String {
        clauses.iter().map(|c| c.surface.as_str()).collect()
    }

    fn reading(clauses: &[LiveClause]) -> String {
        clauses.iter().map(|c| c.reading.as_str()).collect()
    }

    /// 1 文字ずつ打つ。最後に見せた文節を返す。
    fn type_in(live: &mut LiveConversion, converter: &Converter, input: &str) -> Vec<LiveClause> {
        let mut shown = Vec::new();
        for (index, c) in input.char_indices() {
            shown = live.update(converter, &input[..index + c.len_utf8()]);
        }
        shown
    }

    const SENTENCE: &str = "きょうはいいてんきですね";

    #[test]
    fn short_input_is_converted_as_a_whole() {
        let converter = testutil::mini();
        let mut live = LiveConversion::default();
        let input = SENTENCE;
        let shown = type_in(&mut live, &converter, input);
        assert!(live.fixed().is_empty());
        assert_eq!(shown, clauses(&converter, input));
    }

    #[test]
    fn earlier_clauses_are_fixed_once_the_input_is_long() {
        let converter = testutil::mini();
        let mut live = LiveConversion::default();
        let input = SENTENCE.repeat(4);
        let shown = type_in(&mut live, &converter, &input);
        assert!(!live.fixed().is_empty());
        assert_eq!(reading(&shown), input);
        // 固定した文節は、見せる文節の先頭にそのまま出る
        assert_eq!(&shown[..live.fixed().len()], live.fixed());
        // この入力では、固定しても文全体の変換と同じになる
        assert_eq!(text(&shown), text(&clauses(&converter, &input)));
    }

    #[test]
    fn the_last_clauses_stay_open() {
        let converter = testutil::mini();
        let mut live = LiveConversion::new(0, 2);
        let input = SENTENCE.repeat(2);
        let shown = live.update(&converter, &input);
        assert!(shown.len() > 2);
        assert_eq!(live.fixed(), &shown[..shown.len() - 2]);
    }

    #[test]
    fn deleting_into_a_fixed_clause_releases_it() {
        let converter = testutil::mini();
        let mut live = LiveConversion::new(0, 1);
        let input = SENTENCE.repeat(2);
        live.update(&converter, &input);
        let first = live.fixed()[0].clone();

        // 2 文節目の途中まで消すと、固定は 1 文節目だけが残る
        let mut chars = first.reading.chars().count() + 1;
        let cut: String = input.chars().take(chars).collect();
        let shown = live.update(&converter, &cut);
        assert_eq!(reading(&shown), cut);
        assert_eq!(shown[0], first);

        // 1 文節目も消すと、固定はなくなる
        chars = first.reading.chars().count() - 1;
        let cut: String = input.chars().take(chars).collect();
        let shown = live.update(&converter, &cut);
        assert_eq!(reading(&shown), cut);
        assert_eq!(shown, clauses(&converter, &cut));

        assert!(live.update(&converter, "").is_empty());
        assert!(live.fixed().is_empty());
    }

    #[test]
    fn one_mora_is_too_short() {
        for reading in ["", "き", "きょ", "あー", "え？", "！"] {
            assert!(too_short(reading), "{reading}");
        }
        for reading in ["きょう", "かみ", "あっ", "ほん", "->"] {
            assert!(!too_short(reading), "{reading}");
        }
    }

    #[test]
    fn numbers_are_shown_as_space_converts_them() {
        let converter = testutil::mini();
        assert_eq!(text(&clauses(&converter, "100")), "100");
    }
}

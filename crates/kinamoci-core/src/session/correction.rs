//! 少し遅れて届く補正(zenz)を、変換中の文節に当てはめる(`docs/plans/zenz-correction-plan.md`)。
//!
//! 流れ: Space で変換したら [`Session::correction_reading`] の読みを、呼ぶ側が zenz に渡す。答えが来たら
//! [`Session::apply_correction`] に渡す。その間にキーが来ていれば、何も変えない(古い補正を出さない)。
//!
//! 補正は、文節ごとに当てはめる。次の文節は、元のまま残す:
//! - 補正と同じ表記の文節
//! - ユーザー辞書の語が入っている文節と、変換の順位を決めた語([`crate::ranked`])が入っている文節
//! - 覚えた表記(学習)を出している文節。元の変換を選び直した人に、同じ補正を出し続けないため
//!
//! 変えた文節では、補正が 1 番目、元の変換が 2 番目の候補になる。
//!
//! ライブ変換の途中でも、手が止まったら同じように補正する([`Session::live_correction_reading`])。ちらつかないように:
//! - 最後の文節は、変えない(打ちかけのことが多い)
//! - 補正した文節([`Pin`])は、読みが変わるまで保つ。同じ文節は、途中では 1 度しか直さない
//! - 最後の文節より前が、答えをもらったときと同じなら、もう頼まない

use std::collections::HashMap;

use super::*;
use crate::align::AlignToken;

/// 補正を頼む読みの、長さの上限(文字)。これより長い文は、時間内に終わらない。
const MAX_READING: usize = 100;

/// 補正で変わる文節 1 つ分(元の文節をまとめることがある)。
struct Group {
    /// 元の文節の範囲
    clauses: std::ops::Range<usize>,
    /// 補正の表記
    corrected: String,
}

/// ライブ変換の途中で補正した文節。
#[derive(Debug, Clone)]
pub(super) struct Pin {
    /// 読みの中の始まり(文字の数)
    start: usize,
    reading: String,
    surface: String,
    /// 元の変換
    original: String,
}

/// 見せている補正の 1 つ。
pub(super) struct ShownCorrection {
    /// 読みの中の位置(文字の数)
    pub(super) reading: std::ops::Range<usize>,
    pub(super) surface: String,
    pub(super) original: String,
}

impl Live {
    /// `shown` の `i` 番目が、補正した文節なら、その控え。
    pub(super) fn pin_at(&self, i: usize) -> Option<&Pin> {
        let clause = &self.shown[i];
        find_pin(
            &self.pins,
            chars_of(&self.shown[..i]),
            &clause.reading,
            &clause.surface,
        )
    }

    /// 見せていない補正の控えを、捨てる。
    pub(super) fn prune_pins(&mut self) {
        if self.pins.is_empty() {
            return;
        }
        self.pins = (0..self.shown.len())
            .filter_map(|i| self.pin_at(i).cloned())
            .collect();
    }

    /// 変換中の文節にしたとき: 補正した文節に、元の変換を残す。
    pub(super) fn mark_pins(&self, clauses: &mut [Clause]) {
        let mut start = 0;
        for clause in clauses {
            if let Some(pin) = find_pin(&self.pins, start, &clause.reading, clause.surface()) {
                put_first(clause, &pin.surface, &pin.original);
            }
            start += clause.reading.chars().count();
        }
    }

    /// 最後の文節より前。
    fn front(&self) -> &[LiveClause] {
        &self.shown[..self.shown.len().saturating_sub(1)]
    }
}

fn find_pin<'a>(pins: &'a [Pin], start: usize, reading: &str, surface: &str) -> Option<&'a Pin> {
    pins.iter()
        .find(|p| p.start == start && p.reading == reading && p.surface == surface)
}

/// 読みの長さ(文字の数)の合計。
fn chars_of(clauses: &[LiveClause]) -> usize {
    clauses.iter().map(|c| c.reading.chars().count()).sum()
}

/// 補正を頼める読みか(英字が入っていると、頼まない。長すぎる文は、時間内に終わらない)。
fn can_ask(reading: &str) -> bool {
    let letters = |c: char| c.is_ascii_alphabetic() || matches!(c, 'ａ'..='ｚ' | 'Ａ'..='Ｚ');
    reading.chars().count() <= MAX_READING && !reading.contains(letters)
}

/// 候補を、補正・元の変換・残りの順にして、補正を選ぶ。
pub(super) fn put_first(clause: &mut Clause, corrected: &str, original: &str) {
    clause
        .candidates
        .retain(|c| c != corrected && c != original);
    clause.candidates.insert(0, corrected.to_string());
    clause.selected = 0;
    // 補正をやり直して、元の変換に戻ったときは、補正ではない
    let changed = corrected != original;
    if changed {
        clause.candidates.insert(1, original.to_string());
    }
    clause.correction = changed.then(|| corrected.to_string());
    clause.uncorrected = changed.then(|| original.to_string());
}

/// 見直した結果(読み全体の 1 位)に、見せている補正を当てはめる。補正した文節には、迷いを付けない
/// (元の変換をすすめて、行ったり来たりしないように)。文節の切れ目が合わなければ `None`。
pub(super) fn with_corrections(
    clauses: Vec<review::ReviewClause>,
    corrections: &[ShownCorrection],
) -> Option<Vec<review::ReviewClause>> {
    if corrections.is_empty() {
        return Some(clauses);
    }
    let mut out: Vec<review::ReviewClause> = Vec::new();
    // ここまでの補正で、表記が何文字ずれたか(元の長さの合計と、補正の長さの合計)
    let (mut original, mut corrected) = (0, 0);
    let mut corrections = corrections.iter().peekable();
    let mut clauses = clauses.into_iter();
    while let Some(mut clause) = clauses.next() {
        let Some(fix) = corrections.next_if(|f| f.reading.start < clause.end) else {
            if let Some(at) = &mut clause.rival_at {
                at.start = (at.start + corrected).checked_sub(original)?;
            }
            out.push(clause);
            continue;
        };
        if fix.reading.start != clause.start {
            return None;
        }
        let mut surface = clause.surface;
        let mut end = clause.end;
        while end < fix.reading.end {
            let next = clauses.next()?;
            surface.push_str(&next.surface);
            end = next.end;
        }
        if end != fix.reading.end || surface != fix.original {
            return None;
        }
        original += fix.original.chars().count();
        corrected += fix.surface.chars().count();
        out.push(review::ReviewClause {
            start: fix.reading.start,
            end,
            surface: fix.surface.clone(),
            margin: None,
            rival: None,
            rival_at: None,
        });
    }
    // 迷った所が、補正した文節にかかっているものも、付けない
    let fixed: Vec<_> = out
        .iter()
        .filter(|c| c.margin.is_none())
        .map(|c| c.start..c.end)
        .collect();
    for clause in &mut out {
        if let Some(at) = &clause.rival_at
            && fixed
                .iter()
                .any(|f| f.start < at.reading.end && at.reading.start < f.end)
        {
            (clause.margin, clause.rival, clause.rival_at) = (None, None, None);
        }
    }
    Some(out)
}

impl Session {
    /// ライブ変換の途中で、手が止まったときに、補正を頼む読み。頼まないときは `None`
    /// (文節が 1 つだけ、英字が入っている、打ち間違いを直した読み、カーソルが途中、予測を選んでいる、
    /// 最後の文節より前が前と同じ)。
    pub fn live_correction_reading(&self) -> Option<String> {
        // 読みを作るときの、打ったキーの控えを、外に残さない
        romaji_word::with_keys(None, || {
            let State::Input(buffer) = &self.state else {
                return None;
            };
            let live = &self.live;
            let front = live.front();
            if !live.options.enabled
                || front.is_empty()
                || !buffer.after.is_empty()
                || !buffer.fix.is_empty()
                || !buffer.held.is_empty()
                || self.suggest.selected.is_some()
                || front == live.asked
                || (0..front.len()).all(|i| live.pin_at(i).is_some())
            {
                return None;
            }
            let reading = live.shown_reading();
            (can_ask(&reading) && reading == buffer.settled_reading()).then_some(reading)
        })
    }

    /// 途中の補正を、最後の文節より前に当てはめる。
    fn apply_live_correction(
        &mut self,
        converter: &Converter,
        reading: &str,
        text: &str,
    ) -> Option<Output> {
        if self.live_correction_reading().as_deref() != Some(reading) {
            return None;
        }
        let shown = &self.live.shown;
        let parts: Vec<Part> = shown
            .iter()
            .map(|c| (c.reading.as_str(), c.surface.as_str()))
            .collect();
        let groups: Vec<Group> = match_clauses(converter, &parts, reading, text)
            .unwrap_or_default()
            .into_iter()
            .filter(|g| {
                g.clauses.end < shown.len()
                    && !g.clauses.clone().any(|i| self.live.pin_at(i).is_some())
                    && !self.keeps_original(converter, &parts, g)
            })
            .collect();
        let Some(end) = groups.last().map(|g| g.clauses.end) else {
            self.live.asked = self.live.front().to_vec();
            return None;
        };
        let mut new: Vec<LiveClause> = Vec::new();
        let mut at = 0;
        for group in groups {
            new.extend_from_slice(&shown[at..group.clauses.start]);
            at = group.clauses.end;
            let old = &shown[group.clauses];
            let pin = Pin {
                start: chars_of(&new),
                reading: old.iter().map(|c| c.reading.as_str()).collect(),
                surface: group.corrected,
                original: old.iter().map(|c| c.surface.as_str()).collect(),
            };
            new.push(LiveClause {
                reading: pin.reading.clone(),
                surface: pin.surface.clone(),
            });
            self.live.pins.push(pin);
        }
        // 続きを打っても変わらないように、補正した所までを固定する
        self.live.conversion.fix(new.clone());
        new.extend_from_slice(&shown[end..]);
        self.live.shown = new;
        self.live.asked = self.live.front().to_vec();
        if !self.suggest.follow(&self.live)
            && let State::Input(buffer) = &self.state
        {
            self.suggest.reading.clear();
            let history = self.learning.as_ref().filter(|_| !self.no_learning);
            romaji_word::with_keys(None, || {
                self.suggest
                    .update(buffer, Some(converter), &self.live, history);
            });
        }
        let mut out = self.shown();
        out.mode = Some(self.mode);
        Some(out)
    }

    /// 見せている補正(読みの順)。
    pub(super) fn shown_corrections(&self) -> Vec<ShownCorrection> {
        match &self.state {
            State::Input(_) => (0..self.live.shown.len())
                .filter_map(|i| self.live.pin_at(i))
                .map(|p| ShownCorrection {
                    reading: p.start..p.start + p.reading.chars().count(),
                    surface: p.surface.clone(),
                    original: p.original.clone(),
                })
                .collect(),
            State::Converting { clauses, .. } => {
                let mut at = 0;
                let mut out = Vec::new();
                for clause in clauses {
                    let start = at;
                    at += clause.reading.chars().count();
                    if clause.correction.as_deref() == Some(clause.surface()) {
                        out.push(ShownCorrection {
                            reading: start..at,
                            surface: clause.surface().to_string(),
                            original: uncorrected(clause).to_string(),
                        });
                    }
                }
                out
            }
            State::Direct => Vec::new(),
        }
    }

    /// Space で変換した直後で、まだ何もしていないときの、読みの全体。補正を頼めないときは `None`
    /// (英字が入っている、長すぎる、打ち間違いを直した変換)。
    pub fn correction_reading(&self) -> Option<&str> {
        self.correctable.as_deref()
    }

    /// 変換に入ったところで、補正を頼める読みを覚える。
    pub(super) fn offer_correction(&mut self) {
        self.correctable = match &self.state {
            State::Converting { clauses, .. } if !self.corrected => {
                let reading: String = clauses.iter().map(|c| c.reading.as_str()).collect();
                can_ask(&reading).then_some(reading)
            }
            _ => None,
        };
    }

    /// `reading` への補正 `text` を、変換中の文節か、ライブ変換の途中の文節に当てはめる。
    /// 画面が変わるときだけ、新しい内容を返す。
    ///
    /// 頼んでからキーが来ていたとき、`text` が辞書の語とかな書きで組み立てられないときは、何も変えない。
    pub fn apply_correction(
        &mut self,
        converter: &Converter,
        reading: &str,
        text: &str,
    ) -> Option<Output> {
        if matches!(self.state, State::Input(_)) {
            return self.apply_live_correction(converter, reading, text);
        }
        if self.correctable.as_deref() != Some(reading) {
            return None;
        }
        // 1 回の変換に、補正は 1 回だけ
        self.correctable = None;
        let State::Converting { clauses, focus } = &self.state else {
            return None;
        };
        let parts: Vec<Part> = clauses
            .iter()
            .map(|c| (c.reading.as_str(), c.surface()))
            .collect();
        let groups: Vec<Group> = match_clauses(converter, &parts, reading, text)?
            .into_iter()
            .filter(|g| {
                let learned = |c: &Clause| c.learned.as_deref() == Some(c.surface());
                !clauses[g.clauses.clone()].iter().any(learned)
                    && !self.keeps_original(converter, &parts, g)
            })
            .collect();
        if groups.is_empty() {
            return None;
        }
        let whole = groups[0].clauses.len() == clauses.len();
        let old_focus = *focus;
        let State::Converting { clauses, .. } = &mut self.state else {
            unreachable!("上で確かめた")
        };
        let mut old = std::mem::take(clauses).into_iter();
        let mut new: Vec<Clause> = Vec::new();
        let mut new_focus = 0;
        let mut at = 0;
        let mut groups = groups.into_iter().peekable();
        while let Some(first) = old.next() {
            let start = at;
            let clause = match groups.next_if(|g| g.clauses.start == start) {
                Some(group) => {
                    let mut merged = vec![first];
                    merged.extend(old.by_ref().take(group.clauses.len() - 1));
                    at = group.clauses.end;
                    romaji_word::with_candidate_keys(self.typed_keys.clone(), || {
                        corrected_clause(converter, &merged, group.corrected, whole)
                    })
                }
                None => {
                    at += 1;
                    first
                }
            };
            if (start..at).contains(&old_focus) {
                new_focus = new.len();
            }
            new.push(clause);
        }
        self.state = State::Converting {
            clauses: new,
            focus: new_focus,
        };
        let mut out = self.shown();
        out.mode = Some(self.mode);
        Some(out)
    }

    /// 補正で変えない文節か(ユーザー辞書の語か、覚えた表記を出している)。
    fn keeps_original(&self, converter: &Converter, parts: &[Part], group: &Group) -> bool {
        let learning = self.learning.as_ref().map(learning::read);
        group.clauses.clone().any(|i| {
            let (reading, surface) = parts[i];
            let prev = (i > 0).then(|| (parts[i - 1].1, parts[i - 1].0));
            learning
                .as_ref()
                .is_some_and(|l| l.preferred(prev, reading) == Some(surface))
                || converter.contains_user_word(reading, surface)
                || converter.holds_ranked(reading, surface)
        })
    }
}

/// 文節の、読みと、見せている表記。
type Part<'a> = (&'a str, &'a str);

/// 補正する前の表記。
fn uncorrected(clause: &Clause) -> &str {
    match &clause.uncorrected {
        Some(original) if clause.correction.as_deref() == Some(clause.surface()) => original,
        _ => clause.surface(),
    }
}

/// 補正の表記を、元の文節の区切りに合わせて分ける。表記が変わるところだけを返す。
/// 区切りが合わないところは、合うところまでの文節を 1 つにまとめる。
///
/// `text` が、辞書の語とかな書き(読みのまま)で組み立てられなければ `None`。
fn match_clauses(
    converter: &Converter,
    clauses: &[Part],
    reading: &str,
    text: &str,
) -> Option<Vec<Group>> {
    let words = converter
        .align_or_spell(&[AlignToken {
            reading: reading.to_string(),
            surface: text.to_string(),
        }])?
        .words;
    // 語の終わり: 読みの位置 → 表記の位置
    let mut ends: HashMap<usize, usize> = HashMap::new();
    let (mut r, mut s) = (0, 0);
    for word in &words {
        r += word.reading.chars().count();
        s += word.surface.chars().count();
        ends.insert(r, s);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut groups = Vec::new();
    let (mut from, mut from_surface, mut at) = (0, 0, 0);
    for (i, clause) in clauses.iter().enumerate() {
        at += clause.0.chars().count();
        let Some(&end) = ends.get(&at) else {
            continue;
        };
        let corrected: String = chars[from_surface..end].iter().collect();
        let original: String = clauses[from..=i].iter().map(|c| c.1).collect();
        if corrected != original {
            groups.push(Group {
                clauses: from..i + 1,
                corrected,
            });
        }
        from = i + 1;
        from_surface = end;
    }
    Some(groups)
}

/// 補正した文節。候補は、補正・元の変換・ふつうの候補の順。
fn corrected_clause(
    converter: &Converter,
    merged: &[Clause],
    corrected: String,
    whole: bool,
) -> Clause {
    let reading: String = merged.iter().map(|c| c.reading.as_str()).collect();
    // 途中で補正した文節を、もう一度直すときも、2 番目は、いちばん元の変換
    let original: String = merged.iter().map(uncorrected).collect();
    let mut clause = clause_with_first(converter, reading, corrected.clone(), whole);
    put_first(&mut clause, &corrected, &original);
    converter.apply_ranks(&clause.reading, &mut clause.candidates);
    clause
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::mini;
    use crate::userdict::{Pos, UserDictionary, UserWord};
    use std::sync::RwLock;

    fn press(s: &mut Session, key: Key, engine: &Converter) -> Output {
        s.send_key(&KeyEvent::new(key), Some(engine))
    }

    /// `romaji` を打って Space で変換したところ。
    fn converting(engine: &Converter, romaji: &str) -> Session {
        let mut s = Session::new(Arc::new(RomajiTable::builtin()));
        convert(&mut s, engine, romaji);
        s
    }

    fn convert(s: &mut Session, engine: &Converter, romaji: &str) {
        for c in romaji.chars() {
            press(s, Key::Char(c), engine);
        }
        press(s, Key::Space, engine);
    }

    fn text(s: &Session) -> String {
        s.preedit().unwrap().text
    }

    /// 変換して、同じ読みの補正を当てはめる。画面が変わったら、その文字列。
    fn correct(s: &mut Session, engine: &Converter, corrected: &str) -> Option<String> {
        let reading = s.correction_reading()?.to_string();
        s.apply_correction(engine, &reading, corrected)
            .map(|out| out.preedit.unwrap().text)
    }

    #[test]
    fn the_correction_comes_first_and_the_original_stays_second() {
        let engine = mini();
        let mut s = converting(&engine, "kyouto");
        assert_eq!(text(&s), "京都");
        assert_eq!(
            correct(&mut s, &engine, "今日と").as_deref(),
            Some("今日と")
        );
        let (candidates, selected) = s.candidates().unwrap();
        assert_eq!((candidates[1].as_str(), selected), ("京都", 0));
        press(&mut s, Key::Space, &engine);
        assert_eq!(text(&s), "京都");
        let out = press(&mut s, Key::Enter, &engine);
        assert_eq!(out.committed.as_deref(), Some("京都"));
    }

    #[test]
    fn the_same_text_or_text_outside_the_dictionary_changes_nothing() {
        let engine = mini();
        for corrected in ["京都", "狂徒", "", "今日", "きょう都"] {
            let mut s = converting(&engine, "kyouto");
            assert_eq!(correct(&mut s, &engine, corrected), None, "{corrected}");
            assert_eq!(text(&s), "京都");
        }
    }

    #[test]
    fn any_key_after_the_conversion_makes_the_correction_stale() {
        let engine = mini();
        for key in [
            Key::Space,
            Key::Right,
            Key::Enter,
            Key::Escape,
            Key::Char('a'),
        ] {
            let mut s = converting(&engine, "kyouto");
            let reading = s.correction_reading().unwrap().to_string();
            press(&mut s, key, &engine);
            let before = s.preedit();
            assert!(s.apply_correction(&engine, &reading, "今日と").is_none());
            assert_eq!(s.preedit(), before);
        }
        // 別の読みへの補正・確定や取り消しのあとも、使わない
        let mut s = converting(&engine, "kyouto");
        assert!(s.apply_correction(&engine, "きょう", "今日").is_none());
        s.commit();
        assert!(s.correction_reading().is_none());
        let mut s = converting(&engine, "kyouto");
        s.reset();
        assert!(s.correction_reading().is_none());
    }

    #[test]
    fn only_the_changed_clause_is_replaced() {
        let engine = mini();
        let mut s = converting(&engine, "kyouhaiitenkidesune");
        let before = text(&s);
        let (lengths, _) = s.clauses().unwrap();
        assert!(
            before.starts_with("今日は") && lengths.len() >= 2,
            "{before}"
        );
        let corrected = before.replacen("今日は", "きょうは", 1);
        assert_eq!(correct(&mut s, &engine, &corrected), Some(corrected));
        let (after, focus) = s.clauses().unwrap();
        assert_eq!((after[0], focus), (4, 0));
        assert_eq!(after[1..], lengths[1..]);
        assert_eq!(s.candidates().unwrap().0[1], "今日は");
    }

    #[test]
    fn letters_are_not_corrected() {
        let engine = mini();
        let s = converting(&engine, "kyouq");
        assert_eq!(s.correction_reading(), None);
    }

    #[test]
    fn user_words_are_kept() {
        let engine = mini();
        let mut words = UserDictionary::new();
        assert!(words.add(UserWord {
            reading: "きょうと".into(),
            surface: "京都".into(),
            pos: Pos::Noun,
            memo: String::new(),
            day: 1,
        }));
        engine.set_user_dictionary(Arc::new(RwLock::new(words)));
        let mut s = converting(&engine, "kyouto");
        assert_eq!(correct(&mut s, &engine, "今日と"), None);
        assert_eq!(text(&s), "京都");
    }

    #[test]
    fn an_accepted_correction_is_not_learned_but_a_rejected_one_teaches_the_original() {
        let engine = mini();
        let shared: SharedLearning = Arc::new(RwLock::new(Learning::new()));
        let mut s = Session::new(Arc::new(RomajiTable::builtin()));
        s.set_learning(Some(Arc::clone(&shared)));
        convert(&mut s, &engine, "kyouto");
        assert!(correct(&mut s, &engine, "今日と").is_some());
        press(&mut s, Key::Enter, &engine);
        assert_eq!(learning::read(&shared).word_count(), 0);

        // 元の変換を選び直したら、次からは、補正で変えない
        convert(&mut s, &engine, "kyouto");
        assert!(correct(&mut s, &engine, "今日と").is_some());
        press(&mut s, Key::Space, &engine);
        press(&mut s, Key::Enter, &engine);
        convert(&mut s, &engine, "kyouto");
        assert_eq!(correct(&mut s, &engine, "今日と"), None);
        assert_eq!(text(&s), "京都");
    }

    const TYPED: &str = "kyouhaiitenkidesune";

    /// ライブ変換で `romaji` を打ったところ。
    fn typing(engine: &Converter, romaji: &str) -> Session {
        let mut s = Session::new(Arc::new(RomajiTable::builtin()));
        s.set_live(LiveOptions {
            enabled: true,
            ..LiveOptions::default()
        });
        type_all(&mut s, engine, romaji);
        s
    }

    fn type_all(s: &mut Session, engine: &Converter, romaji: &str) {
        for c in romaji.chars() {
            press(s, Key::Char(c), engine);
        }
    }

    /// 手が止まったところで、補正を当てはめる。画面が変わったら、その文字列。
    fn pause(s: &mut Session, engine: &Converter, corrected: &str) -> Option<String> {
        let reading = s.live_correction_reading()?;
        s.apply_correction(engine, &reading, corrected)
            .map(|out| out.preedit.unwrap().text)
    }

    #[test]
    fn a_correction_while_typing_stays_as_typing_goes_on() {
        let engine = mini();
        let mut s = typing(&engine, TYPED);
        assert_eq!(text(&s), "今日はいい天気ですね");
        let corrected = "きょうはいい天気ですね";
        assert_eq!(
            pause(&mut s, &engine, corrected).as_deref(),
            Some(corrected)
        );
        assert_eq!(s.preedit().unwrap().state, PreeditState::Input);
        // 同じところでは、もう頼まない
        assert_eq!(s.live_correction_reading(), None);
        // 続きを打っても、消しても、元に戻らない
        for c in "kyouha".chars() {
            press(&mut s, Key::Char(c), &engine);
            assert!(text(&s).starts_with("きょうは"), "{}", text(&s));
        }
        press(&mut s, Key::Backspace, &engine);
        assert!(text(&s).starts_with("きょうは"));
        // 見えているとおりに確定する
        let shown = text(&s);
        let out = press(&mut s, Key::Enter, &engine);
        assert_eq!(out.committed, Some(shown));
        // 次の入力には、残らない
        type_all(&mut s, &engine, TYPED);
        assert_eq!(text(&s), "今日はいい天気ですね");
        assert!(s.live_correction_reading().is_some());
    }

    #[test]
    fn the_last_clause_is_not_corrected_while_typing() {
        let engine = mini();
        // 文節が 1 つだけなら、頼まない
        assert_eq!(typing(&engine, "kyouto").live_correction_reading(), None);
        let mut s = typing(&engine, TYPED);
        assert_eq!(pause(&mut s, &engine, "今日はいいてんきですね"), None);
        assert_eq!(text(&s), "今日はいい天気ですね");
        // 答えが同じだったので、前の部分が変わるまで、もう頼まない
        assert_eq!(s.live_correction_reading(), None);
    }

    #[test]
    fn keys_after_the_pause_make_the_correction_stale() {
        let engine = mini();
        for key in [
            Key::Char('a'),
            Key::Backspace,
            Key::Left,
            Key::Space,
            Key::Enter,
            Key::Escape,
        ] {
            let mut s = typing(&engine, TYPED);
            let reading = s.live_correction_reading().unwrap();
            press(&mut s, key, &engine);
            let before = s.preedit();
            let corrected = "きょうはいい天気ですね";
            // Space のあとは、変換中の補正として当てはまる
            if key != Key::Space {
                assert!(s.apply_correction(&engine, &reading, corrected).is_none());
                assert_eq!(s.preedit(), before, "{key:?}");
            }
        }
        // ライブ変換がオフ・英字入りは、頼まない
        let mut s = typing(&engine, TYPED);
        s.set_live(LiveOptions::default());
        assert_eq!(s.live_correction_reading(), None);
        assert_eq!(
            typing(&engine, "kyouhaiitenkiqk").live_correction_reading(),
            None
        );
    }

    #[test]
    fn space_after_a_correction_while_typing_offers_the_original_second() {
        let engine = mini();
        let mut s = typing(&engine, TYPED);
        pause(&mut s, &engine, "きょうはいい天気ですね").unwrap();
        press(&mut s, Key::Space, &engine);
        assert_eq!(text(&s), "きょうはいい天気ですね");
        press(&mut s, Key::Home, &engine);
        let (candidates, selected) = s.candidates().unwrap();
        assert_eq!(
            (candidates[..2].to_vec(), selected),
            (vec!["きょうは".into(), "今日は".into()], 0)
        );

        // 文全体の補正が、元の変換と同じに戻したら、補正ではなくなる
        let mut s = typing(&engine, TYPED);
        pause(&mut s, &engine, "きょうはいい天気ですね").unwrap();
        press(&mut s, Key::Space, &engine);
        assert_eq!(
            correct(&mut s, &engine, "今日はいい天気ですね").as_deref(),
            Some("今日はいい天気ですね")
        );
        assert!(s.shown_corrections().is_empty());
        press(&mut s, Key::Home, &engine);
        let (candidates, _) = s.candidates().unwrap();
        assert_eq!(candidates.iter().filter(|c| *c == "今日は").count(), 1);
    }

    #[test]
    fn a_correction_while_typing_is_not_learned() {
        let engine = mini();
        let shared: SharedLearning = Arc::new(RwLock::new(Learning::new()));
        let count = |corrected: bool| {
            let mut s = typing(&engine, "");
            s.set_learning(Some(Arc::clone(&shared)));
            type_all(&mut s, &engine, TYPED);
            if corrected {
                pause(&mut s, &engine, "きょうはいい天気ですね").unwrap();
            }
            press(&mut s, Key::Enter, &engine);
            let learned = learning::read(&shared);
            (
                learned.word_count(),
                learned.preferred(None, "きょうは").map(str::to_string),
            )
        };
        let (with, _) = count(true);
        let (without, first) = count(false);
        // 補正した文節だけ、覚えていない
        assert_eq!(without, with + 1);
        assert_ne!(first.as_deref(), Some("きょうは"));
    }

    #[test]
    fn user_words_are_kept_while_typing() {
        let engine = mini();
        let mut words = UserDictionary::new();
        assert!(words.add(UserWord {
            reading: "きょう".into(),
            surface: "今日".into(),
            pos: Pos::Noun,
            memo: String::new(),
            day: 1,
        }));
        engine.set_user_dictionary(Arc::new(RwLock::new(words)));
        let mut s = typing(&engine, TYPED);
        let before = text(&s);
        assert_eq!(pause(&mut s, &engine, "きょうはいい天気ですね"), None);
        assert_eq!(text(&s), before);
    }

    /// 見直しの文節。`rival` は、迷った相手(読みの範囲, 1 位の中の始まり)。
    fn reviewed(
        start: usize,
        end: usize,
        surface: &str,
        rival: Option<(std::ops::Range<usize>, usize)>,
    ) -> review::ReviewClause {
        review::ReviewClause {
            start,
            end,
            surface: surface.into(),
            margin: rival.is_some().then_some(1.0),
            rival: rival.is_some().then(|| ("あ".into(), "い".into())),
            rival_at: rival.map(|(reading, start)| review::RivalAt { reading, start }),
        }
    }

    #[test]
    fn notices_skip_corrected_clauses_and_move_with_the_text() {
        let clauses = || {
            vec![
                reviewed(0, 4, "今日は", Some((0..3, 0))),
                reviewed(4, 6, "いい", None),
                reviewed(6, 12, "天気ですね", Some((6..9, 5))),
            ]
        };
        let fix = |reading, original: &str| {
            vec![ShownCorrection {
                reading,
                surface: "きょうは".into(),
                original: original.into(),
            }]
        };
        let out = with_corrections(clauses(), &fix(0..4, "今日は")).unwrap();
        assert_eq!(out[0].surface, "きょうは");
        assert!(out[0].rival.is_none());
        // 表記が 1 文字伸びた分、後ろへずれる
        assert_eq!(out[2].rival_at.as_ref().unwrap().start, 6);
        // 2 つの文節をまとめた補正
        let out = with_corrections(clauses(), &fix(0..6, "今日はいい")).unwrap();
        assert_eq!((out.len(), out[0].end), (2, 6));
        assert_eq!(out[1].rival_at.as_ref().unwrap().start, 4);
        // 切れ目や元の表記が合わなければ、知らせない
        assert!(with_corrections(clauses(), &fix(1..4, "今日は")).is_none());
        assert!(with_corrections(clauses(), &fix(0..5, "今日は")).is_none());
        assert!(with_corrections(clauses(), &fix(0..4, "京は")).is_none());
    }
}

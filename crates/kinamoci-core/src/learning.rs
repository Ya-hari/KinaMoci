//! 学習: 利用者が選んだ候補を覚えて、次から上に出す(`docs/dev/learning.md`)。
//!
//! 確定した文節ごとに、次の 2 つを覚える。
//!
//! - 語: 文節の読みと表記。使った回数と、最後に使った日
//! - つながり: 前の文節の表記と読み、今の文節の読みと表記
//!
//! 利用者が候補を動かして選んだもの(`chosen`)には「選んだ印」を付ける。印は、同じ読み(つながりなら、同じ前の文節と読み)
//! で 1 つだけで、別の語を選ぶと、そちらに移る。1 位のまま確定したものは、回数だけを数える。
//!
//! 次から 1 位に出す([`Learning::promote`])のは、次のどちらか。
//!
//! - つながりで印のある表記(同じ前の文節のあと)
//! - 語で印があり、**その読みで確定した回数の半分より多く使った**表記。ずっと 1 位のまま使っている読みで、
//!   たまに別の表記を選んでも、上げない
//! - 語で、**その読みの直近 3 回の確定がすべて同じ**表記。好みが変わったとき、前の回数によらず 3 回で切り替える
//!
//! 語の決まりは [`Rule`] で選ぶ。既定は上の 3 つ([`Rule::default`])。
//!
//! ここは、覚える・引く・忘れるだけで、ファイルを読み書きしない。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};

mod text;

pub use text::UnknownFormat;

/// 覚える語の数の上限。超えたら、最後に使ったのが古いものから消す。
pub const MAX_WORDS: usize = 10_000;

/// 覚えるつながりの数の上限。
pub const MAX_PAIRS: usize = 20_000;

/// この日数より長く使わなかったものは、[`Learning::expire`] で消す。
pub const FORGET_DAYS: u32 = 180;

/// 語で 1 位に上げる決まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// その読みで確定した全部の回数の、半分より多く使った表記(印があるもの)
    Majority,
    /// その読みで、直近の `n` 回(`n` は [`MAX_RECENT`] まで)の確定の、半分より多く使った表記
    Recent(usize),
    /// `Majority` か、直近の `n` 回がすべて同じ表記(好みが変わったとき、早く切り替える)
    MajorityOrStreak(usize),
}

/// 既定の決まりで、「直近の同じ表記」を見る回数。
pub const DEFAULT_STREAK: usize = 3;

impl Default for Rule {
    /// 全体の半分より多く、または直近 [`DEFAULT_STREAK`] 回が同じ(docs/dev/learning.md)。
    fn default() -> Rule {
        Rule::MajorityOrStreak(DEFAULT_STREAK)
    }
}

/// 読みごとに覚えておく、直近の確定の数。
pub const MAX_RECENT: usize = 5;

/// 確定した 1 つの文節。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Committed<'a> {
    pub reading: &'a str,
    pub surface: &'a str,
    /// 利用者が、候補を動かして選んだか(1 位のまま確定したなら false)
    pub chosen: bool,
}

/// 覚えた 1 つの表記。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learned {
    pub surface: String,
    /// 使った回数
    pub count: u32,
    /// 最後に使った日(1970-01-01 からの日数)
    pub day: u32,
    /// 選んだ印(その読みで、最後に利用者が選んだ表記)
    pub chosen: bool,
    /// 最後に使った順番(大きいほど新しい)。上限を超えたときに、小さいものから消す
    seq: u64,
}

/// つながりの鍵: (前の文節の表記, 前の文節の読み, 今の文節の読み)。
type PairKey = (String, String, String);

/// 覚えたものの全体。
#[derive(Debug, Default, Clone)]
pub struct Learning {
    /// 読み → 表記
    words: HashMap<String, Vec<Learned>>,
    /// つながり → 表記
    pairs: HashMap<PairKey, Vec<Learned>>,
    word_count: usize,
    pair_count: usize,
    /// 次に使う順番
    next_seq: u64,
    rule: Rule,
    /// 読み → 直近の確定の表記(古い順)
    recent: HashMap<String, VecDeque<String>>,
    /// 変えるたびに増える数(保存が要るかを、見分けるため)
    generation: u64,
}

/// 覚えてよい文節か。読み 1 文字、数字や英字を含むものは覚えない(暗証番号や ID などを残さないため)。
pub fn learnable(reading: &str, surface: &str) -> bool {
    reading.chars().count() >= 2
        && !surface.is_empty()
        && !reading
            .chars()
            .chain(surface.chars())
            .any(|c| is_alnum(c) || c.is_control())
}

/// サーバーの中で、すべての `Session` が分け合う学習。
pub type SharedLearning = Arc<RwLock<Learning>>;

/// 読むために、ロックする(別のスレッドが書いている途中で落ちていても、そのまま使う)。
pub fn read(shared: &SharedLearning) -> std::sync::RwLockReadGuard<'_, Learning> {
    shared.read().unwrap_or_else(|e| e.into_inner())
}

/// 書くために、ロックする。
pub fn write(shared: &SharedLearning) -> std::sync::RwLockWriteGuard<'_, Learning> {
    shared.write().unwrap_or_else(|e| e.into_inner())
}

/// 今日の日付(1970-01-01 からの日数)。
pub fn today() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| (d.as_secs() / 86_400) as u32)
}

/// 英字か数字(半角・全角)。
fn is_alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || ('０'..='９').contains(&c)
        || ('Ａ'..='Ｚ').contains(&c)
        || ('ａ'..='ｚ').contains(&c)
}

impl Learning {
    pub fn new() -> Learning {
        Learning::default()
    }

    pub fn with_rule(rule: Rule) -> Learning {
        Learning {
            rule,
            ..Learning::default()
        }
    }

    /// 覚えた語の数。
    pub fn word_count(&self) -> usize {
        self.word_count
    }

    /// 覚えたつながりの数。
    pub fn pair_count(&self) -> usize {
        self.pair_count
    }

    pub fn is_empty(&self) -> bool {
        self.word_count == 0 && self.pair_count == 0
    }

    /// 変えるたびに増える数。前に保存したときの数と違えば、保存が要る。
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// 全部忘れる。
    pub fn clear(&mut self) {
        let generation = self.generation + 1;
        *self = Learning::with_rule(self.rule);
        self.generation = generation;
    }

    /// 1 回の確定を覚える。`prev` は、この確定の前にあった文節(表記, 読み)。なければ `None`。
    /// 覚えない文節([`learnable`])は飛ばすが、次の文節の「前の文節」にはしない(つながりも切る)。
    pub fn record(&mut self, prev: Option<(&str, &str)>, clauses: &[Committed], day: u32) {
        let mut prev = prev.filter(|(surface, reading)| learnable(reading, surface));
        for clause in clauses {
            if !learnable(clause.reading, clause.surface) {
                prev = None;
                continue;
            }
            self.generation += 1;
            let seq = self.take_seq();
            let list = self.words.entry(clause.reading.to_string()).or_default();
            if touch(list, clause.surface, clause.chosen, day, seq) {
                self.word_count += 1;
            }
            let recent = self.recent.entry(clause.reading.to_string()).or_default();
            recent.push_back(clause.surface.to_string());
            if recent.len() > MAX_RECENT {
                recent.pop_front();
            }
            if let Some((prev_surface, prev_reading)) = prev {
                let key = (
                    prev_surface.to_string(),
                    prev_reading.to_string(),
                    clause.reading.to_string(),
                );
                let list = self.pairs.entry(key).or_default();
                if touch(list, clause.surface, clause.chosen, day, seq) {
                    self.pair_count += 1;
                }
            }
            prev = Some((clause.surface, clause.reading));
        }
        self.trim();
    }

    /// 読み `reading` の文節で、1 位に出す表記。前の文節(表記, 読み)のつながりで選んだものを先に、
    /// なければ、その読みで選んだもののうち、確定した回数の半分より多く使ったもの。どちらもなければ `None`。
    pub fn preferred(&self, prev: Option<(&str, &str)>, reading: &str) -> Option<&str> {
        if let Some((prev_surface, prev_reading)) = prev {
            let key = (
                prev_surface.to_string(),
                prev_reading.to_string(),
                reading.to_string(),
            );
            if let Some(found) = self.pairs.get(&key).and_then(|list| chosen(list)) {
                return Some(found);
            }
        }
        match self.rule {
            Rule::Majority => self.words.get(reading).and_then(|list| majority(list)),
            Rule::MajorityOrStreak(n) => self
                .words
                .get(reading)
                .and_then(|list| majority(list))
                .or_else(|| {
                    self.recent
                        .get(reading)
                        .and_then(|recent| streak(recent, n))
                }),
            Rule::Recent(n) => self
                .recent
                .get(reading)
                .and_then(|recent| recent_majority(recent, n)),
        }
    }

    /// 候補の一覧で、[`Learning::preferred`] の表記を先頭に動かす。候補になければ、何もしない。動かしたら true。
    pub fn promote(
        &self,
        prev: Option<(&str, &str)>,
        reading: &str,
        candidates: &mut Vec<String>,
    ) -> bool {
        let Some(surface) = self.preferred(prev, reading) else {
            return false;
        };
        match candidates.iter().position(|c| c == surface) {
            Some(0) | None => false,
            Some(index) => {
                let found = candidates.remove(index);
                candidates.insert(0, found);
                true
            }
        }
    }

    /// 読みが `prefix` で始まり、それより長い、覚えた語の(読み, 表記)。使った回数の多い順(同じなら、新しい順)に
    /// `limit` 件まで。1 文字の予測に使う。
    pub fn words_starting_with(&self, prefix: &str, limit: usize) -> Vec<(&str, &str)> {
        let mut found: Vec<(&str, &Learned)> = self
            .words
            .iter()
            .filter(|(reading, _)| reading.len() > prefix.len() && reading.starts_with(prefix))
            .flat_map(|(reading, list)| list.iter().map(move |l| (reading.as_str(), l)))
            .collect();
        found.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(b.1.seq.cmp(&a.1.seq)));
        found
            .into_iter()
            .take(limit)
            .map(|(reading, l)| (reading, l.surface.as_str()))
            .collect()
    }

    /// 読みと表記の組を覚えているか。
    pub(crate) fn knows(&self, reading: &str, surface: &str) -> bool {
        self.words
            .get(reading)
            .is_some_and(|list| list.iter().any(|l| l.surface == surface))
    }

    /// 読みと表記の組を忘れる(語と、それを今の文節に持つつながり)。何か消したら true。
    pub fn forget(&mut self, reading: &str, surface: &str) -> bool {
        let mut removed = 0;
        if let Some(list) = self.words.get_mut(reading) {
            let before = list.len();
            list.retain(|l| l.surface != surface);
            removed += before - list.len();
            self.word_count -= before - list.len();
            if list.is_empty() {
                self.words.remove(reading);
            }
        }
        let mut pair_removed = 0;
        self.pairs.retain(|(_, _, r), list| {
            if r == reading {
                let before = list.len();
                list.retain(|l| l.surface != surface);
                pair_removed += before - list.len();
            }
            !list.is_empty()
        });
        self.pair_count -= pair_removed;
        if let Some(recent) = self.recent.get_mut(reading) {
            recent.retain(|s| s != surface);
        }
        self.sync_recent();
        let changed = removed + pair_removed > 0;
        if changed {
            self.generation += 1;
        }
        changed
    }

    /// `today` から数えて [`FORGET_DAYS`] より長く使わなかったものを消す。
    pub fn expire(&mut self, today: u32) {
        let keep = |l: &Learned| today.saturating_sub(l.day) <= FORGET_DAYS;
        let words = retain_all(&mut self.words, keep);
        let pairs = retain_all(&mut self.pairs, keep);
        self.word_count -= words;
        self.pair_count -= pairs;
        if words + pairs > 0 {
            self.generation += 1;
        }
        self.sync_recent();
    }

    /// 語がなくなった読みの、直近の確定を捨てる。
    fn sync_recent(&mut self) {
        let words = &self.words;
        self.recent
            .retain(|reading, recent| words.contains_key(reading) && !recent.is_empty());
    }

    fn take_seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    /// 上限を超えていたら、古いものから消す。1 件ずつ消すと遅いので、上限の 9 割まで一度に減らす。
    fn trim(&mut self) {
        if self.word_count > MAX_WORDS {
            self.word_count -= drop_oldest(&mut self.words, self.word_count - MAX_WORDS * 9 / 10);
            self.sync_recent();
        }
        if self.pair_count > MAX_PAIRS {
            self.pair_count -= drop_oldest(&mut self.pairs, self.pair_count - MAX_PAIRS * 9 / 10);
        }
    }
}

/// 一覧の `surface` を使ったことにする。新しく足したら true。`chosen` なら、印をこの表記だけに付ける。
fn touch(list: &mut Vec<Learned>, surface: &str, chosen: bool, day: u32, seq: u64) -> bool {
    if chosen {
        for l in list.iter_mut() {
            l.chosen = false;
        }
    }
    if let Some(l) = list.iter_mut().find(|l| l.surface == surface) {
        l.count = l.count.saturating_add(1);
        l.day = day;
        l.seq = seq;
        l.chosen |= chosen;
        return false;
    }
    list.push(Learned {
        surface: surface.to_string(),
        count: 1,
        day,
        chosen,
        seq,
    });
    true
}

/// 印のある表記。
fn chosen(list: &[Learned]) -> Option<&str> {
    list.iter().find(|l| l.chosen).map(|l| l.surface.as_str())
}

/// 印があり、その読みで確定した回数の半分より多く使った表記。
fn majority(list: &[Learned]) -> Option<&str> {
    let total: u64 = list.iter().map(|l| u64::from(l.count)).sum();
    list.iter()
        .find(|l| l.chosen && u64::from(l.count) * 2 > total)
        .map(|l| l.surface.as_str())
}

/// 直近の確定(古い順)の最後の `n` 回で、半分より多く使った表記。
fn recent_majority(recent: &VecDeque<String>, n: usize) -> Option<&str> {
    let window: Vec<&String> = recent.iter().rev().take(n.max(1)).collect();
    window
        .iter()
        .find(|s| window.iter().filter(|t| t == s).count() * 2 > window.len())
        .map(|s| s.as_str())
}

/// 直近の `n` 回がすべて同じなら、その表記。
fn streak(recent: &VecDeque<String>, n: usize) -> Option<&str> {
    let n = n.max(1);
    if recent.len() < n {
        return None;
    }
    let last = recent.back()?;
    recent
        .iter()
        .rev()
        .take(n)
        .all(|s| s == last)
        .then_some(last.as_str())
}

/// `keep` が偽のものを消して、消した数を返す。空になった鍵も消す。
fn retain_all<K: Eq + std::hash::Hash>(
    map: &mut HashMap<K, Vec<Learned>>,
    keep: impl Fn(&Learned) -> bool,
) -> usize {
    let mut removed = 0;
    map.retain(|_, list| {
        let before = list.len();
        list.retain(&keep);
        removed += before - list.len();
        !list.is_empty()
    });
    removed
}

/// 最後に使った順番の古いものから `n` 件を消して、消した数を返す。
fn drop_oldest<K: Eq + std::hash::Hash>(map: &mut HashMap<K, Vec<Learned>>, n: usize) -> usize {
    let mut seqs: Vec<u64> = map.values().flatten().map(|l| l.seq).collect();
    if n == 0 || seqs.is_empty() {
        return 0;
    }
    let n = n.min(seqs.len());
    let (_, &mut cutoff, _) = seqs.select_nth_unstable(n - 1);
    // 順番は 1 回の確定の中で同じものがある(語とつながり)が、同じ表の中では重ならない
    retain_all(map, |l| l.seq > cutoff)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c<'a>(reading: &'a str, surface: &'a str, chosen: bool) -> Committed<'a> {
        Committed {
            reading,
            surface,
            chosen,
        }
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_learning_changes_nothing() {
        let learning = Learning::new();
        let mut candidates = list(&["汽車", "記者", "帰社"]);
        assert!(!learning.promote(None, "きしゃ", &mut candidates));
        assert_eq!(candidates, list(&["汽車", "記者", "帰社"]));
    }

    #[test]
    fn chosen_candidate_comes_first_next_time() {
        let mut learning = Learning::new();
        learning.record(None, &[c("きしゃ", "記者", true)], 1);
        let mut candidates = list(&["汽車", "記者", "帰社"]);
        assert!(learning.promote(None, "きしゃ", &mut candidates));
        assert_eq!(candidates, list(&["記者", "汽車", "帰社"]));
    }

    #[test]
    fn committing_first_only_counts() {
        let mut learning = Learning::new();
        learning.record(None, &[c("きしゃ", "汽車", false)], 1);
        assert_eq!(learning.word_count(), 1);
        assert_eq!(learning.preferred(None, "きしゃ"), None);
    }

    #[test]
    fn needs_more_than_half_of_commits() {
        let mut learning = Learning::with_rule(Rule::Majority);
        learning.record(None, &[c("きしゃ", "汽車", false)], 1);
        learning.record(None, &[c("きしゃ", "汽車", false)], 1);
        // 2 回は 1 位のまま使い、1 回だけ別の表記を選んでも、上げない
        learning.record(None, &[c("きしゃ", "記者", true)], 2);
        assert_eq!(learning.preferred(None, "きしゃ"), None);
        // ちょうど半分でも、上げない
        learning.record(None, &[c("きしゃ", "記者", true)], 3);
        assert_eq!(learning.preferred(None, "きしゃ"), None);
        learning.record(None, &[c("きしゃ", "記者", true)], 4);
        assert_eq!(learning.preferred(None, "きしゃ"), Some("記者"));
        // 上がったあと、1 位のまま確定しても、そのまま
        learning.record(None, &[c("きしゃ", "記者", false)], 5);
        assert_eq!(learning.preferred(None, "きしゃ"), Some("記者"));
    }

    /// 「汽車」を `before` 回 1 位のまま確定したあと、「記者」を選び続けて、何回目で 1 位になるか。
    fn picks_to_switch(rule: Rule, before: usize) -> usize {
        let mut learning = Learning::with_rule(rule);
        for _ in 0..before {
            learning.record(None, &[c("きしゃ", "汽車", false)], 1);
        }
        (1..=50)
            .find(|_| {
                learning.record(None, &[c("きしゃ", "記者", true)], 1);
                learning.preferred(None, "きしゃ") == Some("記者")
            })
            .unwrap_or(50)
    }

    #[test]
    fn switching_speed_by_rule() {
        // 全体の半分より多く: 前の回数に 1 足した回数
        assert_eq!(picks_to_switch(Rule::Majority, 10), 11);
        // 直近 3 回: 2 回
        assert_eq!(picks_to_switch(Rule::Recent(3), 10), 2);
        // 全体の半分より多く、または直近 3 回が同じ: 3 回まで
        assert_eq!(picks_to_switch(Rule::MajorityOrStreak(3), 10), 3);
        assert_eq!(picks_to_switch(Rule::MajorityOrStreak(3), 1), 2);
    }

    #[test]
    fn default_rule_switches_in_three_picks() {
        assert_eq!(Rule::default(), Rule::MajorityOrStreak(DEFAULT_STREAK));
        let mut learning = Learning::new();
        for _ in 0..10 {
            learning.record(None, &[c("きしゃ", "汽車", false)], 1);
        }
        for _ in 0..2 {
            learning.record(None, &[c("きしゃ", "記者", true)], 2);
            assert_eq!(learning.preferred(None, "きしゃ"), None);
        }
        learning.record(None, &[c("きしゃ", "記者", true)], 2);
        assert_eq!(learning.preferred(None, "きしゃ"), Some("記者"));
    }

    #[test]
    fn forget_clears_recent() {
        let mut learning = Learning::with_rule(Rule::Recent(3));
        learning.record(None, &[c("きしゃ", "記者", true)], 1);
        assert_eq!(learning.preferred(None, "きしゃ"), Some("記者"));
        learning.forget("きしゃ", "記者");
        assert_eq!(learning.preferred(None, "きしゃ"), None);
    }

    #[test]
    fn pair_beats_word() {
        let mut learning = Learning::new();
        learning.record(
            None,
            &[c("しんぶん", "新聞", false), c("きしゃ", "記者", true)],
            1,
        );
        learning.record(None, &[c("きしゃ", "汽車", true)], 2);
        learning.record(None, &[c("きしゃ", "汽車", true)], 3);
        assert_eq!(learning.preferred(None, "きしゃ"), Some("汽車"));
        // つながりは、回数の割合を見ず、選んだ表記を使う
        assert_eq!(
            learning.preferred(Some(("新聞", "しんぶん")), "きしゃ"),
            Some("記者")
        );
    }

    #[test]
    fn skips_short_and_alnum_clauses() {
        let mut learning = Learning::new();
        learning.record(
            None,
            &[
                c("は", "葉", true),
                c("いちにさん", "123", true),
                c("えーびー", "ＡＢ", true),
                c("きしゃ", "記者", true),
            ],
            1,
        );
        assert_eq!(learning.word_count(), 1);
        // 飛ばした文節は、つながりの前にしない
        assert_eq!(learning.pair_count(), 0);
    }

    #[test]
    fn forget_restores_order() {
        let mut learning = Learning::new();
        learning.record(
            None,
            &[c("しんぶん", "新聞", false), c("きしゃ", "記者", true)],
            1,
        );
        assert!(learning.forget("きしゃ", "記者"));
        let mut candidates = list(&["汽車", "記者"]);
        assert!(!learning.promote(Some(("新聞", "しんぶん")), "きしゃ", &mut candidates));
        assert_eq!(candidates, list(&["汽車", "記者"]));
        assert_eq!(learning.word_count(), 1);
        assert_eq!(learning.pair_count(), 0);
        assert!(!learning.forget("きしゃ", "記者"));
    }

    #[test]
    fn expire_drops_old_entries() {
        let mut learning = Learning::new();
        learning.record(None, &[c("きしゃ", "記者", true)], 10);
        learning.record(None, &[c("てんき", "天気", false)], 200);
        learning.expire(10 + FORGET_DAYS);
        assert_eq!(learning.word_count(), 2);
        learning.expire(11 + FORGET_DAYS);
        assert_eq!(learning.word_count(), 1);
        assert_eq!(learning.preferred(None, "きしゃ"), None);
    }

    #[test]
    fn trims_oldest_over_limit() {
        let mut learning = Learning::new();
        let readings: Vec<String> = (0..MAX_WORDS + 1)
            .map(|i| {
                // 2 文字以上の、重ならない読み
                let a = char::from_u32('あ' as u32 + (i / 80) as u32).unwrap();
                let b = char::from_u32('あ' as u32 + (i % 80) as u32).unwrap();
                format!("{a}{b}ー")
            })
            .collect();
        for reading in &readings {
            learning.record(None, &[c(reading, "語", true)], 1);
        }
        assert_eq!(learning.word_count(), MAX_WORDS * 9 / 10);
        // 古いものが消え、新しいものが残る
        assert_eq!(learning.preferred(None, &readings[0]), None);
        assert_eq!(
            learning.preferred(None, readings.last().unwrap()),
            Some("語")
        );
    }
}

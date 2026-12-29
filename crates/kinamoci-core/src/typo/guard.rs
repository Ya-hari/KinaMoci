//! 薬と病名を守る: 打ち間違いの直しで、黙って別の薬や病名に変えない。
//!
//! 似た名前が多く(`プラバスタチン` と `ピタバスタチン`)、別の名前への直しは、正しい直しより害が大きい。
//!
//! - **薬**: 直した先が薬の名前なら、いつも直さない。一覧にない薬もあり、近い名前がなくても安全とは言えない
//! - 打ったキーが薬や病名そのものなら、何にも直さない
//! - **病名**: 打ったキーの近くに、別の薬や病名もあるときだけ、直さない
//!
//! 直さない所は、打ったかなのまま見せ、Space の候補に近い名前を並べる(選ぶのは人)。
//! 一覧(`data/medical/names.tsv`)は実行ファイルに組み込むので、辞書パックのオン・オフに関係なく効く。
//! 作り方は `scripts/corpus/medical_names.py`。

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;

const NAMES: &str = include_str!("../../../../data/medical/names.tsv");

/// 病名への直しを止める、別の名前との近さ(打ったキーの違いの数)。
const NEAR: usize = 3;

/// 1 つの名前が、いくつの語に分かれていてもよいか(`高` + `血圧` + `症`)。
const MAX_WORDS: usize = 5;

/// 候補に並べる、近い名前の数の上限。
const MAX_NAMES: usize = 6;

/// 直した変換の、1 つの語。
pub(crate) struct Word<'a> {
    pub surface: &'a str,
    /// 打った字の範囲
    pub range: Range<usize>,
    /// 打ち間違いを直した語か
    pub edited: bool,
}

/// 直すのを止めた所。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// 打った字の範囲
    pub range: Range<usize>,
    /// 近い名前(近い順)
    pub names: Vec<String>,
    /// `names` の先頭からいくつが、打ったキーのとおりの名前か
    pub exact: usize,
}

struct Entry {
    drug: bool,
    key: &'static str,
    names: Vec<String>,
}

struct Names {
    entries: Vec<Entry>,
    /// 表記 → 薬か
    drug: HashMap<String, bool>,
    /// 打つキー(末尾の `n` を除く)
    keys: HashSet<&'static str>,
}

fn names() -> &'static Names {
    static LIST: OnceLock<Names> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut list = Names {
            entries: Vec::new(),
            drug: HashMap::new(),
            keys: HashSet::new(),
        };
        for line in NAMES.lines().filter(|l| !l.starts_with('#')) {
            let mut columns = line.split('\t');
            let (Some(kind), Some(key), Some(surfaces)) =
                (columns.next(), columns.next(), columns.next())
            else {
                continue;
            };
            let drug = kind == "d";
            let names: Vec<String> = surfaces.split('|').map(halfwidth).collect();
            for name in &names {
                *list.drug.entry(name.clone()).or_default() |= drug;
            }
            list.keys.insert(key.trim_end_matches('n'));
            list.entries.push(Entry { drug, key, names });
        }
        list
    })
}

/// 英数字を半角にする(一覧は全角、変換の結果は半角のことがある)。
fn halfwidth(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            c => c,
        })
        .collect()
}

/// 訓令式などで打ったキーを、一覧と同じヘボン式にそろえる(`si` → `shi`)。
fn hepburn(typed: &str) -> String {
    let b = typed.as_bytes();
    let mut out = String::with_capacity(b.len() + 4);
    let mut i = 0;
    while i < b.len() {
        let next = b.get(i + 1).copied();
        let after = b.get(i + 2).copied();
        let before = i.checked_sub(1).map(|p| b[p]);
        let (text, n) = match (b[i], next, after) {
            (b't', Some(b't'), Some(b'i' | b'y')) => ("c", 1),
            (b'z', Some(b'z'), Some(b'i' | b'y')) => ("j", 1),
            (b's', Some(b'i'), _) => ("shi", 2),
            (b't', Some(b'i'), _) => ("chi", 2),
            (b't', Some(b'u'), _) => ("tsu", 2),
            (b'z', Some(b'i'), _) => ("ji", 2),
            (b's', Some(b'y'), _) => ("sh", 2),
            (b't', Some(b'y'), _) => ("ch", 2),
            (b'z' | b'j', Some(b'y'), _) => ("j", 2),
            (b'h', Some(b'u'), _) if !matches!(before, Some(b's' | b'c' | b't' | b'd' | b'w')) => {
                ("fu", 2)
            }
            _ => (&typed[i..i + 1], 1),
        };
        out.push_str(text);
        i += n;
    }
    out
}

/// 打ったキーの違いの数(1 字の抜け・余り・違い・隣どうしの入れ替わりを 1 と数える)。`limit` を超えたら `None`。
fn distance(a: &[u8], b: &[u8], limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    let mut older: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = Vec::with_capacity(b.len() + 1);
        row.push(i);
        for j in 1..=b.len() {
            let mut cost = (last[j] + 1)
                .min(row[j - 1] + 1)
                .min(last[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cost = cost.min(older[j - 2] + 1);
            }
            row.push(cost);
        }
        if row.iter().all(|&cost| cost > limit) {
            return None;
        }
        older = std::mem::replace(&mut last, row);
    }
    Some(last[b.len()]).filter(|&d| d <= limit)
}

/// `typed` の近くの名前(近い順)。
fn near(typed: &str) -> Vec<(usize, &'static Entry)> {
    let key = hepburn(typed);
    let mut found: Vec<(usize, &Entry)> = names()
        .entries
        .iter()
        .filter_map(|e| Some((distance(key.as_bytes(), e.key.as_bytes(), NEAR)?, e)))
        .collect();
    found.sort_by_key(|(d, e)| (*d, !e.drug));
    found
}

/// 直した変換 `words` のうち、薬や病名に変わっていて、直すのを止める所。
pub(crate) fn held(typed: &str, words: &[Word]) -> Vec<Held> {
    let mut out: Vec<Held> = Vec::new();
    if !words.iter().any(|w| w.edited) {
        return out;
    }
    let list = names();
    let edited = |from: usize, to: usize| words[from..=to].iter().any(|w| w.edited);
    let range = |from: usize, to: usize| words[from].range.start..words[to].range.end;
    for from in 0..words.len() {
        let mut name = String::new();
        for to in from..words.len().min(from + MAX_WORDS) {
            name.push_str(&halfwidth(words[to].surface));
            // 打ったキーが、名前そのもの: 正しく打っているので、何にも直さない
            if edited(from, to) {
                let typed = &typed[range(from, to)];
                if list.keys.contains(hepburn(typed).trim_end_matches('n')) {
                    add(&mut out, hold(range(from, to), &near(typed), None));
                    continue;
                }
            }
            let Some(&drug) = list.drug.get(&name) else {
                continue;
            };
            if edited(from, to) {
                let near = near(&typed[range(from, to)]);
                if drug || near.iter().any(|(_, e)| !e.names.contains(&name)) {
                    add(&mut out, hold(range(from, to), &near, Some(&name)));
                }
            }
            // 直した語が、名前のすぐ隣にある: つなげると、別の名前の打ち間違いに見えるなら、止める
            // (`tatanpishirinn` は「タランピシリン」。「たち」+「アンピシリン」にしない)
            let before = from.checked_sub(1).filter(|&i| words[i].edited);
            let after = Some(to + 1).filter(|&i| i < words.len() && words[i].edited);
            for (first, last) in [before.map(|i| (i, to)), after.map(|i| (from, i))]
                .into_iter()
                .flatten()
            {
                let whole = range(first, last);
                let near = near(&typed[whole.clone()]);
                let limit = close(whole.len());
                if near
                    .iter()
                    .any(|(d, e)| *d <= limit && !e.names.contains(&name))
                {
                    add(&mut out, hold(whole, &near, None));
                }
            }
        }
    }
    out
}

/// 候補に並べる名前の近さ。短い名前は、違いが 3 つもあると、似ていない。
fn close(typed_len: usize) -> usize {
    (typed_len / 4).clamp(1, NEAR)
}

/// 止めた所を作る。`target`(直した先の名前)は、いつも候補に入れる。
fn hold(range: Range<usize>, near: &[(usize, &Entry)], target: Option<&str>) -> Held {
    let limit = close(range.len());
    let mut names: Vec<String> = Vec::new();
    let mut exact = 0;
    for (d, entry) in near.iter().filter(|(d, _)| *d <= limit) {
        for n in &entry.names {
            if names.len() < MAX_NAMES && !names.contains(n) {
                names.push(n.clone());
                exact += usize::from(*d == 0);
            }
        }
    }
    if let Some(target) = target
        && !names.iter().any(|n| n == target)
    {
        names.truncate(MAX_NAMES - 1);
        names.push(target.to_string());
        exact = exact.min(names.len() - 1);
    }
    Held {
        range,
        names,
        exact,
    }
}

/// 止めた所を足す。重なるものは、1 つにまとめる。
pub(crate) fn add(list: &mut Vec<Held>, new: Held) {
    let mut new = new;
    while let Some(i) = list
        .iter()
        .position(|h| h.range.start < new.range.end && new.range.start < h.range.end)
    {
        let old = list.remove(i);
        // 広いほうの名前を先にする
        let (mut wide, narrow) = if old.range.len() >= new.range.len() {
            (old, new)
        } else {
            (new, old)
        };
        if wide.range != narrow.range
            && (narrow.range.start < wide.range.start || narrow.range.end > wide.range.end)
        {
            wide.exact = 0;
        }
        wide.range = wide.range.start.min(narrow.range.start)..wide.range.end.max(narrow.range.end);
        for name in narrow.names {
            if wide.names.len() < MAX_NAMES && !wide.names.contains(&name) {
                wide.names.push(name);
            }
        }
        new = wide;
    }
    let at = list.partition_point(|h| h.range.start < new.range.start);
    list.insert(at, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one<'a>(surface: &'a str, typed: &str) -> [Word<'a>; 1] {
        [Word {
            surface,
            range: 0..typed.len(),
            edited: true,
        }]
    }

    #[test]
    fn a_drug_name_is_never_the_result_of_a_fix() {
        // 「プラバスタチン」とも「ピタバスタチン」ともとれる
        let typed = "pirabasutachinn";
        let held = held(typed, &one("ピタバスタチン", typed));
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].range, 0..typed.len());
        for name in ["プラバスタチン", "ピタバスタチン"] {
            assert!(held[0].names.iter().any(|n| n == name), "{held:?}");
        }
        assert_eq!(held[0].exact, 0);
    }

    #[test]
    fn a_disease_name_is_kept_only_when_another_name_is_near() {
        // 「低血圧」と「高血圧」のように、別の病名が近い
        let near = "keiketsuatsu";
        assert_eq!(held(near, &one("低血圧", near)).len(), 1);
        // 近くに別の名前がない病名への直しは、これまでどおり
        let far = "arerugi-seikekkaeun";
        assert!(held(far, &one("アレルギー性結膜炎", far)).is_empty());
        // ふつうの語は、見ない
        assert!(held("gskusei", &one("学生", "gskusei")).is_empty());
    }

    #[test]
    fn a_name_made_of_several_words_is_found_and_the_whole_name_is_held() {
        let word = |surface, range, edited| Word {
            surface,
            range,
            edited,
        };
        let words = [
            word("この", 0..4, false),
            word("低", 4..7, true),
            word("血圧", 7..16, false),
            word("が", 16..18, false),
        ];
        let held = held("konokeiketsuatsuga", &words);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].range, 4..16);
    }

    #[test]
    fn a_fixed_word_next_to_a_name_is_checked_together_with_it() {
        let typed = "tatanpishirinn";
        let word = |surface, range, edited| Word {
            surface,
            range,
            edited,
        };
        // 「タランピシリン」の打ち間違い
        let held_words = held(
            typed,
            &[word("たち", 0..3, true), word("アンピシリン", 3..14, false)],
        );
        assert_eq!(held_words.len(), 1);
        assert_eq!(held_words[0].range, 0..typed.len());
        assert!(held_words[0].names.iter().any(|n| n == "タランピシリン"));
        // ふつうの語の打ち間違いは、隣に薬の名前があっても直す
        let typed = "kinpuanpishirinn";
        let words = [word("昨日", 0..5, true), word("アンピシリン", 5..16, false)];
        assert!(held(typed, &words).is_empty());
    }

    #[test]
    fn a_name_typed_correctly_is_not_fixed_to_anything() {
        // 「フェニラミン」は薬の名前。一覧にない「フェニルアミン」にも直さない
        let typed = "feniraminn";
        let word = |surface, range, edited| Word {
            surface,
            range,
            edited,
        };
        let words = [word("フェニル", 0..6, true), word("アミン", 6..10, false)];
        let held = held(typed, &words);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].names[0], "フェニラミン");
        assert_eq!(held[0].exact, 1);
    }

    #[test]
    fn both_romaji_styles_reach_the_same_name() {
        assert_eq!(hepburn("sittyouzisyou"), "shicchoujishou");
        assert_eq!(hepburn("huhushuchuthudhu"), "fufushuchuthudhu");
        // 打ったとおりの名前は、先頭に数える
        let typed = "pitabasutatinn";
        let held = held(typed, &one("ピタバスタチン", typed));
        assert_eq!(held[0].names[0], "ピタバスタチン");
        assert_eq!(held[0].exact, 1);
    }

    #[test]
    fn distance_counts_a_swap_as_one() {
        assert_eq!(distance(b"abcd", b"abdc", 3), Some(1));
        assert_eq!(distance(b"abcd", b"abcd", 3), Some(0));
        assert_eq!(distance(b"abcd", b"wxyz", 3), None);
    }

    #[test]
    fn the_list_is_readable_and_has_both_kinds() {
        let list = names();
        assert!(list.entries.iter().filter(|e| e.drug).count() > 4000);
        assert!(list.entries.iter().filter(|e| !e.drug).count() > 4000);
        for (name, drug) in [
            ("プラバスタチン", true),
            ("高血圧", false),
            ("低血糖", false),
        ] {
            assert_eq!(list.drug.get(name), Some(&drug), "{name}");
        }
        assert!(
            list.entries
                .iter()
                .all(|e| e.key.is_ascii() && !e.names.is_empty())
        );
    }
}

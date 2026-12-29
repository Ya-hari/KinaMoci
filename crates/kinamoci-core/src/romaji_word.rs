//! 辞書にない英単語を、かなと英字に分けずに、打ったキーそのもの(半角の英字)の 1 語にする。
//!
//! `netflix` を打つと、読みは `ねｔふぃｘ` のように、かなと、かなにならない英字が混ざる。辞書にない語だと、いつもの
//! 変換は、かなの部分と英字の部分を別の語にして、`ねtふぃx` のように混ざった表記になる。そこで、英字の残りを含む区間に、
//! **打ったキーそのものを表記にした語**([`Origin::Typed`])を置き、区切りと順位は、いつもの変換(連接表と言語モデル)に
//! 決めさせる。あわせて、かなに直接くっついた英字の残りのまとまりは、少し出にくくする([`TOUCHING_RUN_PENALTY`])。
//!
//! 読みのどこが、どのキーから来たかは、`Session` が、ローマ字の変換の記録(`Composer::chunks`)から作って、
//! [`with_keys`] で、変換のあいだだけ渡す(変換器は、いくつもの入力で共有しているので、変換器には持たせない)。
//! 渡されていないとき(評価で、読みから変換するときなど)は、何もしない。
//!
//! かなにならない英字が残らない読み(日本語だけの入力)には、何も足さない。日本語だけの変換は変わらない。

use std::cell::RefCell;

use crate::lattice::{Lattice, Node, Origin, UnknownWord};

/// 打ったキーそのものの語の、コストの基準。
pub const TYPED_WORD_COST: i16 = 1000;

/// 打ったキーそのものの語が、かなを 1 拍含むごとに足すコスト(前後の日本語の語を、取り込みにくくする)。
pub const TYPED_WORD_COST_PER_KANA: i16 = 3000;

/// かなに直接くっついた、英字の残りのまとまりに足すペナルティ(1 語の途中で、かなと英字に分かれにくくする)。
pub const TOUCHING_RUN_PENALTY: i16 = 3000;

/// 長い英単語の中に入る、英字の残りと短い英単語に足すペナルティ([`penalize_word_pieces`])。
const WORD_PIECE_PENALTY: i16 = 4000;

/// 1 語に取り込む、英字の残りの前後のかなの拍の数の上限(それぞれの側)。
const MAX_KANA_EACH_SIDE: usize = 2;

/// 読みの 1 区切り(1 回のローマ字の変換で、できた文字)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// 読みの中の文字の位置
    pub start: usize,
    pub end: usize,
    /// この文字を作るのに打ったキー
    pub keys: String,
    /// かなにならずに残った英字か(`false` なら、かな)
    pub leftover: bool,
}

/// 読みと、その区切りごとの打ったキー。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedKeys {
    pub reading: Vec<char>,
    /// 前から順。ローマ字にした部分だけ(大文字のあとの英字など、ローマ字にしない部分は含まない)
    pub groups: Vec<Group>,
}

thread_local! {
    static CURRENT: RefCell<Option<TypedKeys>> = const { RefCell::new(None) };
}

/// `keys` を渡して、`f` を呼ぶ(そのあいだの変換で、打ったキーそのものの語を置く)。
pub fn with_keys<R>(keys: Option<TypedKeys>, f: impl FnOnce() -> R) -> R {
    let previous = CURRENT.with(|c| c.replace(keys));
    // 途中で戻っても(panic でも)、元に戻す
    struct Restore(Option<TypedKeys>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            CURRENT.with(|c| *c.borrow_mut() = previous);
        }
    }
    let _restore = Restore(previous);
    f()
}

/// 変換のあいだに使うキーを決める([`with_keys`] の中で、読みを作るたびに `Session` が呼ぶ)。
pub(crate) fn set_current(keys: TypedKeys) {
    CURRENT.with(|c| *c.borrow_mut() = Some(keys));
}

thread_local! {
    /// 変換のやり直し(文節の長さを変えたとき)で、英数字の候補だけに使うキー。変換には使わない
    static FOR_CANDIDATES: RefCell<Option<TypedKeys>> = const { RefCell::new(None) };
}

/// いま渡されているキー(変換に入るときに取っておき、[`with_candidate_keys`] に渡す)。
pub(crate) fn current() -> Option<TypedKeys> {
    CURRENT.with(|c| c.borrow().clone())
}

/// `keys` を、英数字の候補([`typed_letters`])だけに使わせて、`f` を呼ぶ。
pub(crate) fn with_candidate_keys<R>(keys: Option<TypedKeys>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<TypedKeys>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            FOR_CANDIDATES.with(|c| *c.borrow_mut() = previous);
        }
    }
    let _restore = Restore(FOR_CANDIDATES.with(|c| c.replace(keys)));
    f()
}

/// 読み `reading` を打ったローマ字(`ねこ` → `neko`)。キーが渡されていないか、読みの一部でも、
/// 打ったキーがわからなければ `None`。
pub(crate) fn typed_letters(reading: &str) -> Option<String> {
    let find = |keys: &Option<TypedKeys>| {
        let keys = keys.as_ref()?;
        let chars: Vec<char> = reading.chars().collect();
        let start = offset_of(keys, &chars)?;
        let end = start + chars.len();
        let mut at = start;
        let mut out = String::new();
        for g in keys
            .groups
            .iter()
            .filter(|g| g.start >= start && g.end <= end)
        {
            if g.start != at || g.keys.is_empty() || !g.keys.chars().all(|c| c.is_ascii_graphic()) {
                return None;
            }
            out.push_str(&g.keys);
            at = g.end;
        }
        (at == end).then_some(out)
    };
    CURRENT
        .with(|c| find(&c.borrow()))
        .or_else(|| FOR_CANDIDATES.with(|c| find(&c.borrow())))
}

fn is_leftover_letter(c: char) -> bool {
    matches!(c, 'ａ'..='ｚ')
}

fn is_kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ー')
}

/// 読みの中で、`reading` が始まる位置。区切りの境目に合うところだけ。
fn offset_of(keys: &TypedKeys, reading: &[char]) -> Option<usize> {
    let n = reading.len();
    if n == 0 || n > keys.reading.len() {
        return None;
    }
    let boundary = |p: usize| keys.groups.iter().any(|g| g.start == p || g.end == p);
    (0..=keys.reading.len() - n)
        .find(|&p| keys.reading[p..p + n] == *reading && boundary(p) && boundary(p + n))
}

/// ラティスの読みと、その中の区切り(位置はラティスの読みに合わせる)。英字の残りがないか、キーが渡されていなければ `None`。
fn context(lattice: &Lattice) -> Option<(Vec<char>, Vec<Group>)> {
    let chars: Vec<char> = lattice.reading(0, lattice.len()).chars().collect();
    if !chars.iter().any(|&c| is_leftover_letter(c)) {
        return None;
    }
    groups_of(chars)
}

/// 読み `chars` の中の区切り(位置は `chars` に合わせる)。キーが渡されていないか、読みが合わなければ `None`。
fn groups_of(chars: Vec<char>) -> Option<(Vec<char>, Vec<Group>)> {
    CURRENT.with(|current| {
        let current = current.borrow();
        let keys = current.as_ref()?;
        let offset = offset_of(keys, &chars)?;
        let len = chars.len();
        let groups = keys
            .groups
            .iter()
            .filter(|g| g.start >= offset && g.end <= offset + len)
            .map(|g| Group {
                start: g.start - offset,
                end: g.end - offset,
                ..g.clone()
            })
            .collect();
        Some((chars, groups))
    })
}

/// 英単語に取り込まない、1 拍の助詞(英単語のすぐ前後に打つことが多い。`netflixを` の `を`)。
const PARTICLES: [&str; 8] = ["は", "を", "に", "で", "が", "も", "と", "へ"];

/// 1 語に入れてよい区切り: 英字の残りと、ふつうのかな(キーが英小文字だけのもの。1 拍の助詞は除く)。
fn usable(chars: &[char], g: &Group) -> bool {
    let kana: String = chars[g.start..g.end].iter().collect();
    !g.keys.is_empty()
        && g.keys.chars().all(|c| c.is_ascii_lowercase())
        && (g.leftover || (kana.chars().all(is_kana) && !PARTICLES.contains(&kana.as_str())))
}

/// 区切り `i` から、前(`step` が -1)か後ろ(+1)へ、つながった使える区切りを、かな MAX_KANA_EACH_SIDE 拍まで集める。
fn reach(chars: &[char], groups: &[Group], i: usize, forward: bool) -> Vec<usize> {
    let mut out = vec![i];
    let mut kana = 0;
    let mut j = i;
    loop {
        let next = if forward {
            (j + 1 < groups.len()).then(|| j + 1)
        } else {
            j.checked_sub(1)
        };
        let Some(k) = next else { break };
        let (a, b) = if forward { (j, k) } else { (k, j) };
        if !usable(chars, &groups[k]) || groups[a].end != groups[b].start {
            break;
        }
        if !groups[k].leftover {
            kana += 1;
            if kana > MAX_KANA_EACH_SIDE {
                break;
            }
        }
        out.push(k);
        j = k;
    }
    out
}

/// ラティスに、打ったキーそのものの語([`Origin::Typed`])を置く。
pub(crate) fn add_nodes(lattice: &mut Lattice, unknown: UnknownWord) {
    let Some((chars, groups)) = context(lattice) else {
        return;
    };
    let mut spans = std::collections::BTreeSet::new();
    for (i, g) in groups.iter().enumerate() {
        if !g.leftover || !usable(&chars, g) {
            continue;
        }
        let starts = reach(&chars, &groups, i, false);
        let ends = reach(&chars, &groups, i, true);
        for &s in &starts {
            for &e in &ends {
                spans.insert((s, e));
            }
        }
    }
    // 辞書の英単語(表記に英字を含む語)の区間。英字の残りをすべて含む辞書の語があれば、それより後ろのかなまで
    // 取り込んだ語は置かない(`pushした` を `pushshita` にしない)。前のかなを取り込むのはよい
    // (`neofetch` は、辞書の `fetch` の前に `ねお`)
    let english: Vec<Node> = lattice
        .nodes()
        .iter()
        .filter(|n| {
            matches!(
                n.origin,
                Origin::Dictionary { .. } | Origin::Imported | Origin::User
            ) && n.surface.chars().any(|c| c.is_ascii_alphabetic())
        })
        .cloned()
        .collect();
    for (s, e) in spans {
        let part = &groups[s..=e];
        let kana = part.iter().filter(|g| !g.leftover).count();
        if kana == 0 {
            // 英字の残りだけ: いつものまとまりの語がある
            continue;
        }
        let letters = part.iter().filter(|g| g.leftover);
        let lo = letters.clone().map(|g| g.start).min().unwrap_or(0);
        let hi = letters.map(|g| g.end).max().unwrap_or(0);
        let (start, end) = (part[0].start, part[part.len() - 1].end);
        if english
            .iter()
            .any(|n| n.start <= lo && hi <= n.end && end > n.end)
        {
            continue;
        }
        let cost =
            TYPED_WORD_COST.saturating_add(TYPED_WORD_COST_PER_KANA.saturating_mul(kana as i16));
        // 辞書の英単語と同じ区間なら、その語(表記・品詞。`Discord`、サ変接続の `push`)を、このコストで置く
        let same = english
            .iter()
            .filter(|n| (n.start, n.end) == (start, end))
            .min_by_key(|n| n.cost);
        if let Some(word) = same {
            if cost < word.cost {
                lattice.add_node(Node {
                    cost,
                    penalty: 0,
                    origin: Origin::Typed,
                    ..word.clone()
                });
            }
            continue;
        }
        let surface: String = part.iter().map(|g| g.keys.as_str()).collect();
        lattice.add_node(Node {
            start,
            end,
            surface,
            left_id: unknown.left_id,
            right_id: unknown.right_id,
            cost,
            penalty: 0,
            origin: Origin::Typed,
        });
    }
}

/// 打ったキーで引く語の、キーの長さの上限。
const MAX_KEYED_LEN: usize = 16;

/// 打ったキーで引く語を置く: つながった区切りの、打ったキーの並び(`youtube`)を、全角の英字にして
/// 英単語の辞書(`dictionary` 番目の `dict`)で引く。全部かなとして読める綴りのサービス名を、その綴りを
/// 打ったときだけ英語にする(読みで引かないので、`furu` と打った `ふる` は `Hulu` にならない)。
pub(crate) fn add_keyed_words(
    lattice: &mut Lattice,
    dict: &kinamoci_dict::Dictionary,
    dictionary: usize,
) {
    let chars: Vec<char> = lattice.reading(0, lattice.len()).chars().collect();
    let Some((_, groups)) = groups_of(chars) else {
        return;
    };
    for i in 0..groups.len() {
        let mut keys = String::new();
        for j in i..groups.len() {
            let g = &groups[j];
            if g.keys.is_empty()
                || !g.keys.chars().all(|c| c.is_ascii_lowercase())
                || (j > i && groups[j - 1].end != g.start)
            {
                break;
            }
            keys.push_str(&g.keys);
            if keys.len() > MAX_KEYED_LEN {
                break;
            }
            let reading: String = keys
                .chars()
                .map(|c| char::from_u32(c as u32 + 0xFEE0).unwrap_or(c))
                .collect();
            for entry in dict.lookup(&reading) {
                lattice.add_node(Node {
                    start: groups[i].start,
                    end: g.end,
                    surface: entry.surface.to_string(),
                    left_id: entry.left_id,
                    right_id: entry.right_id,
                    cost: entry.cost,
                    penalty: 0,
                    origin: Origin::Dictionary {
                        dictionary,
                        source: entry.source,
                    },
                });
            }
        }
    }
}

/// かなに直接くっついた、英字の残りのまとまり(辞書にない語)を、出にくくする。ペナルティを決めたあとに呼ぶ。
pub(crate) fn penalize_touching_runs(lattice: &mut Lattice) {
    let Some((chars, groups)) = context(lattice) else {
        return;
    };
    let touches_kana = |p: usize, q: usize| {
        groups
            .iter()
            .any(|g| !g.leftover && usable(&chars, g) && (g.end == p || g.start == q))
    };
    for node in lattice.nodes_mut() {
        let all_letters = node.end > node.start
            && chars[node.start..node.end]
                .iter()
                .all(|&c| is_leftover_letter(c));
        if all_letters && node.origin == Origin::Unknown && touches_kana(node.start, node.end) {
            node.penalty = node.penalty.saturating_add(TOUCHING_RUN_PENALTY);
        }
    }
    penalize_word_pieces(lattice, &chars);
}

/// 長い英単語の中に入る、英字の残りと短い英単語(`fr` + `ame` と読める `frame`)を、出にくくする。
/// 短い英単語が長い英単語の頭にあり、残りがかなだけで読めるもの(`dog` + `まで` の `dogma`)は、そのまま。
fn penalize_word_pieces(lattice: &mut Lattice, chars: &[char]) {
    let english = |n: &Node| {
        matches!(n.origin, Origin::Dictionary { .. })
            && n.surface.chars().any(|c| c.is_ascii_alphabetic())
    };
    let words: Vec<(usize, usize)> = lattice
        .nodes()
        .iter()
        .filter(|n| english(n) && n.surface.len() >= 4)
        .map(|n| (n.start, n.end))
        .filter(|&(p, q)| chars[p..q].iter().any(|&c| is_leftover_letter(c)))
        .collect();
    if words.is_empty() {
        return;
    }
    // 長い英単語の外まで続く、次の(前の)英単語があるか(`squares` の中の `square` + `space`)
    let spans: Vec<(usize, usize)> = lattice
        .nodes()
        .iter()
        .filter(|n| english(n))
        .map(|n| (n.start, n.end))
        .collect();
    for node in lattice.nodes_mut() {
        let (start, end) = (node.start, node.end);
        let letters = node.origin == Origin::Unknown
            && chars[start..end].iter().all(|&c| is_leftover_letter(c));
        let word = english(node) || node.origin == Origin::Typed;
        let piece = words.iter().any(|&(p, q)| {
            p <= start
                && end <= q
                && (p, q) != (start, end)
                && !(word && p == start && !chars[end..q].iter().any(|&c| is_leftover_letter(c)))
                && !(word
                    && spans
                        .iter()
                        .any(|&(a, b)| (a == end && b > q) || (b == start && a < p)))
        });
        if (letters || word) && piece {
            node.penalty = node.penalty.saturating_add(WORD_PIECE_PENALTY);
        }
    }
}

/// `Composer::chunks` から、[`TypedKeys`] を作る(読みは、`fullwidth` でかなにならない英字を全角にしたもの)。
pub fn from_chunks<'a>(
    chunks: impl IntoIterator<Item = (&'a str, &'a str)>,
    reading: &str,
) -> TypedKeys {
    let mut groups = Vec::new();
    let mut at = 0;
    for (romaji, kana) in chunks {
        let n = kana.chars().count();
        if n == 0 {
            continue;
        }
        let leftover = kana.chars().all(|c| c.is_ascii_alphabetic());
        groups.push(Group {
            start: at,
            end: at + n,
            keys: romaji.to_string(),
            leftover,
        });
        at += n;
    }
    TypedKeys {
        reading: reading.chars().collect(),
        groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> TypedKeys {
        // `netflixwo` を打った読み `ねｔふぃｘを`
        from_chunks(
            [
                ("ne", "ね"),
                ("t", "t"),
                ("fi", "ふぃ"),
                ("x", "x"),
                ("wo", "を"),
            ],
            "ねｔふぃｘを",
        )
    }

    #[test]
    fn chunks_become_groups_of_kana_and_leftover_letters() {
        let k = keys();
        let leftover: Vec<bool> = k.groups.iter().map(|g| g.leftover).collect();
        assert_eq!(leftover, [false, true, false, true, false]);
        assert_eq!((k.groups[2].start, k.groups[2].end), (2, 4));
        assert_eq!(offset_of(&k, &['ｔ', 'ふ', 'ぃ']), Some(1));
        // 区切りの途中からは合わない
        assert_eq!(offset_of(&k, &['ぃ', 'ｘ']), None);
    }

    /// `penalize_word_pieces` のあとの、語(始まり, 終わり, 表記)ごとの、足したペナルティ。表記が空なら、英字の残り。
    fn piece_penalties(reading: &str, words: &[(usize, usize, &str)]) -> Vec<i16> {
        let unknown = crate::lattice::UnknownWord {
            left_id: 0,
            right_id: 0,
            cost: 0,
        };
        let mut lattice = Lattice::build(reading, &[], unknown);
        let from = lattice.nodes().len();
        for &(start, end, surface) in words {
            lattice.add_node(Node {
                start,
                end,
                surface: surface.to_string(),
                left_id: 0,
                right_id: 0,
                cost: 0,
                penalty: 0,
                origin: if surface.is_empty() {
                    Origin::Unknown
                } else {
                    Origin::Dictionary {
                        dictionary: 0,
                        source: 0,
                    }
                },
            });
        }
        let chars: Vec<char> = reading.chars().collect();
        penalize_word_pieces(&mut lattice, &chars);
        lattice.nodes()[from..].iter().map(|n| n.penalty).collect()
    }

    #[test]
    fn pieces_inside_a_long_english_word_are_made_unlikely() {
        const P: i16 = WORD_PIECE_PENALTY;
        // `frame` の中の、英字の残りと `am`
        let words = [(0, 3, "frame"), (0, 1, ""), (1, 2, "am")];
        assert_eq!(piece_penalties("ｆらめの", &words), [0, P, P]);
        // `squares` の中の `square`。次の英単語(`space`)に続くなら、そのまま
        let words = [(0, 5, "squares"), (0, 4, "square"), (4, 7, "space")];
        assert_eq!(piece_penalties("ｓくあれｓぱせ", &words), [0, 0, 0]);
        assert_eq!(piece_penalties("ｓくあれｓぱせ", &words[..2]), [0, P]);
        // `dogma` の頭の `dog` は、残りがかなだけなので、そのまま
        let words = [(0, 3, "dogma"), (0, 2, "dog")];
        assert_eq!(piece_penalties("どｇま", &words), [0, 0]);
    }

    #[test]
    fn the_typed_letters_of_a_part_are_found() {
        let found = with_keys(Some(keys()), || {
            [
                typed_letters("ねｔふぃｘ"),
                typed_letters("を"),
                typed_letters("ぃｘ"),
                typed_letters("ねこ"),
            ]
        });
        let expected = [
            Some("netfix".to_string()),
            Some("wo".to_string()),
            None,
            None,
        ];
        assert_eq!(found, expected);
        assert_eq!(typed_letters("を"), None);
        with_candidate_keys(Some(keys()), || {
            assert_eq!(typed_letters("を").as_deref(), Some("wo"));
        });
        assert_eq!(typed_letters("を"), None);
    }

    #[test]
    fn a_word_takes_nearby_kana_but_not_a_particle() {
        let k = keys();
        // `ｔ` から前へは `ね`、後ろへは `ふぃ` `ｘ` まで(`を` は助詞なので入れない)
        assert_eq!(reach(&k.reading, &k.groups, 1, false), [1, 0]);
        assert_eq!(reach(&k.reading, &k.groups, 1, true), [1, 2, 3]);
    }
}

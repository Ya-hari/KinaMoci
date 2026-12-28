//! テストセットの読みを、打つキーの並びにする(`--english-check` と `--zenz`)。
//!
//! かなはローマ字にし、半角の英小文字と数字は、そのまま打つ。打ち方は [`Style`] で選ぶ。

use crate::keystroke::romanize;

/// ヘボン式で打つかな(英語まじりの文は、`shi` `chi` `tsu` `fu` `ji` と打つ人が多い。`pushした` を `pushshita`)。
const HEPBURN: [(&str, &str); 14] = [
    ("しゃ", "sha"),
    ("しゅ", "shu"),
    ("しょ", "sho"),
    ("ちゃ", "cha"),
    ("ちゅ", "chu"),
    ("ちょ", "cho"),
    ("じゃ", "ja"),
    ("じゅ", "ju"),
    ("じょ", "jo"),
    ("し", "shi"),
    ("ち", "chi"),
    ("つ", "tsu"),
    ("ふ", "fu"),
    ("じ", "ji"),
];

/// 句読点と記号を打つキー。
const PUNCTUATION: [(char, char); 6] = [
    ('、', ','),
    ('。', '.'),
    ('！', '!'),
    ('？', '?'),
    ('「', '['),
    ('」', ']'),
];

/// ローマ字の打ち方。
#[derive(Debug, Clone, Copy, Default)]
pub struct Style {
    /// ヘボン式(`cha`)でなく、訓令式(`tya`)で打つ
    pub kunrei: bool,
    /// 「ん」を、`nn` でなく、なるべく `n` 1 つで打つ(`かくにんplease` は `kakuninplease`)。
    /// あとが母音・な行・や行・記号・文の終わりのときは、`nn` のまま
    pub single_n: bool,
    /// 大文字も、そのまま打つ(`IMEの`)。付けなければ、大文字のある問題は測らない
    pub uppercase: bool,
}

/// ひらがなを、ヘボン式でキーの並びにする(ほかのかなは [`romanize`] と同じ)。
fn romanize_hepburn(kana: &str) -> Option<String> {
    let chars: Vec<char> = kana.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut double = false;
    while i < chars.len() {
        if chars[i] == 'っ' && i + 1 < chars.len() {
            double = true;
            i += 1;
            continue;
        }
        let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        let one = chars[i].to_string();
        let (keys, used) = if let Some((_, k)) = HEPBURN.iter().find(|(h, _)| *h == two) {
            ((*k).to_string(), 2)
        } else if let Some((_, k)) = HEPBURN.iter().find(|(h, _)| *h == one) {
            ((*k).to_string(), 1)
        } else if two.chars().count() == 2 && romanize(&two).is_some_and(|r| r.len() == 3) {
            // きゃ などの拗音
            (romanize(&two)?, 2)
        } else {
            (romanize(&one)?, 1)
        };
        if double {
            out.extend(keys.chars().next());
            double = false;
        }
        out.push_str(&keys);
        i += used;
    }
    if double {
        out.push_str("xtu");
    }
    Some(out)
}

/// 「ん」のあとが `next` なら、`n` 1 つで「ん」になるか。
fn single_n_is_enough(next: char) -> bool {
    match next {
        'a'..='z' => !"aiueony".contains(next),
        'ぁ'..='ん' => !"ぁあぃいぅうぇえぉおゃやゅゆょよなにぬねのんっ".contains(next),
        _ => false,
    }
}

/// 読みをキーの並びにする。ひらがな・長音・句読点と、半角の英小文字・数字(そのまま打つ)。
/// ほかの文字が入っていれば `None`(大文字は、[`Style::uppercase`] のときだけ打つ)。
pub fn typed_keys(reading: &str, style: Style) -> Option<String> {
    let kana_keys = if style.kunrei {
        romanize
    } else {
        romanize_hepburn
    };
    let mut out = String::new();
    let mut kana = String::new();
    let flush = |kana: &mut String, out: &mut String| -> Option<()> {
        if !kana.is_empty() {
            out.push_str(&kana_keys(kana)?);
            kana.clear();
        }
        Some(())
    };
    let mut chars = reading.chars().peekable();
    while let Some(c) = chars.next() {
        let direct = if c.is_ascii_lowercase()
            || c.is_ascii_digit()
            || (style.uppercase && c.is_ascii_uppercase())
        {
            Some(c)
        } else if c == 'ん'
            && style.single_n
            && chars.peek().is_some_and(|n| single_n_is_enough(*n))
        {
            Some('n')
        } else {
            PUNCTUATION.iter().find(|(p, _)| *p == c).map(|(_, k)| *k)
        };
        match direct {
            Some(key) => {
                flush(&mut kana, &mut out)?;
                out.push(key);
            }
            None => kana.push(c),
        }
    }
    flush(&mut kana, &mut out)?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(reading: &str, kunrei: bool, single_n: bool) -> Option<String> {
        typed_keys(
            reading,
            Style {
                kunrei,
                single_n,
                ..Style::default()
            },
        )
    }

    #[test]
    fn kana_is_typed_in_hepburn_and_letters_as_they_are() {
        let hepburn = |r| keys(r, false, false);
        assert_eq!(hepburn("pushした").as_deref(), Some("pushshita"));
        assert_eq!(hepburn("きっちゃてん").as_deref(), Some("kicchatenn"));
        assert_eq!(hepburn("きょうはgithub").as_deref(), Some("kyouhagithub"));
        assert_eq!(hepburn("ふつう").as_deref(), Some("futsuu"));
        assert_eq!(hepburn("え、ほんと？").as_deref(), Some("e,honnto?"));
        assert_eq!(hepburn("GitHubで"), None);
        assert_eq!(
            keys("ごちゃごちゃ", true, false).as_deref(),
            Some("gotyagotya")
        );
    }

    #[test]
    fn n_can_be_typed_once_when_it_is_enough() {
        let single = |r| keys(r, false, true);
        assert_eq!(single("かくにんplease").as_deref(), Some("kakuninplease"));
        assert_eq!(single("こんど").as_deref(), Some("kondo"));
        // あとが母音・な行・や行・文の終わりなら `nn`
        assert_eq!(single("ほんをよんで").as_deref(), Some("honwoyonde"));
        assert_eq!(single("てんいん").as_deref(), Some("tenninn"));
        assert_eq!(single("こんな").as_deref(), Some("konnna"));
        assert_eq!(single("さいきんapple").as_deref(), Some("saikinnapple"));
    }
}

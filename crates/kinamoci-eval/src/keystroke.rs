//! 1 打鍵ごとの時間を測る(`--keystroke`)。`Session` に、読みをローマ字にして 1 文字ずつ送り、`send_key` 1 回の時間を測る。
//!
//! 測るのは、サーバーの中で 1 打鍵にかかる時間(ライブ変換・予測の計算を含む)。名前付きパイプでの往復と、DLL の描画は含まない。
//! 出すのは数だけで、読みや表記は出さない(自分のテストセットでも、中身が残らないように)。
//! 設定の組み(ライブ変換・予測変換のオンとオフ)ごとに測って、どこが遅いかを見分けられるようにする。

use std::sync::Arc;
use std::time::Instant;

use kinamoci_core::Converter;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, LiveOptions, Session};

use crate::testset::Case;
use crate::timing::percentile;

/// 目安: 1 打鍵の反応(`docs/dev/concept.md`)。
const TARGET_MS: f64 = 30.0;

/// ひらがな 1 字分(か 2 文字のまとまり)のローマ字。小さい「っ」は、あとで次の子音を重ねる。
fn kana_romaji(kana: &str) -> Option<&'static str> {
    Some(match kana {
        "あ" => "a",
        "い" => "i",
        "う" => "u",
        "え" => "e",
        "お" => "o",
        "か" => "ka",
        "き" => "ki",
        "く" => "ku",
        "け" => "ke",
        "こ" => "ko",
        "さ" => "sa",
        "し" => "si",
        "す" => "su",
        "せ" => "se",
        "そ" => "so",
        "た" => "ta",
        "ち" => "ti",
        "つ" => "tu",
        "て" => "te",
        "と" => "to",
        "な" => "na",
        "に" => "ni",
        "ぬ" => "nu",
        "ね" => "ne",
        "の" => "no",
        "は" => "ha",
        "ひ" => "hi",
        "ふ" => "hu",
        "へ" => "he",
        "ほ" => "ho",
        "ま" => "ma",
        "み" => "mi",
        "む" => "mu",
        "め" => "me",
        "も" => "mo",
        "や" => "ya",
        "ゆ" => "yu",
        "よ" => "yo",
        "ら" => "ra",
        "り" => "ri",
        "る" => "ru",
        "れ" => "re",
        "ろ" => "ro",
        "わ" => "wa",
        "を" => "wo",
        "ん" => "nn",
        "が" => "ga",
        "ぎ" => "gi",
        "ぐ" => "gu",
        "げ" => "ge",
        "ご" => "go",
        "ざ" => "za",
        "じ" => "zi",
        "ず" => "zu",
        "ぜ" => "ze",
        "ぞ" => "zo",
        "だ" => "da",
        "ぢ" => "di",
        "づ" => "du",
        "で" => "de",
        "ど" => "do",
        "ば" => "ba",
        "び" => "bi",
        "ぶ" => "bu",
        "べ" => "be",
        "ぼ" => "bo",
        "ぱ" => "pa",
        "ぴ" => "pi",
        "ぷ" => "pu",
        "ぺ" => "pe",
        "ぽ" => "po",
        "ゔ" => "vu",
        "ぁ" => "xa",
        "ぃ" => "xi",
        "ぅ" => "xu",
        "ぇ" => "xe",
        "ぉ" => "xo",
        "ゃ" => "xya",
        "ゅ" => "xyu",
        "ょ" => "xyo",
        "ー" => "-",
        _ => return None,
    })
}

/// い段のかなの、拗音(きゃ など)にするときの子音と や行(`ky` など)。
fn youon_consonant(kana: char) -> Option<&'static str> {
    Some(match kana {
        'き' => "ky",
        'し' => "sy",
        'ち' => "ty",
        'に' => "ny",
        'ひ' => "hy",
        'み' => "my",
        'り' => "ry",
        'ぎ' => "gy",
        'じ' => "zy",
        'ぢ' => "dy",
        'び' => "by",
        'ぴ' => "py",
        _ => return None,
    })
}

/// ひらがなの読みを、ローマ字のキーの並びにする。ひらがなと「ー」以外が混ざっていたら `None`。
pub fn romanize(reading: &str) -> Option<String> {
    let mut out = String::new();
    let chars: Vec<char> = reading.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == 'っ' {
            // 次の文字の最初の子音を重ねる(次がなければ `xtu`)
            let next = chars
                .get(i + 1)
                .and_then(|n| kana_romaji(&n.to_string()))
                .and_then(|r| r.chars().next())
                .filter(|c| !"aiueon-x".contains(*c));
            match next {
                Some(consonant) => out.push(consonant),
                None => out.push_str("xtu"),
            }
            i += 1;
            continue;
        }
        // きゃ・しゅ・ちょ など(い段 + 小さい や・ゆ・よ)
        let youon = match (chars.get(i + 1), youon_consonant(c)) {
            (Some('ゃ'), Some(y)) => Some((y, 'a')),
            (Some('ゅ'), Some(y)) => Some((y, 'u')),
            (Some('ょ'), Some(y)) => Some((y, 'o')),
            _ => None,
        };
        if let Some((consonant, vowel)) = youon {
            out.push_str(consonant);
            out.push(vowel);
            i += 2;
            continue;
        }
        out.push_str(kana_romaji(&c.to_string())?);
        i += 1;
    }
    Some(out)
}

/// 設定の組。
const CONFIGS: [(&str, bool, bool); 4] = [
    ("ライブ・予測とも オフ", false, false),
    ("ライブ変換だけ", true, false),
    ("予測変換だけ", false, true),
    ("両方オン(既定)", true, true),
];

/// 長さの区切り(いま打っている読みの文字数の上限)。
const BINS: [(usize, &str); 5] = [
    (5, "1〜5 文字目"),
    (10, "6〜10 文字目"),
    (20, "11〜20 文字目"),
    (40, "21〜40 文字目"),
    (usize::MAX, "41 文字目以降"),
];

struct Samples {
    all: Vec<f64>,
    bins: Vec<Vec<f64>>,
    space: Vec<f64>,
    /// 打鍵ごとの、周の中でいちばん速い値。ほかの処理の割り込みを除いた、計算そのものの時間の目安
    best: Vec<f64>,
}

/// `best` の `key` 番目を、`ms` と比べて速いほうにする。`key` は、周ごとに 0 から順に来る。
fn keep_best(best: &mut Vec<f64>, key: usize, ms: f64) {
    match best.get_mut(key) {
        Some(b) => *b = b.min(ms),
        None => best.push(ms),
    }
}

fn run(
    converter: &Converter,
    inputs: &[(String, usize)],
    live: bool,
    prediction: bool,
    typo: bool,
    rounds: usize,
) -> Samples {
    let table = Arc::new(RomajiTable::builtin());
    let mut samples = Samples {
        all: Vec::new(),
        bins: vec![Vec::new(); BINS.len()],
        space: Vec::new(),
        best: Vec::new(),
    };
    for round in 0..rounds {
        let mut key = 0;
        for (romaji, _) in inputs {
            let mut session = Session::new(Arc::clone(&table));
            session.set_live(LiveOptions {
                enabled: live,
                ..LiveOptions::default()
            });
            session.set_prediction(prediction);
            session.set_typo_absorption(typo);
            for (n, c) in romaji.chars().enumerate() {
                let started = Instant::now();
                session.send_key(&KeyEvent::new(Key::Char(c)), Some(converter));
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                // 最初の周は、暖機(ページの読み込みなど)なので数えない
                if round > 0 {
                    samples.all.push(ms);
                    let bin = BINS
                        .iter()
                        .position(|(max, _)| n < *max)
                        .unwrap_or(BINS.len() - 1);
                    samples.bins[bin].push(ms);
                    keep_best(&mut samples.best, key, ms);
                    key += 1;
                }
            }
            let started = Instant::now();
            session.send_key(&KeyEvent::new(Key::Space), Some(converter));
            if round > 0 {
                samples.space.push(started.elapsed().as_secs_f64() * 1000.0);
            }
        }
    }
    samples
}

fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v
}

fn line(label: &str, v: &[f64]) -> String {
    let s = sorted(v.to_vec());
    let over = s.iter().filter(|&&x| x > TARGET_MS).count();
    format!(
        "{label:<22} {:>7} {:>8.2} {:>8.2} {:>8.2} {:>8.2} {:>9}\n",
        s.len(),
        percentile(&s, 0.5),
        percentile(&s, 0.9),
        percentile(&s, 0.99),
        s.last().copied().unwrap_or(0.0),
        format!("{:.1}%", over as f64 * 100.0 / s.len().max(1) as f64),
    )
}

/// 測って、表にする。`rounds` は、数える周の数(暖機の 1 周は、このほかに行う)。
pub fn report(converter: &Converter, cases: &[Case], rounds: usize) -> String {
    let inputs: Vec<(String, usize)> = cases
        .iter()
        .filter_map(|c| romanize(&c.reading).map(|r| (r, c.reading.chars().count())))
        .collect();
    let skipped = cases.len() - inputs.len();
    let keys: usize = inputs.iter().map(|(r, _)| r.chars().count()).sum();
    let mut out = format!(
        "1 打鍵の時間(ms)。{} 問(ローマ字にできなかった {skipped} 問は除く)、{keys} 打鍵 × {rounds} 周。目安は {TARGET_MS} ms 以内\n\
         予測の索引: {}\n\n",
        inputs.len(),
        if converter.prediction_ready() {
            "あり"
        } else {
            "なし(予測は出ない)"
        },
    );
    out.push_str(&format!(
        "{:<22} {:>7} {:>8} {:>8} {:>8} {:>8} {:>9}\n",
        "", "打鍵数", "p50", "p90", "p99", "最大", "目安超え"
    ));
    let mut best = String::new();
    for (label, live, prediction) in CONFIGS {
        let s = run(converter, &inputs, live, prediction, false, rounds + 1);
        out.push_str(&line(label, &s.all));
        best.push_str(&line(label, &s.best));
        if live && prediction {
            out.push_str("\n両方オン(既定)の、打っている読みの長さごと\n");
            for ((_, name), v) in BINS.iter().zip(&s.bins) {
                out.push_str(&line(name, v));
            }
            out.push_str(&line("Space(変換)", &s.space));
        }
    }
    // 打ち間違いを直す(既定: ライブ変換・予測変換もオン)。正しく打つ場合と、打ち間違いを混ぜた場合
    let mut rng = crate::typo_noise::Rng(0x9E37_79B9_7F4A_7C15);
    let noisy: Vec<(String, usize)> = inputs
        .iter()
        .enumerate()
        .map(|(i, (romaji, n))| {
            let kind = i % crate::typo_noise::KINDS.len();
            (crate::typo_noise::typo(&mut rng, romaji, kind), *n)
        })
        .collect();
    out.push_str("\n打ち間違いを直す(ライブ変換・予測変換はオン)\n");
    for (label, set, typo) in [
        ("直さない・打ち間違い", &noisy, false),
        ("直す・正しく打つ", &inputs, true),
        ("直す・打ち間違い", &noisy, true),
    ] {
        let s = run(converter, set, true, true, typo, rounds + 1);
        out.push_str(&line(label, &s.all));
        out.push_str(&line(&format!("  Space({label})"), &s.space));
        best.push_str(&line(&format!("{label}(最速)"), &s.best));
    }
    out.push_str(&format!(
        "\n打鍵ごとに、{rounds} 周の中でいちばん速い値(割り込みを除いた、計算そのものの時間)\n{best}"
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_of_each_key_is_kept() {
        let mut best = Vec::new();
        keep_best(&mut best, 0, 3.0);
        keep_best(&mut best, 1, 5.0);
        keep_best(&mut best, 0, 1.0);
        keep_best(&mut best, 1, 9.0);
        assert_eq!(best, [1.0, 5.0]);
    }

    #[test]
    fn readings_become_romaji() {
        assert_eq!(romanize("きょう").as_deref(), Some("kyou"));
        assert_eq!(romanize("しゃしん").as_deref(), Some("syasinn"));
        assert_eq!(romanize("かった").as_deref(), Some("katta"));
        assert_eq!(romanize("らーめん").as_deref(), Some("ra-menn"));
        assert_eq!(romanize("あっ").as_deref(), Some("axtu"));
        assert_eq!(romanize("漢字"), None);
    }
}

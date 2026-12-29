//! 設定(`kinamoci_ipc::settings::Settings`)と、画面の値の、行き来。範囲の補正も、ここ。
//!
//! 画面の値は、スライダーなどで範囲外にならないが、念のため、書く前に直す(`docs/dev/settings.md`)。

use kinamoci_ipc::protocol::DictionaryInfo;
use kinamoci_ipc::settings::{Appearance, Settings, SpaceClause, Theme};

/// アクセントの色の選択肢(`docs/dev/settings.md`)。画面の色の並びも、ここから作る。
pub const ACCENTS: [&str; 5] = ["#8A3B3B", "#5E7A3E", "#8C5A33", "#2F4F7A", "#4A4440"];

/// 見た目ページの値(画面の `Ui` と、1 対 1)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppearanceView {
    /// 0: ライト、1: ダーク、2: OS に合わせる
    pub theme: i32,
    /// `ACCENTS` の何番目か。-1 は、選択肢にない色(手で書かれた色)
    pub accent_index: i32,
    pub smooth: bool,
    pub corner_radius: i32,
    pub font_size: i32,
    pub page_size: i32,
    pub glass: bool,
    pub reading: bool,
}

/// 変換ページの値(画面の `Ui` と、1 対 1)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversionView {
    pub live: bool,
    /// ライブ変換中の Space で選ぶ文節。0: 末尾、1: 最初
    pub live_space: i32,
    pub prediction: bool,
    /// 打ち間違いを直して変換する
    pub typo_absorption: bool,
    /// 日本語と英語を自動で見分ける
    pub english_detect: bool,
    /// 送る前の誤変換の知らせ
    pub review_notice: bool,
    /// 手が止まってから知らせるまでの時間(ミリ秒)
    pub review_delay_ms: i32,
}

pub fn conversion_view_of(settings: &Settings) -> ConversionView {
    let c = &settings.conversion;
    ConversionView {
        live: c.live,
        prediction: c.prediction,
        typo_absorption: c.typo_absorption,
        english_detect: c.english_detect,
        review_notice: c.review_notice,
        review_delay_ms: i32::from(c.review_delay_ms),
        live_space: match c.live_space {
            SpaceClause::Last => 0,
            SpaceClause::First => 1,
        },
    }
}

/// 「辞書パック」のページの 1 行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRow {
    pub id: &'static str,
    pub name: &'static str,
    /// 説明と、分かればライセンスと出どころ
    pub detail: String,
}

/// 「辞書パック」のページに出す辞書(ID・名前・説明)。
const PACKS: [(&str, &str, &str); 13] = [
    ("mozc", "Mozc", "基本の辞書"),
    ("sudachi", "Sudachi", "Mozc にない名詞を足す"),
    (
        "jmdict",
        "ふつうの言葉",
        "ほかの辞書にない言葉や言い回し(「環状交差点」「枚挙に暇がない」など)を足す",
    ),
    ("zipcode", "地名", "郵便番号データの町の名前などを足す"),
    ("english", "英単語", "日本語と英語を自動で見分けるのに使う"),
    (
        "english-wiki",
        "英単語(名前など)",
        "英語版 Wikipedia でよく使われる名前や語を、見分けに足す",
    ),
    (
        "english-wiktionary",
        "英単語(ふつうの語)",
        "英語版 Wiktionary のふつうの英単語と変化形を、見分けに足す",
    ),
    (
        "names",
        "固有名詞",
        "Wikipedia にある人名・地名・組織・作品の名前を、候補に足す",
    ),
    (
        "literature",
        "文学",
        "小説の古い表記や当て字(「跫音」「卓子」など)を候補に足す",
    ),
    (
        "otaku",
        "オタク",
        "アニメ・ゲーム・ネットの言葉を、候補と予測に足す",
    ),
    (
        "law",
        "法律",
        "法律や裁判の言葉(「公判調書」「取得時効」など)を足す。仕事や勉強で使う人向け",
    ),
    (
        "it",
        "IT",
        "IT の言葉(「脆弱性」「冗長化」など)を足す。仕事や勉強で使う人向け",
    ),
    (
        "medical",
        "医療",
        "薬や病気、体の部位の名前などを足す。仕事や勉強で使う人向け。診療の判断には使わない",
    ),
];

/// 「辞書パック」のページの行。サーバーが止まっていれば、名前と説明だけを出す(オンオフはできる)。
/// サーバーが動いていて、入っていない辞書は、出さない(`keep` が真のものは出す)。
pub fn pack_rows(installed: &[DictionaryInfo], keep: impl Fn(&str) -> bool) -> Vec<PackRow> {
    PACKS
        .iter()
        .filter_map(|&(id, name, description)| {
            let info = installed.iter().find(|d| d.id == id);
            if info.is_none() && !installed.is_empty() && !keep(id) {
                return None;
            }
            let mut detail = description.to_string();
            if let Some(info) = info.filter(|d| !d.license.is_empty()) {
                detail.push_str(&format!("\nライセンス: {}", info.license));
                for source in &info.sources {
                    detail.push_str(&format!("\n出どころ: {} {}", source.name, source.homepage));
                }
            }
            Some(PackRow { id, name, detail })
        })
        .collect()
}

/// 知らせるまでの時間の範囲(ミリ秒。`kinamoci-ipc` の読み込みと同じ)。
pub const REVIEW_DELAY_MS: (i32, i32) = (200, 5000);

/// 知らせるまでの時間のスライダーの目盛り(0.1 秒ごと。0.2〜5.0 秒)。
pub const REVIEW_DELAY_STEPS: (i32, i32) = (REVIEW_DELAY_MS.0 / 100, REVIEW_DELAY_MS.1 / 100);

/// ミリ秒を、スライダーの目盛りにする(いちばん近い 0.1 秒)。
pub fn review_delay_step(ms: i32) -> i32 {
    ((ms + 50) / 100).clamp(REVIEW_DELAY_STEPS.0, REVIEW_DELAY_STEPS.1)
}

/// `0.8 秒` のような、時間の表示。
pub fn review_delay_text(ms: i32) -> String {
    format!("{:.1} 秒", f64::from(ms) / 1000.0)
}

/// 画面の変換の値を、設定に書き込む。
pub fn apply_conversion(settings: &mut Settings, view: ConversionView) {
    settings.conversion.live = view.live;
    settings.conversion.prediction = view.prediction;
    settings.conversion.typo_absorption = view.typo_absorption;
    settings.conversion.english_detect = view.english_detect;
    settings.conversion.review_notice = view.review_notice;
    settings.conversion.review_delay_ms =
        view.review_delay_ms
            .clamp(REVIEW_DELAY_MS.0, REVIEW_DELAY_MS.1) as u16;
    settings.conversion.live_space = if view.live_space == 1 {
        SpaceClause::First
    } else {
        SpaceClause::Last
    };
}

/// `#RRGGBB` を、3 つの値にする。
pub fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some((part(0)?, part(2)?, part(4)?))
}

/// `ACCENTS` の何番目か(大文字・小文字は区別しない)。なければ -1。
pub fn accent_index(hex: &str) -> i32 {
    ACCENTS
        .iter()
        .position(|a| a.eq_ignore_ascii_case(hex))
        .map_or(-1, |i| i as i32)
}

pub fn view_of(settings: &Settings) -> AppearanceView {
    let a = &settings.appearance;
    let w = &a.candidate_window;
    AppearanceView {
        theme: match a.theme {
            Theme::Light => 0,
            Theme::Dark => 1,
            Theme::System => 2,
        },
        accent_index: accent_index(&a.accent),
        smooth: a.smooth_motion,
        corner_radius: i32::from(w.corner_radius),
        font_size: i32::from(w.font_size),
        page_size: i32::from(w.page_size),
        glass: w.frosted_glass,
        reading: w.show_reading,
    }
}

/// 画面の値を、設定に書き込む。範囲外は直す。選択肢にない色は、そのまま残す。
pub fn apply(settings: &mut Settings, view: &AppearanceView) {
    let a = &mut settings.appearance;
    a.theme = match view.theme {
        1 => Theme::Dark,
        2 => Theme::System,
        _ => Theme::Light,
    };
    if let Some(accent) = usize::try_from(view.accent_index)
        .ok()
        .and_then(|i| ACCENTS.get(i))
    {
        a.accent = (*accent).to_string();
    }
    a.smooth_motion = view.smooth;
    let w = &mut a.candidate_window;
    w.corner_radius = view.corner_radius.clamp(0, 16) as u8;
    w.font_size = view.font_size.clamp(12, 22) as u8;
    w.page_size = if view.page_size <= 5 { 5 } else { 9 };
    w.frosted_glass = view.glass;
    w.show_reading = view.reading;
}

/// 見た目を、初期値に戻す。
pub fn reset_appearance(settings: &mut Settings) {
    settings.appearance = Appearance::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 既定値は画面の値になって元に戻る() {
        let settings = Settings::default();
        let view = view_of(&settings);
        assert_eq!(view.accent_index, 0);
        assert_eq!(
            (view.corner_radius, view.font_size, view.page_size),
            (16, 17, 9)
        );
        let mut back = Settings::default();
        apply(&mut back, &view);
        assert_eq!(back, settings);
    }

    #[test]
    fn 変換の値は画面の値になって元に戻る() {
        let mut settings = Settings::default();
        assert_eq!(
            conversion_view_of(&settings),
            ConversionView {
                live: true,
                live_space: 0,
                prediction: true,
                typo_absorption: true,
                english_detect: true,
                review_notice: true,
                review_delay_ms: 800,
            }
        );
        let view = ConversionView {
            live: true,
            live_space: 1,
            prediction: true,
            typo_absorption: false,
            english_detect: false,
            review_notice: false,
            review_delay_ms: 1500,
        };
        apply_conversion(&mut settings, view);
        assert_eq!(settings.conversion.live_space, SpaceClause::First);
        assert_eq!(conversion_view_of(&settings), view);
    }

    #[test]
    fn 辞書の行にはライセンスと出どころが出る() {
        // サーバーが止まっていても、オンオフできるパックは全部出る
        let stopped = pack_rows(&[], |_| false);
        assert!(
            kinamoci_ipc::settings::Packs::IDS
                .iter()
                .all(|id| stopped.iter().any(|r| r.id == *id))
        );
        // 動いていれば、入っている辞書だけ
        let meta =
            r#"{"license":"MIT","sources":[{"name":"元","homepage":"https://example.com/"}]}"#;
        let zipcode = [DictionaryInfo::from_meta("zipcode", "地名", meta)];
        let with_names = pack_rows(&zipcode, |id| id == "names");
        assert_eq!(with_names.last().unwrap().id, "names");
        let rows = pack_rows(&zipcode, |_| false);
        assert_eq!(rows.len(), 1);
        assert!(
            rows[0]
                .detail
                .ends_with("\nライセンス: MIT\n出どころ: 元 https://example.com/")
        );
    }

    #[test]
    fn 知らせるまでの時間は範囲に収めて書く() {
        let mut settings = Settings::default();
        let mut view = conversion_view_of(&settings);
        view.review_delay_ms = 10;
        apply_conversion(&mut settings, view);
        assert_eq!(settings.conversion.review_delay_ms, 200);
        view.review_delay_ms = 99_999;
        apply_conversion(&mut settings, view);
        assert_eq!(settings.conversion.review_delay_ms, 5000);
    }

    #[test]
    fn 知らせるまでの時間の目盛りと表示() {
        assert_eq!(review_delay_step(800), 8);
        assert_eq!(review_delay_step(850), 9);
        assert_eq!(review_delay_step(10), 2);
        assert_eq!(review_delay_step(9_000), 50);
        assert_eq!(review_delay_text(800), "0.8 秒");
        assert_eq!(review_delay_text(1500), "1.5 秒");
    }

    #[test]
    fn ほかの設定を保存しても_誤変換の知らせの値は消えない() {
        let raw = serde_json::json!({
            "format": "kinamoci-settings",
            "version": 1,
            "conversion": { "review_notice": false, "review_delay_ms": 1500, "review_margin": 300 }
        });
        let mut settings = Settings::from_value(&raw).settings;
        // 見た目と、変換のほかの項目を変えて、書き戻す
        let mut look = view_of(&settings);
        look.font_size = 18;
        apply(&mut settings, &look);
        let mut conversion = conversion_view_of(&settings);
        conversion.live = !conversion.live;
        conversion.typo_absorption = !conversion.typo_absorption;
        apply_conversion(&mut settings, conversion);
        let mut written = raw.clone();
        settings.apply_to(&mut written);
        let c = &written["conversion"];
        assert_eq!(c["review_notice"], false);
        assert_eq!(c["review_delay_ms"], 1500);
        // 画面に出さない裏の値も、残る
        assert_eq!(c["review_margin"], 300);
        let again = Settings::from_value(&written).settings.conversion;
        assert!(!again.review_notice);
        assert_eq!((again.review_delay_ms, again.review_margin), (1500, 300));
    }

    #[test]
    fn 範囲外は直して書く() {
        let mut settings = Settings::default();
        let mut view = view_of(&settings);
        view.corner_radius = 99;
        view.font_size = 3;
        view.page_size = 7;
        apply(&mut settings, &view);
        let w = &settings.appearance.candidate_window;
        assert_eq!((w.corner_radius, w.font_size, w.page_size), (16, 12, 9));
    }

    #[test]
    fn 選択肢にない色は残す() {
        let mut settings = Settings::default();
        settings.appearance.accent = "#112233".into();
        let view = view_of(&settings);
        assert_eq!(view.accent_index, -1);
        apply(&mut settings, &view);
        assert_eq!(settings.appearance.accent, "#112233");
    }

    #[test]
    fn 小文字の色も選択肢として見つかる() {
        assert_eq!(accent_index("#5e7a3e"), 1);
    }

    #[test]
    fn 色の読み取り() {
        assert_eq!(parse_hex("#8A3B3B"), Some((0x8A, 0x3B, 0x3B)));
        assert_eq!(parse_hex("8A3B3B"), None);
        assert_eq!(parse_hex("#8A3B"), None);
        assert_eq!(parse_hex("#GG3B3B"), None);
    }

    #[test]
    fn 初期値に戻す() {
        let mut settings = Settings::default();
        settings.appearance.theme = Theme::Dark;
        settings.appearance.candidate_window.font_size = 20;
        reset_appearance(&mut settings);
        assert_eq!(settings, Settings::default());
    }
}

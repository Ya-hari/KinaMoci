//! 設定(`kinamoci_ipc::settings::Settings`)と、画面の値の、行き来。範囲の補正も、ここ。
//!
//! 画面の値は、スライダーなどで範囲外にならないが、念のため、書く前に直す(`docs/settings.md`)。

use kinamoci_ipc::settings::{Appearance, Settings, Theme};

/// アクセントの色の選択肢(`docs/settings.md`)。画面の色の並びも、ここから作る。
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
            (8, 17, 9)
        );
        let mut back = Settings::default();
        apply(&mut back, &view);
        assert_eq!(back, settings);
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

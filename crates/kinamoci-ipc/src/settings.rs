//! 設定ファイル(`settings.json`)の型・既定値・読み込み・保存。形と決まりは `docs/settings.md`。
//!
//! - **読み込み**([`Settings::from_value`]・[`load`]): ないキーは既定値、知らないキーは無視。範囲外・型違いの値は、
//!   その項目だけ既定値にして、警告([`Warning`])を返す。読めないファイル・`format` 違い・新しすぎる `version` は、全部を既定値にする
//! - **保存**([`save`]): 読んだ JSON を値のまま持ち、知っているキーだけを書き換えて、一時ファイルからの置き換えで書く(知らないキーを消さない)
//!
//! 書くのは設定画面だけ。サーバーは、読むだけ。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// `format` の値。
pub const FORMAT: &str = "kinamoci-settings";
/// このクレートが読み書きできる `version`。
pub const VERSION: u64 = 1;

/// アクセントの色の既定値(小豆色)。
pub const DEFAULT_ACCENT: &str = "#8A3B3B";

/// 読み込みで捨てた項目の説明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    /// どのキーか(`appearance.accent` のように、`.` でつなぐ。ファイル全体なら空)
    pub key: String,
    pub message: String,
}

impl Warning {
    fn new(key: &str, message: impl Into<String>) -> Warning {
        Warning {
            key: key.to_string(),
            message: message.into(),
        }
    }
}

/// 配色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    System,
}

/// 候補ウィンドウの見た目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateWindow {
    /// 角の丸さ(px)。0〜16
    pub corner_radius: u8,
    /// 文字の大きさ(px)。12〜22
    pub font_size: u8,
    /// 一度に出す候補の数。5 か 9
    pub page_size: u8,
    /// すりガラス(ぼかしの PR まで、効かない)
    pub frosted_glass: bool,
    /// 候補の横に読みを出す
    pub show_reading: bool,
}

impl Default for CandidateWindow {
    fn default() -> CandidateWindow {
        CandidateWindow {
            corner_radius: 8,
            font_size: 17,
            page_size: 9,
            frosted_glass: true,
            show_reading: false,
        }
    }
}

/// 見た目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    pub theme: Theme,
    /// アクセントの色。`#RRGGBB`(大文字にそろえる)
    pub accent: String,
    /// なめらかな動き
    pub smooth_motion: bool,
    pub candidate_window: CandidateWindow,
}

impl Default for Appearance {
    fn default() -> Appearance {
        Appearance {
            theme: Theme::Light,
            accent: DEFAULT_ACCENT.to_string(),
            smooth_motion: true,
            candidate_window: CandidateWindow::default(),
        }
    }
}

/// 設定(version 1)。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub appearance: Appearance,
}

/// 読み込んだ結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub settings: Settings,
    pub warnings: Vec<Warning>,
}

/// `%APPDATA%\KinaMoci\settings.json`。
pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("KinaMoci").join("settings.json"))
}

fn is_accent(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// `root` の、`path` のキーの値(途中がなければ `None`)。
fn lookup<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(root, |value, key| value.get(*key))
}

impl Settings {
    /// JSON の値から読む。決まりは、このファイルの先頭と `docs/settings.md`。
    pub fn from_value(root: &Value) -> Loaded {
        let reject = |key: &str, message: String| Loaded {
            settings: Settings::default(),
            warnings: vec![Warning::new(key, message)],
        };
        let Some(object) = root.as_object() else {
            return reject(
                "",
                "設定のいちばん上が、オブジェクトではありません。すべて既定値にしました".into(),
            );
        };
        // 空の {} は、既定値(警告なし)
        if object.is_empty() {
            return Loaded {
                settings: Settings::default(),
                warnings: Vec::new(),
            };
        }
        if object.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return reject(
                "format",
                format!(
                    "`format` が \"{FORMAT}\" ではありません(別のファイルかもしれません)。すべて既定値にしました"
                ),
            );
        }
        match object.get("version").and_then(Value::as_u64) {
            Some(version) if version <= VERSION => {}
            Some(version) => {
                return reject(
                    "version",
                    format!(
                        "version {version} は、この版が読める {VERSION} より新しいです。すべて既定値にしました"
                    ),
                );
            }
            None => {
                return reject(
                    "version",
                    "`version` が、整数ではありません。すべて既定値にしました".into(),
                );
            }
        }

        let mut warnings = Vec::new();
        let mut settings = Settings::default();
        let a = &mut settings.appearance;

        // 値を読む小さな部品。ないキーは何も言わず、読めない値は警告を出して、既定値のままにする
        let int = |key: &str,
                   path: &[&str],
                   min: i64,
                   max: i64,
                   out: &mut u8,
                   warnings: &mut Vec<Warning>| {
            let Some(value) = lookup(root, path) else {
                return;
            };
            match value.as_i64() {
                Some(n) if (min..=max).contains(&n) => *out = n as u8,
                Some(n) => warnings.push(Warning::new(
                    key,
                    format!("{n} は、範囲({min}〜{max})の外です。既定値({out})にしました"),
                )),
                None => warnings.push(Warning::new(
                    key,
                    format!("整数ではありません。既定値({out})にしました"),
                )),
            }
        };
        let flag = |key: &str, path: &[&str], out: &mut bool, warnings: &mut Vec<Warning>| {
            let Some(value) = lookup(root, path) else {
                return;
            };
            match value.as_bool() {
                Some(b) => *out = b,
                None => warnings.push(Warning::new(
                    key,
                    format!("true か false ではありません。既定値({out})にしました"),
                )),
            }
        };

        if let Some(value) = lookup(root, &["appearance", "theme"]) {
            match value.as_str() {
                Some("light") => a.theme = Theme::Light,
                Some("dark") => a.theme = Theme::Dark,
                Some("system") => a.theme = Theme::System,
                _ => warnings.push(Warning::new(
                    "appearance.theme",
                    "\"light\"・\"dark\"・\"system\" のどれでもありません。既定値(\"light\")にしました",
                )),
            }
        }
        if let Some(value) = lookup(root, &["appearance", "accent"]) {
            match value.as_str() {
                Some(text) if is_accent(text) => a.accent = text.to_ascii_uppercase(),
                _ => warnings.push(Warning::new(
                    "appearance.accent",
                    format!("`#RRGGBB` の形ではありません。既定値({DEFAULT_ACCENT})にしました"),
                )),
            }
        }
        flag(
            "appearance.smooth_motion",
            &["appearance", "smooth_motion"],
            &mut a.smooth_motion,
            &mut warnings,
        );
        let c = &mut a.candidate_window;
        int(
            "appearance.candidate_window.corner_radius",
            &["appearance", "candidate_window", "corner_radius"],
            0,
            16,
            &mut c.corner_radius,
            &mut warnings,
        );
        int(
            "appearance.candidate_window.font_size",
            &["appearance", "candidate_window", "font_size"],
            12,
            22,
            &mut c.font_size,
            &mut warnings,
        );
        if let Some(value) = lookup(root, &["appearance", "candidate_window", "page_size"]) {
            match value.as_i64() {
                Some(n @ (5 | 9)) => c.page_size = n as u8,
                _ => warnings.push(Warning::new(
                    "appearance.candidate_window.page_size",
                    "5 か 9 ではありません。既定値(9)にしました",
                )),
            }
        }
        flag(
            "appearance.candidate_window.frosted_glass",
            &["appearance", "candidate_window", "frosted_glass"],
            &mut c.frosted_glass,
            &mut warnings,
        );
        flag(
            "appearance.candidate_window.show_reading",
            &["appearance", "candidate_window", "show_reading"],
            &mut c.show_reading,
            &mut warnings,
        );

        Loaded { settings, warnings }
    }

    /// `format`・`version` つきの、設定全体の JSON(`GetEffectiveSettings` の `settings` と、保存する形)。
    pub fn to_value(&self) -> Value {
        let mut value = json!({});
        self.apply_to(&mut value);
        value
    }

    /// `raw` の、知っているキーだけを書き換える(知らないキーは、そのまま残す)。
    pub fn apply_to(&self, raw: &mut Value) {
        if !raw.is_object() {
            *raw = Value::Object(Map::new());
        }
        let root = raw.as_object_mut().expect("上でオブジェクトにした");
        root.insert("format".into(), json!(FORMAT));
        root.insert("version".into(), json!(VERSION));
        let appearance = child_object(root, "appearance");
        let a = &self.appearance;
        appearance.insert(
            "theme".into(),
            serde_json::to_value(a.theme).expect("文字列"),
        );
        appearance.insert("accent".into(), json!(a.accent));
        appearance.insert("smooth_motion".into(), json!(a.smooth_motion));
        let window = child_object(appearance, "candidate_window");
        let c = &a.candidate_window;
        window.insert("corner_radius".into(), json!(c.corner_radius));
        window.insert("font_size".into(), json!(c.font_size));
        window.insert("page_size".into(), json!(c.page_size));
        window.insert("frosted_glass".into(), json!(c.frosted_glass));
        window.insert("show_reading".into(), json!(c.show_reading));
    }
}

/// `parent[key]` をオブジェクトとして取り出す(なければ、オブジェクト以外なら、空のオブジェクトにする)。
fn child_object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    entry.as_object_mut().expect("上でオブジェクトにした")
}

/// ファイルから読む。ファイルがなければ、既定値(警告なし)。読めない・JSON でないときは、既定値と警告。
pub fn load(path: &Path) -> Loaded {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Loaded {
                settings: Settings::default(),
                warnings: Vec::new(),
            };
        }
        Err(e) => {
            return Loaded {
                settings: Settings::default(),
                warnings: vec![Warning::new(
                    "",
                    format!("設定ファイルを読めません({e})。すべて既定値にしました"),
                )],
            };
        }
    };
    // BOM が付いていても読む
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    match serde_json::from_str::<Value>(text) {
        Ok(value) => Settings::from_value(&value),
        Err(e) => Loaded {
            settings: Settings::default(),
            warnings: vec![Warning::new(
                "",
                format!("設定ファイルが JSON として読めません({e})。すべて既定値にしました"),
            )],
        },
    }
}

/// 保存できなかった理由。
#[derive(Debug)]
pub enum SaveError {
    /// ファイルの `version` が、この版より新しい(上書きすると、新しい版のキーが消えるので、保存しない)
    NewerVersion(u64),
    Io(std::io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::NewerVersion(v) => write!(
                f,
                "設定ファイルの version {v} は、この版({VERSION})より新しいので、上書きしません"
            ),
            SaveError::Io(e) => write!(f, "設定ファイルを書けません: {e}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<std::io::Error> for SaveError {
    fn from(e: std::io::Error) -> SaveError {
        SaveError::Io(e)
    }
}

/// 保存する。
///
/// - 既存のファイルの JSON を値のまま読み、知っているキーだけを書き換える(知らないキーを残す)
/// - 既存のファイルが JSON として読めないときは、`settings.json.bak` に退避してから、新しく書く
/// - 同じフォルダの一時ファイル(`settings.json.tmp`)に書いてから、置き換える(サーバーに、途中の状態を読ませない)
///
/// 書いたあとは、サーバーに `ReloadSettings` を送ること(`docs/settings.md`)。
pub fn save(path: &Path, settings: &Settings) -> Result<(), SaveError> {
    let mut raw = match std::fs::read_to_string(path) {
        Ok(text) => {
            let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
            match serde_json::from_str::<Value>(body) {
                Ok(value) => value,
                Err(_) => {
                    // 壊れているので、上書きする前に退避する
                    let mut backup = path.as_os_str().to_owned();
                    backup.push(".bak");
                    std::fs::copy(path, PathBuf::from(backup))?;
                    Value::Object(Map::new())
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Object(Map::new()),
        Err(e) => return Err(e.into()),
    };
    if let Some(version) = raw.get("version").and_then(Value::as_u64) {
        if version > VERSION {
            return Err(SaveError::NewerVersion(version));
        }
    }
    settings.apply_to(&mut raw);

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut text = serde_json::to_string_pretty(&raw).expect("JSON にできる");
    text.push('\n');
    std::fs::write(&tmp, text)?;
    // Windows では、`rename` は、あるファイルを置き換える
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kinamoci-ipc-settings-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn load_json(text: &str) -> Loaded {
        Settings::from_value(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn empty_object_and_missing_file_give_defaults_without_warnings() {
        let loaded = load_json("{}");
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warnings.is_empty());
        let dir = temp_dir("missing");
        let loaded = load(&dir.join("none.json"));
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warnings.is_empty());
    }

    #[test]
    fn defaults_match_the_design() {
        let d = Settings::default().appearance;
        assert_eq!(d.theme, Theme::Light);
        assert_eq!(d.accent, "#8A3B3B");
        assert!(d.smooth_motion);
        let c = d.candidate_window;
        assert_eq!((c.corner_radius, c.font_size, c.page_size), (8, 17, 9));
        assert!(c.frosted_glass && !c.show_reading);
    }

    #[test]
    fn full_document_round_trips() {
        let mut s = Settings::default();
        s.appearance.theme = Theme::Dark;
        s.appearance.accent = "#5E7A3E".into();
        s.appearance.candidate_window.corner_radius = 12;
        s.appearance.candidate_window.page_size = 5;
        let loaded = Settings::from_value(&s.to_value());
        assert_eq!(loaded.settings, s);
        assert!(loaded.warnings.is_empty());
    }

    #[test]
    fn missing_keys_use_defaults_and_unknown_keys_are_ignored() {
        let loaded = load_json(
            r##"{"format":"kinamoci-settings","version":1,"appearance":{"accent":"#2f4f7a","future":123},"something_new":{}}"##,
        );
        assert!(loaded.warnings.is_empty());
        // 小文字の色は、大文字にそろえる
        assert_eq!(loaded.settings.appearance.accent, "#2F4F7A");
        assert_eq!(
            loaded.settings.appearance.candidate_window,
            CandidateWindow::default()
        );
    }

    #[test]
    fn invalid_values_fall_back_one_item_at_a_time() {
        let loaded = load_json(
            r##"{"format":"kinamoci-settings","version":1,"appearance":{
                "theme":"blue","accent":"red","smooth_motion":"yes",
                "candidate_window":{"corner_radius":99,"font_size":17.5,"page_size":7,"frosted_glass":false,"show_reading":true}}}"##,
        );
        let a = &loaded.settings.appearance;
        // 正しい項目は使う
        assert!(a.candidate_window.show_reading && !a.candidate_window.frosted_glass);
        // 正しくない項目は、既定値
        assert_eq!(a.theme, Theme::Light);
        assert_eq!(a.accent, DEFAULT_ACCENT);
        assert!(a.smooth_motion);
        assert_eq!(a.candidate_window.corner_radius, 8);
        assert_eq!(a.candidate_window.font_size, 17);
        assert_eq!(a.candidate_window.page_size, 9);
        let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "appearance.theme",
                "appearance.accent",
                "appearance.smooth_motion",
                "appearance.candidate_window.corner_radius",
                "appearance.candidate_window.font_size",
                "appearance.candidate_window.page_size",
            ]
        );
    }

    #[test]
    fn range_edges_are_accepted() {
        let loaded = load_json(
            r##"{"format":"kinamoci-settings","version":1,"appearance":{"candidate_window":{"corner_radius":0,"font_size":22}}}"##,
        );
        assert!(loaded.warnings.is_empty());
        assert_eq!(loaded.settings.appearance.candidate_window.corner_radius, 0);
        assert_eq!(loaded.settings.appearance.candidate_window.font_size, 22);
        let loaded = load_json(
            r##"{"format":"kinamoci-settings","version":1,"appearance":{"candidate_window":{"corner_radius":17,"font_size":11}}}"##,
        );
        assert_eq!(loaded.warnings.len(), 2);
    }

    #[test]
    fn wrong_format_or_newer_version_or_non_object_loads_nothing() {
        for (text, key) in [
            (
                r#"{"format":"other","version":1,"appearance":{"theme":"dark"}}"#,
                "format",
            ),
            (r#"{"version":1,"appearance":{"theme":"dark"}}"#, "format"),
            (
                r#"{"format":"kinamoci-settings","version":2,"appearance":{"theme":"dark"}}"#,
                "version",
            ),
            (
                r#"{"format":"kinamoci-settings","appearance":{"theme":"dark"}}"#,
                "version",
            ),
            (r#"[1,2,3]"#, ""),
        ] {
            let loaded = load_json(text);
            assert_eq!(loaded.settings, Settings::default(), "{text}");
            assert_eq!(loaded.warnings.len(), 1, "{text}");
            assert_eq!(loaded.warnings[0].key, key, "{text}");
        }
    }

    #[test]
    fn broken_json_file_gives_defaults_with_a_warning() {
        let dir = temp_dir("broken");
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.settings, Settings::default());
        assert_eq!(loaded.warnings.len(), 1);
    }

    #[test]
    fn utf8_bom_is_accepted() {
        let dir = temp_dir("bom");
        let path = dir.join("settings.json");
        std::fs::write(&path, "\u{feff}{\"format\":\"kinamoci-settings\",\"version\":1,\"appearance\":{\"theme\":\"dark\"}}").unwrap();
        assert_eq!(load(&path).settings.appearance.theme, Theme::Dark);
    }

    #[test]
    fn save_keeps_unknown_keys() {
        let dir = temp_dir("keep");
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"format":"kinamoci-settings","version":1,"future_section":{"a":1},"appearance":{"theme":"dark","future_key":true,"candidate_window":{"extra":"x"}}}"#,
        )
        .unwrap();
        let mut s = load(&path).settings;
        s.appearance.accent = "#4A4440".into();
        save(&path, &s).unwrap();

        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["future_section"]["a"], 1);
        assert_eq!(raw["appearance"]["future_key"], true);
        assert_eq!(raw["appearance"]["candidate_window"]["extra"], "x");
        assert_eq!(raw["appearance"]["accent"], "#4A4440");
        assert_eq!(raw["appearance"]["theme"], "dark");
        // 一時ファイルは残らない
        assert!(!dir.join("settings.json.tmp").exists());
        assert_eq!(load(&path).settings.appearance.accent, "#4A4440");
    }

    #[test]
    fn save_creates_the_folder_and_file() {
        let dir = temp_dir("create");
        let path = dir.join("nested").join("settings.json");
        save(&path, &Settings::default()).unwrap();
        assert_eq!(
            load(&path),
            Loaded {
                settings: Settings::default(),
                warnings: Vec::new()
            }
        );
    }

    #[test]
    fn save_backs_up_a_broken_file_and_refuses_newer_versions() {
        let dir = temp_dir("backup");
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ broken").unwrap();
        save(&path, &Settings::default()).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("settings.json.bak")).unwrap(),
            "{ broken"
        );
        assert!(load(&path).warnings.is_empty());

        std::fs::write(&path, r#"{"format":"kinamoci-settings","version":9,"x":1}"#).unwrap();
        let err = save(&path, &Settings::default()).unwrap_err();
        assert!(matches!(err, SaveError::NewerVersion(9)));
        // 上書きしていない
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"x\":1"));
    }
}

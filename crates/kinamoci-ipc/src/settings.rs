//! 設定ファイル(`settings.json`)の型・既定値・読み込み・保存。形と決まりは `docs/dev/settings.md`。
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
    /// 半透明(候補の窓の背景を透かす。ぼかしは付けない)。Windows の「透明効果」がオフなら、透けない窓になる
    pub frosted_glass: bool,
    /// 候補の横に読みを出す
    pub show_reading: bool,
}

impl Default for CandidateWindow {
    fn default() -> CandidateWindow {
        CandidateWindow {
            corner_radius: 16,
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
    /// なめらかな動き(候補の窓を出すときと、選択を移すとき)
    pub smooth_motion: bool,
    /// 入力モードを切り替えたとき、カーソルのそばに「あ」「A」を少しの間だけ出す。既定はオン
    pub mode_popup: bool,
    pub candidate_window: CandidateWindow,
}

impl Default for Appearance {
    fn default() -> Appearance {
        Appearance {
            theme: Theme::Light,
            accent: DEFAULT_ACCENT.to_string(),
            smooth_motion: true,
            mode_popup: true,
            candidate_window: CandidateWindow::default(),
        }
    }
}

/// アプリを開いたときの、最初の入力モード。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InitialMode {
    /// 直接入力(IME は何もしない)
    Direct,
    /// ひらがな入力
    #[default]
    Hiragana,
}

/// アプリごとの最初の入力モードの 1 行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppModeRule {
    /// アプリの名前(`exe:code` のような「種類:値」)。どれかに合えば、この行を使う
    #[serde(rename = "match")]
    pub matches: Vec<String>,
    pub initial: InitialMode,
}

/// ライブ変換中の Space で、最初に選ぶ文節。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceClause {
    /// 末尾の文節
    #[default]
    Last,
    /// 最初の文節
    First,
}

/// 入力していないときの Space の幅。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceWidth {
    /// 入力モードに従う(ひらがなは全角、直接入力は半角。Shift+Space で逆)
    #[default]
    Follow,
    /// いつも半角
    Half,
}

/// 句読点の形。設定ファイルには、句読点そのものを書く。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Punctuation {
    #[default]
    #[serde(rename = "、。")]
    TenMaru,
    #[serde(rename = "，．")]
    CommaPeriod,
    #[serde(rename = "、．")]
    TenPeriod,
    #[serde(rename = "，。")]
    CommaMaru,
}

/// 変換。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversion {
    /// ライブ変換(打っている途中の読みを、変換して見せる)。既定はオン
    pub live: bool,
    pub live_space: SpaceClause,
    /// 入力していないときの Space の幅
    pub space_width: SpaceWidth,
    /// 句読点の形
    pub punctuation: Punctuation,
    /// 予測変換(入力中に、変換候補と、読みの続きの予測を出す)。既定はオン
    pub prediction: bool,
    /// 打ち間違いを直して変換する(隣のキー・抜け・余計な 1 文字・入れ替えを直した読みも試す)。既定はオン
    pub typo_absorption: bool,
    /// 日本語と英語の自動の見分け(ローマ字のまま打った英単語を、英語のまま残す)。既定はオン
    pub english_detect: bool,
    /// 送る前の誤変換の知らせ(手が止まったら、間違っていそうな文節の下線を変える)。既定はオン
    pub review_notice: bool,
    /// 手が止まってから、知らせるまでの時間(ミリ秒)。200〜5000。既定は 800
    pub review_delay_ms: u16,
    /// 知らせる境目(1 位と、近い候補の点の差がこれより小さい文節に印を付ける)。0〜5000。既定は 800。
    /// 設定画面には出さない(設定ファイルにだけ書ける、裏の値)
    pub review_margin: u16,
    /// 少し遅れて zenz の補正を出す(モデルのファイルがあり、CPU が合うときだけ動く)。既定はオン
    pub zenz: bool,
    /// ライブ変換の途中で手が止まったときも、zenz の補正を出す(`zenz` がオンのときだけ効く)。既定はオン
    pub zenz_live: bool,
}

impl Default for Conversion {
    fn default() -> Conversion {
        Conversion {
            live: true,
            live_space: SpaceClause::default(),
            space_width: SpaceWidth::default(),
            punctuation: Punctuation::default(),
            prediction: true,
            typo_absorption: true,
            english_detect: true,
            review_notice: true,
            review_delay_ms: 800,
            review_margin: 800,
            zenz: true,
            zenz_live: true,
        }
    }
}

/// 割り当てを変えられるキーで、入力モードをどうするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyAssign {
    /// 日本語(ひらがな)にする
    ImeOn,
    /// 英語(直接入力)にする
    ImeOff,
    /// 切り替える
    Toggle,
    /// アプリに渡す
    None,
}

impl KeyAssign {
    /// 設定ファイルに書く値。
    pub fn as_str(self) -> &'static str {
        match self {
            KeyAssign::ImeOn => "ime_on",
            KeyAssign::ImeOff => "ime_off",
            KeyAssign::Toggle => "toggle",
            KeyAssign::None => "none",
        }
    }
}

/// キーの割り当て。変換・無変換は、入力中でないときの動き(入力中の動きは、決まっている)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    pub henkan: KeyAssign,
    pub muhenkan: KeyAssign,
    pub ctrl_space: KeyAssign,
}

impl Default for Keys {
    fn default() -> Keys {
        Keys {
            henkan: KeyAssign::ImeOn,
            muhenkan: KeyAssign::ImeOff,
            ctrl_space: KeyAssign::None,
        }
    }
}

/// 辞書パックごとの、使うかどうか。項目の名前は、パックの ID(META の `name`)と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Packs {
    /// Sudachi の名詞。既定はオン
    pub sudachi: bool,
    /// ふつうの言葉のパック(JMdict から選んだ語)。既定はオン
    pub jmdict: bool,
    /// 地名(郵便番号データ)。既定はオン
    pub zipcode: bool,
    /// 固有名詞パック(Wikipedia の人名・地名・作品名など)。既定はオン
    pub names: bool,
    /// 文学パック(青空文庫のルビから作った、小説の古い表記の辞書)。既定はオフ
    pub literature: bool,
    /// オタクパック(アニメ・ゲーム・ネットの言葉。手で書いた語だけ)。既定はオン
    pub otaku: bool,
    /// 法律のパック(法令用語の辞書と JMdict から選んだ語)。既定はオフ
    pub law: bool,
    /// IT のパック(JMdict の IT の印の語)。既定はオフ
    pub it: bool,
}

impl Default for Packs {
    fn default() -> Packs {
        Packs {
            sudachi: true,
            jmdict: true,
            zipcode: true,
            names: true,
            literature: false,
            otaku: true,
            law: false,
            it: false,
        }
    }
}

impl Packs {
    /// オンオフできるパックの ID(画面に出す順)。
    pub const IDS: [&'static str; 8] = [
        "sudachi",
        "jmdict",
        "zipcode",
        "names",
        "literature",
        "otaku",
        "law",
        "it",
    ];

    /// パック `id` を使うか。オンオフできないパックなら `None`。
    pub fn get(mut self, id: &str) -> Option<bool> {
        self.slot(id).copied()
    }

    /// パック `id` の値を入れる場所。オンオフできないパックなら `None`。
    pub fn slot(&mut self, id: &str) -> Option<&mut bool> {
        match id {
            "sudachi" => Some(&mut self.sudachi),
            "jmdict" => Some(&mut self.jmdict),
            "zipcode" => Some(&mut self.zipcode),
            "names" => Some(&mut self.names),
            "literature" => Some(&mut self.literature),
            "otaku" => Some(&mut self.otaku),
            "law" => Some(&mut self.law),
            "it" => Some(&mut self.it),
            _ => None,
        }
    }
}

/// 学習(選んだ候補を覚えて、次から上に出す)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learning {
    /// 学習する。既定はオン(書かなければオン、false でオフ)
    pub enabled: bool,
}

impl Default for Learning {
    fn default() -> Learning {
        Learning { enabled: true }
    }
}

/// 打ち間違いの記録(テストセットを作る材料。この PC の中にだけ残る。既定はオフ)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypoRecord {
    pub enabled: bool,
}

/// 音声入力を呼び出すキー。設定ファイルには `"ctrl+alt+h"` のような文字列で書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum VoiceKey {
    /// Ctrl+変換
    CtrlHenkan,
    /// Ctrl+無変換
    CtrlMuhenkan,
    /// Ctrl+Space(`keys.ctrl_space` より先)
    CtrlSpace,
    /// Ctrl+Shift か Ctrl+Alt と、文字・数字・F1〜F12
    Combo(KeyCombo),
    /// キーでは呼び出さない(タスクバーの右クリックだけ)
    None,
}

impl Default for VoiceKey {
    fn default() -> VoiceKey {
        VoiceKey::Combo(KeyCombo {
            alt: true,
            vk: b'H',
        })
    }
}

impl From<VoiceKey> for String {
    fn from(key: VoiceKey) -> String {
        match key {
            VoiceKey::CtrlHenkan => "ctrl_henkan".into(),
            VoiceKey::CtrlMuhenkan => "ctrl_muhenkan".into(),
            VoiceKey::CtrlSpace => "ctrl_space".into(),
            VoiceKey::Combo(combo) => combo.to_string().to_ascii_lowercase(),
            VoiceKey::None => "none".into(),
        }
    }
}

impl TryFrom<String> for VoiceKey {
    type Error = &'static str;

    fn try_from(text: String) -> Result<VoiceKey, &'static str> {
        Ok(match text.as_str() {
            "ctrl_henkan" => VoiceKey::CtrlHenkan,
            "ctrl_muhenkan" => VoiceKey::CtrlMuhenkan,
            "ctrl_space" => VoiceKey::CtrlSpace,
            "none" => VoiceKey::None,
            _ => text
                .strip_prefix("ctrl+shift+")
                .map(|key| (false, key))
                .or_else(|| text.strip_prefix("ctrl+alt+").map(|key| (true, key)))
                .and_then(|(alt, key)| KeyCombo::new(alt, key))
                .map(VoiceKey::Combo)
                .ok_or("使えないキー")?,
        })
    }
}

/// 画面に出す名前。
impl std::fmt::Display for VoiceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VoiceKey::CtrlHenkan => f.write_str("Ctrl+変換"),
            VoiceKey::CtrlMuhenkan => f.write_str("Ctrl+無変換"),
            VoiceKey::CtrlSpace => f.write_str("Ctrl+Space"),
            VoiceKey::Combo(combo) => combo.fmt(f),
            VoiceKey::None => f.write_str("なし"),
        }
    }
}

/// Ctrl+Shift か Ctrl+Alt と、文字・数字・F1〜F12 の組み合わせ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    /// Ctrl+Alt。`false` なら Ctrl+Shift
    alt: bool,
    /// Windows の仮想キー番号
    vk: u8,
}

/// F1 の仮想キー番号。
const VK_F1: u8 = 0x70;

impl KeyCombo {
    /// `key` は `h`・`7`・`f5` のような名前(大文字でも同じ)。使えないキーなら `None`。
    pub fn new(alt: bool, key: &str) -> Option<KeyCombo> {
        let vk = match *key.as_bytes() {
            [c] if c.is_ascii_alphanumeric() => c.to_ascii_uppercase(),
            [b'f' | b'F', b'1'..=b'9', ..] => {
                let number: u8 = key[1..].parse().ok()?;
                (number <= 12).then(|| VK_F1 + number - 1)?
            }
            _ => return None,
        };
        Some(KeyCombo { alt, vk })
    }

    /// 組み合わせに使えるキーの番号か(文字・数字・F1〜F12)。
    pub fn allows(vk: u8) -> bool {
        vk.is_ascii_digit() || vk.is_ascii_uppercase() || (VK_F1..VK_F1 + 12).contains(&vk)
    }

    /// Ctrl+Alt の組み合わせなら、一緒に押すキーの番号。
    pub fn ctrl_alt_vk(self) -> Option<u8> {
        self.alt.then_some(self.vk)
    }

    /// 押されたキーと同じか。Ctrl は、押されているものとする。
    pub fn matches(self, alt: bool, shift: bool, vk: u8) -> bool {
        self.vk == vk && self.alt == alt && self.alt != shift
    }
}

impl std::fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.alt { "Ctrl+Alt+" } else { "Ctrl+Shift+" })?;
        // F1〜F12 の番号は、小文字の英字(p〜z など)と重なるので、先に見る
        if self.vk >= VK_F1 {
            write!(f, "F{}", self.vk - VK_F1 + 1)
        } else {
            write!(f, "{}", char::from(self.vk))
        }
    }
}

/// 音声入力(実験的。モデルのファイルがあるときだけ動く)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voice {
    /// 既定はオフ
    pub enabled: bool,
    pub key: VoiceKey,
    /// 「えー」や言い直しを省く。既定はオン
    pub clean: bool,
    /// マイクの id。`None` なら、Windows の既定
    pub mic: Option<String>,
}

impl Default for Voice {
    fn default() -> Voice {
        Voice {
            enabled: false,
            key: VoiceKey::default(),
            clean: true,
            mic: None,
        }
    }
}

/// 設定(version 1)。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub appearance: Appearance,
    pub conversion: Conversion,
    pub keys: Keys,
    pub learning: Learning,
    pub typo_record: TypoRecord,
    pub voice: Voice,
    /// 辞書パック
    pub packs: Packs,
    /// 利用者の、アプリごとの最初の入力モード。組み込みの一覧より先に見る
    pub app_modes: Vec<AppModeRule>,
    /// どの一覧にも合わないアプリの、最初の入力モード
    pub default_initial_mode: InitialMode,
}

/// 読み込んだ結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub settings: Settings,
    pub warnings: Vec<Warning>,
}

/// 設定ファイルを置くディレクトリ(Windows: `%APPDATA%\KinaMoci`、macOS: `~/Library/Application Support/KinaMoci`、Linux: `$XDG_CONFIG_HOME/kinamoci`)。
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("KinaMoci"))
    }
    #[cfg(target_os = "macos")]
    {
        macos_dir(
            "XDG_CONFIG_HOME",
            &["Library", "Application Support", "KinaMoci"],
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        xdg_dir("XDG_CONFIG_HOME", ".config")
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

/// 学習・記録などのデータを置くディレクトリ(Windows: `%LOCALAPPDATA%\KinaMoci`、macOS: `~/Library/Application Support/KinaMoci`、Linux: `$XDG_DATA_HOME/kinamoci`)。
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("KinaMoci"))
    }
    #[cfg(target_os = "macos")]
    {
        macos_dir(
            "XDG_DATA_HOME",
            &["Library", "Application Support", "KinaMoci"],
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        xdg_dir("XDG_DATA_HOME", ".local/share")
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

/// 音声入力のモデルの置き場所。設定画面が置き、サーバーが読む。
pub fn voice_model_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("voice-model"))
}

/// あとから入れた辞書パックの置き場所(`<ID>/<版>/<ID>.kmdic`)。設定画面が置き、サーバーが読む。
pub fn packs_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("packs"))
}

/// ログなどの状態ファイルを置くディレクトリ(Windows: `%LOCALAPPDATA%\KinaMoci`、macOS: `~/Library/Logs/KinaMoci`、Linux: `$XDG_STATE_HOME/kinamoci`)。
pub fn state_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("KinaMoci"))
    }
    #[cfg(target_os = "macos")]
    {
        macos_dir("XDG_STATE_HOME", &["Library", "Logs", "KinaMoci"])
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        xdg_dir("XDG_STATE_HOME", ".local/state")
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

/// 辞書などの、インストール先のデータのフォルダ(サーバーと設定画面は、同じフォルダにある)。
pub fn installed_data_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    #[cfg(not(unix))]
    let candidates = [exe_dir.join("..").join("data"), exe_dir.join("data")];
    #[cfg(unix)]
    let candidates = {
        let mut dirs = vec![
            exe_dir.join("..").join("data"),
            exe_dir.join("data"),
            exe_dir
                .join("..")
                .join("share")
                .join("kinamoci")
                .join("data"),
        ];
        #[cfg(target_os = "macos")]
        {
            dirs.insert(0, exe_dir.join("..").join("Resources").join("data"));
        }
        if let Some(user_data) = data_dir() {
            dirs.push(user_data.join("data"));
        }
        dirs.push(PathBuf::from("/usr/local/share/kinamoci/data"));
        dirs.push(PathBuf::from("/usr/share/kinamoci/data"));
        dirs
    };
    for dir in &candidates {
        if dir.is_dir() {
            return dir.clone();
        }
    }
    exe_dir.join("data")
}

/// zenz の補正のモデルのファイル名。隣に、META(`zenz.gguf.meta.json`)が要る。
pub const ZENZ_MODEL_FILE: &str = "zenz.gguf";

/// zenz の補正のプログラムが前提にしている命令(AVX2 など)が、この CPU にあるか。ないまま動かすと、落ちる。
pub fn zenz_cpu_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
            && std::arch::is_x86_feature_detected!("f16c")
            && std::arch::is_x86_feature_detected!("bmi2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

/// zenz の補正のモデルを、設定画面がダウンロードして置く場所。サーバーは、インストール先([`installed_data_dir`])にないときに読む。
pub fn zenz_model_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("zenz-model"))
}

#[cfg(target_os = "macos")]
fn macos_dir(xdg_env_key: &str, fallback_components: &[&str]) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(xdg_env_key).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join("kinamoci"));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| {
            let mut path = PathBuf::from(home);
            for comp in fallback_components {
                path.push(comp);
            }
            path
        })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn xdg_dir(env_key: &str, fallback_under_home: &str) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(env_key).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join("kinamoci"));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(fallback_under_home)
                .join("kinamoci")
        })
}

/// 設定ファイルの標準の場所(Windows: `%APPDATA%\KinaMoci\settings.json`、macOS: `~/Library/Application Support/KinaMoci/settings.json`、Linux: `$XDG_CONFIG_HOME/kinamoci/settings.json`)。
pub fn default_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("settings.json"))
}

fn is_accent(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// `root` の、`path` のキーの値(途中がなければ `None`)。
fn lookup<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(root, |value, key| value.get(*key))
}

impl Settings {
    /// JSON の値から読む。決まりは、このファイルの先頭と `docs/dev/settings.md`。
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
        let int16 = |key: &str,
                     path: &[&str],
                     min: i64,
                     max: i64,
                     out: &mut u16,
                     warnings: &mut Vec<Warning>| {
            let Some(value) = lookup(root, path) else {
                return;
            };
            match value.as_i64() {
                Some(n) if (min..=max).contains(&n) => *out = n as u16,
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
        flag(
            "appearance.mode_popup",
            &["appearance", "mode_popup"],
            &mut a.mode_popup,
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

        flag(
            "conversion.live",
            &["conversion", "live"],
            &mut settings.conversion.live,
            &mut warnings,
        );
        flag(
            "conversion.prediction",
            &["conversion", "prediction"],
            &mut settings.conversion.prediction,
            &mut warnings,
        );
        flag(
            "conversion.typo_absorption",
            &["conversion", "typo_absorption"],
            &mut settings.conversion.typo_absorption,
            &mut warnings,
        );
        flag(
            "conversion.english_detect",
            &["conversion", "english_detect"],
            &mut settings.conversion.english_detect,
            &mut warnings,
        );
        for id in Packs::IDS {
            let value = settings.packs.slot(id).expect("IDS にある");
            flag(&format!("packs.{id}"), &["packs", id], value, &mut warnings);
        }
        flag(
            "conversion.review_notice",
            &["conversion", "review_notice"],
            &mut settings.conversion.review_notice,
            &mut warnings,
        );
        flag(
            "conversion.zenz",
            &["conversion", "zenz"],
            &mut settings.conversion.zenz,
            &mut warnings,
        );
        flag(
            "conversion.zenz_live",
            &["conversion", "zenz_live"],
            &mut settings.conversion.zenz_live,
            &mut warnings,
        );
        int16(
            "conversion.review_delay_ms",
            &["conversion", "review_delay_ms"],
            200,
            5000,
            &mut settings.conversion.review_delay_ms,
            &mut warnings,
        );
        int16(
            "conversion.review_margin",
            &["conversion", "review_margin"],
            0,
            5000,
            &mut settings.conversion.review_margin,
            &mut warnings,
        );
        if let Some(value) = lookup(root, &["conversion", "space_width"]) {
            match SpaceWidth::deserialize(value) {
                Ok(width) => settings.conversion.space_width = width,
                Err(_) => warnings.push(Warning::new(
                    "conversion.space_width",
                    "\"follow\"・\"half\" のどちらでもありません。既定値(\"follow\")にしました",
                )),
            }
        }
        if let Some(value) = lookup(root, &["conversion", "punctuation"]) {
            match Punctuation::deserialize(value) {
                Ok(punctuation) => settings.conversion.punctuation = punctuation,
                Err(_) => warnings.push(Warning::new(
                    "conversion.punctuation",
                    "「、。」「，．」「、．」「，。」のどれでもありません。既定値(「、。」)にしました",
                )),
            }
        }
        flag(
            "typo_record.enabled",
            &["typo_record", "enabled"],
            &mut settings.typo_record.enabled,
            &mut warnings,
        );
        flag(
            "learning.enabled",
            &["learning", "enabled"],
            &mut settings.learning.enabled,
            &mut warnings,
        );
        flag(
            "voice.enabled",
            &["voice", "enabled"],
            &mut settings.voice.enabled,
            &mut warnings,
        );
        flag(
            "voice.clean",
            &["voice", "clean"],
            &mut settings.voice.clean,
            &mut warnings,
        );
        if let Some(value) = lookup(root, &["voice", "key"]) {
            match VoiceKey::deserialize(value) {
                Ok(key) => settings.voice.key = key,
                Err(_) => warnings.push(Warning::new(
                    "voice.key",
                    "使えないキーです。既定値(\"ctrl+alt+h\")にしました",
                )),
            }
        }
        if let Some(value) = lookup(root, &["voice", "mic"]) {
            match Option::<String>::deserialize(value) {
                Ok(mic) => settings.voice.mic = mic.filter(|m| !m.is_empty()),
                Err(_) => warnings.push(Warning::new(
                    "voice.mic",
                    "文字列ではありません。Windows の既定のマイクにしました",
                )),
            }
        }
        let keys = &mut settings.keys;
        for (name, out) in [
            ("henkan", &mut keys.henkan),
            ("muhenkan", &mut keys.muhenkan),
            ("ctrl_space", &mut keys.ctrl_space),
        ] {
            let Some(value) = lookup(root, &["keys", name]) else {
                continue;
            };
            match KeyAssign::deserialize(value) {
                Ok(assign) => *out = assign,
                Err(_) => warnings.push(Warning::new(
                    &format!("keys.{name}"),
                    format!(
                        "\"ime_on\"・\"ime_off\"・\"toggle\"・\"none\" のどれでもありません。既定値(\"{}\")にしました",
                        out.as_str()
                    ),
                )),
            }
        }
        if let Some(value) = lookup(root, &["conversion", "live_space"]) {
            match SpaceClause::deserialize(value) {
                Ok(space) => settings.conversion.live_space = space,
                Err(_) => warnings.push(Warning::new(
                    "conversion.live_space",
                    "\"last\"・\"first\" のどちらでもありません。既定値(\"last\")にしました",
                )),
            }
        }

        if let Some(value) = root.get("default_initial_mode") {
            match InitialMode::deserialize(value) {
                Ok(mode) => settings.default_initial_mode = mode,
                Err(_) => warnings.push(Warning::new(
                    "default_initial_mode",
                    "\"direct\"・\"hiragana\" のどちらでもありません。既定値(\"hiragana\")にしました",
                )),
            }
        }
        if let Some(value) = root.get("app_modes") {
            match value.as_array() {
                Some(rows) => {
                    for (i, row) in rows.iter().enumerate() {
                        // 読めない行は、その行だけを捨てる
                        match AppModeRule::deserialize(row) {
                            Ok(rule) if rule.matches.iter().any(|m| !m.trim().is_empty()) => {
                                settings.app_modes.push(rule);
                            }
                            _ => warnings.push(Warning::new(
                                &format!("app_modes[{i}]"),
                                "`match`(アプリの名前の配列)と `initial`(\"direct\" か \"hiragana\")が読めません。この行を捨てました",
                            )),
                        }
                    }
                }
                None => warnings.push(Warning::new(
                    "app_modes",
                    "配列ではありません。空にしました",
                )),
            }
        }

        Loaded { settings, warnings }
    }

    /// `format`・`version` つきの、設定全体の JSON(`GetEffectiveSettings` の `settings` と、保存する形)。
    pub fn to_value(&self) -> Value {
        let mut value = json!({});
        self.apply_to(&mut value);
        value["learning"] = serde_json::to_value(self.learning).expect("JSON にできる");
        value["keys"] = serde_json::to_value(self.keys).expect("JSON にできる");
        value["voice"] = serde_json::to_value(&self.voice).expect("JSON にできる");
        value["default_initial_mode"] =
            serde_json::to_value(self.default_initial_mode).expect("文字列");
        value["app_modes"] = serde_json::to_value(&self.app_modes).expect("JSON にできる");
        value
    }

    /// `raw` の、知っているキーだけを書き換える(知らないキーは、そのまま残す)。
    ///
    /// `app_modes`・`keys`・`learning`・`voice`・`default_initial_mode` は、**書き換えない**(設定画面に編集の項目がないか、そのページが別に書く。
    /// 書き戻すと、読めなかった行や、新しい版が足した項目を、消してしまうため)。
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
        appearance.insert("mode_popup".into(), json!(a.mode_popup));
        let window = child_object(appearance, "candidate_window");
        let c = &a.candidate_window;
        window.insert("corner_radius".into(), json!(c.corner_radius));
        window.insert("font_size".into(), json!(c.font_size));
        window.insert("page_size".into(), json!(c.page_size));
        window.insert("frosted_glass".into(), json!(c.frosted_glass));
        window.insert("show_reading".into(), json!(c.show_reading));
        let conversion = child_object(root, "conversion");
        conversion.insert("live".into(), json!(self.conversion.live));
        conversion.insert("prediction".into(), json!(self.conversion.prediction));
        conversion.insert(
            "typo_absorption".into(),
            json!(self.conversion.typo_absorption),
        );
        conversion.insert(
            "english_detect".into(),
            json!(self.conversion.english_detect),
        );
        // 裏の値(`review_margin`)は設定画面が扱わず、`zenz`・`zenz_live` はその欄が別に書くので、ここでは書かない(ファイルに書いた値が残る)
        conversion.insert("review_notice".into(), json!(self.conversion.review_notice));
        conversion.insert(
            "review_delay_ms".into(),
            json!(self.conversion.review_delay_ms),
        );
        conversion.insert(
            "live_space".into(),
            serde_json::to_value(self.conversion.live_space).expect("文字列"),
        );
        child_object(root, "typo_record").insert("enabled".into(), json!(self.typo_record.enabled));
        let packs = child_object(root, "packs");
        for id in Packs::IDS {
            packs.insert(id.into(), json!(self.packs.get(id)));
        }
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
/// 書いたあとは、サーバーに `ReloadSettings` を送ること(`docs/dev/settings.md`)。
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
    if let Some(version) = raw.get("version").and_then(Value::as_u64)
        && version > VERSION
    {
        return Err(SaveError::NewerVersion(version));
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
        assert_eq!((c.corner_radius, c.font_size, c.page_size), (16, 17, 9));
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
        assert_eq!(a.candidate_window.corner_radius, 16);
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

    #[test]
    fn app_modes_are_read_and_bad_rows_are_dropped_one_by_one() {
        let loaded = Settings::from_value(&json!({
            "format": FORMAT, "version": 1,
            "default_initial_mode": "direct",
            "app_modes": [
                {"match": ["exe:code"], "initial": "hiragana"},
                {"match": ["exe:x"], "initial": "katakana"},
                {"match": [], "initial": "direct"},
                {"match": ["exe:notepad", "bundle:com.apple.textedit"], "initial": "direct"}
            ]
        }));
        assert_eq!(loaded.settings.default_initial_mode, InitialMode::Direct);
        let first: Vec<&str> = loaded
            .settings
            .app_modes
            .iter()
            .map(|r| r.matches[0].as_str())
            .collect();
        assert_eq!(first, ["exe:code", "exe:notepad"]);
        let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys, ["app_modes[1]", "app_modes[2]"]);
    }

    #[test]
    fn saving_does_not_touch_app_modes() {
        // 読めない行も、そのまま残る
        let rows = json!([{"match": ["exe:x"], "initial": "katakana", "note": "future"}]);
        let mut raw = json!({"format": FORMAT, "version": 1, "app_modes": rows.clone()});
        let loaded = Settings::from_value(&raw);
        loaded.settings.apply_to(&mut raw);
        assert_eq!(raw["app_modes"], rows);
        assert!(raw.get("default_initial_mode").is_none());
    }

    #[test]
    fn reads_the_conversion_settings() {
        assert!(Settings::default().learning.enabled);
        let learning_off =
            load_json(r#"{"format":"kinamoci-settings","version":1,"learning":{"enabled":false}}"#);
        assert!(!learning_off.settings.learning.enabled);
        assert!(Settings::default().conversion.live);
        assert_eq!(Settings::default().conversion.live_space, SpaceClause::Last);
        assert_eq!(
            Settings::default().conversion.space_width,
            SpaceWidth::Follow
        );
        let half = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"space_width":"half"}}"#,
        );
        assert_eq!(half.settings.conversion.space_width, SpaceWidth::Half);
        let bad = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"space_width":"wide"}}"#,
        );
        assert_eq!(bad.settings.conversion.space_width, SpaceWidth::Follow);
        assert_eq!(bad.warnings[0].key, "conversion.space_width");
        assert_eq!(
            Settings::default().conversion.punctuation,
            Punctuation::TenMaru
        );
        let western = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"punctuation":"，．"}}"#,
        );
        assert_eq!(
            western.settings.conversion.punctuation,
            Punctuation::CommaPeriod
        );
        let bad = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"punctuation":",."}}"#,
        );
        assert_eq!(bad.settings.conversion.punctuation, Punctuation::TenMaru);
        assert_eq!(bad.warnings[0].key, "conversion.punctuation");
        assert!(Settings::default().conversion.prediction);
        let off = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"prediction":false}}"#,
        );
        assert!(!off.settings.conversion.prediction);
        assert!(Settings::default().conversion.typo_absorption);
        let off = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"typo_absorption":false}}"#,
        );
        assert!(!off.settings.conversion.typo_absorption);
        let bad = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"typo_absorption":"no"}}"#,
        );
        assert!(bad.settings.conversion.typo_absorption);
        assert_eq!(bad.warnings[0].key, "conversion.typo_absorption");

        assert!(Settings::default().conversion.english_detect);
        let off = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"english_detect":false}}"#,
        );
        assert!(!off.settings.conversion.english_detect);
        let bad = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"english_detect":0}}"#,
        );
        assert!(bad.settings.conversion.english_detect);
        assert_eq!(bad.warnings[0].key, "conversion.english_detect");

        let loaded = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":true,"live_space":"first"}}"#,
        );
        assert!(loaded.warnings.is_empty());
        assert!(loaded.settings.conversion.live);
        assert_eq!(loaded.settings.conversion.live_space, SpaceClause::First);
        assert_eq!(
            Settings::from_value(&loaded.settings.to_value()).settings,
            loaded.settings
        );

        let loaded = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":"yes","live_space":"middle"}}"#,
        );
        assert_eq!(loaded.settings.conversion, Conversion::default());
        let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys, ["conversion.live", "conversion.live_space"]);
    }

    #[test]
    fn typo_record_is_off_by_default_and_round_trips() {
        assert!(!Settings::default().typo_record.enabled);
        let on = load_json(
            r#"{"format":"kinamoci-settings","version":1,"typo_record":{"enabled":true}}"#,
        );
        assert!(on.settings.typo_record.enabled);
        assert_eq!(
            Settings::from_value(&on.settings.to_value()).settings,
            on.settings
        );
        let bad = load_json(
            r#"{"format":"kinamoci-settings","version":1,"typo_record":{"enabled":"yes"}}"#,
        );
        assert!(!bad.settings.typo_record.enabled);
        assert_eq!(bad.warnings[0].key, "typo_record.enabled");
        // 保存しても、ほかのキーは残る
        let mut raw = json!({ "typo_record": { "later": 1 } });
        let mut settings = Settings::default();
        settings.typo_record.enabled = true;
        settings.apply_to(&mut raw);
        assert_eq!(raw["typo_record"], json!({ "enabled": true, "later": 1 }));
    }

    #[test]
    fn review_notice_settings_are_read_checked_and_the_margin_is_kept_on_save() {
        let d = Settings::default().conversion;
        assert!(d.review_notice);
        assert_eq!((d.review_delay_ms, d.review_margin), (800, 800));
        let set = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"review_notice":false,"review_delay_ms":1500,"review_margin":500}}"#,
        );
        let c = set.settings.conversion;
        assert!(!c.review_notice);
        assert_eq!((c.review_delay_ms, c.review_margin), (1500, 500));
        assert!(set.warnings.is_empty());
        let bad = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"review_delay_ms":50,"review_margin":"x"}}"#,
        );
        assert_eq!(bad.settings.conversion.review_delay_ms, 800);
        assert_eq!(bad.settings.conversion.review_margin, 800);
        let keys: Vec<&str> = bad.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(
            keys,
            ["conversion.review_delay_ms", "conversion.review_margin"]
        );
        // 裏の値は、保存で書き換えない(ファイルに書いた値が残る)
        let mut raw = json!({ "conversion": { "review_margin": 500 } });
        Settings::default().apply_to(&mut raw);
        assert_eq!(raw["conversion"]["review_margin"], json!(500));
    }

    #[test]
    fn voice_is_off_by_default_and_kept_on_save() {
        let voice = Settings::default().voice;
        assert!(!voice.enabled && voice.clean && voice.mic.is_none());
        assert_eq!(voice.key.to_string(), "Ctrl+Alt+H");
        let mut raw = json!({"format": FORMAT, "version": 1, "voice":
            {"enabled": true, "key": "ctrl_space", "clean": false, "mic": "{0.0.1}.{x}", "note": "future"}});
        let loaded = Settings::from_value(&raw);
        assert!(loaded.warnings.is_empty());
        assert_eq!(
            loaded.settings.voice,
            Voice {
                enabled: true,
                key: VoiceKey::CtrlSpace,
                clean: false,
                mic: Some("{0.0.1}.{x}".into()),
            }
        );
        let before = raw["voice"].clone();
        loaded.settings.apply_to(&mut raw);
        assert_eq!(raw["voice"], before);
        // 読めない値は、その項目だけ既定に戻す
        let loaded = Settings::from_value(&json!({"format": FORMAT, "version": 1, "voice":
            {"enabled": true, "key": "f5", "mic": 3}}));
        assert_eq!(
            loaded.settings.voice,
            Voice {
                enabled: true,
                ..Voice::default()
            }
        );
        let keys: Vec<_> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys, ["voice.key", "voice.mic"]);
    }

    #[test]
    fn voice_keys_are_written_as_text() {
        for (text, shown) in [
            ("ctrl_henkan", "Ctrl+変換"),
            ("ctrl_muhenkan", "Ctrl+無変換"),
            ("ctrl_space", "Ctrl+Space"),
            ("none", "なし"),
            ("ctrl+alt+h", "Ctrl+Alt+H"),
            ("ctrl+shift+7", "Ctrl+Shift+7"),
            ("ctrl+shift+f", "Ctrl+Shift+F"),
            ("ctrl+alt+f12", "Ctrl+Alt+F12"),
        ] {
            let key = VoiceKey::try_from(text.to_string()).unwrap();
            assert_eq!(key.to_string(), shown);
            assert_eq!(String::from(key), text);
        }
        for text in [
            "",
            "h",
            "ctrl+h",
            "ctrl+alt+",
            "ctrl+alt+f13",
            "ctrl+alt+f0",
            "ctrl+alt+f1x",
            "ctrl+alt+あ",
            "ctrl+alt+enter",
            "ctrl+alt+shift+h",
        ] {
            assert!(VoiceKey::try_from(text.to_string()).is_err(), "{text}");
        }
        let combo = KeyCombo::new(true, "h").unwrap();
        assert!(combo.matches(true, false, b'H'));
        assert!(!combo.matches(true, true, b'H') && !combo.matches(false, true, b'H'));
        assert!(!combo.matches(true, false, b'J'));
        // F1(0x70)は、小文字の p と同じ番号
        assert!(KeyCombo::allows(0x70) && KeyCombo::allows(0x7B) && !KeyCombo::allows(0x7C));
        assert!(!KeyCombo::allows(b'a') && !KeyCombo::allows(0x0D));
    }

    #[test]
    fn zenz_is_on_by_default_and_kept_on_save() {
        let default = Settings::default().conversion;
        assert!(default.zenz && default.zenz_live);
        let mut raw = json!({
            "format": FORMAT, "version": 1, "conversion": {"zenz": false, "zenz_live": false}
        });
        let loaded = Settings::from_value(&raw);
        assert!(!loaded.settings.conversion.zenz && !loaded.settings.conversion.zenz_live);
        assert!(loaded.warnings.is_empty());
        Settings::default().apply_to(&mut raw);
        assert_eq!(raw["conversion"]["zenz"], json!(false));
        assert_eq!(raw["conversion"]["zenz_live"], json!(false));
    }

    #[test]
    fn saving_writes_the_conversion_settings_and_keeps_unknown_ones() {
        let mut raw = json!({ "conversion": { "live": false, "later": 1 } });
        let mut settings = Settings::default();
        settings.conversion.live = true;
        settings.conversion.live_space = SpaceClause::First;
        settings.conversion.prediction = true;
        settings.conversion.typo_absorption = false;
        settings.apply_to(&mut raw);
        assert_eq!(
            raw["conversion"],
            json!({
                "live": true,
                "live_space": "first",
                "prediction": true,
                "typo_absorption": false,
                "english_detect": true,
                "review_notice": true,
                "review_delay_ms": 800,
                "later": 1
            })
        );
    }

    #[test]
    fn packs_are_read_checked_and_kept_on_save() {
        // 1.0.0 までの設定ファイル(`packs` がない)は、そのまま読めて、文学パックだけがオフ
        let old = load_json(
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false,"english_detect":true}}"#,
        );
        assert!(old.warnings.is_empty());
        assert!(!old.settings.conversion.live);
        // 書いていないパックは既定値(文学だけがオフ)。自分でオフにした値は、下のとおり残る
        assert_eq!(old.settings.packs, Packs::default());
        assert_eq!(
            Packs::IDS.map(|id| old.settings.packs.get(id)),
            [
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(false),
                Some(true),
                Some(false),
                Some(false)
            ]
        );
        assert_eq!(old.settings.packs.get("mozc"), None);
        // 全部の項目が書いてある古いファイルでも、同じ
        let mut full = Settings::default().to_value();
        full.as_object_mut().unwrap().remove("packs");
        let full = Settings::from_value(&full);
        assert!(full.warnings.is_empty());
        assert_eq!(full.settings, Settings::default());
        let bad =
            load_json(r#"{"format":"kinamoci-settings","version":1,"packs":{"literature":"yes"}}"#);
        assert!(!bad.settings.packs.literature);
        assert_eq!(bad.warnings[0].key, "packs.literature");
        // 選んだ値は、保存しても変わらない。知らないパックの値も残す
        for chosen in [false, true] {
            let mut raw = json!({"format": FORMAT, "version": 1,
                "packs": {"sudachi": chosen, "jmdict": chosen, "zipcode": chosen, "names": chosen, "literature": chosen, "otaku": chosen, "law": chosen, "it": chosen, "later": false}});
            let before = raw["packs"].clone();
            let loaded = Settings::from_value(&raw);
            assert!(loaded.warnings.is_empty());
            assert!(
                Packs::IDS
                    .iter()
                    .all(|id| loaded.settings.packs.get(id) == Some(chosen))
            );
            loaded.settings.apply_to(&mut raw);
            assert_eq!(raw["packs"], before);
        }
    }

    #[test]
    fn key_bindings_are_read_checked_and_kept_on_save() {
        let mut raw = json!({"format": FORMAT, "version": 1, "keys": {
            "henkan": "toggle", "muhenkan": "katakana", "ctrl_space": "ime_off", "note": "future"
        }});
        let loaded = Settings::from_value(&raw);
        assert_eq!(loaded.settings.keys.henkan, KeyAssign::Toggle);
        // 知らない値は、その項目だけ既定値にする
        assert_eq!(loaded.settings.keys.muhenkan, KeyAssign::ImeOff);
        assert_eq!(loaded.settings.keys.ctrl_space, KeyAssign::ImeOff);
        assert_eq!(loaded.warnings.len(), 1);
        assert_eq!(loaded.warnings[0].key, "keys.muhenkan");
        // 設定画面に項目ができるまで、保存では書き換えない
        let before = raw["keys"].clone();
        loaded.settings.apply_to(&mut raw);
        assert_eq!(raw["keys"], before);
        // サーバーが返す全体の形には入り、読み直せる
        let again = Settings::from_value(&loaded.settings.to_value());
        assert_eq!(again.settings, loaded.settings);
        assert!(again.warnings.is_empty());
    }

    #[test]
    fn key_bindings_default_to_on_off_and_pass() {
        assert_eq!(
            serde_json::to_value(Keys::default()).unwrap(),
            json!({"henkan": "ime_on", "muhenkan": "ime_off", "ctrl_space": "none"})
        );
        for assign in [
            KeyAssign::ImeOn,
            KeyAssign::ImeOff,
            KeyAssign::Toggle,
            KeyAssign::None,
        ] {
            assert_eq!(serde_json::to_value(assign).unwrap(), assign.as_str());
        }
    }
}

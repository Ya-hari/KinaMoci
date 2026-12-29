//! IME 用パイプ(アプリの中の DLL ↔ サーバー)の型とクライアント。形と動きは `docs/dev/ime.md`。
//!
//! 通信の形(4 バイトの長さ + JSON、`{ id, method, params }`、`Hello`)は、管理用パイプと同じ。
//! キーは、Windows の仮想キーコードには依存しない形で送る(DLL が、この形に直す)。

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::{ClientError, Rpc};
use crate::protocol::{EngineState, ErrorBody, ErrorCode, PROTOCOL_VERSION, RequestMessage};
use crate::settings::{Appearance, Theme};

/// 1 つの接続に作れる Session の数の上限。
pub const MAX_SESSIONS: usize = 16;

/// 押されたキー。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Key {
    /// 文字が出るキー(キーボード配列と、Shift・CapsLock が反映された結果の 1 文字)
    Char {
        #[serde(rename = "char")]
        ch: char,
    },
    Space,
    Enter,
    Backspace,
    Delete,
    Escape,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// 入力モードの切り替え(半角/全角キー)
    ToggleMode,
    /// 変換キー。入力中は Space と同じ。入力中でなければ、設定 `keys.henkan` に従う
    Henkan,
    /// 無変換キー。入力中は、カタカナとひらがなの行き来。入力中でなければ、設定 `keys.muhenkan` に従う
    Muhenkan,
    /// F7。Ctrl+F7 は、ユーザー辞書への登録(変換中は、選んでいる候補を登録。入力中は、登録の窓を開く)。Ctrl なしは、`Other` と同じ
    #[serde(rename = "f7")]
    F7,
    /// 上のどれでもない、文字の出ないキー(ファンクションキーなど)
    Other,
    /// このクレートが知らないキー(新しい DLL が、古いサーバーに、新しいキーを送ったとき)。`Other` と同じに扱う
    #[serde(other)]
    Unknown,
}

/// 入力モード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// 直接入力(IME は何もしない)
    Direct,
    /// ひらがな入力
    Hiragana,
    /// このクレートが知らないモード
    #[serde(other)]
    Unknown,
}

/// 修飾キー(どれも、省略すると `false`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Modifiers {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    /// テンキーの数字・記号
    #[serde(default)]
    pub keypad: bool,
    /// Ctrl+Shift・Ctrl+Alt と一緒に押した、文字・数字・F1〜F12 のキーの番号(Windows の仮想キー番号)。
    /// Ctrl を押すと `char` では区別できないので、呼び出すキーを見分けるために送る
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vk: Option<u8>,
}

/// `Hello` の引数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    pub protocol: u32,
    pub client: String,
    #[serde(default)]
    pub client_version: String,
    /// 動いているアプリの名前(ログ用。省略できる)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

/// `Hello` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    pub protocol: u32,
    pub server_version: String,
    pub engine: EngineState,
}

/// `CreateSession` の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateSessionResult {
    pub session: u64,
    /// この Session の、最初の入力モード。省略されたら(古いサーバー)、分からない
    #[serde(default)]
    pub mode: Option<Mode>,
    /// 音声入力がオンで、始めるキーが Ctrl+Alt つきのとき、その文字・数字・F1〜F12 のキーの番号(Windows の仮想キー番号)。
    /// Alt つきのキーは、ふつうのキーとしては IME に届かないので、DLL が予約する
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_ctrl_alt_vk: Option<u8>,
}

/// 候補の一覧の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CandidatesKind {
    /// 変換中の候補
    #[default]
    Conversion,
    /// 入力中の、変換候補と予測(`docs/dev/prediction.md`)。番号は付けない(数字キーは、文字として打つ)
    Input,
}

/// 候補ウィンドウの見た目(設定の `appearance`)。サーバーが、候補といっしょに送る。
/// 設定を変えたら、次に出す窓から効く。DLL は、設定ファイルを読まない(アプリの権限では、読めないことがある)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowLook {
    pub theme: Theme,
    /// アクセントの色。`#RRGGBB`
    pub accent: String,
    /// 角の丸さ(px)。0〜16
    pub corner_radius: u8,
    /// 文字の大きさ(px)。12〜22
    pub font_size: u8,
    /// 一度に出す候補の数。5 か 9
    pub page_size: u8,
    /// 候補の横に読みを出すか
    pub show_reading: bool,
    /// 半透明にするか(Windows の「透明効果」がオフなら、DLL が透けない窓にする)。省かれたら(古いサーバー)、しない
    #[serde(default)]
    pub frosted_glass: bool,
    /// なめらかに動かすか。省かれたら(古いサーバー)、動かさない
    #[serde(default)]
    pub smooth_motion: bool,
}

impl Default for WindowLook {
    /// 設定の既定の見た目(古いサーバーが、見た目を送らないとき)。古いサーバーには、半透明と動きを切る方法が
    /// ないので、どちらも付けない。
    fn default() -> WindowLook {
        WindowLook {
            frosted_glass: false,
            smooth_motion: false,
            ..WindowLook::from_appearance(&Appearance::default())
        }
    }
}

impl WindowLook {
    pub fn from_appearance(appearance: &Appearance) -> WindowLook {
        let window = &appearance.candidate_window;
        WindowLook {
            theme: appearance.theme,
            accent: appearance.accent.clone(),
            corner_radius: window.corner_radius,
            font_size: window.font_size,
            page_size: window.page_size,
            show_reading: window.show_reading,
            frosted_glass: window.frosted_glass,
            smooth_motion: appearance.smooth_motion,
        }
    }
}

/// 変換の候補。文節ごとの変換では、選んでいる文節の候補。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Candidates {
    pub items: Vec<String>,
    /// いま選んでいる番号(0 から)
    pub selected: usize,
    /// 選んでいる文節の、`preedit.text` の中の始まりと長さ(文字の数。Unicode のコードポイント単位)
    #[serde(default)]
    pub clause_start: usize,
    #[serde(default)]
    pub clause_len: usize,
    #[serde(default)]
    pub kind: CandidatesKind,
    /// `items` の何番目から予測か。その前は変換候補(`kind` が `input` のときに使う)
    #[serde(default)]
    pub prediction_start: usize,
    /// どの行も選んでいない(`selected` は意味を持たない)
    #[serde(default)]
    pub unselected: bool,
    /// 選んでいる候補が、学習で順位が上がったものか(DLL は、このときだけ「Ctrl+Delete で学習を消す」を出す)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub learned: bool,
    /// 選んでいる文節の読み(変換中のとき)。候補の横に出す。省かれたら、読みなし
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reading: String,
    /// 窓の見た目。省かれたら(古いサーバー)、DLL の既定の見た目
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<WindowLook>,
}

/// Session だけを指す引数(`DeleteSession`・`Reset`・`Commit`・`Review`・`Correct`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionParams {
    pub session: u64,
}

/// キーを送る引数(`TestKey`・`SendKey`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyParams {
    pub session: u64,
    pub key: Key,
    #[serde(default)]
    pub modifiers: Modifiers,
    /// 学習しない場所(パスワード欄など)か。true の間は、確定した言葉を覚えない(今までの学習の並びは使う)
    #[serde(default)]
    pub no_learning: bool,
}

/// `TestKey` の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestKeyResult {
    /// このキーを、IME が受け取る(アプリに渡さない)か
    pub eaten: bool,
}

/// 入力中の文字列の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreeditState {
    /// 読みを入力している(点線の下線)
    Input,
    /// 変換後の候補を選んでいる(実線の下線)
    Converting,
}

/// 画面に出す、入力中(下線つき)の文字列。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preedit {
    pub text: String,
    /// `text` の中の位置(文字の数。Unicode のコードポイント単位)
    pub cursor: usize,
    pub state: PreeditState,
}

/// 結果に添える、知らせたいこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    /// エンジンが、まだ使えない(読み込み中など)。読みのまま確定した
    EngineNotReady,
    /// 選んでいた候補を、ユーザー辞書に登録した(変換中の Ctrl+F7)。窓の下に「登録しました」と出す
    Registered,
    /// 登録できなかった(読みか表記が登録できない形、辞書がいっぱい、登録の窓を開けない、など)
    CannotRegister,
    /// 読みがひらがなでない(英字など)ので、登録できなかった
    CannotRegisterReading,
    /// このクレートが知らない値
    #[serde(other)]
    Unknown,
}

/// キーを処理した結果(`SendKey`・`Commit` の結果)。DLL が、画面に反映する内容。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Output {
    /// このキーを、IME が受け取ったか(`false` なら、アプリに渡す)
    pub consumed: bool,
    /// 確定した文字列。なければ `null`
    #[serde(default)]
    pub committed: Option<String>,
    /// 入力中の文字列。入力中でなければ `null`(あれば消す)
    #[serde(default)]
    pub preedit: Option<Preedit>,
    #[serde(default)]
    pub notice: Option<Notice>,
    /// キーを処理したあとの、入力モード。省略されたら(古いサーバー)、分からない
    #[serde(default)]
    pub mode: Option<Mode>,
    /// 候補ウィンドウに出す内容(変換中だけ)。なければ `null`(窓を閉じる)
    #[serde(default)]
    pub candidates: Option<Candidates>,
    /// 入力モードを切り替えるキーへの返事で、設定(`appearance.mode_popup`)がオンのときだけ付く。
    /// DLL は、これがあれば、カーソルのそばに新しいモードを短く出す(色と大きさは、この値を使う)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_popup: Option<WindowLook>,
    /// 打ち間違いを直した確定を記録したとき(設定 `typo_record.enabled` がオンのときだけ)、確定して入力中でなくなった
    /// 答えに付く。DLL は、これがあるときだけ、確定の直後の Backspace を 1 回、サーバーに知らせる
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watch_backspace: bool,
    /// 送る前の誤変換の知らせ(設定 `conversion.review_notice` がオンのときだけ、入力中の答えに付く)。
    /// DLL は、次のキーが来ないまま、この時間(ミリ秒)がたったら `Review` を送り、返ってきた所の下線を変える。
    /// 0 は、すぐ(Space で変換したとき)。付いていなければ(古いサーバー、設定がオフ)、`Review` を送らない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_after_ms: Option<u32>,
    /// 少し遅れて出る補正(zenz。設定 `conversion.zenz` がオンのときだけ、Space で変換した答えと、
    /// ライブ変換の途中の答えに付く)。
    /// DLL は、次のキーが来ないまま、この時間(ミリ秒)がたったら `Correct` を送る。付いていなければ、送らない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correct_after_ms: Option<u32>,
    /// 音声入力の様子(設定 `voice.enabled` がオンで、音声入力をしている間と、終わったときの知らせ)。
    /// 省かれたら、音声入力をしていない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
}

/// 音声入力の様子。DLL は `message` を、文字のそばに出す。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voice {
    /// 出す言葉(「聞いています」、マイクが使えない理由など)
    pub message: String,
    /// 音声入力が続いているか(文が確定していない間も含む)。`false` なら、終わったあとの知らせだけ
    #[serde(default)]
    pub active: bool,
    /// この時間(ミリ秒)がたったら、`Voice`(`poll`)を送る。省かれたら、送らない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll_after_ms: Option<u32>,
}

/// `Voice` で、すること。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceAction {
    /// 設定がオンかを聞くだけ(メニューに項目を出すか)
    Query,
    /// 始める。続いていれば、話し終わりにする(呼び出すキーと同じ)
    Toggle,
    /// ここまでの文を聞く
    Poll,
}

/// `Voice` の引数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceParams {
    pub session: u64,
    pub action: VoiceAction,
    /// 学習しない場所(パスワード欄など)か。`true` なら、始めない
    #[serde(default)]
    pub no_learning: bool,
}

/// `Voice` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VoiceResult {
    /// 設定で、音声入力がオンか
    pub enabled: bool,
    /// 画面に出す内容(`Query` では省く)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
}

/// `Correct` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CorrectResult {
    /// まだできていない: この時間(ミリ秒)がたったら、もう一度 `Correct` を送る。省かれたら、これで終わり
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u32>,
    /// 補正で変わったあとの、画面に出す内容。変わらなければ省く
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
}

/// 印を付ける所(`preedit.text` の中の、始まりと長さ。文字の数。Unicode のコードポイント単位)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewMark {
    pub start: usize,
    pub len: usize,
    /// 迷った相手の候補(「もしかして」)。省かれたら(古いサーバー、相手がいない)、出さない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<ReviewSuggestion>,
}

/// 「もしかして」の候補。`start` と `len` は、`preedit.text` の中の、置き換える所(文字の数)。
/// 印の文節より広いことも、狭いこともある。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSuggestion {
    pub start: usize,
    pub len: usize,
    /// 置き換えたあとの表記
    pub text: String,
}

/// `AcceptSuggestion` の引数。`start` と `text` は、`ReviewSuggestion` のものをそのまま返す。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionParams {
    pub session: u64,
    pub start: usize,
    pub text: String,
}

/// `Review` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReviewResult {
    /// 間違っていそうな文節。なければ空(印を消す)
    pub marks: Vec<ReviewMark>,
    /// 印を付けたときの `preedit.text`。DLL は、いま見せている文字列と違えば、使わない
    pub text: String,
}

/// 要求(`method` と `params`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello(HelloParams),
    CreateSession,
    DeleteSession(SessionParams),
    TestKey(KeyParams),
    SendKey(KeyParams),
    Reset(SessionParams),
    Commit(SessionParams),
    /// 送る前の誤変換の知らせ: 入力中の文字列の、間違っていそうな文節を聞く(キーの処理とは別。`docs/plans/misconversion-notice-plan.md`)
    Review(SessionParams),
    /// 「もしかして」を選ぶ。その所を変換中にして、選んだ候補を出す。結果は `Output`。
    /// 入力中の文字列が、候補を返したときと変わっていれば、何も変えずに今の状態を返す
    AcceptSuggestion(SuggestionParams),
    /// 少し遅れて出る補正を受け取る(待たない。できていなければ、`retry_after_ms` が返る)
    Correct(SessionParams),
    /// 音声入力(待たない)。`docs/dev/voice-input.md`
    Voice(VoiceParams),
}

impl Request {
    pub fn method(&self) -> &'static str {
        match self {
            Request::Hello(_) => "Hello",
            Request::CreateSession => "CreateSession",
            Request::DeleteSession(_) => "DeleteSession",
            Request::TestKey(_) => "TestKey",
            Request::SendKey(_) => "SendKey",
            Request::Reset(_) => "Reset",
            Request::Commit(_) => "Commit",
            Request::Review(_) => "Review",
            Request::AcceptSuggestion(_) => "AcceptSuggestion",
            Request::Correct(_) => "Correct",
            Request::Voice(_) => "Voice",
        }
    }

    /// 線の上の形にする。
    pub fn to_message(&self, id: u64) -> RequestMessage {
        let params = match self {
            Request::Hello(p) => serde_json::to_value(p),
            Request::CreateSession => Ok(json!({})),
            Request::DeleteSession(p)
            | Request::Reset(p)
            | Request::Commit(p)
            | Request::Review(p)
            | Request::Correct(p) => serde_json::to_value(p),
            Request::TestKey(p) | Request::SendKey(p) => serde_json::to_value(p),
            Request::AcceptSuggestion(p) => serde_json::to_value(p),
            Request::Voice(p) => serde_json::to_value(p),
        }
        .expect("JSON にできる");
        RequestMessage {
            id,
            method: self.method().to_string(),
            params,
        }
    }

    /// 線の上の形から読む。失敗は、そのまま応答の `error` にできる。
    pub fn from_message(message: &RequestMessage) -> Result<Request, ErrorBody> {
        fn parse<T: serde::de::DeserializeOwned>(
            method: &str,
            params: &Value,
        ) -> Result<T, ErrorBody> {
            serde_json::from_value(params.clone()).map_err(|e| {
                ErrorBody::new(
                    ErrorCode::InvalidRequest,
                    format!("{method} の params が読めません: {e}"),
                )
            })
        }
        let (method, params) = (message.method.as_str(), &message.params);
        match method {
            "Hello" => parse(method, params).map(Request::Hello),
            "CreateSession" => Ok(Request::CreateSession),
            "DeleteSession" => parse(method, params).map(Request::DeleteSession),
            "TestKey" => parse(method, params).map(Request::TestKey),
            "SendKey" => parse(method, params).map(Request::SendKey),
            "Reset" => parse(method, params).map(Request::Reset),
            "Commit" => parse(method, params).map(Request::Commit),
            "Review" => parse(method, params).map(Request::Review),
            "AcceptSuggestion" => parse(method, params).map(Request::AcceptSuggestion),
            "Correct" => parse(method, params).map(Request::Correct),
            "Voice" => parse(method, params).map(Request::Voice),
            other => Err(ErrorBody::new(
                ErrorCode::UnknownMethod,
                format!("知らない method です: {other}"),
            )),
        }
    }
}

/// IME 用パイプのクライアント(DLL が使う)。`Read` + `Write` なら、何の上でも動く。
///
/// 時間切れ・切断・読めない応答のあとは、この接続は使えない([`ClientError::Disconnected`])。つなぎ直すこと。
pub struct ImeClient<T: Read + Write> {
    pub(crate) rpc: Rpc<T>,
}

impl<T: Read + Write> ImeClient<T> {
    pub fn new(stream: T) -> ImeClient<T> {
        ImeClient {
            rpc: Rpc::new(stream),
        }
    }

    fn call_typed<R: serde::de::DeserializeOwned>(
        &mut self,
        request: &Request,
    ) -> Result<R, ClientError> {
        self.rpc.call_typed(|id| request.to_message(id))
    }

    /// 最初の挨拶。つないだら、最初に呼ぶこと。
    pub fn hello(
        &mut self,
        client: &str,
        client_version: &str,
        app: Option<&str>,
    ) -> Result<HelloResult, ClientError> {
        self.call_typed(&Request::Hello(HelloParams {
            protocol: PROTOCOL_VERSION,
            client: client.to_string(),
            client_version: client_version.to_string(),
            app: app.map(str::to_string),
        }))
    }

    /// Session を作る。上限(16)を超えると、`too_many_sessions`。
    pub fn create_session(&mut self) -> Result<u64, ClientError> {
        self.create_session_info().map(|r| r.session)
    }

    /// Session を作って、最初の入力モードも受け取る。
    pub fn create_session_info(&mut self) -> Result<CreateSessionResult, ClientError> {
        self.call_typed(&Request::CreateSession)
    }

    pub fn delete_session(&mut self, session: u64) -> Result<(), ClientError> {
        self.rpc
            .call(|id| Request::DeleteSession(SessionParams { session }).to_message(id))
            .map(|_| ())
    }

    /// このキーを、IME が受け取るか。状態は変わらない。
    pub fn test_key(
        &mut self,
        session: u64,
        key: Key,
        modifiers: Modifiers,
    ) -> Result<bool, ClientError> {
        let result: TestKeyResult = self.call_typed(&Request::TestKey(KeyParams {
            session,
            key,
            modifiers,
            no_learning: false,
        }))?;
        Ok(result.eaten)
    }

    /// キーを処理して、画面に反映する内容を受け取る。
    pub fn send_key(
        &mut self,
        session: u64,
        key: Key,
        modifiers: Modifiers,
    ) -> Result<Output, ClientError> {
        self.send_key_in(session, key, modifiers, false)
    }

    /// `send_key` に、学習しない場所か(`no_learning`)を付けたもの。パスワード欄などでは true にする。
    pub fn send_key_in(
        &mut self,
        session: u64,
        key: Key,
        modifiers: Modifiers,
        no_learning: bool,
    ) -> Result<Output, ClientError> {
        self.call_typed(&Request::SendKey(KeyParams {
            session,
            key,
            modifiers,
            no_learning,
        }))
    }

    /// 状態を、確定せずに捨てる。
    pub fn reset(&mut self, session: u64) -> Result<(), ClientError> {
        self.rpc
            .call(|id| Request::Reset(SessionParams { session }).to_message(id))
            .map(|_| ())
    }

    /// いま出ている内容で確定する。
    pub fn commit(&mut self, session: u64) -> Result<Output, ClientError> {
        self.call_typed(&Request::Commit(SessionParams { session }))
    }

    /// 入力中の文字列の、間違っていそうな文節を聞く。答えに `review_after_ms` が付いたサーバーにだけ送る。
    pub fn review(&mut self, session: u64) -> Result<ReviewResult, ClientError> {
        self.call_typed(&Request::Review(SessionParams { session }))
    }

    /// 「もしかして」を選ぶ。`Review` の答えに `suggestion` が付いたときだけ送る(古いサーバーは知らない method)。
    pub fn accept_suggestion(
        &mut self,
        session: u64,
        start: usize,
        text: &str,
    ) -> Result<Output, ClientError> {
        self.call_typed(&Request::AcceptSuggestion(SuggestionParams {
            session,
            start,
            text: text.to_string(),
        }))
    }

    /// 少し遅れて出る補正を受け取る。答えに `correct_after_ms` が付いたサーバーにだけ送る。
    pub fn correct(&mut self, session: u64) -> Result<CorrectResult, ClientError> {
        self.call_typed(&Request::Correct(SessionParams { session }))
    }

    /// 音声入力。古いサーバーは、知らない method のエラーを返す。
    pub fn voice(
        &mut self,
        session: u64,
        action: VoiceAction,
        no_learning: bool,
    ) -> Result<VoiceResult, ClientError> {
        self.call_typed(&Request::Voice(VoiceParams {
            session,
            action,
            no_learning,
        }))
    }
}

#[cfg(any(windows, unix))]
impl ImeClient<crate::pipe_stream::PipeStream> {
    /// このユーザーの IME 用パイプに、時間切れ(`timeout`。DLL は 200 ミリ秒)でつなぐ。サーバーが動いていなければ、`NotFound`。
    pub fn connect(
        timeout: std::time::Duration,
    ) -> std::io::Result<ImeClient<crate::pipe_stream::PipeStream>> {
        ImeClient::connect_to(&crate::pipe::ime_pipe_path()?, timeout)
    }

    /// 名前を指定してつなぐ(テスト用)。
    pub fn connect_to(
        path: &str,
        timeout: std::time::Duration,
    ) -> std::io::Result<ImeClient<crate::pipe_stream::PipeStream>> {
        crate::pipe_stream::PipeStream::connect_to(path, timeout).map(ImeClient::new)
    }

    /// 読み書き 1 回ごとの時間切れを変える。
    pub fn set_timeout(&mut self, timeout: std::time::Duration) {
        self.rpc.stream.set_timeout(timeout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_documented_wire_shape() {
        assert_eq!(
            serde_json::to_value(Key::Char { ch: 'k' }).unwrap(),
            json!({"kind": "char", "char": "k"})
        );
        assert_eq!(
            serde_json::to_value(Key::Space).unwrap(),
            json!({"kind": "space"})
        );
        assert_eq!(
            serde_json::to_value(Key::PageDown).unwrap(),
            json!({"kind": "page_down"})
        );
        for key in [
            Key::Char { ch: '日' },
            Key::Enter,
            Key::Backspace,
            Key::Delete,
            Key::Escape,
            Key::Tab,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Other,
        ] {
            let back: Key = serde_json::from_value(serde_json::to_value(key).unwrap()).unwrap();
            assert_eq!(back, key);
        }
    }

    #[test]
    fn modifiers_default_to_false_and_can_be_omitted() {
        let p: KeyParams =
            serde_json::from_value(json!({"session": 1, "key": {"kind": "space"}})).unwrap();
        assert_eq!(p.modifiers, Modifiers::default());
        let p: KeyParams = serde_json::from_value(
            json!({"session": 1, "key": {"kind": "space"}, "modifiers": {"shift": true}}),
        )
        .unwrap();
        assert!(p.modifiers.shift && !p.modifiers.ctrl && !p.modifiers.alt);
    }

    #[test]
    fn requests_round_trip_through_messages() {
        let key = KeyParams {
            session: 3,
            key: Key::Char { ch: 'a' },
            modifiers: Modifiers {
                ctrl: true,
                alt: false,
                shift: false,
                keypad: false,
                vk: None,
            },
            no_learning: false,
        };
        let requests = [
            Request::Hello(HelloParams {
                protocol: 1,
                client: "kinamoci-tsf".into(),
                client_version: "0.1.0".into(),
                app: Some("Notepad.exe".into()),
            }),
            Request::Hello(HelloParams {
                protocol: 1,
                client: "x".into(),
                client_version: String::new(),
                app: None,
            }),
            Request::CreateSession,
            Request::DeleteSession(SessionParams { session: 2 }),
            Request::TestKey(key),
            Request::SendKey(key),
            Request::Reset(SessionParams { session: 2 }),
            Request::Commit(SessionParams { session: 2 }),
            Request::Review(SessionParams { session: 2 }),
            Request::AcceptSuggestion(SuggestionParams {
                session: 2,
                start: 1,
                text: "乾燥を".to_string(),
            }),
            Request::Correct(SessionParams { session: 2 }),
        ];
        for (i, request) in requests.iter().enumerate() {
            let message = request.to_message(i as u64 + 1);
            let text = serde_json::to_string(&message).unwrap();
            let back: RequestMessage = serde_json::from_str(&text).unwrap();
            assert_eq!(&Request::from_message(&back).unwrap(), request);
        }
    }

    #[test]
    fn bad_requests_become_errors() {
        let unknown = RequestMessage {
            id: 1,
            method: "Nope".into(),
            params: Value::Null,
        };
        assert_eq!(
            Request::from_message(&unknown).unwrap_err().code,
            ErrorCode::UnknownMethod
        );
        let bad_key = RequestMessage {
            id: 1,
            method: "SendKey".into(),
            // 形が違う(`kind` がない)
            params: json!({"session": 1, "key": {"char": "a"}}),
        };
        assert_eq!(
            Request::from_message(&bad_key).unwrap_err().code,
            ErrorCode::InvalidRequest
        );
        // 知らない種類のキーは、エラーにせず `Unknown` として読む(新しい DLL と古いサーバーの組み合わせ)
        let new_key = RequestMessage {
            id: 1,
            method: "SendKey".into(),
            params: json!({"session": 1, "key": {"kind": "teleport"}}),
        };
        assert!(matches!(
            Request::from_message(&new_key).unwrap(),
            Request::SendKey(KeyParams {
                key: Key::Unknown,
                ..
            })
        ));
        let no_session = RequestMessage {
            id: 1,
            method: "Reset".into(),
            params: json!({}),
        };
        assert_eq!(
            Request::from_message(&no_session).unwrap_err().code,
            ErrorCode::InvalidRequest
        );
        // CreateSession は、params がなくてもよい
        let create = RequestMessage {
            id: 1,
            method: "CreateSession".into(),
            params: Value::Null,
        };
        assert_eq!(
            Request::from_message(&create).unwrap(),
            Request::CreateSession
        );
    }

    #[test]
    fn review_marks_read_without_a_suggestion_and_write_it_only_when_present() {
        // 古いサーバーの答え(suggestion なし)も読める
        let old: ReviewResult = serde_json::from_value(
            json!({"marks":[{"start":0,"len":3}],"text":"感想を果たせず。"}),
        )
        .unwrap();
        assert_eq!(old.marks[0].suggestion, None);
        assert_eq!(
            serde_json::to_value(&old.marks[0]).unwrap(),
            json!({"start":0,"len":3})
        );
        let mark = ReviewMark {
            start: 0,
            len: 3,
            suggestion: Some(ReviewSuggestion {
                start: 0,
                len: 3,
                text: "乾燥を".to_string(),
            }),
        };
        assert_eq!(
            serde_json::to_value(&mark).unwrap(),
            json!({"start":0,"len":3,"suggestion":{"start":0,"len":3,"text":"乾燥を"}})
        );
    }

    #[test]
    fn output_has_the_documented_shape_with_explicit_nulls() {
        let output = Output {
            consumed: true,
            committed: Some("きょうは".into()),
            preedit: Some(Preedit {
                text: "あ".into(),
                cursor: 1,
                state: PreeditState::Input,
            }),
            notice: None,
            mode: Some(Mode::Hiragana),
            candidates: None,
            mode_popup: None,
            watch_backspace: false,
            review_after_ms: None,
            correct_after_ms: None,
            voice: None,
        };
        let value = serde_json::to_value(&output).unwrap();
        assert_eq!(
            value,
            json!({"consumed": true, "committed": "きょうは", "preedit": {"text": "あ", "cursor": 1, "state": "input"}, "notice": null, "mode": "hiragana", "candidates": null})
        );
        assert_eq!(serde_json::from_value::<Output>(value).unwrap(), output);
        // 項目が足りなくても読める(null と同じ)
        let minimal: Output = serde_json::from_value(json!({"consumed": false})).unwrap();
        assert_eq!(minimal, Output::default());
        // 知らない notice・知らない項目は、読めなくならない
        let future: Output = serde_json::from_value(
            json!({"consumed": true, "notice": "something_new", "segments": []}),
        )
        .unwrap();
        assert_eq!(future.notice, Some(Notice::Unknown));
        assert_eq!(
            serde_json::to_value(Notice::EngineNotReady).unwrap(),
            "engine_not_ready"
        );
    }

    #[test]
    fn voice_has_the_documented_shape() {
        let request = Request::Voice(VoiceParams {
            session: 3,
            action: VoiceAction::Toggle,
            no_learning: true,
        });
        let message = request.to_message(1);
        assert_eq!(message.method, "Voice");
        assert_eq!(
            message.params,
            json!({"session": 3, "action": "toggle", "no_learning": true})
        );
        assert_eq!(Request::from_message(&message).unwrap(), request);
        let value = json!({"enabled": true, "output": {"consumed": true, "committed": null,
            "preedit": null, "notice": null, "mode": null, "candidates": null,
            "voice": {"message": "聞いています", "active": true, "poll_after_ms": 100}}});
        let result: VoiceResult = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            result.output.as_ref().unwrap().voice,
            Some(Voice {
                message: "聞いています".into(),
                active: true,
                poll_after_ms: Some(100),
            })
        );
        assert_eq!(serde_json::to_value(result).unwrap(), value);
    }

    #[test]
    fn unknown_error_codes_and_new_codes_are_readable() {
        let e: ErrorBody =
            serde_json::from_value(json!({"code": "unknown_session", "message": "x"})).unwrap();
        assert_eq!(e.code, ErrorCode::UnknownSession);
        let e: ErrorBody =
            serde_json::from_value(json!({"code": "from_the_future", "message": "x"})).unwrap();
        assert_eq!(e.code, ErrorCode::Unknown);
    }
}

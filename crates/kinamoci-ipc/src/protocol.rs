//! 要求・応答・エラーの型。形は `docs/dev/ipc.md`。
//!
//! メッセージは JSON で、要求は `{ "id", "method", "params" }`、応答は `{ "id", "result" }` か `{ "id", "error" }`。

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::settings::Warning;

/// この文書の版。要求・応答に、省略できる項目や新しい `method` を足すだけなら、上げない。
pub const PROTOCOL_VERSION: u32 = 1;

/// サーバーが対応している `protocol` の一覧。
pub const SUPPORTED_PROTOCOLS: &[u32] = &[PROTOCOL_VERSION];

/// `Hello` の引数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    pub protocol: u32,
    /// クライアントの名前(ログ用)
    pub client: String,
    #[serde(default)]
    pub client_version: String,
}

/// `Hello` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    pub protocol: u32,
    pub server_version: String,
}

/// エンジンの状態。
///
/// サーバーに、まだエンジンが載っていない間は `NotConnected`(PR 3 で、エンジンをつなぐまで)。
/// 知らない値は `Unknown` として読む(新しいサーバーが、値を足しても、古い設定画面が読めなくならないように)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineState {
    /// エンジンが、まだつながっていない
    #[serde(rename = "not_connected")]
    NotConnected,
    /// エンジン(辞書など)を読み込んでいる
    #[serde(rename = "loading")]
    Loading,
    /// 動いている
    #[serde(rename = "running")]
    Running,
    /// 失敗した
    #[serde(rename = "error")]
    Error,
    /// このクレートが知らない値
    #[serde(other)]
    Unknown,
}

/// 読み込んでいる辞書。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryInfo {
    pub id: String,
    pub name: String,
    /// 変換に使っているか(設定でオフにした辞書は `false`)。省かれたら(古いサーバー)、使っている
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// 辞書全体のライセンス(SPDX の式。`kinamoci-dictool licenses` と同じ)。分からなければ空
    #[serde(default)]
    pub license: String,
    /// 出どころ
    #[serde(default)]
    pub sources: Vec<DictionarySource>,
    /// パックの版([`pack_version`])
    #[serde(default = "first_pack_version")]
    pub pack_version: u32,
}

/// 版が書かれていないパックの版。版を足す前に作ったものがある(リリース `names-v1` の `names.kmdic`)
fn first_pack_version() -> u32 {
    1
}

/// 辞書の META に書かれた、パックの版(`data/packs/versions.toml`)。書かれていなければ 1、数でなければ 0。
pub fn pack_version(meta: &Value) -> u32 {
    match meta.get("pack_version") {
        None => first_pack_version(),
        Some(v) => v.as_u64().and_then(|v| v.try_into().ok()).unwrap_or(0),
    }
}

/// 辞書の出どころ(`sources.toml` の 1 つ)。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionarySource {
    pub name: String,
    pub homepage: String,
}

fn enabled_by_default() -> bool {
    true
}

impl DictionaryInfo {
    /// 辞書のファイルの META(JSON)から、ライセンスと出どころを読む。読めない項目は空にする。
    pub fn from_meta(id: &str, name: &str, meta_json: &str) -> DictionaryInfo {
        let meta: Value = serde_json::from_str(meta_json).unwrap_or_default();
        let text = |value: &Value, key: &str| value[key].as_str().unwrap_or("").to_string();
        DictionaryInfo {
            id: id.into(),
            name: name.into(),
            enabled: true,
            pack_version: pack_version(&meta),
            license: text(&meta, "license"),
            sources: meta["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| DictionarySource {
                    name: text(s, "name"),
                    homepage: text(s, "homepage"),
                })
                .collect(),
        }
    }
}

/// 利用者がファイルから取り込んだ辞書。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedDictionaryInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub words: u64,
    pub state: ImportedState,
    /// 失敗の理由。なければ空
    #[serde(default)]
    pub message: String,
}

/// 取り込んだ辞書の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportedState {
    /// 取り込んでいる途中
    Building,
    Ready,
    /// 取り込めなかったか、開けない
    Failed,
    /// このクレートが知らない値
    #[serde(other)]
    Unknown,
}

/// 設定ファイルの、読み込みの状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsStatus {
    pub path: String,
    /// 最後に読み込んだ時刻(UTC、RFC 3339)
    pub loaded_at: String,
    /// 捨てた項目。なければ空
    pub warnings: Vec<Warning>,
}

/// `GetStatus` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub server_version: String,
    pub uptime_secs: u64,
    pub engine: EngineState,
    pub dictionaries: Vec<DictionaryInfo>,
    /// 学習した語の数。学習ができるまでは `null`
    pub learned_words: Option<u64>,
    pub settings: SettingsStatus,
    /// 少し遅れて出る補正(zenz)の状態。省かれたら(古いサーバー)、使えない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zenz: Option<ZenzState>,
    /// 取り込んだ辞書(取り込んだ順)。省かれたら(古いサーバー)、取り込めない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<Vec<ImportedDictionaryInfo>>,
}

/// 少し遅れて出る補正(zenz)の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZenzState {
    /// 設定がオフ
    Off,
    /// モデルか、動かすプログラムがない
    NotInstalled,
    /// この CPU では動かない(AVX2 がない)
    UnsupportedCpu,
    /// 起動している途中
    Starting,
    Ready,
    /// 続けて失敗したので、やめた(設定を入れ直すか、サーバーを起動し直すと、また試す)
    Failed,
    /// このクレートが知らない値
    #[serde(other)]
    Unknown,
}

/// `GetEffectiveSettings` の結果。`settings` は、`docs/dev/settings.md` の形(version 1)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSettings {
    pub settings: Value,
}

/// `ReloadSettings` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadResult {
    pub warnings: Vec<Warning>,
}

/// ユーザー辞書の語 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserWordInfo {
    pub reading: String,
    pub surface: String,
    /// `名詞`・`人名`・`地名`・`組織`・`短縮よみ`・`顔文字`・`そのほか`、または `id:左:右`。省くと名詞
    #[serde(default = "default_pos")]
    pub pos: String,
    #[serde(default)]
    pub memo: String,
    /// 登録した日(1970-01-01 からの日数)。足すときは、省くと今日
    #[serde(default)]
    pub day: u32,
}

fn default_pos() -> String {
    "名詞".to_string()
}

/// 読みと表記(ユーザー辞書の語を指す)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserWordKey {
    pub reading: String,
    pub surface: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddUserWordsParams {
    pub words: Vec<UserWordInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateUserWordParams {
    pub reading: String,
    pub surface: String,
    pub word: UserWordInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveUserWordsParams {
    pub words: Vec<UserWordKey>,
}

/// `ImportDictionary` の引数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportDictionaryParams {
    /// 取り込むファイル(この PC の中の絶対パス)
    pub path: String,
    /// 一覧に出す名前
    pub name: String,
}

/// `ImportDictionary` の結果。取り込みは、応答のあとに続く(`GetStatus` の `imported` で見る)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportDictionaryResult {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetImportedDictionaryParams {
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveImportedDictionaryParams {
    pub id: String,
}

/// `ListUserWords` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserWordList {
    pub words: Vec<UserWordInfo>,
}

/// `AddUserWords` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddUserWordsResult {
    /// 新しく入った数
    pub added: usize,
    /// すでにあって、直した数
    pub updated: usize,
    /// 登録できない形(読みがひらがなでない、など)・上限で、入れなかった数
    pub rejected: usize,
}

/// `RemoveUserWords` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveUserWordsResult {
    pub removed: usize,
}

/// 要求(`method` と `params`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello(HelloParams),
    GetStatus,
    GetEffectiveSettings,
    ReloadSettings,
    /// 学習を、全部忘れる
    ClearLearning,
    /// 打ち間違いの記録を、全部消す
    ClearTypoLog,
    /// ユーザー辞書の一覧(登録の古い順)
    ListUserWords,
    /// ユーザー辞書に足す(同じ読みと表記があれば、品詞とメモを直して、いちばん新しい扱いにする)
    AddUserWords(AddUserWordsParams),
    /// ユーザー辞書の 1 語を直す
    UpdateUserWord(UpdateUserWordParams),
    /// ユーザー辞書から消す
    RemoveUserWords(RemoveUserWordsParams),
    /// ファイルから辞書を取り込み始める
    ImportDictionary(ImportDictionaryParams),
    /// 取り込んだ辞書のオン・オフ
    SetImportedDictionary(SetImportedDictionaryParams),
    /// 取り込んだ辞書を消す
    RemoveImportedDictionary(RemoveImportedDictionaryParams),
    Shutdown,
}

/// エラーの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    UnknownMethod,
    UnsupportedProtocol,
    HelloRequired,
    TooLarge,
    Internal,
    /// 知らない Session(IME 用パイプ)
    UnknownSession,
    /// 1 つの接続の Session が、上限を超えた(IME 用パイプ)
    TooManySessions,
    /// このクレートが知らない値(新しいサーバーが、コードを足しても、古いクライアントが読めなくならない)
    #[serde(other)]
    Unknown,
}

/// 応答の `error`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl ErrorBody {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> ErrorBody {
        ErrorBody {
            code,
            message: message.into(),
            data: None,
        }
    }
}

impl std::fmt::Display for ErrorBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

/// 線の上の、要求。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestMessage {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// 線の上の、応答。`result` か `error` の、どちらか1つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResponseMessage {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

impl ResponseMessage {
    pub fn ok(id: u64, result: Value) -> ResponseMessage {
        ResponseMessage {
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: u64, error: ErrorBody) -> ResponseMessage {
        ResponseMessage {
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// `params` を、型 `T` として読む。読めなければ、`InvalidRequest`。
fn params_of<T: serde::de::DeserializeOwned>(message: &RequestMessage) -> Result<T, ErrorBody> {
    serde_json::from_value(message.params.clone()).map_err(|e| {
        ErrorBody::new(
            ErrorCode::InvalidRequest,
            format!("{} の params が読めません: {e}", message.method),
        )
    })
}

impl Request {
    /// `method` の名前。
    pub fn method(&self) -> &'static str {
        match self {
            Request::Hello(_) => "Hello",
            Request::GetStatus => "GetStatus",
            Request::GetEffectiveSettings => "GetEffectiveSettings",
            Request::ReloadSettings => "ReloadSettings",
            Request::ClearLearning => "ClearLearning",
            Request::ClearTypoLog => "ClearTypoLog",
            Request::ListUserWords => "ListUserWords",
            Request::AddUserWords(_) => "AddUserWords",
            Request::UpdateUserWord(_) => "UpdateUserWord",
            Request::RemoveUserWords(_) => "RemoveUserWords",
            Request::ImportDictionary(_) => "ImportDictionary",
            Request::SetImportedDictionary(_) => "SetImportedDictionary",
            Request::RemoveImportedDictionary(_) => "RemoveImportedDictionary",
            Request::Shutdown => "Shutdown",
        }
    }

    /// 線の上の形にする。
    pub fn to_message(&self, id: u64) -> RequestMessage {
        let params = match self {
            Request::Hello(p) => serde_json::to_value(p).expect("JSON にできる"),
            Request::AddUserWords(p) => serde_json::to_value(p).expect("JSON にできる"),
            Request::UpdateUserWord(p) => serde_json::to_value(p).expect("JSON にできる"),
            Request::RemoveUserWords(p) => serde_json::to_value(p).expect("JSON にできる"),
            Request::ImportDictionary(p) => serde_json::to_value(p).expect("JSON にできる"),
            Request::SetImportedDictionary(p) => serde_json::to_value(p).expect("JSON にできる"),
            Request::RemoveImportedDictionary(p) => serde_json::to_value(p).expect("JSON にできる"),
            _ => json!({}),
        };
        RequestMessage {
            id,
            method: self.method().to_string(),
            params,
        }
    }

    /// 線の上の形から読む。失敗は、そのまま応答の `error` にできる。
    pub fn from_message(message: &RequestMessage) -> Result<Request, ErrorBody> {
        match message.method.as_str() {
            "Hello" => serde_json::from_value::<HelloParams>(message.params.clone())
                .map(Request::Hello)
                .map_err(|e| {
                    ErrorBody::new(
                        ErrorCode::InvalidRequest,
                        format!("Hello の params が読めません: {e}"),
                    )
                }),
            "GetStatus" => Ok(Request::GetStatus),
            "GetEffectiveSettings" => Ok(Request::GetEffectiveSettings),
            "ReloadSettings" => Ok(Request::ReloadSettings),
            "ClearLearning" => Ok(Request::ClearLearning),
            "ClearTypoLog" => Ok(Request::ClearTypoLog),
            "ListUserWords" => Ok(Request::ListUserWords),
            "AddUserWords" => params_of(message).map(Request::AddUserWords),
            "UpdateUserWord" => params_of(message).map(Request::UpdateUserWord),
            "RemoveUserWords" => params_of(message).map(Request::RemoveUserWords),
            "ImportDictionary" => params_of(message).map(Request::ImportDictionary),
            "SetImportedDictionary" => params_of(message).map(Request::SetImportedDictionary),
            "RemoveImportedDictionary" => params_of(message).map(Request::RemoveImportedDictionary),
            "Shutdown" => Ok(Request::Shutdown),
            other => Err(ErrorBody::new(
                ErrorCode::UnknownMethod,
                format!("知らない method です: {other}"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_through_messages() {
        let requests = [
            Request::Hello(HelloParams {
                protocol: 1,
                client: "kinamoci-settings".into(),
                client_version: "0.1.0".into(),
            }),
            Request::GetStatus,
            Request::GetEffectiveSettings,
            Request::ReloadSettings,
            Request::ClearLearning,
            Request::ClearTypoLog,
            Request::ListUserWords,
            Request::AddUserWords(AddUserWordsParams {
                words: vec![UserWordInfo {
                    reading: "あ".into(),
                    surface: "亜".into(),
                    pos: "名詞".into(),
                    memo: String::new(),
                    day: 1,
                }],
            }),
            Request::UpdateUserWord(UpdateUserWordParams {
                reading: "あ".into(),
                surface: "亜".into(),
                word: UserWordInfo {
                    reading: "い".into(),
                    surface: "伊".into(),
                    pos: "人名".into(),
                    memo: "m".into(),
                    day: 2,
                },
            }),
            Request::RemoveUserWords(RemoveUserWordsParams {
                words: vec![UserWordKey {
                    reading: "い".into(),
                    surface: "伊".into(),
                }],
            }),
            Request::Shutdown,
        ];
        for (i, request) in requests.iter().enumerate() {
            let message = request.to_message(i as u64 + 1);
            let text = serde_json::to_string(&message).unwrap();
            let back: RequestMessage = serde_json::from_str(&text).unwrap();
            assert_eq!(back.id, i as u64 + 1);
            assert_eq!(&Request::from_message(&back).unwrap(), request);
        }
    }

    #[test]
    fn params_can_be_omitted() {
        let message: RequestMessage =
            serde_json::from_str(r#"{"id":3,"method":"GetStatus"}"#).unwrap();
        assert_eq!(Request::from_message(&message).unwrap(), Request::GetStatus);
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
        let bad_hello = RequestMessage {
            id: 1,
            method: "Hello".into(),
            params: json!({"protocol": "one"}),
        };
        assert_eq!(
            Request::from_message(&bad_hello).unwrap_err().code,
            ErrorCode::InvalidRequest
        );
    }

    #[test]
    fn responses_have_exactly_one_of_result_and_error() {
        let ok = serde_json::to_value(ResponseMessage::ok(7, json!({"a": 1}))).unwrap();
        assert_eq!(ok, json!({"id": 7, "result": {"a": 1}}));
        let err = serde_json::to_value(ResponseMessage::err(
            7,
            ErrorBody::new(ErrorCode::HelloRequired, "x"),
        ))
        .unwrap();
        assert_eq!(
            err,
            json!({"id": 7, "error": {"code": "hello_required", "message": "x"}})
        );
    }

    #[test]
    fn status_matches_the_documented_shape() {
        let status = Status {
            server_version: "0.1.0".into(),
            uptime_secs: 5,
            engine: EngineState::Running,
            dictionaries: vec![],
            learned_words: None,
            settings: SettingsStatus {
                path: "C:\\x\\settings.json".into(),
                loaded_at: "2026-11-30T00:00:00Z".into(),
                warnings: vec![],
            },
            imported: None,
            zenz: None,
        };
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["engine"], "running");
        // 全部の値の、線の上の名前
        for (state, name) in [
            (EngineState::NotConnected, "not_connected"),
            (EngineState::Loading, "loading"),
            (EngineState::Running, "running"),
            (EngineState::Error, "error"),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<EngineState>(json!(name)).unwrap(),
                state
            );
        }
        // 知らない値は、読めなくならずに Unknown
        assert_eq!(
            serde_json::from_value::<EngineState>(json!("paused")).unwrap(),
            EngineState::Unknown
        );
        assert!(value["learned_words"].is_null());
        assert_eq!(value["settings"]["warnings"], json!([]));
        assert_eq!(serde_json::from_value::<Status>(value).unwrap(), status);
    }
}

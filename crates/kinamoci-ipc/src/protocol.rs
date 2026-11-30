//! 要求・応答・エラーの型。形は `docs/ipc.md`。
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
}

/// `GetEffectiveSettings` の結果。`settings` は、`docs/settings.md` の形(version 1)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSettings {
    pub settings: Value,
}

/// `ReloadSettings` の結果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadResult {
    pub warnings: Vec<Warning>,
}

/// 要求(`method` と `params`)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello(HelloParams),
    GetStatus,
    GetEffectiveSettings,
    ReloadSettings,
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

impl Request {
    /// `method` の名前。
    pub fn method(&self) -> &'static str {
        match self {
            Request::Hello(_) => "Hello",
            Request::GetStatus => "GetStatus",
            Request::GetEffectiveSettings => "GetEffectiveSettings",
            Request::ReloadSettings => "ReloadSettings",
            Request::Shutdown => "Shutdown",
        }
    }

    /// 線の上の形にする。
    pub fn to_message(&self, id: u64) -> RequestMessage {
        let params = match self {
            Request::Hello(p) => serde_json::to_value(p).expect("JSON にできる"),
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

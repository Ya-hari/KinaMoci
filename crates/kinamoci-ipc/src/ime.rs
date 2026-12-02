//! IME 用パイプ(アプリの中の DLL ↔ サーバー)の型とクライアント。形と動きは `docs/ime.md`。
//!
//! 通信の形(4 バイトの長さ + JSON、`{ id, method, params }`、`Hello`)は、管理用パイプと同じ。
//! キーは、Windows の仮想キーコードには依存しない形で送る(DLL が、この形に直す)。

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::{ClientError, Rpc};
use crate::protocol::{EngineState, ErrorBody, ErrorCode, PROTOCOL_VERSION, RequestMessage};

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
    /// 上のどれでもない、文字の出ないキー(ファンクションキーなど)
    Other,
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
}

/// Session だけを指す引数(`DeleteSession`・`Reset`・`Commit`)。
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
        }
    }

    /// 線の上の形にする。
    pub fn to_message(&self, id: u64) -> RequestMessage {
        let params = match self {
            Request::Hello(p) => serde_json::to_value(p),
            Request::CreateSession => Ok(json!({})),
            Request::DeleteSession(p) | Request::Reset(p) | Request::Commit(p) => {
                serde_json::to_value(p)
            }
            Request::TestKey(p) | Request::SendKey(p) => serde_json::to_value(p),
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
        let result: CreateSessionResult = self.call_typed(&Request::CreateSession)?;
        Ok(result.session)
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
        self.call_typed(&Request::SendKey(KeyParams {
            session,
            key,
            modifiers,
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
}

#[cfg(windows)]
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
            },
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
            params: json!({"session": 1, "key": {"kind": "teleport"}}),
        };
        assert_eq!(
            Request::from_message(&bad_key).unwrap_err().code,
            ErrorCode::InvalidRequest
        );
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
        };
        let value = serde_json::to_value(&output).unwrap();
        assert_eq!(
            value,
            json!({"consumed": true, "committed": "きょうは", "preedit": {"text": "あ", "cursor": 1, "state": "input"}, "notice": null})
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
    fn unknown_error_codes_and_new_codes_are_readable() {
        let e: ErrorBody =
            serde_json::from_value(json!({"code": "unknown_session", "message": "x"})).unwrap();
        assert_eq!(e.code, ErrorCode::UnknownSession);
        let e: ErrorBody =
            serde_json::from_value(json!({"code": "from_the_future", "message": "x"})).unwrap();
        assert_eq!(e.code, ErrorCode::Unknown);
    }
}

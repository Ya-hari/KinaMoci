//! 管理用パイプのクライアント。`Read` + `Write` なら、何の上でも動く(テストでは、メモリの上で動かす)。
//! Windows では、`ControlClient::connect()` で、ユーザーの管理用パイプにつながる。
//!
//! **時間切れ:** `connect()` でつないだクライアントは、読み書き 1 回ごとに、既定で 3 秒の時間切れがある
//! ([`ControlClient::set_timeout`] で変えられる)。サーバーが返事をしなくても、`ClientError::Timeout` で戻るので、
//! うっかり画面のスレッドで呼んでも、固まらない(それでも、重い処理は別のスレッドに置くのがよい)。
//! **時間切れになった接続は、途中まで読んだかもしれないので、使えなくなる。** そのあとの呼び出しは `Disconnected` を返す。つなぎ直すこと。

use std::io::{Read, Write};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::framing::{FrameError, read_message, write_message};
use crate::protocol::{
    AddUserWordsParams, AddUserWordsResult, EffectiveSettings, ErrorBody, HelloParams, HelloResult,
    ImportDictionaryParams, ImportDictionaryResult, PROTOCOL_VERSION, ReloadResult,
    RemoveImportedDictionaryParams, RemoveUserWordsParams, RemoveUserWordsResult, Request,
    RequestMessage, ResponseMessage, SetImportedDictionaryParams, Status, UpdateUserWordParams,
    UserWordInfo, UserWordKey, UserWordList,
};
use crate::settings::{Loaded, Settings};

/// 呼び出しの失敗。
#[derive(Debug)]
pub enum ClientError {
    /// 時間内に、サーバーの応答が返らなかった(この接続は、もう使えない。つなぎ直すこと)
    Timeout,
    /// 前の呼び出しが失敗して、この接続は、もう使えない。つなぎ直すこと
    Disconnected,
    Io(std::io::Error),
    Frame(FrameError),
    /// 応答が、約束の形ではない(JSON でない、`id` が違う、など)
    Protocol(String),
    /// サーバーが、エラーを返した
    Server(ErrorBody),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Timeout => write!(f, "サーバーの応答が、時間内に返りませんでした"),
            ClientError::Disconnected => write!(
                f,
                "前の呼び出しが失敗したので、この接続は使えません。つなぎ直してください"
            ),
            ClientError::Io(e) => write!(f, "{e}"),
            ClientError::Frame(e) => write!(f, "{e}"),
            ClientError::Protocol(m) => write!(f, "応答が読めません: {m}"),
            ClientError::Server(e) => write!(f, "サーバーのエラー: {e}"),
        }
    }
}

impl std::error::Error for ClientError {}

impl ClientError {
    /// 時間切れか。
    pub fn is_timeout(&self) -> bool {
        matches!(self, ClientError::Timeout)
    }
}

impl From<std::io::Error> for ClientError {
    fn from(e: std::io::Error) -> ClientError {
        if e.kind() == std::io::ErrorKind::TimedOut {
            ClientError::Timeout
        } else {
            ClientError::Io(e)
        }
    }
}

impl From<FrameError> for ClientError {
    fn from(e: FrameError) -> ClientError {
        match e {
            FrameError::Io(e) => e.into(),
            other => ClientError::Frame(other),
        }
    }
}

/// 要求を送って、応答を読む、共通の部分。管理用パイプのクライアント([`ControlClient`])と、IME 用パイプのクライアントが使う。
///
/// 通信の失敗(時間切れ・切断・読めない応答)のあとは、この接続は使えない(以後は [`ClientError::Disconnected`])。
/// サーバーが返したエラーは、接続を壊さない。
pub struct Rpc<T: Read + Write> {
    pub(crate) stream: T,
    next_id: u64,
    /// 通信に失敗して、使えなくなったか(サーバーが、エラーを返しただけなら、使える)
    broken: bool,
}

impl<T: Read + Write> Rpc<T> {
    pub fn new(stream: T) -> Rpc<T> {
        Rpc {
            stream,
            next_id: 1,
            broken: false,
        }
    }

    /// 下の接続(時間切れの設定など)。
    pub fn stream_mut(&mut self) -> &mut T {
        &mut self.stream
    }

    pub fn stream(&self) -> &T {
        &self.stream
    }

    /// 要求を送って、応答の `result` を返す。`build` は、要求の `id` を受け取って、要求を作る。
    /// サーバーのエラーは [`ClientError::Server`]。
    pub fn call(
        &mut self,
        build: impl FnOnce(u64) -> RequestMessage,
    ) -> Result<Value, ClientError> {
        if self.broken {
            return Err(ClientError::Disconnected);
        }
        let result = self.exchange(build);
        // サーバーが返したエラーは、接続が壊れたことではない
        if !matches!(result, Ok(_) | Err(ClientError::Server(_))) {
            self.broken = true;
        }
        result
    }

    /// `call` の結果を、型に読む。
    pub fn call_typed<R: DeserializeOwned>(
        &mut self,
        build: impl FnOnce(u64) -> RequestMessage,
    ) -> Result<R, ClientError> {
        let value = self.call(build)?;
        serde_json::from_value(value).map_err(|e| ClientError::Protocol(e.to_string()))
    }

    fn exchange(
        &mut self,
        build: impl FnOnce(u64) -> RequestMessage,
    ) -> Result<Value, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let message: RequestMessage = build(id);
        let body = serde_json::to_vec(&message).expect("JSON にできる");
        write_message(&mut self.stream, &body)?;
        let reply = read_message(&mut self.stream)?
            .ok_or_else(|| ClientError::Protocol("応答の前に、接続が閉じられました".into()))?;
        let response: ResponseMessage =
            serde_json::from_slice(&reply).map_err(|e| ClientError::Protocol(e.to_string()))?;
        if let Some(error) = response.error {
            return Err(ClientError::Server(error));
        }
        // 読めない要求への応答は、`id` が 0 になる(`docs/dev/ipc.md`)
        if response.id != id {
            return Err(ClientError::Protocol(format!(
                "`id` が違います(送った {id}、返ってきた {})",
                response.id
            )));
        }
        response
            .result
            .ok_or_else(|| ClientError::Protocol("`result` も `error` もありません".into()))
    }
}

/// 管理用パイプのクライアント。
pub struct ControlClient<T: Read + Write> {
    pub(crate) rpc: Rpc<T>,
}

impl<T: Read + Write> ControlClient<T> {
    pub fn new(stream: T) -> ControlClient<T> {
        ControlClient {
            rpc: Rpc::new(stream),
        }
    }

    /// 要求を送って、応答の `result` を返す。サーバーのエラーは [`ClientError::Server`]。
    ///
    /// 通信の失敗(時間切れ・切断・読めない応答)のあとは、この接続は使えない(以後は [`ClientError::Disconnected`])。
    pub fn call(&mut self, request: &Request) -> Result<Value, ClientError> {
        self.rpc.call(|id| request.to_message(id))
    }

    fn call_typed<R: DeserializeOwned>(&mut self, request: &Request) -> Result<R, ClientError> {
        self.rpc.call_typed(|id| request.to_message(id))
    }
    /// 最初の挨拶。つないだら、最初に呼ぶこと。
    pub fn hello(
        &mut self,
        client: &str,
        client_version: &str,
    ) -> Result<HelloResult, ClientError> {
        self.call_typed(&Request::Hello(HelloParams {
            protocol: PROTOCOL_VERSION,
            client: client.to_string(),
            client_version: client_version.to_string(),
        }))
    }

    pub fn get_status(&mut self) -> Result<Status, ClientError> {
        self.call_typed(&Request::GetStatus)
    }

    /// サーバーが、いま使っている設定(読み込みの決まりを通したあと)。
    pub fn get_effective_settings(&mut self) -> Result<Loaded, ClientError> {
        let effective: EffectiveSettings = self.call_typed(&Request::GetEffectiveSettings)?;
        Ok(Settings::from_value(&effective.settings))
    }

    /// 設定ファイルの読み直しを頼む。`settings.json` を書き換えたあとは、必ず呼ぶこと。
    pub fn reload_settings(&mut self) -> Result<ReloadResult, ClientError> {
        self.call_typed(&Request::ReloadSettings)
    }

    /// 学習を、全部忘れさせる。
    pub fn clear_learning(&mut self) -> Result<(), ClientError> {
        self.call(&Request::ClearLearning).map(|_| ())
    }

    /// 打ち間違いの記録を、全部消させる。
    pub fn clear_typo_log(&mut self) -> Result<(), ClientError> {
        self.call(&Request::ClearTypoLog).map(|_| ())
    }

    /// ユーザー辞書の一覧(登録の古い順)。
    pub fn list_user_words(&mut self) -> Result<Vec<UserWordInfo>, ClientError> {
        let list: UserWordList = self.call_typed(&Request::ListUserWords)?;
        Ok(list.words)
    }

    /// ユーザー辞書に足す。
    pub fn add_user_words(
        &mut self,
        words: Vec<UserWordInfo>,
    ) -> Result<AddUserWordsResult, ClientError> {
        self.call_typed(&Request::AddUserWords(AddUserWordsParams { words }))
    }

    /// ユーザー辞書の 1 語を直す。元の語がなければ、サーバーのエラー。
    pub fn update_user_word(
        &mut self,
        reading: &str,
        surface: &str,
        word: UserWordInfo,
    ) -> Result<(), ClientError> {
        self.call(&Request::UpdateUserWord(UpdateUserWordParams {
            reading: reading.to_string(),
            surface: surface.to_string(),
            word,
        }))
        .map(|_| ())
    }

    /// ユーザー辞書から消す。消した数を返す。
    pub fn remove_user_words(&mut self, words: Vec<UserWordKey>) -> Result<usize, ClientError> {
        let result: RemoveUserWordsResult =
            self.call_typed(&Request::RemoveUserWords(RemoveUserWordsParams { words }))?;
        Ok(result.removed)
    }

    /// ファイル `path`(絶対パス)から、辞書を取り込み始めさせる。進み具合は `get_status` の `imported`。
    pub fn import_dictionary(&mut self, path: &str, name: &str) -> Result<String, ClientError> {
        let result: ImportDictionaryResult =
            self.call_typed(&Request::ImportDictionary(ImportDictionaryParams {
                path: path.to_string(),
                name: name.to_string(),
            }))?;
        Ok(result.id)
    }

    /// 取り込んだ辞書をオン・オフする。
    pub fn set_imported_dictionary(&mut self, id: &str, enabled: bool) -> Result<(), ClientError> {
        self.call(&Request::SetImportedDictionary(
            SetImportedDictionaryParams {
                id: id.to_string(),
                enabled,
            },
        ))
        .map(|_| ())
    }

    /// 取り込んだ辞書を消す。
    pub fn remove_imported_dictionary(&mut self, id: &str) -> Result<(), ClientError> {
        self.call(&Request::RemoveImportedDictionary(
            RemoveImportedDictionaryParams { id: id.to_string() },
        ))
        .map(|_| ())
    }

    /// サーバーを終了させる。
    pub fn shutdown(&mut self) -> Result<(), ClientError> {
        self.call(&Request::Shutdown).map(|_| ())
    }
}

#[cfg(any(windows, unix))]
impl ControlClient<crate::pipe_stream::PipeStream> {
    /// このユーザーの管理用パイプに、既定の時間切れ(3 秒)でつなぐ。サーバーが動いていなければ、`NotFound`。
    pub fn connect() -> std::io::Result<ControlClient<crate::pipe_stream::PipeStream>> {
        ControlClient::connect_to(&crate::pipe::control_pipe_path()?)
    }

    /// 名前を指定して、既定の時間切れ(3 秒)でつなぐ(テスト用)。
    pub fn connect_to(
        path: &str,
    ) -> std::io::Result<ControlClient<crate::pipe_stream::PipeStream>> {
        crate::pipe_stream::PipeStream::connect_to(path, crate::pipe_stream::DEFAULT_TIMEOUT)
            .map(ControlClient::new)
    }

    /// 読み書き 1 回ごとの時間切れを変える。
    pub fn set_timeout(&mut self, timeout: std::time::Duration) {
        self.rpc.stream.set_timeout(timeout);
    }

    /// いまの、時間切れ。
    pub fn timeout(&self) -> std::time::Duration {
        self.rpc.stream.timeout()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::framing::write_message;
    use serde_json::json;
    use std::io::Cursor;

    /// 用意しておいた応答を返し、送られた要求を貯める、メモリ上の相手。
    struct Fake {
        replies: Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.replies.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn fake(responses: &[Value]) -> ControlClient<Fake> {
        let mut bytes = Vec::new();
        for r in responses {
            write_message(&mut bytes, serde_json::to_string(r).unwrap().as_bytes()).unwrap();
        }
        ControlClient::new(Fake {
            replies: Cursor::new(bytes),
            sent: Vec::new(),
        })
    }

    #[test]
    fn hello_sends_the_protocol_version_and_parses_the_result() {
        let mut client =
            fake(&[json!({"id": 1, "result": {"protocol": 1, "server_version": "0.1.0"}})]);
        let result = client.hello("kinamoci-settings", "9.9").unwrap();
        assert_eq!(result.server_version, "0.1.0");
        // 送った要求を読み返す(最初の 4 バイトは、長さ)
        let sent = &client.rpc.stream.sent[4..];
        let request: RequestMessage = serde_json::from_slice(sent).unwrap();
        assert_eq!(request.method, "Hello");
        assert_eq!(request.params["protocol"], 1);
        assert_eq!(request.params["client"], "kinamoci-settings");
    }

    #[test]
    fn server_errors_are_reported_with_their_code() {
        let mut client = fake(&[
            json!({"id": 1, "error": {"code": "hello_required", "message": "先に Hello を"}}),
        ]);
        match client.get_status() {
            Err(ClientError::Server(e)) => {
                assert_eq!(e.code, crate::protocol::ErrorCode::HelloRequired)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn mismatched_ids_and_closed_connections_are_protocol_errors() {
        let mut client = fake(&[json!({"id": 99, "result": {}})]);
        assert!(matches!(
            client.reload_settings(),
            Err(ClientError::Protocol(_))
        ));
        let mut client = fake(&[]);
        assert!(matches!(client.shutdown(), Err(ClientError::Protocol(_))));
    }

    #[test]
    fn a_failed_call_makes_the_client_unusable_but_server_errors_do_not() {
        // サーバーのエラーは、接続を壊さない(続けて呼べる)
        let mut client = fake(&[
            json!({"id": 1, "error": {"code": "unknown_method", "message": "x"}}),
            json!({"id": 2, "result": {"warnings": []}}),
        ]);
        assert!(matches!(client.get_status(), Err(ClientError::Server(_))));
        assert!(client.reload_settings().is_ok());

        // 通信の失敗(`id` の食い違い)のあとは、使えない。2 回目は、何も送らない
        let mut client = fake(&[
            json!({"id": 99, "result": {}}),
            json!({"id": 2, "result": {}}),
        ]);
        assert!(matches!(client.shutdown(), Err(ClientError::Protocol(_))));
        let sent_after_first = client.rpc.stream.sent.len();
        assert!(matches!(client.shutdown(), Err(ClientError::Disconnected)));
        assert_eq!(client.rpc.stream.sent.len(), sent_after_first);
    }

    #[test]
    fn timed_out_io_errors_become_timeouts() {
        let e: ClientError = std::io::Error::new(std::io::ErrorKind::TimedOut, "x").into();
        assert!(e.is_timeout());
        let e: ClientError =
            FrameError::Io(std::io::Error::new(std::io::ErrorKind::TimedOut, "x")).into();
        assert!(e.is_timeout());
        let e: ClientError = FrameError::Truncated.into();
        assert!(!e.is_timeout());
    }
    #[test]
    fn effective_settings_are_parsed_with_the_same_rules() {
        let settings = Settings::default().to_value();
        let mut client = fake(&[json!({"id": 1, "result": {"settings": settings}})]);
        let loaded = client.get_effective_settings().unwrap();
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warnings.is_empty());
    }
}

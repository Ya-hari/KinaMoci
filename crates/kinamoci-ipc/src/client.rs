//! 管理用パイプのクライアント。`Read` + `Write` なら、何の上でも動く(テストでは、メモリの上で動かす)。
//! Windows では、`ControlClient::connect()` で、ユーザーの管理用パイプにつながる。
//!
//! 応答を待つ間は、ブロックする(読み取りに、時間切れはない)。画面を止めたくない設定画面は、別のスレッドで呼ぶこと。

use std::io::{Read, Write};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::framing::{FrameError, read_message, write_message};
use crate::protocol::{
    EffectiveSettings, ErrorBody, HelloParams, HelloResult, PROTOCOL_VERSION, ReloadResult,
    Request, RequestMessage, ResponseMessage, Status,
};
use crate::settings::{Loaded, Settings};

/// 呼び出しの失敗。
#[derive(Debug)]
pub enum ClientError {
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
            ClientError::Io(e) => write!(f, "{e}"),
            ClientError::Frame(e) => write!(f, "{e}"),
            ClientError::Protocol(m) => write!(f, "応答が読めません: {m}"),
            ClientError::Server(e) => write!(f, "サーバーのエラー: {e}"),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<std::io::Error> for ClientError {
    fn from(e: std::io::Error) -> ClientError {
        ClientError::Io(e)
    }
}

impl From<FrameError> for ClientError {
    fn from(e: FrameError) -> ClientError {
        ClientError::Frame(e)
    }
}

pub struct ControlClient<T: Read + Write> {
    stream: T,
    next_id: u64,
}

impl<T: Read + Write> ControlClient<T> {
    pub fn new(stream: T) -> ControlClient<T> {
        ControlClient { stream, next_id: 1 }
    }

    /// 要求を送って、応答の `result` を返す。サーバーのエラーは [`ClientError::Server`]。
    pub fn call(&mut self, request: &Request) -> Result<Value, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let message: RequestMessage = request.to_message(id);
        let body = serde_json::to_vec(&message).expect("JSON にできる");
        write_message(&mut self.stream, &body)?;
        let reply = read_message(&mut self.stream)?
            .ok_or_else(|| ClientError::Protocol("応答の前に、接続が閉じられました".into()))?;
        let response: ResponseMessage =
            serde_json::from_slice(&reply).map_err(|e| ClientError::Protocol(e.to_string()))?;
        if let Some(error) = response.error {
            return Err(ClientError::Server(error));
        }
        // 読めない要求への応答は、`id` が 0 になる(`docs/ipc.md`)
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

    fn call_typed<R: DeserializeOwned>(&mut self, request: &Request) -> Result<R, ClientError> {
        let value = self.call(request)?;
        serde_json::from_value(value).map_err(|e| ClientError::Protocol(e.to_string()))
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

    /// サーバーを終了させる。
    pub fn shutdown(&mut self) -> Result<(), ClientError> {
        self.call(&Request::Shutdown).map(|_| ())
    }
}

#[cfg(windows)]
impl ControlClient<std::fs::File> {
    /// このユーザーの管理用パイプにつなぐ。サーバーが動いていなければ、`NotFound`。
    pub fn connect() -> std::io::Result<ControlClient<std::fs::File>> {
        ControlClient::connect_to(&crate::pipe::control_pipe_path()?)
    }

    /// 名前を指定してつなぐ(テスト用)。ほかの接続で、パイプが埋まっているときは、500 ミリ秒まで待つ。
    pub fn connect_to(path: &str) -> std::io::Result<ControlClient<std::fs::File>> {
        const ERROR_PIPE_BUSY: i32 = 231;
        let started = std::time::Instant::now();
        loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
            {
                Ok(file) => return Ok(ControlClient::new(file)),
                Err(e)
                    if e.raw_os_error() == Some(ERROR_PIPE_BUSY)
                        && started.elapsed() < std::time::Duration::from_millis(500) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        }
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
        let sent = &client.stream.sent[4..];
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
    fn effective_settings_are_parsed_with_the_same_rules() {
        let settings = Settings::default().to_value();
        let mut client = fake(&[json!({"id": 1, "result": {"settings": settings}})]);
        let loaded = client.get_effective_settings().unwrap();
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warnings.is_empty());
    }
}

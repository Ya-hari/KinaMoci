//! 1 つの接続の処理。挨拶(`Hello`)・要求の振り分け・エラー応答。形は `docs/ipc.md`。
//!
//! `Read` + `Write` なら何の上でも動く(本番は名前付きパイプ、テストはメモリ)。

use std::io::{self, Read, Write};

use kinamoci_ipc::framing::{FrameError, read_message, write_message};
use kinamoci_ipc::protocol::{
    ErrorBody, ErrorCode, HelloResult, PROTOCOL_VERSION, ReloadResult, Request, RequestMessage,
    ResponseMessage, SUPPORTED_PROTOCOLS,
};
use serde_json::json;

use crate::log;
use crate::state::ServerState;

/// 要求 1 つの処理の結果。`close` が true なら、応答を返したあと、接続を閉じる。
pub(crate) struct Outcome {
    pub(crate) response: ResponseMessage,
    pub(crate) close: bool,
}

pub(crate) fn reply(response: ResponseMessage) -> Outcome {
    Outcome {
        response,
        close: false,
    }
}

fn dispatch(state: &ServerState, hello_done: &mut bool, message: &RequestMessage) -> Outcome {
    let id = message.id;
    let request = match Request::from_message(message) {
        Ok(request) => request,
        Err(error) => return reply(ResponseMessage::err(id, error)),
    };
    if !*hello_done && !matches!(request, Request::Hello(_)) {
        return reply(ResponseMessage::err(
            id,
            ErrorBody::new(ErrorCode::HelloRequired, "最初に Hello を送ってください"),
        ));
    }
    match request {
        Request::Hello(params) => {
            if SUPPORTED_PROTOCOLS.contains(&params.protocol) {
                *hello_done = true;
                log!(
                    "hello: client={} {} protocol={}",
                    params.client,
                    params.client_version,
                    params.protocol
                );
                let result = HelloResult {
                    protocol: params.protocol,
                    server_version: state.version().to_string(),
                };
                reply(ResponseMessage::ok(
                    id,
                    serde_json::to_value(result).expect("JSON にできる"),
                ))
            } else {
                log!(
                    "hello: unsupported protocol {} from {}",
                    params.protocol,
                    params.client
                );
                let mut error = ErrorBody::new(
                    ErrorCode::UnsupportedProtocol,
                    format!(
                        "protocol {} には対応していません(対応: {SUPPORTED_PROTOCOLS:?}、このサーバーの版: {PROTOCOL_VERSION})",
                        params.protocol
                    ),
                );
                error.data = Some(json!({ "supported": SUPPORTED_PROTOCOLS }));
                Outcome {
                    response: ResponseMessage::err(id, error),
                    close: true,
                }
            }
        }
        Request::GetStatus => reply(ResponseMessage::ok(
            id,
            serde_json::to_value(state.status()).expect("JSON にできる"),
        )),
        Request::GetEffectiveSettings => reply(ResponseMessage::ok(
            id,
            json!({ "settings": state.effective_settings() }),
        )),
        Request::ReloadSettings => {
            let warnings = state.reload();
            log!("reload settings: {} warning(s)", warnings.len());
            reply(ResponseMessage::ok(
                id,
                serde_json::to_value(ReloadResult { warnings }).expect("JSON にできる"),
            ))
        }
        Request::Shutdown => {
            log!("shutdown requested");
            state.request_shutdown();
            Outcome {
                response: ResponseMessage::ok(id, json!({})),
                close: true,
            }
        }
    }
}

pub(crate) fn send<S: Write>(stream: &mut S, response: &ResponseMessage) -> io::Result<()> {
    let body = serde_json::to_vec(response).expect("JSON にできる");
    write_message(stream, &body)
}

/// 接続の共通のループ: 要求を 1 つ読み、`handle` で処理して、応答を返す。相手が閉じるまで(または `close` が来るまで)繰り返す。
/// 要求は 1 つずつ、応答を返してから、次を読む。読めない要求・大きすぎる要求への応答は、ここで返す。
pub(crate) fn serve_loop<S: Read + Write>(
    stream: &mut S,
    mut handle: impl FnMut(&RequestMessage) -> Outcome,
) -> io::Result<()> {
    loop {
        let body = match read_message(stream) {
            Ok(Some(body)) => body,
            // 相手が閉じた
            Ok(None) | Err(FrameError::Truncated) => return Ok(()),
            Err(FrameError::TooLarge(len)) => {
                // 中身は読まずに、エラーを返して、切る(読み飛ばすと、区切りが分からなくなる)
                let error = ErrorBody::new(
                    ErrorCode::TooLarge,
                    format!("メッセージが大きすぎます({len} バイト)"),
                );
                let _ = send(stream, &ResponseMessage::err(0, error));
                return Ok(());
            }
            Err(FrameError::Io(e)) => return Err(e),
        };
        let message: RequestMessage = match serde_json::from_slice(&body) {
            Ok(message) => message,
            Err(e) => {
                // 読めない要求の応答の `id` は 0
                let error =
                    ErrorBody::new(ErrorCode::InvalidRequest, format!("要求が読めません: {e}"));
                send(stream, &ResponseMessage::err(0, error))?;
                continue;
            }
        };
        let outcome = handle(&message);
        send(stream, &outcome.response)?;
        if outcome.close {
            return Ok(());
        }
    }
}

/// 管理用パイプの接続を、相手が閉じるまで処理する。
pub fn serve_connection<S: Read + Write>(stream: &mut S, state: &ServerState) -> io::Result<()> {
    let mut hello_done = false;
    serve_loop(stream, |message| dispatch(state, &mut hello_done, message))
}
#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_ipc::client::ControlClient;
    use kinamoci_ipc::protocol::EngineState;
    use serde_json::Value;
    use std::path::PathBuf;

    /// 用意した入力を読ませ、書かれたものを貯める、メモリ上の接続。
    struct Duplex {
        input: io::Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Duplex {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Duplex {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.output.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn frames(bodies: &[&str]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for body in bodies {
            write_message(&mut bytes, body.as_bytes()).unwrap();
        }
        bytes
    }

    /// 入力を全部読ませて、返ってきた応答(JSON)の一覧を返す。
    fn run(state: &ServerState, input: Vec<u8>) -> Vec<Value> {
        let mut duplex = Duplex {
            input: io::Cursor::new(input),
            output: Vec::new(),
        };
        serve_connection(&mut duplex, state).unwrap();
        let mut reader = io::Cursor::new(duplex.output);
        let mut responses = Vec::new();
        while let Some(body) = read_message(&mut reader).unwrap() {
            responses.push(serde_json::from_slice(&body).unwrap());
        }
        responses
    }

    fn state() -> ServerState {
        ServerState::new("9.9.9", None)
    }

    const HELLO: &str = r#"{"id":1,"method":"Hello","params":{"protocol":1,"client":"test"}}"#;

    #[test]
    fn requests_before_hello_are_refused() {
        let responses = run(
            &state(),
            frames(&[
                r#"{"id":1,"method":"GetStatus"}"#,
                HELLO,
                r#"{"id":2,"method":"GetStatus"}"#,
            ]),
        );
        assert_eq!(responses[0]["error"]["code"], "hello_required");
        assert_eq!(responses[0]["id"], 1);
        // Hello のあとは、通る
        assert_eq!(responses[1]["result"]["server_version"], "9.9.9");
        assert_eq!(responses[2]["result"]["engine"], "not_connected");
    }

    #[test]
    fn unsupported_protocol_is_refused_and_the_connection_closes() {
        let responses = run(
            &state(),
            frames(&[
                r#"{"id":1,"method":"Hello","params":{"protocol":99,"client":"future"}}"#,
                // 閉じたあとの要求は、処理されない
                r#"{"id":2,"method":"GetStatus"}"#,
            ]),
        );
        assert_eq!(responses.len(), 1);
        assert_eq!(responses[0]["error"]["code"], "unsupported_protocol");
        assert_eq!(responses[0]["error"]["data"]["supported"], json!([1]));
    }

    #[test]
    fn unknown_methods_and_bad_json_do_not_break_the_connection() {
        let responses = run(
            &state(),
            frames(&[
                HELLO,
                r#"{"id":5,"method":"Nope"}"#,
                "{ not json",
                r#"{"id":6,"method":"GetStatus"}"#,
            ]),
        );
        assert_eq!(responses[1]["error"]["code"], "unknown_method");
        assert_eq!(responses[1]["id"], 5);
        // 読めない要求の応答の id は 0
        assert_eq!(responses[2]["error"]["code"], "invalid_request");
        assert_eq!(responses[2]["id"], 0);
        // そのあとも、続けられる
        assert_eq!(responses[3]["id"], 6);
        assert!(responses[3]["result"].is_object());
    }

    #[test]
    fn too_large_message_gets_an_error_and_closes() {
        let mut input = frames(&[HELLO]);
        input.extend_from_slice(&(kinamoci_ipc::framing::MAX_MESSAGE_BYTES + 1).to_le_bytes());
        input.extend_from_slice(b"ignored");
        let responses = run(&state(), input);
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[1]["error"]["code"], "too_large");
        assert_eq!(responses[1]["id"], 0);
    }

    #[test]
    fn shutdown_sets_the_flag_and_closes() {
        let state = state();
        let responses = run(
            &state,
            frames(&[
                HELLO,
                r#"{"id":2,"method":"Shutdown"}"#,
                r#"{"id":3,"method":"GetStatus"}"#,
            ]),
        );
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[1]["result"], json!({}));
        assert!(state.shutdown_requested());
    }

    fn temp_settings(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kinamoci-server-serve-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, text).unwrap();
        path
    }

    /// 設定画面が、設定を書き換えて、ReloadSettings を送る流れ(`docs/settings.md`)を、実際の書き込みで確かめる。
    #[test]
    fn writing_the_file_then_reload_applies_the_new_settings() {
        use kinamoci_ipc::settings::{Settings, Theme, save};
        let path = temp_settings("flow", r#"{"format":"kinamoci-settings","version":1}"#);
        let state = ServerState::new("0", Some(path.clone()));
        assert_eq!(state.settings().appearance.theme, Theme::Light);

        // 設定画面の側: 保存してから、ReloadSettings を送る
        let mut settings = Settings::default();
        settings.appearance.theme = Theme::Dark;
        settings.appearance.candidate_window.page_size = 5;
        save(&path, &settings).unwrap();

        let responses = run(
            &state,
            frames(&[
                HELLO,
                r#"{"id":2,"method":"ReloadSettings"}"#,
                r#"{"id":3,"method":"GetEffectiveSettings"}"#,
                r#"{"id":4,"method":"GetStatus"}"#,
            ]),
        );
        assert_eq!(responses[1]["result"]["warnings"], json!([]));
        let effective = &responses[2]["result"]["settings"];
        assert_eq!(effective["appearance"]["theme"], "dark");
        assert_eq!(effective["appearance"]["candidate_window"]["page_size"], 5);
        assert_eq!(effective["format"], "kinamoci-settings");
        assert_eq!(
            responses[3]["result"]["settings"]["path"],
            path.display().to_string()
        );
    }

    #[test]
    fn reload_reports_discarded_items_in_the_response() {
        let path = temp_settings(
            "warn",
            r##"{"format":"kinamoci-settings","version":1,"appearance":{"accent":"nope","theme":"dark"}}"##,
        );
        let state = ServerState::new("0", Some(path));
        let responses = run(
            &state,
            frames(&[HELLO, r#"{"id":2,"method":"ReloadSettings"}"#]),
        );
        let warnings = responses[1]["result"]["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0]["key"], "appearance.accent");
        // 正しい項目は使われる
        assert_eq!(
            state.settings().appearance.theme,
            kinamoci_ipc::settings::Theme::Dark
        );
    }

    /// クライアントの部品(`kinamoci-ipc`)と、サーバーの部品を、メモリの上でつなぐ(本番の流れの確認)。
    #[test]
    fn the_client_library_talks_to_the_server_logic() {
        // 要求を、サーバーに処理させて、その応答だけを、クライアントに読ませる
        // (実際には、id を 1、2 として送る)
        let requests = frames(&[HELLO, r#"{"id":2,"method":"GetStatus"}"#]);
        let state = ServerState::new("1.0.0", None);
        let mut duplex = Duplex {
            input: io::Cursor::new(requests),
            output: Vec::new(),
        };
        serve_connection(&mut duplex, &state).unwrap();

        // 応答だけを、クライアントに読ませる(書き込みは、捨てる)
        struct ReplayOnly(io::Cursor<Vec<u8>>);
        impl Read for ReplayOnly {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0.read(buf)
            }
        }
        impl Write for ReplayOnly {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut client = ControlClient::new(ReplayOnly(io::Cursor::new(duplex.output)));
        let hello = client.hello("lib", "").unwrap();
        assert_eq!(hello.server_version, "1.0.0");
        let status = client.get_status().unwrap();
        assert_eq!(status.engine, EngineState::NotConnected);
    }
}

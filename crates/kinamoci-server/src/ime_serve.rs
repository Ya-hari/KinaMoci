//! IME 用パイプの接続の処理。Session・キー・変換。形と動きは `docs/ime.md`。
//!
//! 1 つの接続(DLL の 1 回の起動)が、いくつかの Session を持つ(上限 16)。接続が切れたら、Session も消える。
//! `Read` + `Write` なら何の上でも動く(本番は名前付きパイプ、テストはメモリ)。
//!
//! **打った文字・確定した文字は、ログに書かない**(プライバシーのため)。書くのは、挨拶と、Session の数だけ。

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::{Arc, OnceLock};

use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{self, Session};
use kinamoci_ipc::ime::{
    self, CreateSessionResult, HelloResult, KeyParams, MAX_SESSIONS, Request, SessionParams,
    TestKeyResult,
};
use kinamoci_ipc::protocol::{
    ErrorBody, ErrorCode, PROTOCOL_VERSION, RequestMessage, ResponseMessage, SUPPORTED_PROTOCOLS,
};
#[cfg(test)]
use serde_json::Value;
use serde_json::json;

use crate::log;
use crate::serve::{Outcome, reply, serve_loop};
use crate::state::ServerState;

/// ローマ字の表は、どの Session でも同じなので、1 度だけ作る。
fn romaji_table() -> Arc<RomajiTable> {
    static TABLE: OnceLock<Arc<RomajiTable>> = OnceLock::new();
    Arc::clone(TABLE.get_or_init(|| Arc::new(RomajiTable::builtin())))
}

fn to_core_key(key: ime::Key) -> session::Key {
    use ime::Key as W;
    use session::Key as C;
    match key {
        W::Char { ch } => C::Char(ch),
        W::Space => C::Space,
        W::Enter => C::Enter,
        W::Backspace => C::Backspace,
        W::Delete => C::Delete,
        W::Escape => C::Escape,
        W::Tab => C::Tab,
        W::Left => C::Left,
        W::Right => C::Right,
        W::Up => C::Up,
        W::Down => C::Down,
        W::Home => C::Home,
        W::End => C::End,
        W::PageUp => C::PageUp,
        W::PageDown => C::PageDown,
        W::Other => C::Other,
    }
}

fn to_core_event(params: &KeyParams) -> session::KeyEvent {
    session::KeyEvent::with(
        to_core_key(params.key),
        session::Modifiers {
            ctrl: params.modifiers.ctrl,
            alt: params.modifiers.alt,
            shift: params.modifiers.shift,
        },
    )
}

fn to_wire(output: session::Output) -> ime::Output {
    ime::Output {
        consumed: output.consumed,
        committed: output.committed,
        preedit: output.preedit.map(|p| ime::Preedit {
            text: p.text,
            cursor: p.cursor,
            state: match p.state {
                session::PreeditState::Input => ime::PreeditState::Input,
                session::PreeditState::Converting => ime::PreeditState::Converting,
            },
        }),
        notice: output.notice.map(|n| match n {
            session::Notice::EngineNotReady => ime::Notice::EngineNotReady,
        }),
    }
}

/// 1 つの接続の状態。
struct ImeConnection {
    hello_done: bool,
    sessions: HashMap<u64, Session>,
    next_session: u64,
}

fn error(id: u64, code: ErrorCode, message: impl Into<String>) -> Outcome {
    reply(ResponseMessage::err(id, ErrorBody::new(code, message)))
}

fn ok<T: serde::Serialize>(id: u64, result: &T) -> Outcome {
    reply(ResponseMessage::ok(
        id,
        serde_json::to_value(result).expect("JSON にできる"),
    ))
}

impl ImeConnection {
    fn new() -> ImeConnection {
        ImeConnection {
            hello_done: false,
            sessions: HashMap::new(),
            next_session: 1,
        }
    }

    fn dispatch(&mut self, state: &ServerState, message: &RequestMessage) -> Outcome {
        let id = message.id;
        let request = match Request::from_message(message) {
            Ok(request) => request,
            Err(e) => return reply(ResponseMessage::err(id, e)),
        };
        if !self.hello_done && !matches!(request, Request::Hello(_)) {
            return error(
                id,
                ErrorCode::HelloRequired,
                "最初に Hello を送ってください",
            );
        }
        match request {
            Request::Hello(params) => {
                if SUPPORTED_PROTOCOLS.contains(&params.protocol) {
                    self.hello_done = true;
                    log!(
                        "ime hello: client={} {} app={} protocol={}",
                        params.client,
                        params.client_version,
                        params.app.as_deref().unwrap_or("?"),
                        params.protocol
                    );
                    ok(
                        id,
                        &HelloResult {
                            protocol: params.protocol,
                            server_version: state.version().to_string(),
                            engine: state.engine_state(),
                        },
                    )
                } else {
                    let mut e = ErrorBody::new(
                        ErrorCode::UnsupportedProtocol,
                        format!(
                            "protocol {} には対応していません(対応: {SUPPORTED_PROTOCOLS:?}、このサーバーの版: {PROTOCOL_VERSION})",
                            params.protocol
                        ),
                    );
                    e.data = Some(json!({ "supported": SUPPORTED_PROTOCOLS }));
                    Outcome {
                        response: ResponseMessage::err(id, e),
                        close: true,
                    }
                }
            }
            Request::CreateSession => {
                if self.sessions.len() >= MAX_SESSIONS {
                    return error(
                        id,
                        ErrorCode::TooManySessions,
                        format!("Session が上限({MAX_SESSIONS})に達しています"),
                    );
                }
                let session = self.next_session;
                self.next_session += 1;
                self.sessions.insert(session, Session::new(romaji_table()));
                ok(id, &CreateSessionResult { session })
            }
            Request::DeleteSession(SessionParams { session }) => {
                match self.sessions.remove(&session) {
                    Some(_) => reply(ResponseMessage::ok(id, json!({}))),
                    None => unknown_session(id, session),
                }
            }
            Request::TestKey(params) => match self.sessions.get(&params.session) {
                Some(s) => ok(
                    id,
                    &TestKeyResult {
                        eaten: s.test_key(&to_core_event(&params)),
                    },
                ),
                None => unknown_session(id, params.session),
            },
            Request::SendKey(params) => match self.sessions.get_mut(&params.session) {
                Some(s) => {
                    // 変換器は、呼び出しごとに、いま使えるものを渡す(読み込み中なら、None)
                    let engine = state.engine();
                    ok(
                        id,
                        &to_wire(s.send_key(&to_core_event(&params), engine.as_deref())),
                    )
                }
                None => unknown_session(id, params.session),
            },
            Request::Reset(SessionParams { session }) => match self.sessions.get_mut(&session) {
                Some(s) => {
                    s.reset();
                    reply(ResponseMessage::ok(id, json!({})))
                }
                None => unknown_session(id, session),
            },
            Request::Commit(SessionParams { session }) => match self.sessions.get_mut(&session) {
                Some(s) => ok(id, &to_wire(s.commit())),
                None => unknown_session(id, session),
            },
        }
    }
}

fn unknown_session(id: u64, session: u64) -> Outcome {
    error(
        id,
        ErrorCode::UnknownSession,
        format!("知らない Session です: {session}"),
    )
}

/// IME 用パイプの接続を、相手が閉じるまで処理する。
pub fn serve_ime_connection<S: Read + Write>(
    stream: &mut S,
    state: &ServerState,
) -> io::Result<()> {
    let mut connection = ImeConnection::new();
    let result = serve_loop(stream, |message| connection.dispatch(state, message));
    if connection.hello_done {
        log!(
            "ime connection closed ({} session(s))",
            connection.sessions.len()
        );
    }
    result
}

/// `ResponseMessage` の `result` を取り出す(テスト用)。
#[cfg(test)]
fn result_of(response: &ResponseMessage) -> &Value {
    response
        .result
        .as_ref()
        .unwrap_or_else(|| panic!("エラーでした: {:?}", response.error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_core::testutil::mini;
    use kinamoci_ipc::framing::{read_message, write_message};
    use kinamoci_ipc::ime::{HelloParams, Key, Modifiers, Output, PreeditState};
    use kinamoci_ipc::protocol::{DictionaryInfo, EngineState};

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

    /// 要求の並びを送って、返ってきた応答を、全部返す。
    fn run(state: &ServerState, requests: &[Request]) -> Vec<ResponseMessage> {
        let mut bytes = Vec::new();
        for (i, request) in requests.iter().enumerate() {
            let body = serde_json::to_vec(&request.to_message(i as u64 + 1)).unwrap();
            write_message(&mut bytes, &body).unwrap();
        }
        run_bytes(state, bytes)
    }

    fn run_bytes(state: &ServerState, bytes: Vec<u8>) -> Vec<ResponseMessage> {
        let mut duplex = Duplex {
            input: io::Cursor::new(bytes),
            output: Vec::new(),
        };
        serve_ime_connection(&mut duplex, state).unwrap();
        let mut reader = io::Cursor::new(duplex.output);
        let mut responses = Vec::new();
        while let Some(body) = read_message(&mut reader).unwrap() {
            responses.push(serde_json::from_slice(&body).unwrap());
        }
        responses
    }

    fn hello() -> Request {
        Request::Hello(HelloParams {
            protocol: 1,
            client: "test".into(),
            client_version: "0".into(),
            app: Some("Test.exe".into()),
        })
    }

    fn state_with_engine() -> ServerState {
        let state = ServerState::new("9.9.9", None);
        state.set_engine(
            mini(),
            vec![DictionaryInfo {
                id: "mini".into(),
                name: "Mini".into(),
            }],
        );
        state
    }

    fn send(session: u64, key: Key) -> Request {
        Request::SendKey(KeyParams {
            session,
            key,
            modifiers: Modifiers::default(),
        })
    }

    fn test_key(session: u64, key: Key) -> Request {
        Request::TestKey(KeyParams {
            session,
            key,
            modifiers: Modifiers::default(),
        })
    }

    fn chars(session: u64, text: &str) -> Vec<Request> {
        text.chars()
            .map(|c| send(session, Key::Char { ch: c }))
            .collect()
    }

    fn output(response: &ResponseMessage) -> Output {
        serde_json::from_value(result_of(response).clone()).unwrap()
    }

    #[test]
    fn hello_is_required_and_reports_the_engine_state() {
        let state = state_with_engine();
        let responses = run(
            &state,
            &[Request::CreateSession, hello(), Request::CreateSession],
        );
        assert_eq!(
            responses[0].error.as_ref().unwrap().code,
            ErrorCode::HelloRequired
        );
        assert_eq!(result_of(&responses[1])["server_version"], "9.9.9");
        assert_eq!(result_of(&responses[1])["engine"], "running");
        assert_eq!(result_of(&responses[2])["session"], 1);
        // まだ載っていないときは not_connected
        let responses = run(&ServerState::new("1", None), &[hello()]);
        assert_eq!(result_of(&responses[0])["engine"], "not_connected");
    }

    #[test]
    fn unsupported_protocol_closes_the_connection() {
        let bad = Request::Hello(HelloParams {
            protocol: 99,
            client: "future".into(),
            client_version: String::new(),
            app: None,
        });
        let responses = run(&state_with_engine(), &[bad, Request::CreateSession]);
        assert_eq!(responses.len(), 1);
        assert_eq!(
            responses[0].error.as_ref().unwrap().code,
            ErrorCode::UnsupportedProtocol
        );
    }

    #[test]
    fn typing_converting_and_committing_over_the_protocol() {
        let state = state_with_engine();
        let mut requests = vec![hello(), Request::CreateSession];
        requests.extend(chars(1, "kyouha"));
        requests.push(send(1, Key::Space));
        requests.push(test_key(1, Key::Space));
        requests.push(send(1, Key::Enter));
        let responses = run(&state, &requests);

        // 6 文字目の結果: 入力中の「きょうは」
        let typed = output(&responses[7]);
        assert!(typed.consumed);
        let preedit = typed.preedit.unwrap();
        assert_eq!(
            (preedit.text.as_str(), preedit.state, preedit.cursor),
            ("きょうは", PreeditState::Input, 4)
        );
        // Space: 変換
        let converted = output(&responses[8]).preedit.unwrap();
        assert_eq!(
            (converted.text.as_str(), converted.state),
            ("今日は", PreeditState::Converting)
        );
        // TestKey: 変換中の Space も、受け取る
        assert_eq!(result_of(&responses[9])["eaten"], true);
        // Enter: 確定
        let committed = output(&responses[10]);
        assert_eq!(committed.committed.as_deref(), Some("今日は"));
        assert!(committed.preedit.is_none() && committed.consumed);
    }

    #[test]
    fn without_an_engine_space_commits_the_reading_with_a_notice() {
        let state = ServerState::new("1", None);
        let mut requests = vec![hello(), Request::CreateSession];
        requests.extend(chars(1, "kyouha"));
        requests.push(send(1, Key::Space));
        let responses = run(&state, &requests);
        let out = output(responses.last().unwrap());
        assert_eq!(out.committed.as_deref(), Some("きょうは"));
        assert_eq!(out.notice, Some(ime::Notice::EngineNotReady));
        assert!(out.preedit.is_none());
    }

    #[test]
    fn test_key_does_not_change_the_state_and_non_input_keys_pass() {
        let state = state_with_engine();
        let responses = run(
            &state,
            &[
                hello(),
                Request::CreateSession,
                test_key(1, Key::Char { ch: 'k' }),
                test_key(1, Key::Char { ch: '1' }),
                // TestKey では、入力は始まらない。入力中でないとき、Space・Enter は、アプリに渡す
                send(1, Key::Space),
                send(1, Key::Enter),
            ],
        );
        assert_eq!(result_of(&responses[2])["eaten"], true);
        assert_eq!(result_of(&responses[3])["eaten"], false);
        for r in &responses[4..] {
            assert!(!output(r).consumed);
        }
    }

    #[test]
    fn unknown_sessions_are_errors_and_deleted_sessions_are_gone() {
        let state = state_with_engine();
        let responses = run(
            &state,
            &[
                hello(),
                send(7, Key::Space),
                Request::CreateSession,
                Request::DeleteSession(SessionParams { session: 1 }),
                send(1, Key::Space),
                Request::DeleteSession(SessionParams { session: 1 }),
                Request::Reset(SessionParams { session: 1 }),
                Request::Commit(SessionParams { session: 1 }),
            ],
        );
        assert_eq!(
            responses[1].error.as_ref().unwrap().code,
            ErrorCode::UnknownSession
        );
        assert!(responses[3].result.is_some());
        for r in &responses[4..] {
            assert_eq!(r.error.as_ref().unwrap().code, ErrorCode::UnknownSession);
        }
    }

    #[test]
    fn the_number_of_sessions_is_limited_per_connection() {
        let state = state_with_engine();
        let mut requests = vec![hello()];
        requests.extend((0..MAX_SESSIONS + 1).map(|_| Request::CreateSession));
        requests.push(Request::DeleteSession(SessionParams { session: 3 }));
        requests.push(Request::CreateSession);
        let responses = run(&state, &requests);
        assert!(
            responses[1..=MAX_SESSIONS]
                .iter()
                .all(|r| r.result.is_some())
        );
        assert_eq!(
            responses[MAX_SESSIONS + 1].error.as_ref().unwrap().code,
            ErrorCode::TooManySessions
        );
        // 1 つ消せば、また作れる
        assert!(responses.last().unwrap().result.is_some());
    }

    #[test]
    fn reset_and_commit_work_on_their_own_session_only() {
        let state = state_with_engine();
        let mut requests = vec![hello(), Request::CreateSession, Request::CreateSession];
        requests.extend(chars(1, "kyou"));
        requests.extend(chars(2, "ha"));
        requests.push(Request::Reset(SessionParams { session: 1 }));
        // Session 1 は、捨てた。Session 2 は、そのまま(Commit で「は」)
        requests.push(Request::Commit(SessionParams { session: 2 }));
        requests.push(Request::Commit(SessionParams { session: 1 }));
        let responses = run(&state, &requests);
        let n = responses.len();
        assert_eq!(output(&responses[n - 2]).committed.as_deref(), Some("は"));
        assert_eq!(output(&responses[n - 1]).committed, None);
    }

    #[test]
    fn invalid_requests_do_not_break_the_connection() {
        // 読めない JSON と、知らない method のあとも、続けられる
        let mut bytes = Vec::new();
        write_message(
            &mut bytes,
            &serde_json::to_vec(&hello().to_message(1)).unwrap(),
        )
        .unwrap();
        write_message(&mut bytes, b"{ not json").unwrap();
        write_message(&mut bytes, br#"{"id":3,"method":"Nope"}"#).unwrap();
        write_message(
            &mut bytes,
            &serde_json::to_vec(&Request::CreateSession.to_message(4)).unwrap(),
        )
        .unwrap();
        let responses = run_bytes(&state_with_engine(), bytes);
        assert_eq!(
            responses[1].error.as_ref().unwrap().code,
            ErrorCode::InvalidRequest
        );
        assert_eq!(responses[1].id, 0);
        assert_eq!(
            responses[2].error.as_ref().unwrap().code,
            ErrorCode::UnknownMethod
        );
        assert_eq!(responses[3].id, 4);
        assert!(responses[3].result.is_some());
    }

    #[test]
    fn engine_state_is_reported_by_the_server_state() {
        let state = ServerState::new("1", None);
        assert_eq!(state.engine_state(), EngineState::NotConnected);
        assert!(state.engine().is_none());
        state.set_engine(
            mini(),
            vec![DictionaryInfo {
                id: "mini".into(),
                name: "Mini".into(),
            }],
        );
        assert_eq!(state.engine_state(), EngineState::Running);
        assert!(state.engine().is_some());
        let status = state.status();
        assert_eq!(status.engine, EngineState::Running);
        assert_eq!(status.dictionaries[0].id, "mini");
    }
}

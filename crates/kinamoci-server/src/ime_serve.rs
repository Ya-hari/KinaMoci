//! IME 用パイプの接続の処理。Session・キー・変換。形と動きは `docs/ime.md`。
//!
//! 1 つの接続(DLL の 1 回の起動)が、いくつかの Session を持つ(上限 16)。接続が切れたら、Session も消える。
//! `Read` + `Write` なら何の上でも動く(本番は名前付きパイプ、テストはメモリ)。
//!
//! **打った文字・確定した文字は、ログに書かない**(プライバシーのため)。書くのは、挨拶と、Session の数だけ。

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::{Arc, OnceLock};

use kinamoci_core::app_modes::{self, AppModeRule};
use kinamoci_core::review::ReviewRule;
use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{self, Session};
use kinamoci_core::userdict;
use kinamoci_ipc::ime::{
    self, CorrectResult, CreateSessionResult, HelloResult, KeyParams, MAX_SESSIONS, Request,
    ReviewMark, ReviewResult, ReviewSuggestion, SessionParams, SuggestionParams, TestKeyResult,
    VoiceAction, VoiceParams, VoiceResult,
};
use kinamoci_ipc::protocol::{
    ErrorBody, ErrorCode, PROTOCOL_VERSION, RequestMessage, ResponseMessage, SUPPORTED_PROTOCOLS,
};
use kinamoci_ipc::settings::{self, InitialMode, Settings, VoiceKey};
#[cfg(test)]
use serde_json::Value;
use serde_json::json;

use crate::dictation::{self, Dictation, Press};
use crate::log;
use crate::serve::{Outcome, reply, serve_loop};
use crate::state::ServerState;
use crate::zenz::{self, Poll, Ticket, Zenz};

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
        W::ToggleMode => C::ToggleMode,
        W::Henkan => C::Henkan,
        W::Muhenkan => C::Muhenkan,
        W::F7 => C::F7,
        // 知らないキーは、文字の出ないキーとして扱う
        W::Other | W::Unknown => C::Other,
    }
}

fn to_core_mode(mode: InitialMode) -> session::Mode {
    match mode {
        InitialMode::Direct => session::Mode::Direct,
        InitialMode::Hiragana => session::Mode::Hiragana,
    }
}

/// `app` の最初の入力モード。利用者の一覧(設定)、組み込みの一覧、設定の既定、の順に見る。
/// アプリの名前が分からなければ、設定の既定。
fn initial_mode(settings: &Settings, app: Option<&str>) -> session::Mode {
    let default = to_core_mode(settings.default_initial_mode);
    let Some(app) = app else {
        return default;
    };
    let mut rules: Vec<AppModeRule> = settings
        .app_modes
        .iter()
        .map(|rule| AppModeRule {
            matches: rule.matches.clone(),
            initial: to_core_mode(rule.initial),
        })
        .collect();
    rules.extend(app_modes::builtin_rules());
    app_modes::initial_mode_for(app, &rules, default)
}

fn to_live_options(conversion: settings::Conversion) -> session::LiveOptions {
    session::LiveOptions {
        enabled: conversion.live,
        space: match conversion.live_space {
            settings::SpaceClause::Last => session::SpaceClause::Last,
            settings::SpaceClause::First => session::SpaceClause::First,
        },
    }
}

fn to_space_width(width: settings::SpaceWidth) -> session::SpaceWidth {
    match width {
        settings::SpaceWidth::Follow => session::SpaceWidth::FollowMode,
        settings::SpaceWidth::Half => session::SpaceWidth::Half,
    }
}

fn to_punctuation(punctuation: settings::Punctuation) -> session::Punctuation {
    use settings::Punctuation::{CommaMaru, CommaPeriod, TenMaru, TenPeriod};
    let (comma, period) = match punctuation {
        TenMaru => (false, false),
        CommaPeriod => (true, true),
        TenPeriod => (false, true),
        CommaMaru => (true, false),
    };
    session::Punctuation { comma, period }
}

fn to_key_bindings(keys: settings::Keys) -> session::KeyBindings {
    let assign = |assign| match assign {
        settings::KeyAssign::ImeOn => session::KeyAssign::ImeOn,
        settings::KeyAssign::ImeOff => session::KeyAssign::ImeOff,
        settings::KeyAssign::Toggle => session::KeyAssign::Toggle,
        settings::KeyAssign::None => session::KeyAssign::None,
    };
    session::KeyBindings {
        henkan: assign(keys.henkan),
        muhenkan: assign(keys.muhenkan),
        ctrl_space: assign(keys.ctrl_space),
    }
}

fn to_wire_mode(mode: session::Mode) -> ime::Mode {
    match mode {
        session::Mode::Direct => ime::Mode::Direct,
        session::Mode::Hiragana => ime::Mode::Hiragana,
    }
}

fn to_core_event(params: &KeyParams) -> session::KeyEvent {
    session::KeyEvent::with(
        to_core_key(params.key),
        session::Modifiers {
            ctrl: params.modifiers.ctrl,
            alt: params.modifiers.alt,
            shift: params.modifiers.shift,
            keypad: params.modifiers.keypad,
            vk: params.modifiers.vk,
        },
    )
}

/// `session` でキーを処理した結果を、IPC の形にする。変換中なら、候補の一覧も付ける(候補ウィンドウは、DLL が描く)。
fn reply_of(session: &Session, output: session::Output, look: &ime::WindowLook) -> ime::Output {
    let mut wire = to_wire(output);
    wire.candidates =
        session
            .candidates()
            .zip(session.clauses())
            .map(|((items, selected), (lengths, focus))| {
                let (clause_start, clause_len) = clause_span(&lengths, focus);
                ime::Candidates {
                    items: items.into_owned(),
                    selected,
                    learned: session.selected_is_learned(),
                    clause_start,
                    clause_len,
                    reading: session.clause_reading().unwrap_or_default().into_owned(),
                    look: Some(look.clone()),
                    ..ime::Candidates::default()
                }
            });
    // 打ち間違いを直して確定した直後なら、DLL に「次の Backspace を知らせて」と伝える(記録のため。設定オフなどでは付かない)
    wire.watch_backspace = session.watching_backspace();
    // 入力中は、予測の窓(あれば)
    if wire.candidates.is_none() {
        wire.candidates = session.suggestions().map(|s| ime::Candidates {
            items: s.items,
            selected: s.selected.unwrap_or(0),
            clause_start: s.start,
            clause_len: s.len,
            kind: ime::CandidatesKind::Input,
            prediction_start: s.prediction_start,
            unselected: s.selected.is_none(),
            // 入力中の窓では、学習を消せない
            learned: false,
            reading: String::new(),
            look: Some(look.clone()),
        });
    }
    wire
}

/// 文節の長さの並びから、`focus` 番目の文節の始まりと長さ(文字の数)。
fn clause_span(lengths: &[usize], focus: usize) -> (usize, usize) {
    let start = lengths.iter().take(focus).sum();
    (start, lengths.get(focus).copied().unwrap_or(0))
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
        mode: output.mode.map(to_wire_mode),
        candidates: None,
        mode_popup: None,
        watch_backspace: false,
        review_after_ms: None,
        correct_after_ms: None,
        voice: None,
    }
}

/// 音声入力を呼び出すキーか。設定は、Ctrl があるときだけ見る。
fn calls_voice(state: &ServerState, params: &KeyParams) -> bool {
    let ime::Modifiers {
        ctrl,
        alt,
        shift,
        vk,
        ..
    } = params.modifiers;
    if !ctrl {
        return false;
    }
    let voice = state.voice_settings();
    let plain = !alt && !shift;
    voice.enabled
        && match voice.key {
            VoiceKey::CtrlHenkan => plain && params.key == ime::Key::Henkan,
            VoiceKey::CtrlMuhenkan => plain && params.key == ime::Key::Muhenkan,
            VoiceKey::CtrlSpace => plain && params.key == ime::Key::Space,
            VoiceKey::Combo(combo) => vk.is_some_and(|vk| combo.matches(alt, shift, vk)),
            VoiceKey::None => false,
        }
}

/// 音声入力の答え。`committed` は確定する文、`voice` は出す言葉。
fn voice_output(
    session: &Session,
    committed: Option<String>,
    voice: Option<ime::Voice>,
) -> ime::Output {
    ime::Output {
        consumed: true,
        committed,
        mode: Some(to_wire_mode(session.mode())),
        voice,
        ..ime::Output::default()
    }
}

/// 続いている音声入力の、いまの文と様子。
fn dictating(session: &Session, dictation: &Dictation) -> ime::Output {
    let text = dictation.text();
    ime::Output {
        preedit: (!text.is_empty()).then(|| ime::Preedit {
            text: text.to_string(),
            cursor: text.chars().count(),
            state: ime::PreeditState::Input,
        }),
        ..voice_output(session, None, Some(dictation.voice()))
    }
}

/// 終わったあとの知らせ(音声入力は、もう続いていない)。
fn voice_notice(message: &str) -> Option<ime::Voice> {
    Some(ime::Voice {
        message: message.to_string(),
        active: false,
        poll_after_ms: None,
    })
}

/// 音声入力の間に来たキーの、扱い。
enum VoiceKeyed {
    /// これで答える
    Reply(Box<ime::Output>),
    /// ふつうのキーとして続ける。`Some` なら、音声入力の文を、先に確定する
    Continue(Option<String>),
}

/// 1 つの接続の状態。
struct ImeConnection {
    hello_done: bool,
    sessions: HashMap<u64, Session>,
    next_session: u64,
    /// `Hello` で聞いた、アプリの名前(`exe:code` など)
    app: Option<String>,
    /// 頼んである補正(Session ごとに、最後の 1 つ)
    corrections: HashMap<u64, Correction>,
    /// 音声入力をしている Session。接続が切れると、いっしょに消えて、録音も止まる
    dictations: HashMap<u64, Dictation>,
}

/// 少し遅れて出る補正の、進み具合。
enum Correction {
    /// ライブ変換の途中: 手が止まって、DLL が聞きに来たら、頼む
    WhenPaused,
    Asked(Ticket),
}

/// 頼んである補正を捨てる(キーが来たときなど)。作っている途中なら、やめさせる。
fn drop_correction(corrections: &mut HashMap<u64, Correction>, zenz: &Zenz, session: u64) {
    if let Some(Correction::Asked(ticket)) = corrections.remove(&session) {
        zenz.cancel(&ticket);
    }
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
            app: None,
            corrections: HashMap::new(),
            dictations: HashMap::new(),
        }
    }

    /// 音声入力を始める。入力中の文字があれば、`text` に続けて確定する。
    fn start_voice(
        &mut self,
        state: &ServerState,
        id: u64,
        no_learning: bool,
        text: String,
    ) -> ime::Output {
        drop_correction(&mut self.corrections, state.zenz(), id);
        self.dictations.remove(&id);
        let s = self.sessions.get_mut(&id).expect("呼ぶ側が確かめた");
        s.set_typo_record(state.typo_record_enabled());
        let committed = s.commit().committed;
        state.record_typo_events(&s.take_typo_events());
        let committed = Some(text + &committed.unwrap_or_default()).filter(|t| !t.is_empty());
        if no_learning {
            let message = "パスワードの欄やプライベートの窓では、音声入力を使えません";
            return voice_output(s, committed, voice_notice(message));
        }
        let voice = state.voice_settings();
        let dictation = Dictation::new(state.voice().start(voice.mic, voice.clean));
        self.dictations.insert(id, dictation);
        ime::Output {
            committed,
            ..self.poll_voice(state, id)
        }
    }

    /// 音声入力の、いまの様子。終わっていれば、片付ける。
    fn poll_voice(&mut self, state: &ServerState, id: u64) -> ime::Output {
        let s = &self.sessions[&id];
        let Some(dictation) = self.dictations.get_mut(&id) else {
            // もう終わっている(別のキーで終わった、など)。画面は変えない
            return ime::Output {
                preedit: to_wire(session::Output {
                    preedit: s.preedit(),
                    ..session::Output::default()
                })
                .preedit,
                ..voice_output(s, None, None)
            };
        };
        dictation.update();
        let out = match dictation.settled() {
            Some(Press::End(Some(text))) => voice_output(s, Some(text), None),
            // 始めたときに、音声入力を使ってよい欄かを確かめてある
            Some(Press::Restart(text)) => return self.start_voice(state, id, false, text),
            Some(_) => voice_output(s, None, voice_notice(dictation.message())),
            None => return dictating(s, dictation),
        };
        self.dictations.remove(&id);
        out
    }

    /// 音声入力に関わるキーなら、処理する。
    fn voice_key(&mut self, state: &ServerState, params: &KeyParams) -> VoiceKeyed {
        let id = params.session;
        let Some(s) = self.sessions.get(&id) else {
            return VoiceKeyed::Continue(None);
        };
        let calls = calls_voice(state, params);
        let Some(dictation) = self.dictations.get_mut(&id) else {
            return if calls {
                VoiceKeyed::Reply(Box::new(self.start_voice(
                    state,
                    id,
                    params.no_learning,
                    String::new(),
                )))
            } else {
                VoiceKeyed::Continue(None)
            };
        };
        if !dictation.eats(params, calls) {
            return VoiceKeyed::Reply(Box::new(ime::Output {
                consumed: false,
                ..dictating(s, dictation)
            }));
        }
        dictation.update();
        let out = match dictation.press(params, calls) {
            Press::Keep => {
                dictation.update();
                dictating(s, dictation)
            }
            Press::End(text) => {
                let out = voice_output(s, text, None);
                self.dictations.remove(&id);
                out
            }
            Press::Restart(text) => self.start_voice(state, id, params.no_learning, text),
            Press::PassOn(text) => {
                self.dictations.remove(&id);
                return VoiceKeyed::Continue(Some(text));
            }
        };
        VoiceKeyed::Reply(Box::new(out))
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
                    self.app = params.app.clone();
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
                let mut new_session = Session::new(romaji_table());
                new_session.set_mode(initial_mode(&state.settings(), self.app.as_deref()));
                let mode = Some(to_wire_mode(new_session.mode()));
                self.sessions.insert(session, new_session);
                let voice = state.voice_settings();
                let voice_ctrl_alt_vk = match voice.key {
                    VoiceKey::Combo(combo) if voice.enabled => combo.ctrl_alt_vk(),
                    _ => None,
                };
                ok(
                    id,
                    &CreateSessionResult {
                        session,
                        mode,
                        voice_ctrl_alt_vk,
                    },
                )
            }
            Request::DeleteSession(SessionParams { session }) => {
                drop_correction(&mut self.corrections, state.zenz(), session);
                self.dictations.remove(&session);
                match self.sessions.remove(&session) {
                    Some(_) => reply(ResponseMessage::ok(id, json!({}))),
                    None => unknown_session(id, session),
                }
            }
            Request::TestKey(params) => match self.sessions.get_mut(&params.session) {
                Some(s) => {
                    // 入力していないときの Space の幅は、設定で変わるので、聞かれるたびに合わせる
                    s.set_space_width(to_space_width(state.conversion_settings().space_width));
                    s.set_key_bindings(to_key_bindings(state.key_settings()));
                    s.set_page_size(state.window_look().page_size.into());
                    let calls = calls_voice(state, &params);
                    let eaten = if let Some(dictation) = self.dictations.get(&params.session) {
                        dictation.eats(&params, calls)
                    } else if params.modifiers.ctrl
                        && matches!(params.key, ime::Key::Henkan | ime::Key::Muhenkan)
                    {
                        // 音声入力のほかには、まだ動きがない(アプリに渡す)
                        calls
                    } else {
                        calls || s.test_key(&to_core_event(&params))
                    };
                    ok(id, &TestKeyResult { eaten })
                }
                None => unknown_session(id, params.session),
            },
            Request::SendKey(params) => {
                let spoken = match self.voice_key(state, &params) {
                    VoiceKeyed::Reply(out) => return ok(id, &out),
                    VoiceKeyed::Continue(spoken) => spoken,
                };
                match self.sessions.get_mut(&params.session) {
                    Some(s) => {
                        // 変換器は、呼び出しごとに、いま使えるものを渡す(読み込み中なら、None)
                        let engine = state.engine();
                        // 設定の読み直しが、次のキーから効く
                        let conversion = state.conversion_settings();
                        s.set_live(to_live_options(conversion));
                        s.set_space_width(to_space_width(conversion.space_width));
                        s.set_punctuation(to_punctuation(conversion.punctuation));
                        s.set_key_bindings(to_key_bindings(state.key_settings()));
                        s.set_prediction(conversion.prediction);
                        s.set_typo_absorption(conversion.typo_absorption);
                        if let Some(engine) = engine.as_deref() {
                            engine.set_english_enabled(conversion.english_detect);
                            engine.set_literature_enabled(conversion.literature);
                        }
                        // 打ち間違いの記録: 設定がオンのときだけ。パスワード欄などでは、Session が溜めない
                        s.set_typo_record(state.typo_record_enabled());
                        // 学習: オンなら、共有の学習を渡す。パスワード欄などでは、覚えない
                        s.set_learning(state.learning_for_session());
                        s.set_no_learning(params.no_learning);
                        let look = state.window_look();
                        s.set_page_size(look.page_size.into());
                        if conversion.prediction {
                            state.ensure_prediction_ready();
                        }
                        let before = s.mode();
                        let out = s.send_key(&to_core_event(&params), engine.as_deref());
                        let toggled = s.mode() != before;
                        let register = s.take_register();
                        state.record_typo_events(&s.take_typo_events());
                        let mut wire = reply_of(s, out, &look);
                        if let Some(request) = register {
                            wire.notice = handle_register(state, &request);
                        }
                        if toggled && state.settings().appearance.mode_popup {
                            wire.mode_popup = Some(look);
                        }
                        if conversion.review_notice {
                            // 入力中は、手が止まってから。Space で変換したら、すぐ
                            wire.review_after_ms = wire.preedit.as_ref().map(|p| match p.state {
                                ime::PreeditState::Input => conversion.review_delay_ms.into(),
                                ime::PreeditState::Converting => 0,
                            });
                        }
                        // 補正: Space で変換した直後に頼む。前の頼みは、どのキーでも捨てる
                        drop_correction(&mut self.corrections, state.zenz(), params.session);
                        if conversion.zenz
                            && let Some(ticket) = s
                                .correction_reading()
                                .and_then(|reading| state.zenz().request(reading, zenz::LIMIT))
                        {
                            self.corrections
                                .insert(params.session, Correction::Asked(ticket));
                            wire.correct_after_ms = Some(zenz::POLL_MS);
                            // 補正で文字が変わることがあるので、誤変換の知らせは、そのあとにする
                            if let Some(after) = &mut wire.review_after_ms {
                                *after = zenz::LIMIT.as_millis() as u32;
                            }
                        } else if conversion.zenz
                            && conversion.zenz_live
                            && state.zenz().state() == zenz::ZenzState::Ready
                            && s.live_correction_reading().is_some()
                        {
                            // ライブ変換の途中は、手が止まってから頼む(打つたびには頼まない)
                            self.corrections
                                .insert(params.session, Correction::WhenPaused);
                            wire.correct_after_ms = Some(zenz::PAUSE_MS);
                            if let Some(after) = &mut wire.review_after_ms {
                                let settled = zenz::PAUSE_MS + zenz::LIVE_LIMIT.as_millis() as u32;
                                *after = settled.max(*after);
                            }
                        }
                        if let Some(text) = spoken {
                            dictation::join(text, params.key, &mut wire);
                        }
                        ok(id, &wire)
                    }
                    None => unknown_session(id, params.session),
                }
            }
            Request::Voice(VoiceParams {
                session,
                action,
                no_learning,
            }) => {
                if !self.sessions.contains_key(&session) {
                    return unknown_session(id, session);
                }
                let enabled = state.voice_settings().enabled;
                let output = match action {
                    VoiceAction::Query => None,
                    VoiceAction::Poll => Some(self.poll_voice(state, session)),
                    VoiceAction::Toggle => match self.dictations.get_mut(&session) {
                        Some(dictation) if dictation.voice().poll_after_ms.is_some() => {
                            dictation.call();
                            Some(self.poll_voice(state, session))
                        }
                        // 前の文が、確定を待っている
                        Some(dictation) => {
                            let text = dictation.text().to_string();
                            Some(self.start_voice(state, session, no_learning, text))
                        }
                        None if enabled => {
                            Some(self.start_voice(state, session, no_learning, String::new()))
                        }
                        None => None,
                    },
                };
                ok(id, &VoiceResult { enabled, output })
            }
            Request::Reset(SessionParams { session }) => match self.sessions.get_mut(&session) {
                Some(s) => {
                    drop_correction(&mut self.corrections, state.zenz(), session);
                    self.dictations.remove(&session);
                    s.reset();
                    reply(ResponseMessage::ok(id, json!({})))
                }
                None => unknown_session(id, session),
            },
            Request::Review(SessionParams { session }) => match self.sessions.get(&session) {
                Some(s) => {
                    // 知らせを出したあとは、文字を変えない
                    drop_correction(&mut self.corrections, state.zenz(), session);
                    let conversion = state.conversion_settings();
                    let engine = state.engine();
                    let text = s.preedit().map(|p| p.text).unwrap_or_default();
                    let marks = match engine.as_deref() {
                        Some(engine) if conversion.review_notice => s.review_notices(
                            engine,
                            ReviewRule {
                                margin: conversion.review_margin.into(),
                                ..ReviewRule::default()
                            },
                        ),
                        _ => Vec::new(),
                    };
                    ok(
                        id,
                        &ReviewResult {
                            marks: marks
                                .into_iter()
                                .map(|m| ReviewMark {
                                    start: m.start,
                                    len: m.len,
                                    suggestion: m.suggestion.map(|g| ReviewSuggestion {
                                        start: g.start,
                                        len: g.len,
                                        text: g.text,
                                    }),
                                })
                                .collect(),
                            text,
                        },
                    )
                }
                None => unknown_session(id, session),
            },
            Request::AcceptSuggestion(SuggestionParams {
                session,
                start,
                text,
            }) => match self.sessions.get_mut(&session) {
                Some(s) => {
                    // 選ぶと、その所が変換中になる。学習は、確定したとき(候補から選んだのと同じ)
                    let out = match state.engine().as_deref() {
                        Some(engine) => s.accept_suggestion(engine, start, &text),
                        // エンジンがまだ使えない: 何も変えずに、今の状態を返す
                        None => session::Output {
                            consumed: true,
                            preedit: s.preedit(),
                            ..session::Output::default()
                        },
                    };
                    let mut wire = reply_of(s, out, &state.window_look());
                    wire.mode = Some(to_wire_mode(s.mode()));
                    ok(id, &wire)
                }
                None => unknown_session(id, session),
            },
            Request::Correct(SessionParams { session }) => match self.sessions.get_mut(&session) {
                Some(s) => {
                    let mut result = CorrectResult::default();
                    match self.corrections.remove(&session) {
                        Some(Correction::WhenPaused) => {
                            if let Some(ticket) = s
                                .live_correction_reading()
                                .and_then(|r| state.zenz().request(&r, zenz::LIVE_LIMIT))
                            {
                                self.corrections.insert(session, Correction::Asked(ticket));
                                result.retry_after_ms = Some(zenz::POLL_MS);
                            }
                        }
                        Some(Correction::Asked(ticket)) => match ticket.poll() {
                            Poll::Waiting => {
                                self.corrections.insert(session, Correction::Asked(ticket));
                                result.retry_after_ms = Some(zenz::POLL_MS);
                            }
                            Poll::Done(text) => {
                                result.output = state
                                    .engine()
                                    .and_then(|e| s.apply_correction(&e, &ticket.reading, &text))
                                    .map(|out| reply_of(s, out, &state.window_look()));
                            }
                            // 時間切れなら、作っている途中のものをやめさせる
                            Poll::Nothing => state.zenz().cancel(&ticket),
                        },
                        None => {}
                    }
                    ok(id, &result)
                }
                None => unknown_session(id, session),
            },
            Request::Commit(SessionParams { session }) => match self.sessions.get_mut(&session) {
                Some(s) => {
                    drop_correction(&mut self.corrections, state.zenz(), session);
                    s.set_typo_record(state.typo_record_enabled());
                    let out = s.commit();
                    state.record_typo_events(&s.take_typo_events());
                    let mut wire = reply_of(s, out, &state.window_look());
                    if let Some(dictation) = self.dictations.remove(&session) {
                        dictation::join(dictation.text().to_string(), ime::Key::Other, &mut wire);
                    }
                    ok(id, &wire)
                }
                None => unknown_session(id, session),
            },
        }
    }
}

/// Ctrl+F7 の頼みを実行する。候補があれば、ユーザー辞書に登録する。なければ、登録の窓を開く。
/// 知らせることがあれば(登録した・できなかった)、それを返す。窓を開けたときは、窓が見えるので、知らせない。
fn handle_register(state: &ServerState, request: &session::RegisterRequest) -> Option<ime::Notice> {
    match &request.surface {
        // 英字の読み(vf など)は、辞書に入れられない。理由が分かる知らせにする
        Some(_) if !userdict::valid_reading(&request.reading) => {
            Some(ime::Notice::CannotRegisterReading)
        }
        Some(surface) => Some(if state.register_user_word(&request.reading, surface) {
            ime::Notice::Registered
        } else {
            ime::Notice::CannotRegister
        }),
        None => {
            (!crate::register_window::open(&request.reading)).then_some(ime::Notice::CannotRegister)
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
    let result = serve_loop(stream, |message| {
        guarded(&mut connection, message, |c| c.dispatch(state, message))
    });
    if connection.hello_done {
        log!(
            "ime connection closed ({} session(s))",
            connection.sessions.len()
        );
    }
    result
}

/// 要求 1 回を処理する。途中で panic したら、その要求だけを失敗(`Internal`)にして、接続は続ける。
/// その要求の Session は、途中の状態が壊れているかもしれないので、同じモードで作り直す(入力中の文字は消える)。
/// panic の場所は、`main` のフックが server.log に書く。
fn guarded(
    connection: &mut ImeConnection,
    message: &RequestMessage,
    handle: impl FnOnce(&mut ImeConnection) -> Outcome,
) -> Outcome {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(connection))) {
        Ok(outcome) => outcome,
        Err(_) => {
            let session = match Request::from_message(message) {
                Ok(
                    Request::SendKey(KeyParams { session, .. })
                    | Request::TestKey(KeyParams { session, .. })
                    | Request::Reset(SessionParams { session })
                    | Request::Commit(SessionParams { session })
                    | Request::Correct(SessionParams { session })
                    | Request::Voice(VoiceParams { session, .. }),
                ) => Some(session),
                _ => None,
            };
            if let Some(id) = session {
                connection.dictations.remove(&id);
            }
            if let Some(old) = session.and_then(|id| connection.sessions.get_mut(&id)) {
                let mode = old.mode();
                let mut fresh = Session::new(romaji_table());
                fresh.set_mode(mode);
                *old = fresh;
            }
            log!("request failed inside the server; the connection goes on");
            error(
                message.id,
                ErrorCode::Internal,
                "サーバーの中で失敗しました",
            )
        }
    }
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

    /// `app` で挨拶して、Session を作ったときの、最初のモード。
    fn first_mode(state: &ServerState, app: &str) -> Option<ime::Mode> {
        created(state, app).mode
    }

    fn created(state: &ServerState, app: &str) -> CreateSessionResult {
        let hello = Request::Hello(HelloParams {
            protocol: 1,
            client: "test".into(),
            client_version: "0".into(),
            app: Some(app.into()),
        });
        let responses = run(state, &[hello, Request::CreateSession]);
        serde_json::from_value(responses[1].result.clone().unwrap()).unwrap()
    }

    #[test]
    fn a_new_session_names_the_ctrl_alt_key_only_while_voice_is_on() {
        for (i, (voice, expected)) in [
            (r#"{"key":"ctrl+alt+h","enabled":true}"#, Some(b'H')),
            (r#"{"key":"ctrl+alt+h","enabled":false}"#, None),
            (r#"{"key":"ctrl+shift+h","enabled":true}"#, None),
            (r#"{"key":"ctrl_space","enabled":true}"#, None),
        ]
        .into_iter()
        .enumerate()
        {
            let state = state_with_voice(&format!("voice-reserve-{i}"), voice);
            let result = created(&state, "exe:notepad");
            assert_eq!(result.voice_ctrl_alt_vk, expected, "{voice}");
        }
    }

    #[test]
    fn the_first_mode_depends_on_the_app() {
        let state = ServerState::new("9.9.9", None);
        assert_eq!(first_mode(&state, "exe:code"), Some(ime::Mode::Direct));
        assert_eq!(first_mode(&state, "exe:notepad"), Some(ime::Mode::Hiragana));
        // 知らない形(古い DLL は、実行ファイル名をそのまま送る)は、一覧に合わないものとして扱う
        assert_eq!(first_mode(&state, "Code.exe"), Some(ime::Mode::Hiragana));
    }

    #[test]
    fn the_users_app_modes_come_before_the_builtin_list() {
        let dir = std::env::temp_dir().join(format!("kinamoci-app-modes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"format":"kinamoci-settings","version":1,"default_initial_mode":"direct",
                "app_modes":[{"match":["exe:code"],"initial":"hiragana"}]}"#,
        )
        .unwrap();
        let state = ServerState::new("9.9.9", Some(path));
        assert_eq!(first_mode(&state, "exe:code"), Some(ime::Mode::Hiragana));
        assert_eq!(first_mode(&state, "exe:cursor"), Some(ime::Mode::Direct));
        assert_eq!(first_mode(&state, "exe:notepad"), Some(ime::Mode::Direct));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_selected_clause_is_found_from_the_lengths() {
        assert_eq!(clause_span(&[3, 2, 4], 0), (0, 3));
        assert_eq!(clause_span(&[3, 2, 4], 2), (5, 4));
        assert_eq!(clause_span(&[], 0), (0, 0));
    }

    #[test]
    fn the_candidates_are_sent_only_while_converting() {
        let state = state_with_engine();
        let mut requests = vec![hello(), Request::CreateSession];
        requests.extend(chars(1, "kyou"));
        let typed = requests.len() - 1;
        requests.push(send(1, Key::Space));
        requests.push(send(1, Key::Down));
        requests.push(send(1, Key::Enter));
        let responses = run(&state, &requests);
        let n = responses.len();
        assert_eq!(output(&responses[typed]).candidates, None);
        let first = output(&responses[n - 3]).candidates.unwrap();
        assert_eq!(first.selected, 0);
        assert_eq!(first.clause_start, 0);
        assert_eq!(first.clause_len, first.items[0].chars().count());
        assert!(first.items.len() > 1);
        let second = output(&responses[n - 2]);
        assert_eq!(second.candidates.as_ref().unwrap().selected, 1);
        // 画面の文字は、選んでいる候補
        assert_eq!(second.preedit.unwrap().text, first.items[1]);
        assert_eq!(output(&responses[n - 1]).candidates, None);
    }

    fn send(session: u64, key: Key) -> Request {
        Request::SendKey(KeyParams {
            session,
            key,
            modifiers: Modifiers::default(),
            no_learning: false,
        })
    }

    #[test]
    fn a_panic_fails_only_that_request_and_the_session_starts_over() {
        let state = state_with_engine();
        let mut connection = ImeConnection::new();
        let mut handle = |request: Request, id: u64| {
            let message = request.to_message(id);
            guarded(&mut connection, &message, |c| c.dispatch(&state, &message))
        };
        handle(hello(), 1);
        handle(Request::CreateSession, 2);
        handle(send(1, Key::Char { ch: 'a' }), 3);
        // 途中で panic した要求は、Internal の失敗になる
        let message = send(1, Key::Char { ch: 'i' }).to_message(4);
        let outcome = guarded(&mut connection, &message, |_| panic!("テストの panic"));
        assert_eq!(outcome.response.error.unwrap().code, ErrorCode::Internal);
        // 接続と Session は残り、Session は作り直されている(入力中の文字は消えた)
        let message = send(1, Key::Char { ch: 'u' }).to_message(5);
        let response =
            guarded(&mut connection, &message, |c| c.dispatch(&state, &message)).response;
        assert_eq!(output(&response).preedit.unwrap().text, "う");
    }

    fn test_key(session: u64, key: Key) -> Request {
        Request::TestKey(KeyParams {
            session,
            key,
            modifiers: Modifiers::default(),
            no_learning: false,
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
    fn the_toggle_key_switches_to_direct_mode_and_back_over_the_protocol() {
        let state = state_with_engine();
        let requests = vec![
            hello(),
            Request::CreateSession,
            send(1, Key::ToggleMode),
            test_key(1, Key::Char { ch: 'k' }),
            send(1, Key::Char { ch: 'k' }),
            test_key(1, Key::ToggleMode),
            send(1, Key::ToggleMode),
            send(1, Key::Char { ch: 'k' }),
        ];
        let responses = run(&state, &requests);
        // 新しい Session は、ひらがなから始まる(結果に、最初のモードが入る)
        assert_eq!(result_of(&responses[1])["mode"], "hiragana");
        let toggled = output(&responses[2]);
        assert!(toggled.consumed);
        assert_eq!(toggled.mode, Some(ime::Mode::Direct));
        // 直接入力では、文字キーを受け取らない。切り替えのキーは、いつも受け取る
        assert_eq!(result_of(&responses[3])["eaten"], false);
        let passed = output(&responses[4]);
        assert!(!passed.consumed);
        assert_eq!(passed.mode, Some(ime::Mode::Direct));
        assert_eq!(result_of(&responses[5])["eaten"], true);
        assert_eq!(output(&responses[6]).mode, Some(ime::Mode::Hiragana));
        assert!(output(&responses[7]).consumed);
    }

    #[test]
    fn live_conversion_follows_the_settings() {
        let dir = std::env::temp_dir().join(format!("kinamoci-server-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let typed = |conversion: &str| {
            let text = format!(
                r#"{{"format":"kinamoci-settings","version":1,"conversion":{conversion}}}"#
            );
            std::fs::write(&path, text).unwrap();
            let state = ServerState::new("1", Some(path.clone()));
            state.set_engine(mini(), Vec::new());
            let mut requests = vec![hello(), Request::CreateSession];
            requests.extend(chars(1, "kyouhaiitenkidesune"));
            requests.push(send(1, Key::Space));
            let responses = run(&state, &requests);
            let shown = output(&responses[responses.len() - 2]).preedit.unwrap();
            let converted = output(&responses[responses.len() - 1]);
            (shown, converted)
        };

        let (shown, converted) = typed(r#"{"live":false}"#);
        assert_eq!(shown.text, "きょうはいいてんきですね");
        assert_eq!(converted.candidates.unwrap().clause_start, 0);

        // 何も書かなければ、既定のオン
        let (default_shown, _) = typed("{}");
        assert_eq!(default_shown.state, PreeditState::Input);
        assert_ne!(default_shown.text, "きょうはいいてんきですね");

        let (shown, converted) = typed(r#"{"live":true}"#);
        let preedit = converted.preedit.unwrap();
        assert_eq!(shown.text, preedit.text);
        assert_eq!(shown.state, PreeditState::Input);
        // 既定では、末尾の文節を選ぶ
        let candidates = converted.candidates.unwrap();
        assert_eq!(
            candidates.clause_start + candidates.clause_len,
            preedit.text.chars().count()
        );
        assert!(candidates.clause_start > 0);

        let (_, converted) = typed(r#"{"live":true,"live_space":"first"}"#);
        assert_eq!(converted.candidates.unwrap().clause_start, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 補正を動かした状態(にせのプロセス)。設定は `conversion.zenz` だけを変える。
    fn state_with_zenz(name: &str, on: bool) -> (ServerState, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-server-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            format!(r#"{{"format":"kinamoci-settings","version":1,"conversion":{{"zenz":{on}}}}}"#),
        )
        .unwrap();
        let state = ServerState::new("1", Some(path));
        state.set_engine(mini(), Vec::new());
        state.configure_zenz(vec![crate::zenz::tests::fake("echo")]);
        (state, dir)
    }

    #[test]
    fn without_the_setting_nothing_is_corrected() {
        let (state, dir) = state_with_zenz("zenz-off", false);
        assert_eq!(state.zenz().state(), zenz::ZenzState::Off);
        let mut requests = vec![hello(), Request::CreateSession];
        requests.extend(chars(1, "kyouto"));
        requests.push(send(1, Key::Space));
        requests.push(Request::Correct(SessionParams { session: 1 }));
        requests.push(Request::Correct(SessionParams { session: 9 }));
        let responses = run(&state, &requests);
        let n = responses.len();
        assert_eq!(output(&responses[n - 3]).correct_after_ms, None);
        assert_eq!(result_of(&responses[n - 2]), &serde_json::json!({}));
        assert!(responses[n - 1].error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_correction_arrives_after_the_conversion_and_a_key_drops_it() {
        let (state, dir) = state_with_zenz("zenz-on", true);
        if state.zenz().state() == zenz::ZenzState::UnsupportedCpu {
            return;
        }
        crate::zenz::tests::wait_for("ready", || state.zenz().state() == zenz::ZenzState::Ready);
        let mut connection = ImeConnection::new();
        let ask = |connection: &mut ImeConnection, request: Request| {
            connection.dispatch(&state, &request.to_message(1)).response
        };
        ask(&mut connection, hello());
        ask(&mut connection, Request::CreateSession);
        for request in chars(1, "kyouto") {
            let typed = output(&ask(&mut connection, request));
            assert_eq!(typed.correct_after_ms, None, "入力中は、補正を頼まない");
        }
        let converted = output(&ask(&mut connection, send(1, Key::Space)));
        assert_eq!(converted.preedit.unwrap().text, "京都");
        assert_eq!(converted.correct_after_ms, Some(zenz::POLL_MS));
        // 補正が出るまで、知らせを待たせる
        assert_eq!(converted.review_after_ms, Some(300));
        // 混んだ機械では、時間を過ぎて出ないことがある。出たときは、中身を確かめる
        let mut corrected = None;
        loop {
            let response = ask(
                &mut connection,
                Request::Correct(SessionParams { session: 1 }),
            );
            let result: CorrectResult =
                serde_json::from_value(result_of(&response).clone()).unwrap();
            if result.retry_after_ms.is_none() {
                corrected = result.output.or(corrected);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if let Some(out) = corrected {
            assert_eq!(out.preedit.unwrap().text, "今日と");
            let candidates = out.candidates.unwrap();
            assert_eq!(candidates.items[..2], ["今日と", "京都"]);
        }

        // 次のキーで、頼みは捨てる
        ask(&mut connection, send(1, Key::Escape));
        ask(&mut connection, send(1, Key::Space));
        let moved = output(&ask(&mut connection, send(1, Key::Down)));
        assert_eq!(moved.correct_after_ms, None);
        let response = ask(
            &mut connection,
            Request::Correct(SessionParams { session: 1 }),
        );
        assert_eq!(result_of(&response), &serde_json::json!({}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `Correct` を、終わりまで聞く。変わった内容があれば、それ。
    fn finish_correction(
        state: &ServerState,
        connection: &mut ImeConnection,
    ) -> Option<ime::Output> {
        loop {
            let request = Request::Correct(SessionParams { session: 1 });
            let response = connection.dispatch(state, &request.to_message(1)).response;
            let result: CorrectResult =
                serde_json::from_value(result_of(&response).clone()).unwrap();
            if result.retry_after_ms.is_none() {
                return result.output;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_pause_while_typing_corrects_the_front_and_the_setting_turns_only_that_off() {
        let (state, dir) = state_with_zenz("zenz-live", true);
        if state.zenz().state() == zenz::ZenzState::UnsupportedCpu {
            return;
        }
        crate::zenz::tests::wait_for("ready", || state.zenz().state() == zenz::ZenzState::Ready);
        let start = || {
            let mut connection = ImeConnection::new();
            for request in [hello(), Request::CreateSession] {
                connection.dispatch(&state, &request.to_message(1));
            }
            connection
        };
        let type_all = |connection: &mut ImeConnection| {
            let mut last = None;
            for request in chars(1, "kyouhaiitenkidesune") {
                last = Some(output(
                    &connection.dispatch(&state, &request.to_message(1)).response,
                ));
            }
            last.unwrap()
        };
        // 混んだ機械では、時間を過ぎて出ないことがある。何度か試す
        let mut corrected = None;
        for _ in 0..20 {
            let mut connection = start();
            let typed = type_all(&mut connection);
            assert_eq!(typed.preedit.unwrap().text, "今日はいい天気ですね");
            assert_eq!(typed.correct_after_ms, Some(zenz::PAUSE_MS));
            assert_eq!(typed.review_after_ms, Some(800));
            corrected = finish_correction(&state, &mut connection);
            if corrected.is_some() {
                break;
            }
        }
        let preedit = corrected.expect("補正").preedit.unwrap();
        assert_eq!(preedit.text, "きょうはいい天気ですね");
        assert_eq!(preedit.state, PreeditState::Input);

        // 知らせを聞いたあとは、もう変えない
        let mut connection = start();
        type_all(&mut connection);
        let review = Request::Review(SessionParams { session: 1 });
        connection.dispatch(&state, &review.to_message(1));
        assert!(connection.corrections.is_empty());
        assert_eq!(finish_correction(&state, &mut connection), None);

        // 途中の補正だけを切る。Space のあとの補正は、そのまま
        std::fs::write(
            dir.join("settings.json"),
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"zenz":true,"zenz_live":false,"review_delay_ms":300}}"#,
        )
        .unwrap();
        state.reload();
        let mut connection = start();
        let typed = type_all(&mut connection);
        assert_eq!(typed.correct_after_ms, None);
        assert_eq!(typed.review_after_ms, Some(300));
        let space = send(1, Key::Space).to_message(1);
        let converted = output(&connection.dispatch(&state, &space).response);
        assert_eq!(converted.correct_after_ms, Some(zenz::POLL_MS));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn review_marks_a_close_homophone_and_follows_the_settings() {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-server-review-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        // 天気と転機が、ほとんど同じ点
        let typed = |conversion: &str| {
            let text = format!(
                r#"{{"format":"kinamoci-settings","version":1,"conversion":{conversion}}}"#
            );
            std::fs::write(&path, text).unwrap();
            let state = ServerState::new("1", Some(path.clone()));
            state.set_engine(
                kinamoci_core::testutil::mini_with(&[("てんき", 1, 1, 3600, "転機")]),
                Vec::new(),
            );
            let mut requests = vec![hello(), Request::CreateSession];
            requests.extend(chars(1, "kyouhaiitenkidesune"));
            requests.push(Request::Review(SessionParams { session: 1 }));
            requests.push(send(1, Key::Space));
            requests.push(Request::Review(SessionParams { session: 1 }));
            let responses = run(&state, &requests);
            let n = responses.len();
            let review = |r: &ResponseMessage| -> ReviewResult {
                serde_json::from_value(result_of(r).clone()).unwrap()
            };
            (
                output(&responses[n - 4]),
                review(&responses[n - 3]),
                output(&responses[n - 2]),
                review(&responses[n - 1]),
            )
        };

        // 既定: オン、0.8 秒
        let (shown, review, converted, again) = typed("{}");
        assert_eq!(shown.review_after_ms, Some(800));
        assert_eq!(review.text, shown.preedit.unwrap().text);
        assert_eq!(review.marks.len(), 1);
        let mark = review.marks[0].clone();
        let marked: String = review
            .text
            .chars()
            .skip(mark.start)
            .take(mark.len)
            .collect();
        assert!(marked.contains("天気"), "{marked}");
        // 迷った相手(もしかして)が付く
        let suggestion = mark.suggestion.expect("もしかして");
        assert!(suggestion.text.contains("転機"), "{}", suggestion.text);
        // Space で変換したら、すぐ
        assert_eq!(converted.review_after_ms, Some(0));
        assert_eq!(again.marks, review.marks);

        let (shown, review, _, _) = typed(r#"{"review_delay_ms":1500}"#);
        assert_eq!(shown.review_after_ms, Some(1500));
        assert_eq!(review.marks.len(), 1);

        // 裏の値で、境目を変えられる
        let (_, review, _, _) = typed(r#"{"review_margin":0}"#);
        assert!(review.marks.is_empty());

        // オフなら、時間を付けず、聞かれても印を返さない
        let (shown, review, converted, _) = typed(r#"{"review_notice":false}"#);
        assert_eq!(shown.review_after_ms, None);
        assert_eq!(converted.review_after_ms, None);
        assert!(review.marks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepting_a_suggestion_converts_that_part_to_it_and_a_stale_one_changes_nothing() {
        let state = ServerState::new("1", None);
        state.set_engine(
            kinamoci_core::testutil::mini_with(&[("てんき", 1, 1, 3600, "転機")]),
            Vec::new(),
        );
        let mut requests = vec![hello(), Request::CreateSession];
        requests.extend(chars(1, "kyouhaiitenkidesune"));
        requests.push(Request::Review(SessionParams { session: 1 }));
        let responses = run(&state, &requests);
        let review: ReviewResult =
            serde_json::from_value(result_of(responses.last().unwrap()).clone()).unwrap();
        let suggestion = review.marks[0].suggestion.clone().expect("もしかして");

        let accept = |start: usize, text: &str| {
            let mut requests = requests.clone();
            requests.push(Request::AcceptSuggestion(SuggestionParams {
                session: 1,
                start,
                text: text.to_string(),
            }));
            output(run(&state, &requests).last().unwrap())
        };
        let chosen = accept(suggestion.start, &suggestion.text);
        let preedit = chosen.preedit.expect("入力中のまま");
        assert_eq!(preedit.state, ime::PreeditState::Converting);
        assert!(preedit.text.contains("転機"), "{}", preedit.text);
        let candidates = chosen.candidates.expect("候補の窓");
        assert!(candidates.items[candidates.selected].contains(&suggestion.text));
        assert!(chosen.mode.is_some());

        // 違う候補(古い答えなど)なら、何も変えない
        let stale = accept(suggestion.start, "知らない語");
        let preedit = stale.preedit.expect("入力中のまま");
        assert_eq!(preedit.state, ime::PreeditState::Input);
        assert_eq!(preedit.text, review.text);
    }

    #[test]
    fn an_unknown_key_kind_is_treated_as_a_key_without_a_character() {
        let key: Key =
            serde_json::from_value(serde_json::json!({"kind": "brand_new_key"})).unwrap();
        assert_eq!(key, Key::Unknown);
        assert_eq!(to_core_key(key), session::Key::Other);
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
        // ライブ変換はオフにして、読みのまま見える動きを確かめる(既定はオン)
        let dir =
            std::env::temp_dir().join(format!("kinamoci-server-typing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false}}"#,
        )
        .unwrap();
        let state = ServerState::new("9.9.9", Some(path));
        state.set_engine(mini(), Vec::new());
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 「きょう」を打って、2 番目の候補(京)を選んで確定し、もう一度「きょう」を変換したときの、1 位の表記。
    fn second_conversion_after_picking(settings_json: &str, no_learning_first: bool) -> String {
        let dir = std::env::temp_dir().join(format!(
            "kinamoci-server-learn-{}-{}",
            std::process::id(),
            settings_json.len() + usize::from(no_learning_first)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, settings_json).unwrap();
        let state = ServerState::new("9.9.9", Some(path));
        state.set_engine(mini(), Vec::new());

        let mut first = vec![hello(), Request::CreateSession];
        for c in "kyou".chars() {
            first.push(Request::SendKey(KeyParams {
                session: 1,
                key: Key::Char { ch: c },
                modifiers: Modifiers::default(),
                no_learning: no_learning_first,
            }));
        }
        for key in [Key::Space, Key::Space, Key::Enter] {
            first.push(Request::SendKey(KeyParams {
                session: 1,
                key,
                modifiers: Modifiers::default(),
                no_learning: no_learning_first,
            }));
        }
        let picked = run(&state, &first);
        assert_eq!(
            output(picked.last().unwrap()).committed.as_deref(),
            Some("京")
        );

        let mut second = vec![hello(), Request::CreateSession];
        second.extend(chars(1, "kyou"));
        second.push(send(1, Key::Space));
        let again = run(&state, &second);
        let text = output(again.last().unwrap()).preedit.unwrap().text;
        let _ = std::fs::remove_dir_all(&dir);
        text
    }

    /// 打ち間違いを直して確定したときの、確定の答えの `watch_backspace`。
    fn watch_after_a_fix(settings_json: &str, no_learning: bool) -> (Option<String>, bool) {
        let dir = std::env::temp_dir().join(format!(
            "kinamoci-server-watch-{}-{}-{}",
            std::process::id(),
            settings_json.len(),
            no_learning
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, settings_json).unwrap();
        let state = ServerState::new("9.9.9", Some(path));
        state.set_engine(mini(), Vec::new());
        let mut requests = vec![hello(), Request::CreateSession];
        // 「きょうはいいてんき」の「て」を、隣のキーの w と打ち間違えた入力
        for key in "kyouhaiitwnki"
            .chars()
            .map(|ch| Key::Char { ch })
            .chain([Key::Space, Key::Enter])
        {
            requests.push(Request::SendKey(KeyParams {
                session: 1,
                key,
                modifiers: Modifiers::default(),
                no_learning,
            }));
        }
        let responses = run(&state, &requests);
        let last = output(responses.last().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        (last.committed, last.watch_backspace)
    }

    #[test]
    fn watch_backspace_is_set_only_after_a_recorded_fix() {
        let on = r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false},"typo_record":{"enabled":true}}"#;
        let off = r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false}}"#;
        let (committed, watch) = watch_after_a_fix(on, false);
        assert_eq!(committed.as_deref(), Some("今日はいい天気"));
        assert!(watch);
        // 設定がオフ(既定)なら、付かない
        assert!(!watch_after_a_fix(off, false).1);
        // 学習を止める欄(パスワードなど)では、付かない
        assert!(!watch_after_a_fix(on, true).1);
    }

    #[test]
    fn a_picked_candidate_comes_first_next_time_unless_learning_is_off() {
        let live_off = r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false}}"#;
        // 既定(オン): 選んだ「京」が、次は 1 位
        assert_eq!(second_conversion_after_picking(live_off, false), "京");
        // 学習しない場所(パスワード欄など)で選んだ分は、覚えない
        assert_eq!(second_conversion_after_picking(live_off, true), "今日");
        // 設定でオフ
        let off = r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false},"learning":{"enabled":false}}"#;
        assert_eq!(second_conversion_after_picking(off, false), "今日");
    }

    #[test]
    fn ctrl_f7_registers_the_selected_candidate_and_it_comes_first_next_time() {
        let dir = std::env::temp_dir().join(format!("kinamoci-server-f7-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.json");
        std::fs::write(
            &settings,
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"live":false}}"#,
        )
        .unwrap();
        let state = ServerState::new("9.9.9", Some(settings));
        state.load_user_dictionary(dir.join("user-dictionary.tsv"));
        state.set_engine(mini(), Vec::new());
        let ctrl_f7 = |session| {
            Request::SendKey(KeyParams {
                session,
                key: Key::F7,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
                no_learning: false,
            })
        };
        // 「きょう」を変換して 2 番目(京)を選び、Ctrl+F7
        let mut first = vec![hello(), Request::CreateSession];
        first.extend(chars(1, "kyou"));
        first.extend([send(1, Key::Space), send(1, Key::Space), ctrl_f7(1)]);
        let responses = run(&state, &first);
        let registered = output(responses.last().unwrap());
        assert_eq!(registered.notice, Some(ime::Notice::Registered));
        assert_eq!(registered.preedit.unwrap().state, PreeditState::Converting);
        assert_eq!(state.user_words().len(), 1);
        assert_eq!(state.user_words()[0].surface, "京");
        // 英字の読みは、理由の分かる知らせになる
        let mut latin = vec![hello(), Request::CreateSession];
        latin.extend(chars(1, "vf"));
        latin.push(send(1, Key::Space));
        latin.push(ctrl_f7(1));
        let rejected = run(&state, &latin);
        assert_eq!(
            output(rejected.last().unwrap()).notice,
            Some(ime::Notice::CannotRegisterReading)
        );
        assert_eq!(state.user_words().len(), 1);
        // 次は、「京」が 1 位(1 位は「今日」)
        let mut second = vec![hello(), Request::CreateSession];
        second.extend(chars(1, "kyou"));
        second.push(send(1, Key::Space));
        let again = run(&state, &second);
        assert_eq!(output(again.last().unwrap()).preedit.unwrap().text, "京");
        // 入力中の Ctrl+F7 は、登録の窓(設定画面のプログラムがないテストでは、開けない知らせ)
        let mut third = vec![hello(), Request::CreateSession];
        third.extend(chars(1, "kyou"));
        third.push(ctrl_f7(1));
        let opened = run(&state, &third);
        assert_eq!(
            output(opened.last().unwrap()).notice,
            Some(ime::Notice::CannotRegister)
        );
        let _ = std::fs::remove_dir_all(&dir);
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
                test_key(1, Key::Char { ch: ' ' }),
                // TestKey では、入力は始まらない。入力中でないとき、Enter は、アプリに渡す
                send(1, Key::Enter),
            ],
        );
        assert_eq!(result_of(&responses[2])["eaten"], true);
        assert_eq!(result_of(&responses[3])["eaten"], false);
        assert!(!output(&responses[4]).consumed);
    }

    #[test]
    fn idle_space_is_full_width_in_hiragana_and_follows_the_setting() {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-server-space-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let space = |conversion: &str, shift: bool| {
            let text = format!(
                r#"{{"format":"kinamoci-settings","version":1,"conversion":{conversion}}}"#
            );
            std::fs::write(&path, text).unwrap();
            let state = ServerState::new("1", Some(path.clone()));
            state.set_engine(mini(), Vec::new());
            let params = KeyParams {
                session: 1,
                key: Key::Space,
                modifiers: Modifiers {
                    shift,
                    ..Modifiers::default()
                },
                no_learning: false,
            };
            let responses = run(
                &state,
                &[
                    hello(),
                    Request::CreateSession,
                    Request::TestKey(params),
                    Request::SendKey(params),
                ],
            );
            let eaten = result_of(&responses[2])["eaten"] == true;
            let out = output(&responses[3]);
            assert_eq!(eaten, out.consumed);
            out.committed
        };
        let full = Some("\u{3000}".to_string());
        // 既定: ひらがなは全角、Shift で半角(アプリに渡す)
        assert_eq!(space("{}", false), full);
        assert_eq!(space("{}", true), None);
        // 常に半角
        assert_eq!(space(r#"{"space_width":"half"}"#, false), None);
        assert_eq!(space(r#"{"space_width":"half"}"#, true), None);
        let _ = std::fs::remove_dir_all(&dir);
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

    /// 音声入力のにせのプロセスを使う状態。
    fn state_with_voice(name: &str, voice: &str) -> ServerState {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-server-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            format!(r#"{{"format":"kinamoci-settings","version":1,"voice":{voice}}}"#),
        )
        .unwrap();
        let state = ServerState::new("1", Some(path));
        let _ = std::fs::remove_dir_all(&dir);
        state.set_engine(mini(), Vec::new());
        state
            .voice()
            .configure(crate::voice::tests::fake(std::path::Path::new("unused")));
        state
    }

    /// 1 つの接続で、続けて頼む。
    struct Talk<'a>(&'a ServerState, ImeConnection);

    impl Talk<'_> {
        fn new(state: &ServerState) -> Talk<'_> {
            let mut talk = Talk(state, ImeConnection::new());
            talk.ask(hello());
            talk.ask(Request::CreateSession);
            talk
        }

        fn ask(&mut self, request: Request) -> Value {
            let response = self.1.dispatch(self.0, &request.to_message(1)).response;
            result_of(&response).clone()
        }

        fn params(key: Key, ctrl: bool) -> KeyParams {
            KeyParams {
                session: 1,
                key,
                modifiers: Modifiers {
                    ctrl,
                    ..Modifiers::default()
                },
                no_learning: false,
            }
        }

        fn eaten(&mut self, key: Key, ctrl: bool) -> bool {
            self.ask(Request::TestKey(Self::params(key, ctrl)))["eaten"] == json!(true)
        }

        fn press(&mut self, key: Key) -> Output {
            serde_json::from_value(self.ask(Request::SendKey(Self::params(key, false)))).unwrap()
        }

        /// 音声入力を呼び出すキー(Ctrl+変換)。
        fn call(&mut self) -> Output {
            serde_json::from_value(self.ask(Request::SendKey(Self::params(Key::Henkan, true))))
                .unwrap()
        }

        fn voice(&mut self, action: VoiceAction) -> VoiceResult {
            serde_json::from_value(self.ask(Request::Voice(VoiceParams {
                session: 1,
                action,
                no_learning: false,
            })))
            .unwrap()
        }

        /// `done` になるまで、様子を聞く。
        fn poll(&mut self, what: &str, done: impl Fn(&Output) -> bool) -> Output {
            let mut last = None;
            crate::voice::tests::wait(what, || {
                last = self.voice(VoiceAction::Poll).output;
                last.as_ref().is_some_and(&done)
            });
            last.unwrap()
        }

        /// 始めて、下書きが出るまで待つ。
        fn hear(&mut self) {
            assert!(self.call().voice.unwrap().active);
            self.poll("下書き", |o| shown(o) == "今日は");
        }
    }

    fn shown(out: &Output) -> &str {
        out.preedit.as_ref().map_or("", |p| &p.text)
    }

    #[test]
    fn voice_does_nothing_unless_switched_on() {
        let state = state_with_voice("voice-off", "{}");
        let mut talk = Talk::new(&state);
        assert!(!talk.eaten(Key::Henkan, true));
        assert_eq!(talk.voice(VoiceAction::Query), VoiceResult::default());
        assert_eq!(talk.voice(VoiceAction::Toggle), VoiceResult::default());
        // 入力中でも、いままでどおりアプリに渡す
        talk.press(Key::Char { ch: 'a' });
        assert!(!talk.eaten(Key::Henkan, true));
        assert!(talk.eaten(Key::Henkan, false));
    }

    #[test]
    fn the_key_starts_and_stops_and_enter_commits() {
        let state = state_with_voice("voice-on", r#"{"key":"ctrl_henkan","enabled":true}"#);
        let mut talk = Talk::new(&state);
        assert!(talk.voice(VoiceAction::Query).enabled);
        assert!(talk.eaten(Key::Henkan, true) && !talk.eaten(Key::Muhenkan, true));
        // 打ちかけの文字は、確定してから始める
        talk.press(Key::Char { ch: 'a' });
        let started = talk.call();
        assert_eq!(started.committed.as_deref(), Some("あ"));
        assert_eq!(started.voice.unwrap().poll_after_ms, Some(100));
        // 文が出るまで、矢印やショートカットはアプリに渡す
        if talk.1.dictations[&1].text().is_empty() {
            assert!(!talk.eaten(Key::Left, false) && !talk.eaten(Key::Char { ch: 'c' }, true));
        }
        assert!(talk.eaten(Key::Escape, false));
        talk.poll("下書き", |o| shown(o) == "今日は");
        assert!(talk.eaten(Key::Left, false));
        assert_eq!(shown(&talk.press(Key::Space)), "今日は");
        talk.call();
        let done = talk.poll("終わり", |o| {
            o.voice.as_ref().is_some_and(|v| v.poll_after_ms.is_none())
        });
        assert_eq!(shown(&done), "今日は晴れです。");
        assert!(done.voice.unwrap().active);
        assert_eq!(shown(&talk.press(Key::Backspace)), "今日は晴れです");
        let out = talk.press(Key::Enter);
        assert_eq!(out.committed.as_deref(), Some("今日は晴れです"));
        assert_eq!((out.preedit, out.voice), (None, None));
        assert!(!talk.eaten(Key::Enter, false));
    }

    #[test]
    fn a_chosen_combination_calls_it() {
        let combo = |alt, shift, vk| KeyParams {
            session: 1,
            key: Key::Other,
            modifiers: Modifiers {
                ctrl: true,
                alt,
                shift,
                vk,
                ..Modifiers::default()
            },
            no_learning: false,
        };
        let eaten =
            |talk: &mut Talk, params| talk.ask(Request::TestKey(params))["eaten"] == json!(true);
        // 既定は Ctrl+Alt+H
        let state = state_with_voice("voice-combo", r#"{"enabled":true}"#);
        let mut talk = Talk::new(&state);
        let call = combo(true, false, Some(b'H'));
        assert!(eaten(&mut talk, call));
        for other in [
            combo(false, true, Some(b'H')),
            combo(true, true, Some(b'H')),
            combo(true, false, Some(b'J')),
            combo(true, false, None),
        ] {
            assert!(!eaten(&mut talk, other), "{other:?}");
        }
        assert!(!talk.eaten(Key::Henkan, true));
        let out: Output = serde_json::from_value(talk.ask(Request::SendKey(call))).unwrap();
        assert!(out.voice.unwrap().active);
        talk.poll("下書き", |o| shown(o) == "今日は");
        // もう一度押すと、話し終わり
        talk.ask(Request::SendKey(call));
        talk.poll("終わり", |o| shown(o) == "今日は晴れです。");
        // オフなら、アプリに渡す
        let state = state_with_voice("voice-combo-off", "{}");
        assert!(!eaten(&mut Talk::new(&state), call));
    }

    #[test]
    fn enter_while_listening_commits_after_the_last_words() {
        let state = state_with_voice("voice-enter", r#"{"key":"ctrl_henkan","enabled":true}"#);
        let mut talk = Talk::new(&state);
        talk.hear();
        let out = talk.press(Key::Enter);
        assert_eq!(out.committed, None);
        let out = talk.poll("確定", |o| o.committed.is_some());
        assert_eq!(out.committed.as_deref(), Some("今日は晴れです。"));
        assert_eq!((out.preedit, out.voice), (None, None));
    }

    #[test]
    fn other_keys_end_it() {
        let state = state_with_voice("voice-keys", r#"{"key":"ctrl_henkan","enabled":true}"#);
        let mut talk = Talk::new(&state);
        // Esc は取り消し
        talk.hear();
        let out = talk.press(Key::Escape);
        assert_eq!((out.committed, out.preedit, out.voice), (None, None, None));
        // 文字は、ここまでの文を確定して、続きを打つ
        talk.hear();
        let out = talk.press(Key::Char { ch: 'a' });
        assert_eq!(out.committed.as_deref(), Some("今日は"));
        assert_eq!(out.preedit.unwrap().text, "あ");
        talk.press(Key::Escape);
        talk.hear();
        let out = talk.press(Key::ToggleMode);
        assert_eq!(out.committed.as_deref(), Some("今日は"));
        assert_eq!(out.mode, Some(ime::Mode::Direct));
        // 直接入力でも使える。入力を始めない文字は、確定に足す
        talk.hear();
        let out = talk.press(Key::Char { ch: '5' });
        assert_eq!(out.committed.as_deref(), Some("今日は5"));
        // アプリが入力を終わらせたら、録音もやめる
        talk.hear();
        talk.ask(Request::Reset(SessionParams { session: 1 }));
        assert!(talk.1.dictations.is_empty());
        let out = talk.voice(VoiceAction::Poll).output.unwrap();
        assert_eq!((out.preedit, out.voice), (None, None));
        // メニューから始めて、もう一度で終わりにして、確定する
        assert!(
            talk.voice(VoiceAction::Toggle)
                .output
                .unwrap()
                .voice
                .unwrap()
                .active
        );
        talk.poll("下書き", |o| shown(o) == "今日は");
        talk.voice(VoiceAction::Toggle);
        talk.poll("終わり", |o| shown(o) == "今日は晴れです。");
        let out = talk.ask(Request::Commit(SessionParams { session: 1 }));
        assert_eq!(out["committed"], "今日は晴れです。");
    }

    #[test]
    fn calling_again_while_finishing_starts_the_next_one() {
        let state = state_with_voice(
            "voice-again",
            r#"{"enabled":true,"key":"ctrl_henkan","mic":"slow"}"#,
        );
        let mut talk = Talk::new(&state);
        let held = || std::thread::sleep(std::time::Duration::from_millis(250));
        let message = |out: &Output| out.voice.as_ref().unwrap().message.clone();
        talk.hear();
        held();
        assert_eq!(message(&talk.call()), "文字にしています");
        // 押しっぱなしは、数えない
        assert_eq!(message(&talk.call()), "文字にしています");
        held();
        assert_eq!(
            message(&talk.call()),
            "文字にしています(終わったら、続けて聞きます)"
        );
        // 前の文を確定して、そのまま次を聞く
        let out = talk.poll("確定", |o| o.committed.is_some());
        assert_eq!(out.committed.as_deref(), Some("今日は晴れです。"));
        assert!(out.voice.unwrap().poll_after_ms.is_some());
        talk.poll("次の下書き", |o| shown(o) == "今日は");
        // 予約したあとの Enter は、確定して終わり
        held();
        talk.call();
        held();
        talk.voice(VoiceAction::Toggle);
        talk.press(Key::Enter);
        let out = talk.poll("確定", |o| o.committed.is_some());
        assert_eq!(out.committed.as_deref(), Some("今日は晴れです。"));
        assert_eq!(out.voice, None);
        // Esc は、予約も取り消す
        talk.hear();
        held();
        talk.call();
        held();
        talk.call();
        assert_eq!(talk.press(Key::Escape).voice, None);
        assert!(talk.1.dictations.is_empty());
    }

    #[test]
    fn it_tells_why_it_cannot_listen() {
        let state = state_with_voice(
            "voice-blocked",
            r#"{"key":"ctrl_henkan","enabled":true,"mic":"blocked"}"#,
        );
        let mut talk = Talk::new(&state);
        // パスワードの欄では、プロセスも起動しない
        let mut params = Talk::params(Key::Henkan, true);
        params.no_learning = true;
        let out: Output = serde_json::from_value(talk.ask(Request::SendKey(params))).unwrap();
        assert!(!out.voice.unwrap().active && talk.1.dictations.is_empty());
        // Windows の設定で止められている
        talk.call();
        let out = talk.poll("理由", |o| o.voice.as_ref().is_some_and(|v| !v.active));
        assert_eq!(out.voice.unwrap().message, "許可がない");
        assert!(talk.1.dictations.is_empty());
    }

    #[test]
    fn assigned_keys_follow_the_settings_and_carry_the_popup_only_when_the_mode_changes() {
        let dir = std::env::temp_dir().join(format!("kinamoci-server-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let press = |keys: &str, key: Key, ctrl: bool| {
            let text = format!(r#"{{"format":"kinamoci-settings","version":1,"keys":{keys}}}"#);
            std::fs::write(&path, text).unwrap();
            let state = ServerState::new("1", Some(path.clone()));
            let params = KeyParams {
                session: 1,
                key,
                modifiers: Modifiers {
                    ctrl,
                    ..Modifiers::default()
                },
                no_learning: false,
            };
            let responses = run(
                &state,
                &[
                    hello(),
                    Request::CreateSession,
                    Request::TestKey(params),
                    Request::SendKey(params),
                ],
            );
            let out = output(&responses[3]);
            assert_eq!(result_of(&responses[2])["eaten"], out.consumed);
            (out.consumed, out.mode.unwrap(), out.mode_popup.is_some())
        };
        let (on, off) = (ime::Mode::Hiragana, ime::Mode::Direct);
        // 既定(ひらがなで始まる)
        assert_eq!(press("{}", Key::Henkan, false), (true, on, false));
        assert_eq!(press("{}", Key::Muhenkan, false), (true, off, true));
        assert_eq!(press("{}", Key::Space, true), (false, on, false));
        // 設定で変える
        assert_eq!(
            press(r#"{"muhenkan":"none"}"#, Key::Muhenkan, false),
            (false, on, false)
        );
        assert_eq!(
            press(r#"{"ctrl_space":"toggle"}"#, Key::Space, true),
            (true, off, true)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

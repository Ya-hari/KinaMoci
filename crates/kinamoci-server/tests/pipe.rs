//! 本物の名前付きパイプでの、通しの確認(Windows のみ)。サーバーを同じプロセスの別スレッドで動かして、
//! `kinamoci-ipc` のクライアントでつなぐ。パイプの名前は、テストごとに別(本物のサーバーと、ぶつからない)。

#![cfg(windows)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use kinamoci_ipc::client::{ClientError, ControlClient};
use kinamoci_ipc::protocol::{EngineState, ErrorCode};
use kinamoci_ipc::settings::{Settings, Theme, save};
use kinamoci_server::pipe::{PipeError, run};
use kinamoci_server::state::ServerState;

fn unique_pipe(name: &str) -> String {
    format!(
        r"\\.\pipe\kinamoci-test-{}-{name}-control",
        std::process::id()
    )
}

fn temp_settings(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kinamoci-server-pipe-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("settings.json")
}

/// サーバーを別スレッドで動かして、つなげるようになるまで待つ。
fn start(pipe: &str, state: &Arc<ServerState>) -> std::thread::JoinHandle<Result<(), PipeError>> {
    let (pipe_owned, state) = (pipe.to_string(), Arc::clone(state));
    let handle = std::thread::spawn(move || run(&pipe_owned, state));
    for _ in 0..100 {
        if std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe)
            .is_ok()
        {
            // 試しにつないだ接続は、すぐ閉じる(サーバーは、次の接続を待つ)
            return handle;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("サーバーが、パイプを作りませんでした");
}

#[test]
fn full_conversation_over_a_real_named_pipe() {
    let pipe = unique_pipe("full");
    let settings_path = temp_settings("full");
    let state = Arc::new(ServerState::new("0.1.0", Some(settings_path.clone())));
    let server = start(&pipe, &state);

    let mut client = ControlClient::connect_to(&pipe).unwrap();
    // Hello の前の要求は、断られる
    match client.get_status() {
        Err(ClientError::Server(e)) => assert_eq!(e.code, ErrorCode::HelloRequired),
        other => panic!("{other:?}"),
    }
    let hello = client.hello("pipe-test", "0").unwrap();
    assert_eq!(hello.protocol, 1);
    assert_eq!(hello.server_version, "0.1.0");

    let status = client.get_status().unwrap();
    assert_eq!(status.engine, EngineState::NotConnected);
    assert_eq!(status.settings.path, settings_path.display().to_string());
    assert!(client.get_effective_settings().unwrap().settings == Settings::default());

    // 設定画面の流れ: 保存 → ReloadSettings → 反映
    let mut settings = Settings::default();
    settings.appearance.theme = Theme::Dark;
    settings.appearance.candidate_window.corner_radius = 12;
    save(&settings_path, &settings).unwrap();
    let reloaded = client.reload_settings().unwrap();
    assert!(reloaded.warnings.is_empty());
    let effective = client.get_effective_settings().unwrap();
    assert_eq!(effective.settings, settings);

    // もう 1 つの接続が、同時にあってもよい
    let mut second = ControlClient::connect_to(&pipe).unwrap();
    second.hello("second", "0").unwrap();
    assert_eq!(
        second
            .get_effective_settings()
            .unwrap()
            .settings
            .appearance
            .theme,
        Theme::Dark
    );
    drop(second);

    // 終了: 応答が返り、待ち受けが止まる
    client.shutdown().unwrap();
    assert!(server.join().unwrap().is_ok());
    assert!(state.shutdown_requested());
    // パイプは、もうない
    assert!(ControlClient::connect_to(&pipe).is_err());
}

#[test]
fn a_second_server_with_the_same_pipe_name_is_refused() {
    let pipe = unique_pipe("twice");
    let state = Arc::new(ServerState::new("0.1.0", None));
    let server = start(&pipe, &state);

    let other = Arc::new(ServerState::new("0.1.0", None));
    match run(&pipe, other) {
        Err(PipeError::AlreadyRunning) => {}
        other => panic!("2 つ目は、断られるはず: {other:?}"),
    }

    let mut client = ControlClient::connect_to(&pipe).unwrap();
    client.hello("t", "0").unwrap();
    client.shutdown().unwrap();
    assert!(server.join().unwrap().is_ok());
}

#[test]
fn the_default_pipe_name_is_per_user_and_matches_the_documented_form() {
    let name = kinamoci_ipc::pipe::control_pipe_path().unwrap();
    assert!(name.starts_with(r"\\.\pipe\kinamoci-S-1-"), "{name}");
    assert!(name.ends_with("-control"), "{name}");
}

// ---- IME 用パイプ ---------------------------------------------------------

use kinamoci_core::testutil::mini;
use kinamoci_ipc::ime::{ImeClient, Key, Modifiers, PreeditState};
use kinamoci_ipc::protocol::DictionaryInfo;
use kinamoci_server::pipe::run_ime;

fn unique_ime_pipe(name: &str) -> String {
    format!(r"\\.\pipe\kinamoci-test-{}-{name}-ime", std::process::id())
}

/// パイプのサーバーを動かしているスレッド。
type PipeThread = std::thread::JoinHandle<Result<(), PipeError>>;

/// 2 本のパイプのサーバーを、別スレッドで動かして、つなげるようになるまで待つ。
fn start_both(control: &str, ime: &str, state: &Arc<ServerState>) -> (PipeThread, PipeThread) {
    let control_thread = start(control, state);
    let (ime_owned, ime_state) = (ime.to_string(), Arc::clone(state));
    let ime_thread = std::thread::spawn(move || run_ime(&ime_owned, ime_state));
    for _ in 0..100 {
        if std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(ime)
            .is_ok()
        {
            return (control_thread, ime_thread);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("IME 用パイプが、作られませんでした");
}

fn type_text(
    client: &mut ImeClient<kinamoci_ipc::pipe_stream::PipeStream>,
    session: u64,
    text: &str,
) {
    for c in text.chars() {
        client
            .send_key(session, Key::Char { ch: c }, Modifiers::default())
            .unwrap();
    }
}

#[test]
fn ime_pipe_conversation_with_the_engine_over_a_real_named_pipe() {
    let (control, ime) = (unique_pipe("ime-conv"), unique_ime_pipe("conv"));
    let state = Arc::new(ServerState::new("0.1.0", None));
    state.set_engine(
        mini(),
        vec![DictionaryInfo {
            id: "mini".into(),
            name: "Mini".into(),
        }],
    );
    let (control_thread, ime_thread) = start_both(&control, &ime, &state);

    let mut client = ImeClient::connect_to(&ime, Duration::from_secs(3)).unwrap();
    let hello = client.hello("pipe-test", "0", Some("Test.exe")).unwrap();
    assert_eq!(hello.engine, EngineState::Running);
    let session = client.create_session().unwrap();

    type_text(&mut client, session, "kyouha");
    assert!(
        client
            .test_key(session, Key::Space, Modifiers::default())
            .unwrap()
    );
    let converted = client
        .send_key(session, Key::Space, Modifiers::default())
        .unwrap();
    let preedit = converted.preedit.unwrap();
    assert_eq!(
        (preedit.text.as_str(), preedit.state),
        ("今日は", PreeditState::Converting)
    );
    let committed = client
        .send_key(session, Key::Enter, Modifiers::default())
        .unwrap();
    assert_eq!(committed.committed.as_deref(), Some("今日は"));

    // 管理用パイプの状態に、エンジンと辞書が出る
    let mut ctl = ControlClient::connect_to(&control).unwrap();
    ctl.hello("t", "0").unwrap();
    let status = ctl.get_status().unwrap();
    assert_eq!(status.engine, EngineState::Running);
    assert_eq!(status.dictionaries[0].id, "mini");

    // 2 つ目の接続の Session は、独立している
    let mut second = ImeClient::connect_to(&ime, Duration::from_secs(3)).unwrap();
    second.hello("second", "0", None).unwrap();
    let s2 = second.create_session().unwrap();
    assert!(
        !second
            .send_key(s2, Key::Space, Modifiers::default())
            .unwrap()
            .consumed
    );
    drop(second);
    drop(client);

    // 終了: 管理用パイプの Shutdown で、2 本とも、待ち受けが止まる
    ctl.shutdown().unwrap();
    assert!(control_thread.join().unwrap().is_ok());
    assert!(ime_thread.join().unwrap().is_ok());
    assert!(ImeClient::connect_to(&ime, Duration::from_millis(100)).is_err());
}

/// パイプの、アクセス権と整合性レベルを、SDDL の文字列で読む。
fn sddl_of(path: &str) -> String {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{
        DACL_SECURITY_INFORMATION, LABEL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    };
    use windows::core::PWSTR;

    // 直前の接続が、サーバー側で片づくまで、パイプが埋まっている(ERROR_PIPE_BUSY = 231)ことがある。再試行する
    let started = std::time::Instant::now();
    let file = loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
        {
            Ok(file) => break file,
            Err(e)
                if e.raw_os_error() == Some(231) && started.elapsed() < Duration::from_secs(2) =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => panic!("パイプを開けません: {e}"),
        }
    };
    let handle = HANDLE(file.as_raw_handle());
    let information = DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `handle` は、いま開いているパイプのハンドル。`descriptor` は有効な書き込み先
    unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            information,
            None,
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    }
    .ok()
    .unwrap();
    let mut text = PWSTR::null();
    // SAFETY: `descriptor` は、`GetSecurityInfo` が返した有効な記述子。`text` は有効な書き込み先
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            SDDL_REVISION_1,
            information,
            &mut text,
            None,
        )
    }
    .unwrap();
    // SAFETY: 0 で終わる文字列が確保された
    let sddl = unsafe { text.to_string() }.unwrap();
    // SAFETY: どちらも、システムが `LocalAlloc` で確保したもの
    unsafe {
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
    }
    sddl
}

#[test]
fn ime_pipe_allows_app_containers_and_has_a_low_integrity_label_but_the_control_pipe_does_not() {
    let (control, ime) = (unique_pipe("acl"), unique_ime_pipe("acl"));
    let state = Arc::new(ServerState::new("0.1.0", None));
    let (control_thread, ime_thread) = start_both(&control, &ime, &state);

    let ime_sddl = sddl_of(&ime);
    let control_sddl = sddl_of(&control);
    // IME 用: AppContainer(ALL APPLICATION PACKAGES = S-1-15-2-1、別名 AC)に、許可がある。整合性レベルは Low(LW)
    assert!(
        ime_sddl.contains("S-1-15-2-1") || ime_sddl.contains(";AC)"),
        "{ime_sddl}"
    );
    assert!(ime_sddl.contains("ML;;NW;;;LW"), "{ime_sddl}");
    // 管理用: ユーザーだけ。AppContainer への許可も、Low の印も、ない
    assert!(
        !control_sddl.contains("S-1-15-2") && !control_sddl.contains(";AC)"),
        "{control_sddl}"
    );
    assert!(!control_sddl.contains("ML;;NW"), "{control_sddl}");

    let mut ctl = ControlClient::connect_to(&control).unwrap();
    ctl.hello("t", "0").unwrap();
    ctl.shutdown().unwrap();
    assert!(control_thread.join().unwrap().is_ok());
    assert!(ime_thread.join().unwrap().is_ok());
}

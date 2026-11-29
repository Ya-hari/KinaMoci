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

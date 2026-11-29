//! kinamoci-server: KinaMoci のサーバー(別プロセス)。
//!
//! 使い方(普段は、DLL がバックグラウンドで起動する。手で動かすときの例):
//! ```text
//! cargo run -p kinamoci-server                         # 標準の設定ファイルとパイプ名で動かす
//! cargo run -p kinamoci-server -- --settings C:\x\settings.json --pipe \\.\pipe\kinamoci-test-control
//! ```
//! 終了は、`cargo run -p kinamoci-ipc --example ctl -- shutdown`。ログは `%LOCALAPPDATA%\KinaMoci\log\server.log`。
//! リリースビルドは、コンソールの窓を出さない(デバッグビルドは、出す)。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use std::sync::Arc;
    use std::time::Duration;

    use kinamoci_server::log;
    use kinamoci_server::pipe::{PipeError, run};
    use kinamoci_server::state::ServerState;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let value_of = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    log::init(log::default_path());
    let version = env!("CARGO_PKG_VERSION");
    let settings_path = value_of("--settings")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_ipc::settings::default_path);
    let pipe_path = match value_of("--pipe") {
        Some(path) => path,
        None => match kinamoci_ipc::pipe::control_pipe_path() {
            Ok(path) => path,
            Err(e) => {
                log!("cannot determine the pipe name: {e}");
                eprintln!("パイプの名前を決められません: {e}");
                std::process::exit(1);
            }
        },
    };
    log!(
        "starting: version={version} pid={} pipe={pipe_path} settings={settings_path:?}",
        std::process::id()
    );

    let state = Arc::new(ServerState::new(version, settings_path));
    for warning in &state.status().settings.warnings {
        log!("settings: {} {}", warning.key, warning.message);
    }

    // 保険: 設定ファイルの更新時刻を 1 秒ごとに見て、変わっていたら読み直す(本筋は、設定画面からの ReloadSettings)
    let watcher_state = Arc::clone(&state);
    std::thread::spawn(move || {
        while !watcher_state.shutdown_requested() {
            std::thread::sleep(Duration::from_secs(1));
            if watcher_state.poll_file_change() {
                log!("settings file changed on disk; reloaded");
            }
        }
    });

    match run(&pipe_path, state) {
        Ok(()) => log!("stopped"),
        Err(PipeError::AlreadyRunning) => {
            log!("another server is already running; exiting");
            eprintln!("サーバーは、すでに動いています");
        }
        Err(e) => {
            log!("pipe server failed: {e}");
            eprintln!("失敗しました: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("kinamoci-server は、Windows でだけ動きます");
    std::process::exit(1);
}

//! kinamoci-server: KinaMoci のサーバー(別プロセス)。
//!
//! 使い方(普段は、DLL がバックグラウンドで起動する。手で動かすときの例):
//! ```text
//! cargo run -p kinamoci-server -- --data-dir build     # リポジトリの build/ の辞書で動かす(標準の設定ファイルとパイプ名)
//! cargo run -p kinamoci-server -- --data-dir build --settings C:\x\settings.json --pipe \\.\pipe\kinamoci-test-control --ime-pipe \\.\pipe\kinamoci-test-ime
//! ```
//! 辞書(`base-mozc.kmdic`・`sudachi.kmdic`)と連接表(`mozc.kmcon`)は、`--data-dir` で指定する。指定しなければ、実行ファイルの隣の
//! `..\data\`、なければ `data\` を使う。読み込みは別のスレッドで行い、その間も、管理用パイプには答える(`engine` が `loading`)。
//! 終了は、`cargo run -p kinamoci-ipc --example ctl -- shutdown`。ログは `%LOCALAPPDATA%\KinaMoci\log\server.log`。
//! リリースビルドは、コンソールの窓を出さない(デバッグビルドは、出す)。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use std::sync::Arc;
    use std::time::Duration;

    use kinamoci_server::log;
    use kinamoci_server::pipe::{PipeError, run, run_ime};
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
    let ime_pipe_path = match value_of("--ime-pipe") {
        Some(path) => path,
        None => match kinamoci_ipc::pipe::ime_pipe_path() {
            Ok(path) => path,
            Err(e) => {
                log!("cannot determine the IME pipe name: {e}");
                eprintln!("IME 用パイプの名前を決められません: {e}");
                std::process::exit(1);
            }
        },
    };
    // 辞書の場所: --data-dir、なければ、実行ファイルの隣の ..\data、なければ data
    let data_dir = value_of("--data-dir")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
                .unwrap_or_default();
            let shared = exe_dir.join("..").join("data");
            if shared.is_dir() {
                shared
            } else {
                exe_dir.join("data")
            }
        });
    log!(
        "starting: version={version} pid={} pipe={pipe_path} ime-pipe={ime_pipe_path} settings={settings_path:?} data={}",
        std::process::id(),
        data_dir.display()
    );

    let state = Arc::new(ServerState::new(version, settings_path));
    state.start_engine_loading(data_dir);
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

    // IME 用パイプは、別のスレッドで待ち受ける。止まったら(失敗したら)、サーバー全体を止める
    let ime_state = Arc::clone(&state);
    std::thread::spawn(move || {
        if let Err(e) = run_ime(&ime_pipe_path, Arc::clone(&ime_state)) {
            log!("IME pipe server failed: {e}");
            ime_state.request_shutdown();
            // 管理用パイプの待ち受けを起こして、終了させる
            for path in ime_state.pipe_paths() {
                let _ = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&path);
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

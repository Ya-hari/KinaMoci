//! kinamoci-server: KinaMoci のサーバー(別プロセス)。
//!
//! 使い方(普段は、DLL がバックグラウンドで起動する。手で動かすときの例):
//! ```text
//! cargo run -p kinamoci-server -- --data-dir build     # リポジトリの build/ の辞書で動かす(標準の設定ファイルとパイプ名)
//! cargo run -p kinamoci-server -- --data-dir build --settings C:\x\settings.json --pipe \\.\pipe\kinamoci-test-control --ime-pipe \\.\pipe\kinamoci-test-ime
//! ```
//! 辞書(`base-mozc.kmdic`・`sudachi.kmdic`)と連接表(`mozc.kmcon`)は、`--data-dir` で指定する。指定しなければ、実行ファイルの隣の
//! `..\data\`、なければ `data\` を使う。読み込みは別のスレッドで行い、その間も、管理用パイプには答える(`engine` が `loading`)。
//! 起動したら、まず、名前付きミューテックスで「ユーザーごとに 1 つだけ」に絞る(取れなければ、何もせずに終了する)。
//! 状態を見る・止めるのは、`kinamoci-ctl status` / `kinamoci-ctl stop`(コンソール用の別の実行ファイル)。
//! ログは `%LOCALAPPDATA%\KinaMoci\log\server.log`。
//! リリースビルドは、コンソールの窓を出さない(デバッグビルドは、出す)。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// 補正を作るプログラムの場所(サーバーの隣)。
#[cfg(any(windows, unix))]
fn default_zenz_exe() -> std::path::PathBuf {
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name(format!("kinamoci-zenz{}", std::env::consts::EXE_SUFFIX))
}

/// 音声入力のプログラムの場所(サーバーの隣)。
#[cfg(any(windows, unix))]
fn default_voice_exe() -> std::path::PathBuf {
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name(format!("kinamoci-voice{}", std::env::consts::EXE_SUFFIX))
}

#[cfg(unix)]
mod unix_signal {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI32, Ordering};

    use kinamoci_server::log;
    use kinamoci_server::pipe::wake_pipes;
    use kinamoci_server::state::ServerState;

    static WAKE_WRITE_FD: AtomicI32 = AtomicI32::new(-1);

    #[cfg(target_os = "linux")]
    fn errno_ptr() -> *mut libc::c_int {
        // SAFETY: __errno_location は現在のスレッドの errno へのポインタを返す
        unsafe { libc::__errno_location() }
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    fn errno_ptr() -> *mut libc::c_int {
        // SAFETY: __error は現在のスレッドの errno へのポインタを返す
        unsafe { libc::__error() }
    }

    extern "C" fn on_signal(_sig: libc::c_int) {
        let ptr = errno_ptr();
        // SAFETY: ptr は現在スレッドの有効な errno アドレス
        let saved_errno = unsafe { *ptr };
        let fd = WAKE_WRITE_FD.load(Ordering::Acquire);
        if fd >= 0 {
            let byte = 1u8;
            // SAFETY: write は async-signal-safe であり、fd は非ブロッキングのパイプ書き込み端
            let _ = unsafe { libc::write(fd, (&raw const byte).cast(), 1) };
        }
        // SAFETY: シグナルハンドラ終了前に errno を元の値へ戻す
        unsafe { *ptr = saved_errno };
    }

    pub fn install(state: Arc<ServerState>) {
        let mut fds = [-1i32; 2];
        // SAFETY: 2 要素の有効な配列ポインタを渡してパイプを作成する
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            log!("failed to create signal pipe");
            return;
        }
        let close_both = |fds: [i32; 2]| {
            // SAFETY: pipe が返した有効な fd を閉じる
            unsafe {
                libc::close(fds[0]);
                libc::close(fds[1]);
            }
        };
        for fd in fds {
            // SAFETY: pipe が返した有効な fd に対して FD_CLOEXEC を設定する
            let ok = unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                flags >= 0 && libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) == 0
            };
            if !ok {
                log!("failed to set FD_CLOEXEC on signal pipe");
                close_both(fds);
                return;
            }
        }
        // SAFETY: fds[1] は有効なパイプ書き込み端であり、非ブロッキングにする
        let nonblock_ok = unsafe {
            let flags = libc::fcntl(fds[1], libc::F_GETFL);
            flags >= 0 && libc::fcntl(fds[1], libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
        };
        if !nonblock_ok {
            log!("failed to set O_NONBLOCK on signal pipe");
            close_both(fds);
            return;
        }
        WAKE_WRITE_FD.store(fds[1], Ordering::Release);

        // SAFETY: sigaction 構造体をゼロ初期化して async-signal-safe なハンドラを登録する
        let registered = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as *const () as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&raw mut action.sa_mask);
            libc::sigaction(libc::SIGTERM, &raw const action, std::ptr::null_mut()) == 0
                && libc::sigaction(libc::SIGINT, &raw const action, std::ptr::null_mut()) == 0
        };
        if !registered {
            log!("failed to register signal handlers");
            WAKE_WRITE_FD.store(-1, Ordering::Release);
            close_both(fds);
            return;
        }

        let read_fd = fds[0];
        std::thread::spawn(move || {
            let mut buf = [0u8; 16];
            loop {
                // SAFETY: read_fd はこのスレッドが所有する有効なパイプ読み取り端
                let n = unsafe { libc::read(read_fd, buf.as_mut_ptr().cast(), buf.len()) };
                if n > 0 {
                    log!("received termination signal; shutting down");
                    state.request_shutdown();
                    wake_pipes(&state.pipe_paths());
                    break;
                }
                if n == 0 {
                    break;
                }
                if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                    break;
                }
            }
            WAKE_WRITE_FD.store(-1, Ordering::Release);
            // SAFETY: read_fd はこのスレッドだけが所有している
            unsafe {
                libc::close(read_fd);
            }
        });
    }
}

#[cfg(any(windows, unix))]
fn main() {
    use std::sync::Arc;
    use std::time::Duration;

    use kinamoci_server::log;
    use kinamoci_server::pipe::{PipeError, run, run_ime, wake_pipes};
    use kinamoci_server::single::{self, Acquire};
    use kinamoci_server::state::ServerState;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let value_of = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    // 取り込んだ辞書を作るだけの起動(`imported_store` から)。サーバーとしては動かず、失敗の理由を標準エラーに書く
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if raw.first().is_some_and(|a| a == "--build-dictionary") {
        let result = kinamoci_server::imported_store::Job::from_args(&raw[1..])
            .ok_or_else(|| "引数が正しくありません".to_string())
            .and_then(|job| job.run());
        if let Err(message) = result {
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "{message}");
            std::process::exit(1);
        }
        return;
    }

    log::init(log::default_path());
    // 落ちたら、場所だけを記録する(中身には、打った文字が入ることがあるので、書かない)。
    // 接続ごとのスレッドが落ちると、DLL からは「応答の前に、接続が閉じられました」としか見えない
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        log::write(&format!("panicked at {at}"));
    }));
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
    // ユーザーごとに 1 つだけ: **辞書もパイプも触る前に**、排他ロックで絞る。
    // 2 つが同時に起動したとき、片方が管理用を、もう片方が IME 用を取って、両方とも終了するのを防ぐ。
    // 取れなかった側は、何もせずに終了する。この値は、終了するまで持っておく(`_single`)
    let _single = match single::acquire(&single::mutex_name_for(&pipe_path)) {
        Ok(Acquire::Acquired(guard)) => Some(guard),
        Ok(Acquire::AlreadyRunning) => {
            log!("another server is already running; exiting");
            eprintln!("サーバーは、すでに動いています");
            return;
        }
        Err(e) => {
            // ロックを作れなくても、止まらない(待ち受け側が 2 つ目を断る)
            log!("cannot create the single-instance lock: {e}; continuing without it");
            None
        }
    };
    let data_dir = value_of("--data-dir")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(kinamoci_ipc::settings::installed_data_dir);
    log!(
        "starting: version={version} pid={} pipe={pipe_path} ime-pipe={ime_pipe_path} settings={settings_path:?} data={}",
        std::process::id(),
        data_dir.display()
    );

    let state = Arc::new(ServerState::new(version, settings_path));
    #[cfg(unix)]
    unix_signal::install(Arc::clone(&state));
    // zenz のモデル: インストール先にあれば、それを使う。なければ、設定画面が置いたもの
    let zenz_models = match value_of("--zenz-model") {
        Some(model) => vec![model.into()],
        None => std::iter::once(data_dir.clone())
            .chain(kinamoci_ipc::settings::zenz_model_dir())
            .map(|dir| dir.join(kinamoci_ipc::settings::ZENZ_MODEL_FILE))
            .collect(),
    };
    let zenz_exe = value_of("--zenz-exe")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_zenz_exe);
    state.configure_zenz(
        zenz_models
            .iter()
            .map(|model: &std::path::PathBuf| {
                kinamoci_server::zenz::Launch::new(zenz_exe.clone(), model)
            })
            .collect(),
    );
    let voice_model = value_of("--voice-model")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_ipc::settings::voice_model_dir);
    if let Some(model) = voice_model {
        let exe = value_of("--voice-exe")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(default_voice_exe);
        state
            .voice()
            .configure(kinamoci_server::voice::launch(exe, &model));
    }
    if let Some(dir) = value_of("--dictionaries")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_server::imported_store::default_dir)
    {
        state
            .imported()
            .configure(dir, data_dir.clone(), std::env::current_exe().ok());
    }
    let packs_dir = value_of("--packs")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_ipc::settings::packs_dir);
    state.start_engine_loading(data_dir, packs_dir);
    if let Some(path) = value_of("--user-dictionary")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_server::userdict_store::default_path)
    {
        state.load_user_dictionary(path);
    }
    if let Some(path) = value_of("--learning")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_server::learning_store::default_path)
    {
        state.load_learning(path);
        state.start_learning_saver();
    }
    if let Some(path) = value_of("--typo-log")
        .map(std::path::PathBuf::from)
        .or_else(kinamoci_server::typo_store::default_path)
    {
        state.set_typo_log_path(path);
    }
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

    struct ShutdownOnDrop(Arc<ServerState>);
    impl Drop for ShutdownOnDrop {
        fn drop(&mut self) {
            self.0.request_shutdown();
            wake_pipes(&self.0.pipe_paths());
        }
    }

    let ime_state = Arc::clone(&state);
    let ime_handle = std::thread::spawn(move || {
        let _wake = ShutdownOnDrop(Arc::clone(&ime_state));
        let res = run_ime(&ime_pipe_path, Arc::clone(&ime_state));
        if let Err(ref e) = res {
            log!("IME pipe server failed: {e}");
        }
        res
    });

    let result = run(&pipe_path, Arc::clone(&state));
    state.request_shutdown();
    wake_pipes(&state.pipe_paths());
    let ime_result = ime_handle.join();

    if state.save_learning() {
        log!("learning saved at shutdown");
    }
    match result {
        Ok(()) => match ime_result {
            Ok(Ok(())) => log!("stopped"),
            Ok(Err(e)) => {
                eprintln!("失敗しました: {e}");
                std::process::exit(1);
            }
            Err(_) => {
                log!("IME pipe thread panicked");
                eprintln!("IME パイプのスレッドが異常終了しました");
                std::process::exit(1);
            }
        },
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

#[cfg(not(any(windows, unix)))]
fn main() {
    eprintln!("kinamoci-server は、この OS にまだ対応していません");
    std::process::exit(1);
}

//! 簡単なファイルのログ。
//!
//! DLL はアプリの中で動くので、失敗してもアプリには何も見えない。そこで、`%LOCALAPPDATA%\KinaMoci\log\tsf.log` に書く。
//! ログを書く処理が失敗しても、アプリには影響させない(エラーは捨てる)。
//! ファイルが 1MB を超えたら、`tsf.log.old` に回して、新しく書き始める。

use std::io::Write;
use std::path::PathBuf;

const MAX_BYTES: u64 = 1 << 20;

/// `%LOCALAPPDATA%\KinaMoci` の場所。
pub fn app_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("KinaMoci"))
}

fn log_path() -> Option<PathBuf> {
    app_dir().map(|dir| dir.join("log").join("tsf.log"))
}

/// 1行書く。時刻は UNIX 時間の秒(Windows の API を増やさないため)。プロセスの ID も付ける(どのアプリのログか分かるように)。
pub fn write(message: &str) {
    let Some(path) = log_path() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = writeln!(file, "{secs} pid={} {message}", std::process::id());
}

/// 書式付きでログを書く。
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::log::write(&format!($($arg)*))
    };
}
pub(crate) use log;

/// `%LOCALAPPDATA%\KinaMoci\disable` というファイルがあれば true。
/// 困ったときに、このファイルを作れば、IME はキーを何も受け取らなくなる(アンインストールしなくてもよい)。
pub fn is_disabled() -> bool {
    app_dir().is_some_and(|dir| dir.join("disable").exists())
}

//! 簡単なファイルのログ: `%LOCALAPPDATA%\KinaMoci\log\server.log`。1MB を超えたら、`server.log.old` に回す。
//!
//! `init` を呼ぶまでは、何も書かない(テストが、本物のログを汚さないように)。書けなくても、エラーにはしない。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const MAX_BYTES: u64 = 1 << 20;

static PATH: OnceLock<PathBuf> = OnceLock::new();

/// ログを書き始める。`path` は、ログのファイル(`None` なら、書かない)。
pub fn init(path: Option<PathBuf>) {
    if let Some(path) = path {
        let _ = PATH.set(path);
    }
}

/// 標準の場所(`%LOCALAPPDATA%\KinaMoci\log\server.log`)。
pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| {
        PathBuf::from(dir)
            .join("KinaMoci")
            .join("log")
            .join("server.log")
    })
}

/// `path` に 1 行足す。ディレクトリがなければ作り、`max_bytes` を超えていたら `.old` に回す。
fn write_at(path: &Path, message: &str, max_bytes: u64) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > max_bytes) {
        let _ = std::fs::rename(path, path.with_extension("log.old"));
    }
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = writeln!(file, "{secs} {message}");
}

/// 1 行書く。
pub fn write(message: &str) {
    if let Some(path) = PATH.get() {
        write_at(path, message, MAX_BYTES);
    }
}

/// 書式付きでログを書く。
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::log::write(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_rotates() {
        let dir = std::env::temp_dir().join(format!("kinamoci-server-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("log").join("server.log");
        for i in 0..30 {
            write_at(&path, &format!("line {i}"), 100);
        }
        assert!(dir.join("log").join("server.log.old").exists());
        assert!(std::fs::read_to_string(&path).unwrap().contains("line 29"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn does_nothing_before_init() {
        // init を呼んでいないので、書かない(パニックもしない)
        write("ignored");
    }
}

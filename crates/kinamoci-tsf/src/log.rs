//! 簡単なファイルのログ。
//!
//! DLL はアプリの中で動くので、失敗してもアプリには何も見えない。そこで、`%LOCALAPPDATA%\KinaMoci\log\tsf.log` に書く。
//! 書くのは、起動(`Activate`)・終了(`Deactivate`)・登録・エラー(パニックや編集の失敗)のとき。キーを打つたびには書かない。
//! ログを書く処理が失敗しても、アプリには影響させない(エラーは捨てる)。
//! ファイルが 1MB を超えたら、`tsf.log.old` に回して、新しく書き始める。

use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 1 << 20;

/// `%LOCALAPPDATA%\KinaMoci` の場所。
pub fn app_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("KinaMoci"))
}

fn log_path() -> Option<PathBuf> {
    app_dir().map(|dir| dir.join("log").join("tsf.log"))
}

/// `path` に1行足す。ディレクトリがなければ作る。`max_bytes` を超えていたら、`.old` に回してから書く。
/// 時刻は UNIX 時間の秒(Windows の API を増やさないため)。プロセスの ID も付ける(どのアプリのログか分かるように)。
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
    let _ = writeln!(file, "{secs} pid={} {message}", std::process::id());
}

/// 1行書く。
pub fn write(message: &str) {
    if let Some(path) = log_path() {
        write_at(&path, message, MAX_BYTES);
    }
}

/// 書式付きでログを書く。
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::log::write(&format!($($arg)*))
    };
}
pub(crate) use log;

/// `dir` の中に `disable` というファイルがあるか。
fn disabled_in(dir: &Path) -> bool {
    dir.join("disable").exists()
}

/// `%LOCALAPPDATA%\KinaMoci\disable` というファイルがあれば true。
/// 困ったときに、このファイルを作れば、IME はキーを何も受け取らなくなる(アンインストールしなくてもよい)。
pub fn is_disabled() -> bool {
    app_dir().is_some_and(|dir| disabled_in(&dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// テスト用の、空の一時フォルダ(プロセスごと・テストごとに別の名前)。
    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-log-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn writes_lines_and_creates_missing_directories() {
        let dir = temp_dir("write");
        // log\ のフォルダがまだなくても、作って書く
        let path = dir.join("log").join("tsf.log");
        write_at(&path, "first", MAX_BYTES);
        write_at(&path, "second", MAX_BYTES);
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        // 「時刻 pid=番号 メッセージ」の形
        let pid = format!("pid={} ", std::process::id());
        assert!(lines[0].contains(&pid) && lines[0].ends_with(" first"));
        assert!(lines[1].ends_with(" second"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotates_when_the_file_is_too_large() {
        let dir = temp_dir("rotate");
        let path = dir.join("tsf.log");
        // 上限を 100 バイトにして、超えるまで書く
        for i in 0..20 {
            write_at(&path, &format!("line {i}"), 100);
        }
        let old = dir.join("tsf.log.old");
        assert!(old.exists(), "上限を超えたら、.old に回す");
        assert!(std::fs::metadata(&path).unwrap().len() <= 200);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_to_an_unwritable_place_does_not_panic() {
        // ファイルがある場所を、フォルダとして使おうとする(書けない)。エラーは捨てて、パニックしない
        let dir = temp_dir("unwritable");
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        write_at(&blocker.join("log").join("tsf.log"), "ignored", MAX_BYTES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disable_file_is_detected() {
        let dir = temp_dir("disable");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!disabled_in(&dir));
        std::fs::write(dir.join("disable"), "").unwrap();
        assert!(disabled_in(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

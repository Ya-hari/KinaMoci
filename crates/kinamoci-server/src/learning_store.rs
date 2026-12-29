//! 学習の保存と読み込み(`%LOCALAPPDATA%\KinaMoci\learning\learning.tsv`)。形は `docs/dev/learning.md`。
//!
//! - 読む: 壊れている・知らない形式なら、`learning.tsv.broken` に名前を変えて、空で始める(中身はログに出さない。数だけ)
//! - 書く: 一時ファイルに書いてから、入れ替える(途中で止まっても、前のファイルが残る)
//!
//! 暗号化(`storage.encrypt`)を足すときは、この読み書きだけを変える。

use std::io;
use std::path::{Path, PathBuf};

use kinamoci_core::learning::{self, Learning};

use crate::log;

/// 標準の場所(Windows: `%LOCALAPPDATA%\KinaMoci\learning\learning.tsv`、Unix: `$XDG_DATA_HOME/kinamoci/learning/learning.tsv`)。
pub fn default_path() -> Option<PathBuf> {
    kinamoci_ipc::settings::data_dir().map(|dir| dir.join("learning").join("learning.tsv"))
}

/// 読む。ファイルがなければ空。古いものは捨てる(`expire`)。
pub fn load(path: &Path) -> Learning {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Learning::new(),
        Err(e) => {
            log!("learning: cannot read the file ({e}); starting empty");
            set_aside(path);
            return Learning::new();
        }
    };
    match Learning::from_text(&text, Default::default()) {
        Ok((mut learning, skipped)) => {
            learning.expire(learning::today());
            log!(
                "learning: loaded {} words, {} pairs ({skipped} lines skipped)",
                learning.word_count(),
                learning.pair_count()
            );
            learning
        }
        Err(_) => {
            log!("learning: unknown file format; moved aside and starting empty");
            set_aside(path);
            Learning::new()
        }
    }
}

/// 読めないファイルを、`.broken` に回す(次に保存するとき、上書きされないように)。
fn set_aside(path: &Path) {
    let mut broken = path.as_os_str().to_owned();
    broken.push(".broken");
    let _ = std::fs::rename(path, PathBuf::from(broken));
}

/// 書く(`text` は `Learning::to_text()`)。一時ファイルに書いてから、入れ替える。
pub fn save(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_core::learning::Committed;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-learning-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn one_word() -> Learning {
        let mut l = Learning::new();
        let committed = [Committed {
            reading: "きょう",
            surface: "京",
            chosen: true,
        }];
        l.record(None, &committed, learning::today());
        l
    }

    #[test]
    fn saves_and_loads_back() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("learning").join("learning.tsv");
        save(&path, &one_word().to_text()).unwrap();
        assert!(!path.with_extension("tsv.tmp").exists());
        assert_eq!(load(&path).word_count(), 1);
    }

    #[test]
    fn a_missing_file_is_empty() {
        let dir = temp_dir("missing");
        assert!(load(&dir.join("none.tsv")).is_empty());
    }

    #[test]
    fn an_unknown_format_is_set_aside() {
        let dir = temp_dir("broken");
        let path = dir.join("learning.tsv");
        std::fs::write(&path, "something else\n").unwrap();
        assert!(load(&path).is_empty());
        assert!(!path.exists());
        assert!(dir.join("learning.tsv.broken").exists());
    }
}

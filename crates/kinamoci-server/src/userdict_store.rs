//! ユーザー辞書の保存と読み込み(`%APPDATA%\KinaMoci\user-dictionary.tsv`)。形は `docs/dev/learning.md` の「ユーザー辞書」。
//!
//! 書くのはサーバーだけ。変わったらすぐ、一時ファイルに書いてから入れ替える。
//! 読めない(知らない形式の)ファイルは、`.broken` に回して、空で始める(上書きで失わないため)。
//! 暗号化を足すときは、この読み書きだけを変える(学習と同じ作り)。

use std::io;
use std::path::{Path, PathBuf};

use kinamoci_core::userdict::UserDictionary;

use crate::log;

/// 標準の場所(Windows: `%APPDATA%\KinaMoci\user-dictionary.tsv`、Unix: `$XDG_CONFIG_HOME/kinamoci/user-dictionary.tsv`)。
pub fn default_path() -> Option<PathBuf> {
    kinamoci_ipc::settings::config_dir().map(|dir| dir.join("user-dictionary.tsv"))
}

/// 読む。ファイルがなければ空。
pub fn load(path: &Path) -> UserDictionary {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return UserDictionary::new(),
        Err(e) => {
            log!("user dictionary: cannot read the file ({e}); starting empty");
            set_aside(path);
            return UserDictionary::new();
        }
    };
    match UserDictionary::from_text(&text) {
        Ok((dictionary, skipped)) => {
            log!(
                "user dictionary: loaded {} words ({skipped} lines skipped)",
                dictionary.len()
            );
            dictionary
        }
        Err(_) => {
            log!("user dictionary: unknown file format; moved aside and starting empty");
            set_aside(path);
            UserDictionary::new()
        }
    }
}

fn set_aside(path: &Path) {
    let mut broken = path.as_os_str().to_owned();
    broken.push(".broken");
    let _ = std::fs::rename(path, PathBuf::from(broken));
}

/// 書く(`text` は `UserDictionary::to_text()`)。一時ファイルに書いてから、入れ替える。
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
    use kinamoci_core::userdict::{Pos, UserWord};

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-userdict-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saves_and_loads_back() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("sub").join("user-dictionary.tsv");
        let mut d = UserDictionary::new();
        d.add(UserWord {
            reading: "きなもち".into(),
            surface: "KinaMoci".into(),
            pos: Pos::Noun,
            memo: String::new(),
            day: 1,
        });
        save(&path, &d.to_text()).unwrap();
        assert_eq!(load(&path).len(), 1);
    }

    #[test]
    fn a_missing_file_is_empty_and_an_unknown_format_is_set_aside() {
        let dir = temp_dir("broken");
        assert!(load(&dir.join("none.tsv")).is_empty());
        let path = dir.join("user-dictionary.tsv");
        std::fs::write(&path, "other\n").unwrap();
        assert!(load(&path).is_empty());
        assert!(!path.exists());
        assert!(dir.join("user-dictionary.tsv.broken").exists());
    }
}

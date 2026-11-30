//! 変換エンジン(辞書と連接表からの変換器)の読み込み。サーバーが起動したら、別のスレッドで行う。
//!
//! 辞書は mmap で開くので、読み込みは速い(辞書だけで、起動 0.06 秒・メモリ 74MB という測定がある)。言語モデルは、まだ使わない。

use std::path::Path;

use kinamoci_core::Converter;
use kinamoci_core::penalty::Penalties;
use kinamoci_dict::{Connection, Dictionary};
use kinamoci_ipc::protocol::DictionaryInfo;

/// 連接表のファイル名(必須)。
pub const CONNECTION_FILE: &str = "mozc.kmcon";

/// 辞書のファイル名と、`GetStatus` に出す ID・名前。最初のものが先に引かれる。1 つ以上、あればよい。
pub const DICTIONARY_FILES: &[(&str, &str, &str)] = &[
    ("base-mozc.kmdic", "mozc", "Mozc"),
    ("sudachi.kmdic", "sudachi", "Sudachi(名詞)"),
];

/// 読み込んだエンジン。
pub struct Loaded {
    pub converter: Converter,
    pub dictionaries: Vec<DictionaryInfo>,
}

/// `data_dir` から、連接表と辞書を読んで、変換器を作る。失敗の理由は、人が読める文章で返す。
pub fn load(data_dir: &Path) -> Result<Loaded, String> {
    let connection_path = data_dir.join(CONNECTION_FILE);
    let connection = Connection::open(&connection_path)
        .map_err(|e| format!("連接表 {} を開けません: {e}", connection_path.display()))?;

    let mut dictionaries = Vec::new();
    let mut infos = Vec::new();
    for (file, id, name) in DICTIONARY_FILES {
        let path = data_dir.join(file);
        if !path.exists() {
            continue;
        }
        let dictionary = Dictionary::open(&path)
            .map_err(|e| format!("辞書 {} を開けません: {e}", path.display()))?;
        dictionaries.push(dictionary);
        infos.push(DictionaryInfo {
            id: (*id).to_string(),
            name: (*name).to_string(),
        });
    }
    if dictionaries.is_empty() {
        return Err(format!(
            "辞書が 1 つもありません({} の下の {})",
            data_dir.display(),
            DICTIONARY_FILES
                .iter()
                .map(|(f, _, _)| *f)
                .collect::<Vec<_>>()
                .join("・")
        ));
    }

    let mut converter =
        Converter::new(dictionaries, connection).map_err(|e| format!("変換器を作れません: {e}"))?;
    converter.set_penalties(Penalties::default());
    Ok(Loaded {
        converter,
        dictionaries: infos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_give_readable_errors() {
        let dir =
            std::env::temp_dir().join(format!("kinamoci-server-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let message = load(&dir).err().expect("連接表がないので、失敗");
        assert!(message.contains(CONNECTION_FILE), "{message}");
        let message = load(&dir.join("nope"))
            .err()
            .expect("フォルダがないので、失敗");
        assert!(message.contains(CONNECTION_FILE), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

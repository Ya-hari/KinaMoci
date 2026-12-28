//! 変換エンジン(辞書と連接表からの変換器)の読み込み。サーバーが起動したら、別のスレッドで行う。
//!
//! 辞書は mmap で開くので、読み込みは速い(辞書だけで、起動 0.06 秒・メモリ 74MB という測定がある)。
//! 言語モデルは、変換器を使えるようにしたあとで読んで、付ける(語彙の表を作るので、0.5 秒ほどかかる)。
//! 言語モデルがなくても、読めなくても、辞書だけで変換できる。

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use kinamoci_core::Converter;
use kinamoci_core::penalty::Penalties;
use kinamoci_core::rerank::DEFAULT_WEIGHT;
use kinamoci_core::typed_lang::TypedLang;
use kinamoci_dict::ngram::NgramModel;
use kinamoci_dict::{Connection, Dictionary};
use kinamoci_ipc::protocol::DictionaryInfo;

/// 連接表のファイル名(必須)。
pub const CONNECTION_FILE: &str = "mozc.kmcon";

/// 辞書のファイル名と、`GetStatus` に出す ID・名前(Mozc のほかは、ID は META の `name` と同じ)。最初のものが先に引かれる。1 つ以上、あればよい。
pub const DICTIONARY_FILES: &[(&str, &str, &str)] = &[
    ("base-mozc.kmdic", "mozc", "Mozc"),
    ("sudachi.kmdic", "sudachi", "Sudachi(名詞)"),
    ("zipcode.kmdic", "zipcode", "地名(郵便番号)"),
    ("english.kmdic", "english", "英単語(EJDict-hand)"),
    (
        "english-wiki.kmdic",
        "english-wiki",
        "英単語(英語版 Wikipedia)",
    ),
    ("names.kmdic", "names", "固有名詞(Wikipedia)"),
    ("literature.kmdic", "literature", "文学(青空文庫のルビ)"),
    ("otaku.kmdic", "otaku", "オタク"),
];

/// 言語モデルのファイル名(なくてもよい)。
pub const LANGUAGE_MODEL_FILE: &str = "lm.kmlm";

/// 打ったキーが英語か日本語かを見分ける表(`data/english/typed-lang.tsv`)。なくても動く。
pub const TYPED_LANG_FILE: &str = "typed-lang.tsv";

/// 候補に出す英語のつづりの表(`data/english/wikipedia-spellings.tsv`。CC BY-SA なので、プログラムに埋め込まない)。なくても動く。
pub const SPELLINGS_FILE: &str = "wikipedia-spellings.tsv";

/// 読み込んだエンジン。
pub struct Loaded {
    pub converter: Converter,
    pub dictionaries: Vec<DictionaryInfo>,
}

/// `data_dir` から、連接表と辞書を読んで、変換器を作る。失敗の理由は、人が読める文章で返す。
pub fn load(data_dir: &Path) -> Result<Loaded, String> {
    // 起動の直後は、ファイルが OS のキャッシュにない。使うページを 1 つずつ読むと遅いので、
    // 別のスレッドで、順に読んでおく(読み終わるのは、待たない)
    read_ahead(data_dir);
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
        // 配った辞書は、全部の語の検査を省いて開く(起動を速くする。語は、読むたびに確かめる)
        let dictionary = Dictionary::open_without_surface_check(&path)
            .map_err(|e| format!("辞書 {} を開けません: {e}", path.display()))?;
        infos.push(DictionaryInfo::from_meta(id, name, dictionary.meta_json()));
        dictionaries.push(dictionary);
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
    converter.use_candidate_data();
    attach_typed_lang(data_dir, &converter)?;
    attach_spellings(data_dir, &converter)?;
    Ok(Loaded {
        converter,
        dictionaries: infos,
    })
}

/// 連接表と辞書のファイルを、別のスレッドで先頭から読んで、OS のキャッシュに載せる。中身は使わない。
/// 読めないファイルは、飛ばす(開けないことは、[`load`] が知らせる)。
fn read_ahead(data_dir: &Path) {
    let paths: Vec<_> = std::iter::once(CONNECTION_FILE)
        .chain(DICTIONARY_FILES.iter().map(|(file, _, _)| *file))
        .map(|file| data_dir.join(file))
        .collect();
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; 1 << 20];
        for path in paths {
            let Ok(mut file) = std::fs::File::open(path) else {
                continue;
            };
            while matches!(file.read(&mut buffer), Ok(n) if n > 0) {}
        }
    });
}

/// `data_dir` に、打ったキーが英語か日本語かを見分ける表があれば、読んで変換器に付ける。
/// なければ、英語の文の見分けだけが使えない。
fn attach_typed_lang(data_dir: &Path, converter: &Converter) -> Result<(), String> {
    let path = data_dir.join(TYPED_LANG_FILE);
    if !path.exists() {
        return Ok(());
    }
    let table = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| TypedLang::parse(&text))
        .map_err(|e| format!("英語の見分けの表 {} を開けません: {e}", path.display()))?;
    converter.attach_typed_lang(table);
    Ok(())
}

/// `data_dir` に、英語のつづりの表があれば、読んで変換器に付ける。なければ、その候補が出ないだけ。
fn attach_spellings(data_dir: &Path, converter: &Converter) -> Result<(), String> {
    let path = data_dir.join(SPELLINGS_FILE);
    if path.exists() {
        let table = std::fs::read_to_string(&path)
            .map_err(|e| format!("英語のつづりの表 {} を開けません: {e}", path.display()))?;
        converter.attach_spellings(table);
    }
    Ok(())
}

/// `data_dir` に言語モデルがあれば、読んで変換器に付ける。付けたら `true`、ファイルがなければ `false`。
pub fn load_language_model(data_dir: &Path, converter: &Converter) -> Result<bool, String> {
    let path = data_dir.join(LANGUAGE_MODEL_FILE);
    if !path.exists() {
        return Ok(false);
    }
    let model = NgramModel::open(&path)
        .map_err(|e| format!("言語モデル {} を開けません: {e}", path.display()))?;
    Ok(converter.attach_language_model(model, DEFAULT_WEIGHT))
}

/// 起動の直後の最初の変換が遅くならないように、決まった短い文を何度か変換しておく(辞書と言語モデルの、
/// mmap したページを、先に読ませる。最初の変換が 200 ms を超えると、DLL が「サーバーの応答が間に合わない」と見て、
/// ひらがなだけの動きに切り替えてしまうため)。入力の内容は使わない。
pub fn warm_up(converter: &Converter) {
    use kinamoci_core::romaji::RomajiTable;
    use kinamoci_core::session::{Key, KeyEvent, Session};

    const SENTENCES: [&str; 4] = [
        "kyouhaiitenkidesune",
        "watashinonamaehananakanodesu",
        "kinounoyorugohanhasushidatta",
        "ashitanokaigiwananjikarakana",
    ];
    let table = Arc::new(RomajiTable::builtin());
    for sentence in SENTENCES {
        let mut session = Session::new(Arc::clone(&table));
        for c in sentence.chars() {
            session.send_key(&KeyEvent::new(Key::Char(c)), Some(converter));
        }
        session.send_key(&KeyEvent::new(Key::Space), Some(converter));
        session.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_model_is_optional() {
        use kinamoci_dict::ngram::NgramBuilder;

        let dir = std::env::temp_dir().join(format!("kinamoci-server-lm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let converter = kinamoci_core::testutil::mini();
        // ファイルがない
        assert_eq!(load_language_model(&dir, &converter), Ok(false));
        // 壊れたファイル
        std::fs::write(dir.join(LANGUAGE_MODEL_FILE), b"broken").unwrap();
        let message = load_language_model(&dir, &converter).unwrap_err();
        assert!(message.contains(LANGUAGE_MODEL_FILE), "{message}");
        // 読めるファイル
        let vocab = ["<unk>", "<s>", "</s>"].map(String::from).to_vec();
        let bytes = NgramBuilder::new(vocab).unwrap().build().unwrap();
        std::fs::write(dir.join(LANGUAGE_MODEL_FILE), bytes).unwrap();
        assert_eq!(load_language_model(&dir, &converter), Ok(true));
        drop(converter);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn warming_up_leaves_the_converter_usable() {
        let converter = kinamoci_core::testutil::mini();
        warm_up(&converter);
        assert_eq!(converter.convert("きょう").text(), "今日");
    }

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

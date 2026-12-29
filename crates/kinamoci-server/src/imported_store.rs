//! 利用者がファイルから取り込んだ辞書の、置き場所と、オン・オフ・削除。設計は `docs/dev/imported-dictionaries.md`。
//!
//! 置き場所は `%LOCALAPPDATA%\KinaMoci\dictionaries`(PC の中だけ。外には送らない)。1 つの辞書は、3 つのファイル:
//! - `<id>.tsv`: 取り込んだ語(読み・表記・品詞)。これが元で、更新では変わらない
//! - `<id>.json`: 名前・オンオフ・語の数。取り込みの最後に書くので、これがなければ、途中で終わった取り込み
//! - `<id>.kmdic`: 変換に使う形。`<id>.tsv` から作り直せる(更新で、品詞の番号や作り方が変わったとき)
//!
//! 書くのはサーバーだけ。`<id>.kmdic` を作るところは、メモリと時間を使うので、別のプロセス(自分自身を
//! `--build-dictionary` で起動したもの)でする。

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use kinamoci_core::Converter;
use kinamoci_core::imported::{self, Cost, MAX_WORDS};
use kinamoci_core::userdict::{self, Pos, UserWord};
use kinamoci_dict::{Connection, Dictionary};
use kinamoci_ipc::protocol::{ImportedDictionaryInfo, ImportedState};
use serde_json::{Value, json};

use crate::log;

const HEADER: &str = "# kinamoci-imported-dictionary 1";
const FORMAT: &str = "kinamoci-imported-dictionary";

/// `.kmdic` の作り方の番号。コストの決め方などを変えたら上げる(次の起動で、作り直す)。
const BUILD: u32 = 1;

/// 取り込める辞書の数。
pub const MAX_DICTIONARIES: usize = 20;

/// 取り込めるファイルの大きさ。
pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;

const MAX_NAME_CHARS: usize = 60;

/// 標準の置き場所。
pub fn default_dir() -> Option<PathBuf> {
    kinamoci_ipc::settings::data_dir().map(|dir| dir.join("dictionaries"))
}

/// 辞書を 1 つ作る仕事。
#[derive(Debug, Clone)]
pub struct Job {
    pub dir: PathBuf,
    /// 連接表のあるフォルダ
    pub data_dir: PathBuf,
    pub id: String,
    /// 新しく取り込むときの、元のファイルと名前。`None` なら、`<id>.tsv` から作り直す
    pub import: Option<(PathBuf, String)>,
    pub max_words: usize,
}

impl Job {
    /// `--build-dictionary` の引数にする。
    fn args(&self) -> Vec<std::ffi::OsString> {
        let mut args: Vec<std::ffi::OsString> = vec![
            "--build-dictionary".into(),
            self.id.clone().into(),
            self.dir.clone().into(),
            self.data_dir.clone().into(),
            self.max_words.to_string().into(),
        ];
        if let Some((source, name)) = &self.import {
            args.extend([source.clone().into(), name.clone().into()]);
        }
        args
    }

    /// `--build-dictionary` の後ろの引数から。
    pub fn from_args(args: &[std::ffi::OsString]) -> Option<Job> {
        let [id, dir, data_dir, max_words, rest @ ..] = args else {
            return None;
        };
        let import = match rest {
            [] => None,
            [source, name] => Some((source.into(), name.to_string_lossy().into_owned())),
            _ => return None,
        };
        Some(Job {
            id: id.to_str().filter(|id| valid_id(id))?.to_string(),
            dir: dir.into(),
            data_dir: data_dir.into(),
            max_words: max_words.to_str()?.parse().ok()?,
            import,
        })
    }

    /// 作る。失敗の理由は、画面にそのまま出せる文で返す。
    pub fn run(&self) -> Result<(), String> {
        let path = |ext: &str| file(&self.dir, &self.id, ext);
        let words = match &self.import {
            Some((source, _)) => read_source(source)?,
            None => read_words(&path("tsv"))?,
        };
        if words.is_empty() {
            return Err("取り込める語がありませんでした".into());
        }
        let connection = Connection::open(&self.data_dir.join(crate::engine::CONNECTION_FILE))
            .map_err(|e| format!("連接表を開けません: {e}"))?;
        let meta = json!({ "name": "imported", "build": BUILD }).to_string();
        let (bytes, count) = imported::build(&words, &connection, meta, Cost::default())
            .map_err(|e| format!("辞書を作れませんでした: {e}"))?;
        if count > self.max_words {
            return Err(too_many(self.max_words));
        }
        let failed = |e: std::io::Error| format!("保存できませんでした: {e}");
        if let Some((_, name)) = &self.import {
            write(&path("tsv"), to_text(&words).as_bytes()).map_err(failed)?;
            write(&path("kmdic"), &bytes).map_err(failed)?;
            // 最後に書く(これがあれば、取り込みは済んでいる)
            let info = json!({
                "format": FORMAT, "version": 1, "name": name, "enabled": true, "words": count,
            });
            write(&path("json"), info.to_string().as_bytes()).map_err(failed)?;
        } else {
            write(&path("kmdic"), &bytes).map_err(failed)?;
        }
        Ok(())
    }
}

fn too_many(rest: usize) -> String {
    format!(
        "語が多すぎます。使う辞書は、合わせて {} 万語までです(残り {rest} 語)",
        MAX_WORDS / 10_000
    )
}

/// 一時ファイルに書いてから、入れ替える。
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn read_source(path: &Path) -> Result<Vec<UserWord>, String> {
    let unreadable = "このファイルは開けませんでした";
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| unreadable)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("ファイルが大きすぎます".into());
    }
    let read = userdict::read_export(&bytes, 0).ok_or("このファイルは読めませんでした")?;
    Ok(read.words)
}

fn to_text(words: &[UserWord]) -> String {
    let mut text = format!("{HEADER}\n");
    for w in words {
        text.push_str(&format!("{}\t{}\t{}\n", w.reading, w.surface, w.pos.name()));
    }
    text
}

fn read_words(path: &Path) -> Result<Vec<UserWord>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("取り込んだ語のファイルを読めません: {e}"))?;
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err("取り込んだ語のファイルの形が違います".into());
    }
    Ok(lines
        .filter_map(|line| {
            let mut f = line.split('\t');
            let (reading, surface) = (f.next()?, f.next()?);
            (userdict::valid_reading(reading) && !surface.is_empty()).then(|| UserWord {
                reading: reading.into(),
                surface: surface.into(),
                pos: f.next().and_then(Pos::from_name).unwrap_or(Pos::Noun),
                memo: String::new(),
                day: 0,
            })
        })
        .collect())
}

/// 自分で付けた ID か(`d` と数字だけ)。パイプから来た ID を、ファイルの名前に使うので、必ず確かめる。
fn valid_id(id: &str) -> bool {
    id.strip_prefix('d')
        .is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn file(dir: &Path, id: &str, ext: &str) -> PathBuf {
    dir.join(format!("{id}.{ext}"))
}

struct Item {
    id: String,
    /// `<id>.json` の中身。知らない項目も、書き直すときに残す
    info: Value,
    state: ImportedState,
    message: String,
    dictionary: Option<Arc<Dictionary>>,
}

impl Item {
    fn enabled(&self) -> bool {
        self.info["enabled"].as_bool().unwrap_or(false)
    }

    fn words(&self) -> usize {
        self.info["words"].as_u64().unwrap_or(0) as usize
    }
}

/// 取り込んだ辞書の全部。
#[derive(Default)]
pub struct Imported {
    /// 置き場所と、連接表のあるフォルダ(決まるまでは、取り込めない)
    place: Mutex<Option<(PathBuf, PathBuf)>>,
    /// 辞書を作るプログラム(`None` なら、このプロセスの中で作る。テスト用)
    exe: Mutex<Option<PathBuf>>,
    items: Mutex<Vec<Item>>,
    /// 辞書を付ける相手(エンジンの読み込みが終わるまでは `None`)
    converter: Mutex<Option<Arc<Converter>>>,
    /// 変換器に付けるところは、1 つずつ
    work: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Imported {
    /// 置き場所を決めて、一覧を読む。途中で終わった取り込みの残りは、消す。
    pub fn configure(&self, dir: PathBuf, data_dir: PathBuf, exe: Option<PathBuf>) {
        *lock(&self.items) = read_list(&dir);
        *lock(&self.place) = Some((dir, data_dir));
        *lock(&self.exe) = exe;
    }

    fn place(&self) -> Result<(PathBuf, PathBuf), String> {
        lock(&self.place)
            .clone()
            .ok_or_else(|| "辞書の置き場所が分かりません".into())
    }

    /// 画面に出す一覧(取り込んだ順)。
    pub fn list(&self) -> Vec<ImportedDictionaryInfo> {
        lock(&self.items)
            .iter()
            .map(|item| ImportedDictionaryInfo {
                id: item.id.clone(),
                name: item.info["name"]
                    .as_str()
                    .unwrap_or("取り込んだ辞書")
                    .into(),
                enabled: item.enabled(),
                words: item.words() as u64,
                state: item.state,
                message: item.message.clone(),
            })
            .collect()
    }

    /// 取り込みを始めるために、一覧に足す。戻り値の仕事を、別のスレッドで [`Imported::finish`] に渡す。
    pub fn begin(&self, source: &Path, name: &str) -> Result<Job, String> {
        let (dir, data_dir) = self.place()?;
        if !source.is_absolute() {
            return Err("ファイルの場所は、絶対パスで指定してください".into());
        }
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NAME_CHARS)
            .collect();
        let name = match name.trim() {
            "" => "取り込んだ辞書".to_string(),
            name => name.to_string(),
        };
        let mut items = lock(&self.items);
        if items.iter().any(|i| i.state == ImportedState::Building) {
            return Err("ほかの辞書を取り込んでいるところです".into());
        }
        if items.len() >= MAX_DICTIONARIES {
            return Err(format!("取り込める辞書は {MAX_DICTIONARIES} 個までです"));
        }
        // 取り込んだ順に並ぶように、時刻を ID にする(同じなら、ずらす)
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let last = items.iter().filter_map(|i| i.id[1..].parse().ok()).max();
        let id = format!("d{}", now.max(last.map_or(0, |n: u64| n + 1)));
        items.push(Item {
            id: id.clone(),
            info: json!({ "name": name, "enabled": true, "words": 0 }),
            state: ImportedState::Building,
            message: String::new(),
            dictionary: None,
        });
        let used: usize = items.iter().filter(|i| i.enabled()).map(Item::words).sum();
        Ok(Job {
            dir,
            data_dir,
            id,
            import: Some((source.to_path_buf(), name)),
            max_words: MAX_WORDS.saturating_sub(used),
        })
    }

    /// 取り込みの仕事をして、結果を一覧に書く。時間がかかる。
    pub fn finish(&self, job: &Job) {
        let result = self.build(job).and_then(|()| {
            read_info(&job.dir, &job.id).ok_or_else(|| "保存できませんでした".to_string())
        });
        if let Err(message) = &result {
            log!("imported dictionary {}: {message}", job.id);
            remove_files(&job.dir, &job.id);
        }
        let mut items = lock(&self.items);
        let Some(item) = items.iter_mut().find(|i| i.id == job.id) else {
            return;
        };
        match result {
            Ok(info) => {
                item.info = info;
                item.state = ImportedState::Ready;
                log!("imported dictionary {}: {} words", job.id, item.words());
            }
            Err(message) => {
                item.info["enabled"] = false.into();
                item.state = ImportedState::Failed;
                item.message = message;
            }
        }
    }

    /// 辞書を作る。`exe` があれば、別のプロセスで。
    fn build(&self, job: &Job) -> Result<(), String> {
        let Some(exe) = lock(&self.exe).clone() else {
            return job.run();
        };
        let mut command = Command::new(exe);
        command
            .args(job.args())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS(打つのを遅くしない)
            command.creation_flags(0x0800_0000 | 0x0000_4000);
        }
        let output = command
            .output()
            .map_err(|e| format!("辞書を作るプログラムを動かせません: {e}"))?;
        if output.status.success() {
            return Ok(());
        }
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if message.is_empty() {
            "辞書を作るプログラムが、途中で止まりました".into()
        } else {
            message
        })
    }

    /// オン・オフを変えて、保存する。反映は [`Imported::sync`]。
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let (dir, _) = self.place()?;
        let mut items = lock(&self.items);
        let used: usize = items
            .iter()
            .filter(|i| i.enabled() && i.id != id)
            .map(Item::words)
            .sum();
        let item = items
            .iter_mut()
            .find(|i| i.id == id && i.state != ImportedState::Building)
            .ok_or("その辞書はありません")?;
        if enabled && used + item.words() > MAX_WORDS {
            return Err(too_many(MAX_WORDS.saturating_sub(used)));
        }
        let mut info = item.info.clone();
        info["enabled"] = enabled.into();
        // 取り込めなかったものは、ファイルがない
        if file(&dir, id, "json").exists() {
            write(&file(&dir, id, "json"), info.to_string().as_bytes())
                .map_err(|e| format!("保存できませんでした: {e}"))?;
            item.state = ImportedState::Ready;
            item.message.clear();
        } else {
            return Err("この辞書は、取り込めていません".into());
        }
        item.info = info;
        Ok(())
    }

    /// 一覧から消す。残りのファイルは [`Imported::sync`] のあとで、[`Imported::remove_files`] が消す。
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let (dir, _) = self.place()?;
        let mut items = lock(&self.items);
        let at = items
            .iter()
            .position(|i| i.id == id && i.state != ImportedState::Building)
            .ok_or("その辞書はありません")?;
        // 先にこれを消す(ここで終わっても、次の起動で、残りが消える)
        match std::fs::remove_file(file(&dir, id, "json")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("削除できませんでした: {e}"));
            }
            _ => {}
        }
        items.remove(at);
        Ok(())
    }

    /// 消した辞書の、残りのファイルを消す。変換の途中で使っている間は消せないので、少し待って試す。
    pub fn remove_files(&self, id: &str) {
        let Ok((dir, _)) = self.place() else {
            return;
        };
        for _ in 0..20 {
            if valid_id(id) && remove_files(&dir, id) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        log!("imported dictionary {id}: some files remain; they will be removed at the next start");
    }

    /// エンジンの読み込みが終わったので、オンの辞書を付ける。
    pub fn attach(&self, converter: Arc<Converter>) {
        *lock(&self.converter) = Some(converter);
        self.sync();
    }

    /// オンの辞書を開いて(要れば作り直して)、変換器に付ける。オフの辞書は閉じて、メモリを空ける。
    /// エンジンの読み込みがまだなら、何もしない([`Imported::attach`] で付く)。
    pub fn sync(&self) {
        let _one = lock(&self.work);
        let Some(converter) = lock(&self.converter).clone() else {
            return;
        };
        let Ok((dir, data_dir)) = self.place() else {
            return;
        };
        let wanted: Vec<String> = lock(&self.items)
            .iter()
            .filter(|i| i.enabled() && i.dictionary.is_none() && i.state == ImportedState::Ready)
            .map(|i| i.id.clone())
            .collect();
        for id in wanted {
            let opened = open(&dir, &id, &converter).or_else(|| {
                log!("imported dictionary {id}: rebuilding");
                None
            });
            let opened = match opened {
                Some(dictionary) => Ok(dictionary),
                None => self
                    .build(&Job {
                        dir: dir.clone(),
                        data_dir: data_dir.clone(),
                        id: id.clone(),
                        import: None,
                        max_words: MAX_WORDS,
                    })
                    .and_then(|()| {
                        open(&dir, &id, &converter).ok_or_else(|| "辞書を開けません".to_string())
                    }),
            };
            if let Some(item) = lock(&self.items).iter_mut().find(|i| i.id == id) {
                match opened {
                    Ok(dictionary) => item.dictionary = Some(Arc::new(dictionary)),
                    Err(message) => {
                        log!("imported dictionary {id}: {message}");
                        item.state = ImportedState::Failed;
                        item.message = message;
                    }
                }
            }
        }
        let active: Vec<Arc<Dictionary>> = {
            let mut items = lock(&self.items);
            for item in items.iter_mut().filter(|i| !i.enabled()) {
                item.dictionary = None;
            }
            items.iter().filter_map(|i| i.dictionary.clone()).collect()
        };
        // 使い始める前に、メモリに読んで固定する(最初の打鍵で、ファイルを読ませない)
        if !active.is_empty() {
            crate::resident::keep_with(&converter, &active);
        }
        converter.set_imported(active);
    }
}

/// 変換に使う形を開く。ない・壊れている・作り方や品詞の番号が違うときは `None`(作り直す)。
fn open(dir: &Path, id: &str, converter: &Converter) -> Option<Dictionary> {
    let dictionary = Dictionary::open(&file(dir, id, "kmdic")).ok()?;
    let meta: Value = serde_json::from_str(dictionary.meta_json()).ok()?;
    (meta["build"] == BUILD && dictionary.pos_system_id() == converter.connection().pos_system_id())
        .then_some(dictionary)
}

fn read_info(dir: &Path, id: &str) -> Option<Value> {
    let text = std::fs::read_to_string(file(dir, id, "json")).ok()?;
    serde_json::from_str(&text).ok().filter(Value::is_object)
}

/// 全部消せたら(元からなくても)`true`。
fn remove_files(dir: &Path, id: &str) -> bool {
    ["json", "tsv", "kmdic", "json.tmp", "tsv.tmp", "kmdic.tmp"]
        .iter()
        .all(|ext| match std::fs::remove_file(file(dir, id, ext)) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        })
}

fn read_list(dir: &Path) -> Vec<Item> {
    let mut ids: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.split('.').next()?;
            valid_id(id).then(|| id.to_string())
        })
        .collect();
    ids.sort_by_key(|id| (id.len(), id.clone()));
    ids.dedup();
    ids.into_iter()
        .filter_map(|id| {
            if !file(dir, &id, "json").exists() {
                remove_files(dir, &id);
                return None;
            }
            // 読めなくても、語は残っているかもしれないので、消さずに、オフで見せる
            let info = read_info(dir, &id).unwrap_or_else(|| json!({ "enabled": false }));
            Some(Item {
                id,
                info,
                state: ImportedState::Ready,
                message: String::new(),
                dictionary: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinamoci_core::testutil::mini;

    /// ミニ辞書の連接表を `data` に置いた、空の置き場所。
    fn place(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("kinamoci-imported-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dir, data) = (root.join("dictionaries"), root.join("data"));
        std::fs::create_dir_all(&data).unwrap();
        let text = include_str!("../../../data/testdict/mini-connection.tsv");
        kinamoci_dict::ConnectionBuilder::from_text(text)
            .unwrap()
            .write_to(&data.join(crate::engine::CONNECTION_FILE))
            .unwrap();
        (root, dir, data)
    }

    fn import(imported: &Imported, root: &Path, name: &str, text: &str) -> String {
        let source = root.join(format!("{name}.txt"));
        std::fs::write(&source, text).unwrap();
        let job = imported.begin(&source, name).unwrap();
        imported.finish(&job);
        // 元のファイルは、取り込んだあとは要らない
        std::fs::remove_file(source).unwrap();
        job.id
    }

    fn files(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |d| d.count())
    }

    fn text(c: &Converter) -> String {
        c.convert("ねこみみずく").text()
    }

    #[test]
    fn a_dictionary_is_switched_kept_over_a_restart_and_removed() {
        let (root, dir, data) = place("cycle");
        let c = Arc::new(mini());
        let before = text(&c);
        let imported = Imported::default();
        imported.configure(dir.clone(), data.clone(), None);
        let id = import(&imported, &root, "鳥", "ねこみみずく\t猫木菟\t名詞\nだめ\n");
        let other = import(&imported, &root, "別", "みみずく\t木菟\t名詞\n");
        assert_ne!(id, other);
        // エンジンの読み込みの前に取り込んだものは、読み込みのあとで付く
        imported.sync();
        assert_eq!(text(&c), before);
        imported.attach(Arc::clone(&c));
        assert_eq!(text(&c), "猫木菟");
        let info = &imported.list()[0];
        assert_eq!(
            (info.name.as_str(), info.words, info.enabled),
            ("鳥", 1, true)
        );

        imported.set_enabled(&id, false).unwrap();
        imported.sync();
        assert_ne!(text(&c), "猫木菟");

        // 起動し直しても、オフのまま。オンにすれば、また使える
        let imported = Imported::default();
        imported.configure(dir.clone(), data.clone(), None);
        let states: Vec<bool> = imported.list().iter().map(|i| i.enabled).collect();
        assert_eq!(states, [false, true]);
        imported.attach(Arc::clone(&c));
        assert_ne!(text(&c), "猫木菟");
        imported.set_enabled(&id, true).unwrap();
        imported.sync();
        assert_eq!(text(&c), "猫木菟");

        for id in [&id, &other] {
            imported.remove(id).unwrap();
            imported.sync();
            imported.remove_files(id);
        }
        assert_eq!((files(&dir), imported.list().len()), (0, 0));
        assert_eq!(text(&c), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_converted_file_is_rebuilt_when_it_is_missing_or_old() {
        let (root, dir, data) = place("rebuild");
        let imported = Imported::default();
        imported.configure(dir.clone(), data.clone(), None);
        let id = import(&imported, &root, "鳥", "ねこみみずく\t猫木菟\t名詞\n");
        let built = file(&dir, &id, "kmdic");
        // 品詞の体系が違うもの(更新で変わったとき)・壊れたもの・ないもの
        let other = kinamoci_dict::DictionaryBuilder::new(1).build().unwrap();
        for broken in [Some(other), Some(b"x".to_vec()), None] {
            match broken {
                Some(bytes) => std::fs::write(&built, bytes).unwrap(),
                None => std::fs::remove_file(&built).unwrap(),
            }
            let (c, imported) = (Arc::new(mini()), Imported::default());
            imported.configure(dir.clone(), data.clone(), None);
            imported.attach(Arc::clone(&c));
            assert_eq!(text(&c), "猫木菟");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_unfinished_import_is_cleaned_up_but_a_broken_list_file_is_not() {
        let (root, dir, data) = place("cleanup");
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "d1.tsv",
            "d1.kmdic.tmp",
            "d2.tsv",
            "d2.json",
            "memo.txt",
            "dx.tsv",
        ] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let imported = Imported::default();
        imported.configure(dir.clone(), data, None);
        let list = imported.list();
        assert_eq!(
            (list.len(), list[0].id.as_str(), list[0].enabled),
            (1, "d2", false)
        );
        // 途中の取り込みだけが消える。自分のものでないファイルには、触らない
        assert_eq!(files(&dir), 4);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failures_leave_nothing_behind_and_ids_from_outside_are_checked() {
        let (root, dir, data) = place("failure");
        let imported = Imported::default();
        assert!(imported.begin(&root.join("a.txt"), "a").is_err());
        imported.configure(dir.clone(), data, None);
        assert!(imported.begin(Path::new("a.txt"), "a").is_err());
        let id = import(&imported, &root, "空", "だめ\n");
        let info = &imported.list()[0];
        assert_eq!((info.state, info.enabled), (ImportedState::Failed, false));
        assert!(!info.message.is_empty());
        assert_eq!(files(&dir), 0);
        assert!(imported.set_enabled(&id, true).is_err());
        imported.remove(&id).unwrap();
        assert!(imported.list().is_empty());
        for bad in ["", "d", "..", "d1/../x", "x1"] {
            assert!(!valid_id(bad));
            assert!(imported.remove(bad).is_err() && imported.set_enabled(bad, true).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn too_many_words_are_refused() {
        let (root, dir, data_dir) = place("limit");
        let source = root.join("a.txt");
        std::fs::write(&source, "あ\t亜\nい\t伊\n").unwrap();
        let mut job = Job {
            dir: dir.clone(),
            data_dir,
            id: "d1".into(),
            import: Some((source, "a".into())),
            max_words: 1,
        };
        assert!(job.run().unwrap_err().contains("多すぎ"));
        assert_eq!(files(&dir), 0);
        job.max_words = 2;
        let args = job.args();
        Job::from_args(&args[1..]).unwrap().run().unwrap();
        assert_eq!(files(&dir), 3);
        std::fs::remove_dir_all(root).unwrap();
    }
}

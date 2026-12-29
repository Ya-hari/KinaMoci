//! サーバーの状態。設定の読み込み・読み直し・更新時刻の見張りと、終了の合図。どの OS でもテストできる。
//!
//! 設定の読み直しの本筋は、設定画面からの `ReloadSettings`(`docs/dev/settings.md` の「書き込みと反映」)。
//! 更新時刻の見張り(`poll_file_change`)は、送り忘れや、手で書き換えたときのための保険。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use kinamoci_core::Converter;
use kinamoci_core::learning::{self, Learning, SharedLearning};
use kinamoci_core::userdict::{Pos, SharedUserDictionary, UserDictionary, UserWord};
use kinamoci_ipc::protocol::{
    AddUserWordsResult, DictionaryInfo, EngineState, SettingsStatus, Status, UserWordInfo,
    UserWordKey,
};
use kinamoci_ipc::settings::{self, Loaded, Settings, Warning};
use kinamoci_ipc::timefmt::format_utc_rfc3339;
use serde_json::Value;

use crate::imported_store::Imported;
use crate::voice::Voice;
use crate::zenz::{Launch, Zenz};

/// ファイルが変わったかを見分けるための、更新時刻と大きさ(ファイルがなければ `None`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

fn stamp_of(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| Stamp {
        modified: m.modified().ok(),
        len: m.len(),
    })
}

struct Inner {
    loaded: Loaded,
    /// 読み込んだ時刻(UNIX 時間の秒)
    loaded_at: u64,
    stamp: Option<Stamp>,
}

/// エンジン(変換器)の状態。
struct EngineSlot {
    state: EngineState,
    converter: Option<Arc<Converter>>,
    dictionaries: Vec<DictionaryInfo>,
}

pub struct ServerState {
    version: String,
    started: Instant,
    settings_path: Option<PathBuf>,
    inner: Mutex<Inner>,
    engine: RwLock<EngineSlot>,
    /// 待ち受けているパイプの名前(終了のとき、待ち受けを起こすために、全部につなぐ)
    pipes: Mutex<Vec<String>>,
    shutdown: AtomicBool,
    /// 予測の索引を、作り始めたか
    preparing_prediction: AtomicBool,
    /// 学習(全部の Session で共有する)
    learning: SharedLearning,
    /// 学習の保存先(`None` なら、保存しない)
    learning_path: Mutex<Option<PathBuf>>,
    /// 最後に保存した(または読み込んだ)ときの学習の世代
    saved_generation: Mutex<u64>,
    /// 打ち間違いの記録の保存先(`None` なら、保存しない)。追記と削除が重ならないよう、ロックしたまま書く
    typo_log_path: Mutex<Option<PathBuf>>,
    /// ユーザー辞書(全部の Session と、変換器で共有する)
    user_dictionary: SharedUserDictionary,
    /// ユーザー辞書の保存先(`None` なら、保存しない)
    user_dictionary_path: Mutex<Option<PathBuf>>,
    /// 少し遅れて出る補正(設定 `conversion.zenz` がオンのときだけ動く)
    zenz: Zenz,
    /// ファイルから取り込んだ辞書
    imported: Arc<Imported>,
    /// 音声入力(設定 `voice.enabled` がオンのときだけ使う)
    voice: Voice,
}

/// 今日(1970-01-01 からの日数)。
fn today() -> u32 {
    (now_secs() / 86_400) as u32
}

fn to_info(word: &UserWord) -> UserWordInfo {
    UserWordInfo {
        reading: word.reading.clone(),
        surface: word.surface.clone(),
        pos: word.pos.name(),
        memo: word.memo.clone(),
        day: word.day,
    }
}

/// 線の上の形から。品詞が読めなければ `None`。日が 0(省略)なら、今日。
fn from_info(info: &UserWordInfo) -> Option<UserWord> {
    Some(UserWord {
        reading: info.reading.clone(),
        surface: info.surface.clone(),
        pos: Pos::from_name(&info.pos)?,
        memo: info.memo.clone(),
        day: if info.day == 0 { today() } else { info.day },
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl ServerState {
    /// `settings_path` の設定を読んで、状態を作る。`None`(場所が分からない)なら、既定値で動く。
    pub fn new(version: &str, settings_path: Option<PathBuf>) -> ServerState {
        let (loaded, stamp) = Self::read(settings_path.as_deref());
        ServerState {
            version: version.to_string(),
            started: Instant::now(),
            settings_path,
            inner: Mutex::new(Inner {
                loaded,
                loaded_at: now_secs(),
                stamp,
            }),
            // エンジンを読み込み始めるまで(読み込む場所がないときも)は、つながっていない
            engine: RwLock::new(EngineSlot {
                state: EngineState::NotConnected,
                converter: None,
                dictionaries: Vec::new(),
            }),
            pipes: Mutex::new(Vec::new()),
            shutdown: AtomicBool::new(false),
            preparing_prediction: AtomicBool::new(false),
            learning: Arc::new(RwLock::new(Learning::new())),
            learning_path: Mutex::new(None),
            saved_generation: Mutex::new(0),
            typo_log_path: Mutex::new(None),
            user_dictionary: Arc::new(RwLock::new(UserDictionary::new())),
            user_dictionary_path: Mutex::new(None),
            zenz: Zenz::default(),
            imported: Arc::default(),
            voice: Voice::default(),
        }
    }

    /// 補正を作るプログラムを決めて、設定がオンなら動かし始める。
    pub fn configure_zenz(&self, launches: Vec<Launch>) {
        self.zenz.configure(launches);
        self.sync_zenz();
    }

    /// 設定に合わせて、補正のプロセスを動かす・止める。
    fn sync_zenz(&self) {
        self.zenz.set_enabled(self.conversion_settings().zenz);
    }

    pub fn zenz(&self) -> &Zenz {
        &self.zenz
    }

    pub fn voice(&self) -> &Voice {
        &self.voice
    }

    pub fn imported(&self) -> &Imported {
        &self.imported
    }

    /// ファイルから辞書を取り込み始める。ID を返して、続きは別のスレッドでする。
    pub fn import_dictionary(&self, path: &str, name: &str) -> Result<String, String> {
        let job = self.imported.begin(Path::new(path), name)?;
        let id = job.id.clone();
        let imported = Arc::clone(&self.imported);
        std::thread::spawn(move || {
            imported.finish(&job);
            imported.sync();
        });
        Ok(id)
    }

    /// 取り込んだ辞書をオン・オフする。
    pub fn set_imported_dictionary(&self, id: &str, enabled: bool) -> Result<(), String> {
        self.imported.set_enabled(id, enabled)?;
        let imported = Arc::clone(&self.imported);
        std::thread::spawn(move || imported.sync());
        Ok(())
    }

    /// 取り込んだ辞書を消す。
    pub fn remove_imported_dictionary(&self, id: &str) -> Result<(), String> {
        self.imported.remove(id)?;
        let (imported, id) = (Arc::clone(&self.imported), id.to_string());
        std::thread::spawn(move || {
            imported.sync();
            imported.remove_files(&id);
        });
        Ok(())
    }

    /// ユーザー辞書を `path` から読んで、以後ここに保存する。
    pub fn load_user_dictionary(&self, path: PathBuf) {
        *self
            .user_dictionary
            .write()
            .unwrap_or_else(|e| e.into_inner()) = crate::userdict_store::load(&path);
        *self
            .user_dictionary_path
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// 変わったので、すぐ保存する。
    fn save_user_dictionary(&self) {
        let Some(path) = self
            .user_dictionary_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return;
        };
        let text = self
            .user_dictionary
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .to_text();
        if let Err(e) = crate::userdict_store::save(&path, &text) {
            crate::log!("user dictionary: cannot save ({e})");
        }
    }

    /// ユーザー辞書の一覧(登録の古い順)。
    pub fn user_words(&self) -> Vec<UserWordInfo> {
        self.user_dictionary
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .words()
            .iter()
            .map(to_info)
            .collect()
    }

    /// 足す。同じ読みと表記があれば、直す。
    pub fn add_user_words(&self, words: &[UserWordInfo]) -> AddUserWordsResult {
        let mut result = AddUserWordsResult {
            added: 0,
            updated: 0,
            rejected: 0,
        };
        {
            let mut dictionary = self
                .user_dictionary
                .write()
                .unwrap_or_else(|e| e.into_inner());
            for info in words {
                let Some(word) = from_info(info) else {
                    result.rejected += 1;
                    continue;
                };
                let exists = dictionary
                    .lookup(&word.reading)
                    .any(|w| w.surface == word.surface);
                if !dictionary.add(word) {
                    result.rejected += 1;
                } else if exists {
                    result.updated += 1;
                } else {
                    result.added += 1;
                }
            }
        }
        if result.added + result.updated > 0 {
            self.save_user_dictionary();
        }
        result
    }

    /// 1 語を直す。元の語がない・新しい内容が登録できないときは `false`。
    pub fn update_user_word(&self, reading: &str, surface: &str, info: &UserWordInfo) -> bool {
        let Some(word) = from_info(info) else {
            return false;
        };
        let changed = self
            .user_dictionary
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .update(reading, surface, word);
        if changed {
            self.save_user_dictionary();
        }
        changed
    }

    /// 消す。消した数を返す。
    pub fn remove_user_words(&self, keys: &[UserWordKey]) -> usize {
        let removed = {
            let mut dictionary = self
                .user_dictionary
                .write()
                .unwrap_or_else(|e| e.into_inner());
            keys.iter()
                .filter(|k| dictionary.remove(&k.reading, &k.surface))
                .count()
        };
        if removed > 0 {
            self.save_user_dictionary();
        }
        removed
    }

    /// 候補から登録する(Ctrl+F7)。品詞は名詞。登録できたら `true`。
    pub fn register_user_word(&self, reading: &str, surface: &str) -> bool {
        let result = self.add_user_words(&[UserWordInfo {
            reading: reading.to_string(),
            surface: surface.to_string(),
            pos: Pos::Noun.name(),
            memo: String::new(),
            day: 0,
        }]);
        result.added + result.updated > 0
    }

    /// 学習を `path` から読んで、以後ここに保存する。
    pub fn load_learning(&self, path: PathBuf) {
        let loaded = crate::learning_store::load(&path);
        let generation = loaded.generation();
        *learning::write(&self.learning) = loaded;
        // 読み込みで古いものを消したなら、次の保存で書き出す(世代を覚え直さない)
        *self
            .saved_generation
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = if generation == 0 { 0 } else { u64::MAX };
        *self.learning_path.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// Session に渡す学習。設定でオフなら `None`(覚えないし、並びにも使わない)。
    pub fn learning_for_session(&self) -> Option<SharedLearning> {
        self.conversion_learning_enabled()
            .then(|| Arc::clone(&self.learning))
    }

    fn conversion_learning_enabled(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .settings
            .learning
            .enabled
    }

    /// 学習が変わっていたら、保存する。保存したら `true`。
    pub fn save_learning(&self) -> bool {
        let Some(path) = self
            .learning_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return false;
        };
        let (text, generation) = {
            let l = learning::read(&self.learning);
            (l.to_text(), l.generation())
        };
        {
            let saved = self
                .saved_generation
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if *saved == generation {
                return false;
            }
        }
        match crate::learning_store::save(&path, &text) {
            Ok(()) => {
                *self
                    .saved_generation
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = generation;
                true
            }
            Err(e) => {
                crate::log!("learning: cannot save ({e})");
                false
            }
        }
    }

    /// 学習を全部忘れる(保存先のファイルも、空に書き直す)。
    pub fn clear_learning(&self) {
        learning::write(&self.learning).clear();
        self.save_learning();
    }

    /// 打ち間違いの記録の保存先を決める(`None` のままなら、記録しない)。
    pub fn set_typo_log_path(&self, path: PathBuf) {
        *self.typo_log_path.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// 打ち間違いを記録する設定か(`typo_record.enabled`。既定はオフ)。
    pub fn typo_record_enabled(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .settings
            .typo_record
            .enabled
    }

    /// 打ち間違いの記録を、ファイルに足す。設定がオフのとき・保存先がないときは、何もしない。
    pub fn record_typo_events(&self, events: &[kinamoci_core::typo_event::TypoEvent]) {
        if events.is_empty() || !self.typo_record_enabled() {
            return;
        }
        let guard = self.typo_log_path.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = guard.as_ref() else {
            return;
        };
        let date = kinamoci_ipc::timefmt::format_utc_rfc3339(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        );
        if let Err(e) = crate::typo_store::append(path, &date[..10], events) {
            crate::log!("typo log: cannot write ({e})");
        }
    }

    /// 打ち間違いの記録を、全部消す。
    pub fn clear_typo_log(&self) {
        let guard = self.typo_log_path.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(path) = guard.as_ref()
            && let Err(e) = crate::typo_store::clear(path)
        {
            crate::log!("typo log: cannot delete ({e})");
        }
    }

    /// 学習の世代(変わったかの見張り用)。
    pub fn learning_generation(&self) -> u64 {
        learning::read(&self.learning).generation()
    }

    /// 覚えた言葉の数(読み→表記)。
    pub fn learned_words(&self) -> u64 {
        learning::read(&self.learning).word_count() as u64
    }

    /// 学習を、別のスレッドで見張って、変わったら保存する。
    /// 最後の変更から 30 秒たったら保存する。変わり続けても、5 分ごとには保存する。
    pub fn start_learning_saver(self: &Arc<Self>) {
        let state = Arc::clone(self);
        std::thread::spawn(move || {
            let mut seen = state.learning_generation();
            let mut changed_at = Instant::now();
            let mut dirty_since: Option<Instant> = None;
            while !state.shutdown_requested() {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let now_generation = state.learning_generation();
                if now_generation != seen {
                    seen = now_generation;
                    changed_at = Instant::now();
                    dirty_since.get_or_insert(changed_at);
                }
                if let Some(since) = dirty_since
                    && (changed_at.elapsed().as_secs() >= 30 || since.elapsed().as_secs() >= 300)
                {
                    state.save_learning();
                    dirty_since = None;
                }
            }
        });
    }

    /// エンジンの読み込みを、別のスレッドで始める(`packs_dir` は、あとから入れた辞書パックの置き場所)。読み込み中は `loading`、できたら `running`、失敗したら `error`。
    pub fn start_engine_loading(self: &Arc<Self>, data_dir: PathBuf, packs_dir: Option<PathBuf>) {
        self.set_engine_state(EngineState::Loading);
        let state = Arc::clone(self);
        std::thread::spawn(move || {
            let started = Instant::now();
            match crate::engine::load(&data_dir, packs_dir.as_deref()) {
                Ok(loaded) => {
                    crate::log!(
                        "engine loaded in {:?} from {}",
                        started.elapsed(),
                        data_dir.display()
                    );
                    // 最初の変換が遅くならないよう、使えるようにする前に、一度変換して温めておく
                    let warm = Instant::now();
                    crate::engine::warm_up(&loaded.converter);
                    crate::log!("engine warmed up in {:?}", warm.elapsed());
                    state.set_engine(loaded.converter, loaded.dictionaries);
                    // 変換はもう使える。言語モデルは、そのあとで付ける
                    if let Some(converter) = state.engine() {
                        let started = Instant::now();
                        match crate::engine::load_language_model(&data_dir, &converter) {
                            Ok(true) => {
                                crate::log!("language model loaded in {:?}", started.elapsed());
                                // 言語モデルを使う最初の変換も、遅くならないように
                                let warm = Instant::now();
                                crate::engine::warm_up(&converter);
                                crate::log!("language model warmed up in {:?}", warm.elapsed());
                            }
                            Ok(false) => crate::log!("no language model"),
                            Err(message) => {
                                crate::log!("language model failed to load: {message}")
                            }
                        }
                        // しばらく使わないと、Windows が辞書と言語モデルをメモリから追い出して、次の打鍵が
                        // 数百 ms かかる。言語モデルまで読んだあとで、固定する(変換は、固定の間も使える)
                        crate::resident::keep(&converter);
                        state.imported.attach(converter);
                    }
                }
                Err(message) => {
                    crate::log!("engine failed to load: {message}");
                    state.set_engine_state(EngineState::Error);
                }
            }
        });
    }

    fn set_engine_state(&self, engine_state: EngineState) {
        self.engine.write().unwrap_or_else(|e| e.into_inner()).state = engine_state;
    }

    /// 読み込み済みの変換器を載せる(`running` になる)。
    pub fn set_engine(&self, converter: Converter, dictionaries: Vec<DictionaryInfo>) {
        // 登録した語は、変換のたびにラティスへ入る(中身は共有していて、登録のたびに変わる)
        converter.set_user_dictionary(Arc::clone(&self.user_dictionary));
        self.apply_packs(&converter);
        let mut slot = self.engine.write().unwrap_or_else(|e| e.into_inner());
        *slot = EngineSlot {
            state: EngineState::Running,
            converter: Some(Arc::new(converter)),
            dictionaries,
        };
    }

    /// 変換に使える変換器(まだ読み込み中・失敗なら `None`)。
    pub fn engine(&self) -> Option<Arc<Converter>> {
        self.engine
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .converter
            .clone()
    }

    /// 予測の索引がまだなら、裏で作り始める(予測をオンにしている人の分だけ、メモリを使う)。
    pub fn ensure_prediction_ready(&self) {
        let Some(converter) = self.engine() else {
            return;
        };
        if converter.prediction_ready()
            || !converter.has_language_model()
            || self.preparing_prediction.swap(true, Ordering::SeqCst)
        {
            return;
        }
        std::thread::spawn(move || {
            let started = Instant::now();
            converter.prepare_prediction();
            crate::log!("prediction index built in {:?}", started.elapsed());
        });
    }

    pub fn engine_state(&self) -> EngineState {
        self.engine.read().unwrap_or_else(|e| e.into_inner()).state
    }

    /// 待ち受けているパイプの名前を覚える。
    pub fn register_pipe(&self, path: &str) {
        self.pipes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(path.to_string());
    }

    /// 終了を頼んだあと、待ち受けているすべてのパイプにつないで、`ConnectNamedPipe` の待ちを起こす。
    pub fn pipe_paths(&self) -> Vec<String> {
        self.pipes.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn read(path: Option<&Path>) -> (Loaded, Option<Stamp>) {
        match path {
            Some(path) => {
                // 読む前の更新時刻を覚える(読んでいる間に変わったら、次の見張りで、もう一度読む)
                let stamp = stamp_of(path);
                (settings::load(path), stamp)
            }
            None => (
                Loaded {
                    settings: Settings::default(),
                    warnings: vec![Warning {
                        key: String::new(),
                        message:
                            "設定ファイルの場所(%APPDATA%)が分かりません。すべて既定値で動きます"
                                .into(),
                    }],
                },
                None,
            ),
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// 設定を読み直して、反映する。捨てた項目(警告)を返す。
    pub fn reload(&self) -> Vec<Warning> {
        let (loaded, stamp) = Self::read(self.settings_path.as_deref());
        let warnings = loaded.warnings.clone();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *inner = Inner {
            loaded,
            loaded_at: now_secs(),
            stamp,
        };
        drop(inner);
        self.sync_zenz();
        warnings
    }

    /// ファイルの更新時刻・大きさが変わっていたら、読み直す。読み直したら `true`。
    pub fn poll_file_change(&self) -> bool {
        let Some(path) = &self.settings_path else {
            return false;
        };
        let current = stamp_of(path);
        let changed = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.stamp != current
        };
        if changed {
            self.reload();
        }
        changed
    }

    /// いま使っている設定。
    pub fn settings(&self) -> Settings {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .settings
            .clone()
    }

    /// いま使っている、変換の設定(キーのたびに見るので、全体は複製しない)。
    pub fn key_settings(&self) -> settings::Keys {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .settings
            .keys
    }

    pub fn voice_settings(&self) -> settings::Voice {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .settings
            .voice
            .clone()
    }

    pub fn conversion_settings(&self) -> settings::Conversion {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded
            .settings
            .conversion
    }

    /// いま使っている、候補ウィンドウの見た目(候補といっしょに、DLL へ送る)。
    pub fn window_look(&self) -> kinamoci_ipc::ime::WindowLook {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        kinamoci_ipc::ime::WindowLook::from_appearance(&inner.loaded.settings.appearance)
    }

    /// 辞書パックのオンオフを、設定に合わせる(打鍵のたびに呼ぶので、読み直した設定が、次のキーから効く)。
    pub fn apply_packs(&self, converter: &Converter) {
        let packs = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.loaded.settings.packs
        };
        for id in settings::Packs::IDS {
            converter.set_pack_enabled(id, packs.get(id) == Some(true));
        }
    }

    /// `format`・`version` つきの、いま使っている設定(`GetEffectiveSettings` の `settings`)。
    pub fn effective_settings(&self) -> Value {
        self.settings().to_value()
    }

    /// `GetStatus` の結果。
    pub fn status(&self) -> Status {
        // モデルをあとから置いたときに、気づけるように
        self.sync_zenz();
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let engine = self.engine.read().unwrap_or_else(|e| e.into_inner());
        Status {
            server_version: self.version.clone(),
            uptime_secs: self.started.elapsed().as_secs(),
            engine: engine.state,
            dictionaries: engine
                .dictionaries
                .iter()
                .cloned()
                .map(|mut d| {
                    let settings = &inner.loaded.settings;
                    d.enabled = match d.id.as_str() {
                        "english" | "english-wiki" | "english-wiktionary" => {
                            settings.conversion.english_detect
                        }
                        id => settings.packs.get(id).unwrap_or(true),
                    };
                    d
                })
                .collect(),
            learned_words: Some(self.learned_words()),
            settings: SettingsStatus {
                path: self
                    .settings_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                loaded_at: format_utc_rfc3339(inner.loaded_at),
                warnings: inner.loaded.warnings.clone(),
            },
            zenz: Some(self.zenz.state()),
            imported: Some(self.imported.list()),
        }
    }

    /// 終了を頼む(待ち受けの側が、これを見て止まる)。
    pub fn request_shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }

    pub fn shutdown_requested(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kinamoci-server-state-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const DARK: &str =
        r#"{"format":"kinamoci-settings","version":1,"appearance":{"theme":"dark"}}"#;
    const LIGHT_BAD: &str = r#"{"format":"kinamoci-settings","version":1,"appearance":{"theme":"light","accent":"red"}}"#;

    /// 辞書パックは、設定がオンのときだけ変換に使う。読み直した設定は、再起動なしで効く。
    #[test]
    fn packs_follow_the_settings_without_a_restart() {
        let dir = temp_dir("packs");
        let path = dir.join("settings.json");
        let write = |packs: &str| {
            let text = format!(r#"{{"format":"kinamoci-settings","version":1{packs}}}"#);
            std::fs::write(&path, text).unwrap();
        };
        for id in settings::Packs::IDS {
            // `packs` がない古いファイルは、既定のとおり
            write("");
            let state = ServerState::new("test", Some(path.clone()));
            let converter = kinamoci_core::testutil::mini_with_english(id, &[("きょう", "此日")]);
            let info = |id: &str| DictionaryInfo::from_meta(id, id, "");
            state.set_engine(converter, vec![info("mozc"), info(id)]);
            let engine = state.engine().unwrap();
            let used = || {
                state.apply_packs(&engine);
                let candidates = engine.nbest("きょう", 50);
                let found = candidates.iter().any(|c| c.text() == "此日");
                let shown = state.status().dictionaries;
                assert!(shown[0].enabled, "基本の辞書は、いつもオン");
                assert_eq!(shown[1].enabled, found, "{id}");
                found
            };
            let default = settings::Packs::default().get(id).unwrap();
            assert_eq!(used(), default, "{id}");
            for on in [!default, default] {
                write(&format!(r#","packs":{{"{id}":{on}}}"#));
                state.reload();
                assert_eq!(used(), on, "{id}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 変換器がオンオフできるパックと既定は、設定と同じ。
    #[test]
    fn the_converter_and_the_settings_agree_on_the_packs() {
        let packs = settings::Packs::default();
        let expected = settings::Packs::IDS.map(|id| (id, packs.get(id).unwrap()));
        assert_eq!(kinamoci_core::converter::SWITCHABLE_PACKS, expected);
    }

    #[test]
    fn missing_file_means_defaults_without_warnings() {
        let dir = temp_dir("missing");
        let state = ServerState::new("1.2.3", Some(dir.join("settings.json")));
        assert_eq!(state.settings(), Settings::default());
        let status = state.status();
        assert_eq!(status.server_version, "1.2.3");
        assert!(status.settings.warnings.is_empty());
        assert_eq!(status.engine, EngineState::NotConnected);
        assert!(status.dictionaries.is_empty());
        assert_eq!(status.learned_words, Some(0));
        assert!(status.settings.loaded_at.ends_with('Z'));
    }

    #[test]
    fn no_settings_path_runs_with_defaults_and_a_warning() {
        let state = ServerState::new("0", None);
        assert_eq!(state.settings(), Settings::default());
        assert_eq!(state.status().settings.warnings.len(), 1);
        assert!(!state.poll_file_change());
    }

    #[test]
    fn reload_applies_changes_and_reports_warnings() {
        let dir = temp_dir("reload");
        let path = dir.join("settings.json");
        std::fs::write(&path, DARK).unwrap();
        let state = ServerState::new("0", Some(path.clone()));
        assert_eq!(state.settings().appearance.theme, settings::Theme::Dark);

        std::fs::write(&path, LIGHT_BAD).unwrap();
        // 読み直すまでは、前の設定のまま
        assert_eq!(state.settings().appearance.theme, settings::Theme::Dark);
        let warnings = state.reload();
        assert_eq!(state.settings().appearance.theme, settings::Theme::Light);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].key, "appearance.accent");
        // 状態にも、警告が出る
        assert_eq!(state.status().settings.warnings, warnings);
        assert_eq!(
            state.effective_settings()["appearance"]["accent"],
            "#8A3B3B"
        );
    }

    #[test]
    fn poll_detects_changes_but_not_idle() {
        let dir = temp_dir("poll");
        let path = dir.join("settings.json");
        std::fs::write(&path, DARK).unwrap();
        let state = ServerState::new("0", Some(path.clone()));
        assert!(
            !state.poll_file_change(),
            "変わっていなければ、読み直さない"
        );

        // 大きさが変わる書き換え
        std::fs::write(&path, LIGHT_BAD).unwrap();
        assert!(state.poll_file_change());
        assert_eq!(state.settings().appearance.theme, settings::Theme::Light);
        assert!(!state.poll_file_change(), "読み直したあとは、また静か");

        // ファイルが消えたら、既定値に戻る
        std::fs::remove_file(&path).unwrap();
        assert!(state.poll_file_change());
        assert_eq!(state.settings(), Settings::default());
    }

    #[test]
    fn shutdown_flag() {
        let state = ServerState::new("0", None);
        assert!(!state.shutdown_requested());
        state.request_shutdown();
        assert!(state.shutdown_requested());
    }
}

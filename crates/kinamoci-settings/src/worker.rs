//! 管理用パイプを話す専用のスレッド。**パイプの呼び出しは、画面のスレッドでは、しない**(`docs/ipc.md`)。
//!
//! - 画面からは、`Command` を送る(`Save`: 設定を書く、`SaveLearning`: 学習のオン・オフも書く、`SaveChannel`: 知らせる更新の版を書く、`SaveVoice`: 音声入力の設定を書く、`SaveZenz`: zenz の補正の設定を書く、`SaveValue`: `Save` が書かない値を 1 つ書く、`ClearLearning`: 学習を全部消す、`ClearTypoLog`: 打ち間違いの記録を全部消す、`Restart`: エンジンの再起動、`Quit`: 終わる)
//! - 画面へは、`Event` を、`emit` で返す(画面のスレッドに渡すのは、呼ぶ側)
//! - `Save` は、200 ミリ秒まとめる(続けて来たら、最後の 1 つだけ書く)。書いたあと、必ず `ReloadSettings` を送る(`docs/settings.md`)
//! - `GetStatus` は、2 秒ごと。つながっていなければ、そのたびにつなぎ直す。サーバーが止まっていても、設定ファイルは書く

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use kinamoci_ipc::client::{ClientError, ControlClient};
use kinamoci_ipc::protocol::{EngineState, Status, ZenzState};
use kinamoci_ipc::settings::{self, Settings, Voice, Warning};
use kinamoci_update::Channel;
use serde_json::Value;

/// 設定を書く前に、続けて来る変更を、まとめて待つ時間。
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// `GetStatus` の間隔。
pub const STATUS_INTERVAL: Duration = Duration::from_secs(2);

/// 画面から、ワーカーへ。
pub enum Command {
    /// 設定を保存して、サーバーに読み直させる(続けて来たら、最後のものだけ)
    Save(Settings),
    /// `Save` に加えて、`learning.enabled` も書く(すぐ書く)
    SaveLearning(Settings),
    /// 知らせる更新の版(`update.channel`)を書く(すぐ書く。待っている保存があれば、一緒に書く)
    SaveChannel(Channel),
    /// 音声入力の設定(`voice`)を書く(すぐ書く。待っている保存があれば、一緒に書く)
    SaveVoice(Voice),
    /// zenz の補正の設定(`conversion.zenz`・`conversion.zenz_live`)を書く(すぐ書く。待っている保存があれば、一緒に書く)
    SaveZenz { enabled: bool, live: bool },
    /// `Save` が書かない値を 1 つ書く(すぐ書く。待っている保存があれば、一緒に書く)。`section` が空なら、いちばん上のキー
    SaveValue {
        section: &'static str,
        key: &'static str,
        value: Value,
    },
    /// 学習(覚えた語とつながり)を、サーバーに全部忘れさせる
    ClearLearning,
    /// 打ち間違いの記録を、サーバーに全部消させる
    ClearTypoLog,
    /// エンジンを再起動する(`Shutdown`。次のキー入力で、DLL がサーバーを起動し直す)
    Restart,
    /// 溜まっている保存を済ませて、終わる
    Quit,
}

/// ワーカーから、画面へ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Status(StatusView),
    Saved(SaveOutcome),
}

/// 画面に出す、サーバーの状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusView {
    /// 0: 停止中、1: エンジン未接続、2: 読み込み中、3: 動作中、4: 失敗、5: 不明(`src/window.rs`)
    pub engine_kind: i32,
    pub engine_text: String,
    pub server_version: String,
    pub uptime: String,
    /// (id, 名前)
    pub dictionaries: Vec<(String, String)>,
    pub learned_words: String,
    /// zenz の補正の状態(止まっている・古いサーバーなら `None`)
    pub zenz: Option<ZenzState>,
    pub settings_path: String,
    pub warnings: Vec<String>,
}

/// 保存の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOutcome {
    /// ステータスバーに出す一文
    pub note: String,
    pub failed: bool,
    /// サーバーが、読み直しで捨てた項目(読み直せたときだけ)
    pub warnings: Option<Vec<String>>,
}

impl StatusView {
    /// サーバーに、つながらないとき。
    pub fn stopped(settings_path: &str) -> StatusView {
        StatusView {
            engine_kind: 0,
            engine_text: "停止中".into(),
            server_version: String::new(),
            uptime: String::new(),
            dictionaries: Vec::new(),
            learned_words: "—".into(),
            zenz: None,
            settings_path: settings_path.into(),
            warnings: Vec::new(),
        }
    }

    pub fn from_status(status: &Status) -> StatusView {
        let (engine_kind, engine_text) = match status.engine {
            EngineState::NotConnected => (1, "エンジン未接続"),
            EngineState::Loading => (2, "エンジン読み込み中"),
            EngineState::Running => (3, "エンジン動作中"),
            EngineState::Error => (4, "エンジンの失敗"),
            EngineState::Unknown => (5, "エンジンの状態が不明"),
        };
        StatusView {
            engine_kind,
            engine_text: engine_text.into(),
            server_version: status.server_version.clone(),
            uptime: format_uptime(status.uptime_secs),
            dictionaries: status
                .dictionaries
                .iter()
                .map(|d| (d.id.clone(), d.name.clone()))
                .collect(),
            learned_words: status
                .learned_words
                .map_or_else(|| "—".to_string(), |n| n.to_string()),
            zenz: status.zenz,
            settings_path: status.settings.path.clone(),
            warnings: format_warnings(&status.settings.warnings),
        }
    }
}

pub fn format_warnings(warnings: &[Warning]) -> Vec<String> {
    warnings
        .iter()
        .map(|w| {
            if w.key.is_empty() {
                w.message.clone()
            } else {
                format!("{}: {}", w.key, w.message)
            }
        })
        .collect()
}

pub fn format_uptime(secs: u64) -> String {
    let (days, hours, minutes) = (secs / 86_400, secs % 86_400 / 3_600, secs % 3_600 / 60);
    if days > 0 {
        format!("{days}日{hours}時間")
    } else if hours > 0 {
        format!("{hours}時間{minutes}分")
    } else if minutes > 0 {
        format!("{minutes}分")
    } else {
        format!("{secs}秒")
    }
}

/// 管理用パイプにつなぐ(挨拶まで済ませる)。
type Connect<T> = Box<dyn FnMut() -> Result<ControlClient<T>, ClientError>>;

pub struct Worker<T: Read + Write> {
    settings_path: Option<PathBuf>,
    connect: Connect<T>,
    client: Option<ControlClient<T>>,
}

impl<T: Read + Write> Worker<T> {
    pub fn new(
        settings_path: Option<PathBuf>,
        connect: impl FnMut() -> Result<ControlClient<T>, ClientError> + 'static,
    ) -> Worker<T> {
        Worker {
            settings_path,
            connect: Box::new(connect),
            client: None,
        }
    }

    fn path_text(&self) -> String {
        self.settings_path
            .as_ref()
            .map_or_else(String::new, |p| p.display().to_string())
    }

    /// つながっていなければ、つなぐ。つなげなければ `None`(サーバーが止まっている)。
    fn client(&mut self) -> Option<&mut ControlClient<T>> {
        if self.client.is_none() {
            self.client = (self.connect)().ok();
        }
        self.client.as_mut()
    }

    /// 通信に失敗した接続は捨てて、次に、つなぎ直す(サーバーが返したエラーは、接続を壊さない)。
    fn note_error(&mut self, error: &ClientError) {
        if !matches!(error, ClientError::Server(_)) {
            self.client = None;
        }
    }

    fn poll_status(&mut self) -> StatusView {
        let stopped = StatusView::stopped(&self.path_text());
        let Some(client) = self.client() else {
            return stopped;
        };
        match client.get_status() {
            Ok(status) => StatusView::from_status(&status),
            Err(e) => {
                self.note_error(&e);
                stopped
            }
        }
    }

    /// 書いて、`ReloadSettings` を送る。`extra` は、`Settings` の保存では書かれない値(まとまりと、その中のキー・値)。
    fn save(
        &mut self,
        settings: &Settings,
        extra: Option<(&str, &[(&str, Value)])>,
    ) -> SaveOutcome {
        let Some(path) = self.settings_path.clone() else {
            return SaveOutcome {
                note: "保存できませんでした: 設定の場所(APPDATA)が分かりません".into(),
                failed: true,
                warnings: None,
            };
        };
        let written = settings::save(&path, settings)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                extra.map_or(Ok(()), |(section, values)| {
                    write_values(&path, section, values).map_err(|e| e.to_string())
                })
            });
        if let Err(e) = written {
            return SaveOutcome {
                note: format!("保存できませんでした: {e}"),
                failed: true,
                warnings: None,
            };
        }
        let Some(client) = self.client() else {
            return SaveOutcome {
                note: "保存しました(サーバー停止中。次の起動時に反映されます)".into(),
                failed: false,
                warnings: None,
            };
        };
        match client.reload_settings() {
            Ok(result) => SaveOutcome {
                note: "保存して、反映しました".into(),
                failed: false,
                warnings: Some(format_warnings(&result.warnings)),
            },
            Err(ClientError::Server(e)) => SaveOutcome {
                note: format!("保存しました(サーバーの読み直しに失敗: {})", e.message),
                failed: true,
                warnings: None,
            },
            Err(e) => {
                self.note_error(&e);
                SaveOutcome {
                    note: "保存しました(サーバーに届きませんでした。最大 1 秒ほどで反映されます)"
                        .into(),
                    failed: false,
                    warnings: None,
                }
            }
        }
    }

    fn clear_learning(&mut self) -> SaveOutcome {
        let outcome = |note: String, failed| SaveOutcome {
            note,
            failed,
            warnings: None,
        };
        let Some(client) = self.client() else {
            return outcome(
                "サーバーが停止中なので、学習を消せませんでした".into(),
                true,
            );
        };
        match client.clear_learning() {
            Ok(()) => outcome("学習の内容を消しました".into(), false),
            Err(e) => {
                self.note_error(&e);
                outcome(format!("学習を消せませんでした: {e}"), true)
            }
        }
    }

    fn clear_typo_log(&mut self) -> SaveOutcome {
        let outcome = |note: String, failed| SaveOutcome {
            note,
            failed,
            warnings: None,
        };
        let Some(client) = self.client() else {
            return outcome(
                "サーバーが停止中なので、打ち間違いの記録を消せませんでした".into(),
                true,
            );
        };
        match client.clear_typo_log() {
            Ok(()) => outcome("打ち間違いの記録を消しました".into(), false),
            Err(e) => {
                self.note_error(&e);
                outcome(format!("打ち間違いの記録を消せませんでした: {e}"), true)
            }
        }
    }

    fn restart(&mut self) -> SaveOutcome {
        let Some(client) = self.client() else {
            return SaveOutcome {
                note: "サーバーは停止中です(次のキー入力で起動します)".into(),
                failed: false,
                warnings: None,
            };
        };
        match client.shutdown() {
            Ok(()) => {
                self.client = None;
                SaveOutcome {
                    note: "エンジンを止めました。次のキー入力で起動します".into(),
                    failed: false,
                    warnings: None,
                }
            }
            Err(e) => {
                self.note_error(&e);
                SaveOutcome {
                    note: format!("再起動できませんでした: {e}"),
                    failed: true,
                    warnings: None,
                }
            }
        }
    }

    /// 待っている保存の内容。なければ、ファイルに今ある内容。
    fn waiting_or_saved(&self, pending: Option<(Settings, Instant)>) -> Settings {
        match (pending, &self.settings_path) {
            (Some((settings, _)), _) => settings,
            (None, Some(path)) => settings::load(path).settings,
            (None, None) => Settings::default(),
        }
    }

    /// 命令を受けて、動き続ける(`Quit` か、送り手がいなくなったら、溜まった保存を済ませて終わる)。
    pub fn run(mut self, commands: Receiver<Command>, emit: impl Fn(Event)) {
        let mut pending: Option<(Settings, Instant)> = None;
        let mut next_poll = Instant::now();
        loop {
            let now = Instant::now();
            if pending.as_ref().is_some_and(|(_, due)| now >= *due)
                && let Some((settings, _)) = pending.take()
            {
                let outcome = self.save(&settings, None);
                emit(Event::Saved(outcome));
                next_poll = now; // 反映のあとの状態を、すぐ見せる
            }
            if now >= next_poll {
                emit(Event::Status(self.poll_status()));
                next_poll = Instant::now() + STATUS_INTERVAL;
            }

            let wake = pending
                .as_ref()
                .map_or(next_poll, |(_, due)| next_poll.min(*due));
            let timeout = wake.saturating_duration_since(Instant::now());
            match commands.recv_timeout(timeout) {
                Ok(Command::Save(settings)) => {
                    pending = Some((settings, Instant::now() + DEBOUNCE))
                }
                Ok(Command::SaveLearning(settings)) => {
                    // 待っている保存の内容は、こちらに含まれている
                    pending = None;
                    let enabled = [("enabled", settings.learning.enabled.into())];
                    let outcome = self.save(&settings, Some(("learning", &enabled)));
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::SaveChannel(channel)) => {
                    let settings = self.waiting_or_saved(pending.take());
                    let values = [("channel", channel.as_str().into())];
                    let outcome = self.save(&settings, Some(("update", &values)));
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::SaveVoice(voice)) => {
                    let settings = self.waiting_or_saved(pending.take());
                    let values = [
                        ("enabled", voice.enabled.into()),
                        ("key", serde_json::to_value(voice.key).expect("文字列")),
                        ("clean", voice.clean.into()),
                        ("mic", voice.mic.into()),
                    ];
                    let outcome = self.save(&settings, Some(("voice", &values)));
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::SaveZenz { enabled, live }) => {
                    let settings = self.waiting_or_saved(pending.take());
                    let values = [("zenz", enabled.into()), ("zenz_live", live.into())];
                    let outcome = self.save(&settings, Some(("conversion", &values)));
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::SaveValue {
                    section,
                    key,
                    value,
                }) => {
                    let settings = self.waiting_or_saved(pending.take());
                    let outcome = self.save(&settings, Some((section, &[(key, value)])));
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::ClearLearning) => {
                    let outcome = self.clear_learning();
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::ClearTypoLog) => {
                    let outcome = self.clear_typo_log();
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::Restart) => {
                    let outcome = self.restart();
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => {
                    if let Some((settings, _)) = pending.take() {
                        let outcome = self.save(&settings, None);
                        emit(Event::Saved(outcome));
                    }
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

/// `section` の、`values` のキーだけを書き換える。`kinamoci-ipc` の `apply_to` が書かないもの(`learning`・`update`・`voice` と、`conversion` の `zenz`・`zenz_live`・`space_width` など)に使う。
/// `section` が空なら、いちばん上のキー。
/// 先に `settings::save` を通した(JSON のオブジェクトで、版も新しすぎない)ファイルに使う。
fn write_values(path: &Path, section: &str, values: &[(&str, Value)]) -> std::io::Result<()> {
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let Some(root) = raw.as_object_mut() else {
        return Err(std::io::ErrorKind::InvalidData.into());
    };
    if section.is_empty() {
        for (key, value) in values {
            root.insert((*key).to_string(), value.clone());
        }
    } else {
        let section = root.entry(section).or_insert_with(|| serde_json::json!({}));
        if !section.is_object() {
            *section = serde_json::json!({});
        }
        for (key, value) in values {
            section[*key] = value.clone();
        }
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, format!("{}\n", serde_json::to_string_pretty(&raw)?))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Cursor;
    use std::sync::mpsc;

    fn stopped_worker(path: PathBuf) -> Worker<Cursor<Vec<u8>>> {
        // サーバーが動いていない(つなげない)
        Worker::new(Some(path), || {
            Err(ClientError::Io(std::io::Error::from(
                std::io::ErrorKind::NotFound,
            )))
        })
    }

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kinamoci-settings-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("settings.json")
    }

    #[test]
    fn 続けて来た保存は最後の1つだけ書く() {
        let path = temp_path("debounce");
        let (tx, rx) = mpsc::channel();
        let events = RefCell::new(Vec::new());
        let mut a = Settings::default();
        a.appearance.candidate_window.font_size = 14;
        let mut b = Settings::default();
        b.appearance.candidate_window.font_size = 20;
        tx.send(Command::Save(a)).unwrap();
        tx.send(Command::Save(b)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |e| events.borrow_mut().push(e));

        let saved: Vec<_> = events
            .borrow()
            .iter()
            .filter_map(|e| match e {
                Event::Saved(o) => Some(o.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(saved.len(), 1, "保存は 1 回だけ");
        assert!(!saved[0].failed);
        assert!(saved[0].note.contains("サーバー停止中"));
        assert_eq!(
            settings::load(&path)
                .settings
                .appearance
                .candidate_window
                .font_size,
            20
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn 停止中でも状態を返す() {
        let path = temp_path("stopped");
        let (tx, rx) = mpsc::channel();
        let events = RefCell::new(Vec::new());
        tx.send(Command::Quit).unwrap();
        stopped_worker(path).run(rx, |e| events.borrow_mut().push(e));
        let first = events.borrow()[0].clone();
        match first {
            Event::Status(s) => assert_eq!((s.engine_kind, s.engine_text.as_str()), (0, "停止中")),
            other => panic!("最初は状態のはず: {other:?}"),
        }
    }

    #[test]
    fn 場所が分からないときは保存の失敗を返す() {
        let mut worker: Worker<Cursor<Vec<u8>>> =
            Worker::new(None, || Err(ClientError::Disconnected));
        let outcome = worker.save(&Settings::default(), None);
        assert!(outcome.failed);
    }

    #[test]
    fn 学習のオンオフを書いて_ほかのキーは残す() {
        let path = temp_path("learning");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"version":1,"learning":{"future":1},"other":2}"#).unwrap();
        let mut settings = Settings::default();
        settings.learning.enabled = false;
        let (tx, rx) = mpsc::channel();
        tx.send(Command::SaveLearning(settings.clone())).unwrap();
        // 後から来る普通の保存でも、消えない
        tx.send(Command::Save(settings)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});

        assert!(!settings::load(&path).settings.learning.enabled);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            (&raw["learning"]["future"], &raw["other"]),
            (&1.into(), &2.into())
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn ほかの設定を保存しても_知らせる版は消えない() {
        use crate::update_check::channel_in;
        let path = temp_path("channel");
        let mut settings = Settings::default();
        settings.appearance.candidate_window.font_size = 20;
        let (tx, rx) = mpsc::channel();
        // まだファイルがなくても書ける。待っている保存も、一緒に書く
        tx.send(Command::Save(settings.clone())).unwrap();
        tx.send(Command::SaveChannel(Channel::Rc)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});
        assert_eq!(channel_in(&path), Some(Channel::Rc));
        let saved = settings::load(&path).settings;
        assert_eq!(saved.appearance.candidate_window.font_size, 20);

        // 学習のオン・オフの保存と、見た目などの保存のあとも残る
        let (tx, rx) = mpsc::channel();
        settings.appearance.candidate_window.font_size = 14;
        settings.learning.enabled = false;
        tx.send(Command::SaveLearning(settings.clone())).unwrap();
        tx.send(Command::Save(settings)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});
        assert_eq!(channel_in(&path), Some(Channel::Rc));

        // 知らせる版だけを変えても、ほかの設定は変わらない
        let (tx, rx) = mpsc::channel();
        tx.send(Command::SaveChannel(Channel::Stable)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});
        assert_eq!(channel_in(&path), Some(Channel::Stable));
        let saved = settings::load(&path).settings;
        assert_eq!(saved.appearance.candidate_window.font_size, 14);
        assert!(!saved.learning.enabled);

        // BOM が付いていても読む。知らない名前は、ないものとする
        std::fs::write(&path, "\u{feff}{\"update\":{\"channel\":\"alpha\"}}").unwrap();
        assert_eq!(channel_in(&path), Some(Channel::Alpha));
        std::fs::write(&path, r#"{"update":{"channel":"x"}}"#).unwrap();
        assert_eq!(channel_in(&path), None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn 補正の設定を書いて_ほかの保存でも消えない() {
        let path = temp_path("zenz");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"format":"kinamoci-settings","version":1,"conversion":{"review_margin":900}}"#,
        )
        .unwrap();
        let mut settings = settings::load(&path).settings;
        settings.conversion.prediction = false;
        let (tx, rx) = mpsc::channel();
        // 待っている保存も、一緒に書く。後から来る普通の保存は、画面を開いたときの値(オフ)を持っているが、戻さない
        tx.send(Command::Save(settings.clone())).unwrap();
        tx.send(Command::SaveZenz {
            enabled: true,
            live: false,
        })
        .unwrap();
        tx.send(Command::Save(settings)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});

        let conversion = settings::load(&path).settings.conversion;
        assert!(conversion.zenz && !conversion.zenz_live && !conversion.prediction);
        assert_eq!(conversion.review_margin, 900);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn 入力のページの値を書いて_ほかの保存でも消えない() {
        use kinamoci_ipc::settings::{InitialMode, SpaceWidth};
        let path = temp_path("input");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // 画面にない項目(前に仮の表示だったもの)の値も、そのまま残す
        std::fs::write(
            &path,
            r#"{"format":"kinamoci-settings","version":1,"input":{"method":"kana"},"dictionaries":["x"],
                "app_modes":[{"match":["exe:code"],"initial":"hiragana"}],"conversion":{"enter_convert":true}}"#,
        )
        .unwrap();
        let mut settings = settings::load(&path).settings;
        settings.conversion.prediction = false;
        let value = |section, key, value: &str| Command::SaveValue {
            section,
            key,
            value: value.into(),
        };
        let (tx, rx) = mpsc::channel();
        tx.send(Command::Save(settings.clone())).unwrap();
        tx.send(value("", "default_initial_mode", "direct"))
            .unwrap();
        tx.send(value("conversion", "space_width", "half")).unwrap();
        tx.send(Command::Save(settings)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});

        let loaded = settings::load(&path);
        assert!(loaded.warnings.is_empty());
        let settings = loaded.settings;
        assert_eq!(settings.default_initial_mode, InitialMode::Direct);
        assert_eq!(settings.conversion.space_width, SpaceWidth::Half);
        assert!(!settings.conversion.prediction);
        assert_eq!(settings.app_modes.len(), 1);
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["input"]["method"], "kana");
        assert_eq!(raw["dictionaries"][0], "x");
        assert_eq!(raw["conversion"]["enter_convert"], true);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn 音声入力の設定を書いて_ほかの保存でも消えない() {
        use kinamoci_ipc::settings::VoiceKey;
        let path = temp_path("voice");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"format":"kinamoci-settings","version":1,"voice":{"future":1}}"#,
        )
        .unwrap();
        let voice = Voice {
            enabled: true,
            key: VoiceKey::CtrlMuhenkan,
            clean: false,
            mic: Some("{a}".into()),
        };
        let mut settings = Settings::default();
        settings.appearance.candidate_window.font_size = 20;
        let (tx, rx) = mpsc::channel();
        // 待っている見た目の保存も、一緒に書く。後から来る普通の保存でも、音声入力の設定は変わらない
        tx.send(Command::Save(settings.clone())).unwrap();
        tx.send(Command::SaveVoice(voice.clone())).unwrap();
        tx.send(Command::Save(settings)).unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});

        let loaded = settings::load(&path);
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.settings.voice, voice);
        assert_eq!(loaded.settings.appearance.candidate_window.font_size, 20);
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["voice"]["future"], 1);

        // 既定のマイクに戻す
        let (tx, rx) = mpsc::channel();
        tx.send(Command::SaveVoice(Voice { mic: None, ..voice }))
            .unwrap();
        tx.send(Command::Quit).unwrap();
        stopped_worker(path.clone()).run(rx, |_| {});
        assert_eq!(settings::load(&path).settings.voice.mic, None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn 停止中は打ち間違いの記録を消せないと返す() {
        let mut worker = stopped_worker(temp_path("clear-typo"));
        let outcome = worker.clear_typo_log();
        assert!(outcome.failed);
        assert!(outcome.note.contains("打ち間違いの記録"));
    }

    #[test]
    fn 停止中は学習を消せないと返す() {
        let mut worker = stopped_worker(temp_path("clear"));
        assert!(worker.clear_learning().failed);
    }

    #[test]
    fn 稼働時間の書き方() {
        assert_eq!(format_uptime(42), "42秒");
        assert_eq!(format_uptime(125), "2分");
        assert_eq!(format_uptime(3 * 3600 + 5 * 60), "3時間5分");
        assert_eq!(format_uptime(2 * 86_400 + 3 * 3600), "2日3時間");
    }

    #[test]
    fn 状態の表示() {
        use kinamoci_ipc::protocol::{DictionaryInfo, SettingsStatus};
        let status = Status {
            server_version: "0.1.0".into(),
            uptime_secs: 90,
            engine: EngineState::NotConnected,
            dictionaries: vec![DictionaryInfo {
                id: "mozc".into(),
                name: "Mozc".into(),
            }],
            learned_words: None,
            settings: SettingsStatus {
                path: "C:\\s.json".into(),
                loaded_at: "2026-11-30T09:12:34Z".into(),
                warnings: vec![Warning {
                    key: "appearance.accent".into(),
                    message: "色が読めません".into(),
                }],
            },
            zenz: None,
        };
        let view = StatusView::from_status(&status);
        assert_eq!((view.engine_kind, view.learned_words.as_str()), (1, "—"));
        assert_eq!(
            view.dictionaries,
            vec![("mozc".to_string(), "Mozc".to_string())]
        );
        assert_eq!(
            view.warnings,
            vec!["appearance.accent: 色が読めません".to_string()]
        );
    }
}

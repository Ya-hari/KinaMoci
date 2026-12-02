//! 管理用パイプを話す専用のスレッド。**パイプの呼び出しは、画面のスレッドでは、しない**(`docs/ipc.md`)。
//!
//! - 画面からは、`Command` を送る(`Save`: 設定を書く、`Restart`: エンジンの再起動、`Quit`: 終わる)
//! - 画面へは、`Event` を、`emit` で返す(Slint の `upgrade_in_event_loop` に渡すのは、呼ぶ側)
//! - `Save` は、200 ミリ秒まとめる(続けて来たら、最後の 1 つだけ書く)。書いたあと、必ず `ReloadSettings` を送る(`docs/settings.md`)
//! - `GetStatus` は、2 秒ごと。つながっていなければ、そのたびにつなぎ直す。サーバーが止まっていても、設定ファイルは書く

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use kinamoci_ipc::client::{ClientError, ControlClient};
use kinamoci_ipc::protocol::{EngineState, Status};
use kinamoci_ipc::settings::{self, Settings, Warning};

/// 設定を書く前に、続けて来る変更を、まとめて待つ時間。
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// `GetStatus` の間隔。
pub const STATUS_INTERVAL: Duration = Duration::from_secs(2);

/// 画面から、ワーカーへ。
pub enum Command {
    /// 設定を保存して、サーバーに読み直させる(続けて来たら、最後のものだけ)
    Save(Settings),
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
    /// 0: 停止中、1: エンジン未接続、2: 読み込み中、3: 動作中、4: 失敗、5: 不明(`ui/state.slint`)
    pub engine_kind: i32,
    pub engine_text: String,
    pub server_version: String,
    pub uptime: String,
    /// (id, 名前)
    pub dictionaries: Vec<(String, String)>,
    pub learned_words: String,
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

    /// 書いて、`ReloadSettings` を送る。
    fn save(&mut self, settings: &Settings) -> SaveOutcome {
        let Some(path) = self.settings_path.clone() else {
            return SaveOutcome {
                note: "保存できませんでした: 設定の場所(APPDATA)が分かりません".into(),
                failed: true,
                warnings: None,
            };
        };
        if let Err(e) = settings::save(&path, settings) {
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

    /// 命令を受けて、動き続ける(`Quit` か、送り手がいなくなったら、溜まった保存を済ませて終わる)。
    pub fn run(mut self, commands: Receiver<Command>, emit: impl Fn(Event)) {
        let mut pending: Option<(Settings, Instant)> = None;
        let mut next_poll = Instant::now();
        loop {
            let now = Instant::now();
            if pending.as_ref().is_some_and(|(_, due)| now >= *due)
                && let Some((settings, _)) = pending.take()
            {
                let outcome = self.save(&settings);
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
                Ok(Command::Restart) => {
                    let outcome = self.restart();
                    emit(Event::Saved(outcome));
                    next_poll = Instant::now();
                }
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => {
                    if let Some((settings, _)) = pending.take() {
                        let outcome = self.save(&settings);
                        emit(Event::Saved(outcome));
                    }
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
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
        let outcome = worker.save(&Settings::default());
        assert!(outcome.failed);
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

//! サーバーの状態。設定の読み込み・読み直し・更新時刻の見張りと、終了の合図。どの OS でもテストできる。
//!
//! 設定の読み直しの本筋は、設定画面からの `ReloadSettings`(`docs/settings.md` の「書き込みと反映」)。
//! 更新時刻の見張り(`poll_file_change`)は、送り忘れや、手で書き換えたときのための保険。

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use kinamoci_ipc::protocol::{DictionaryInfo, EngineState, SettingsStatus, Status};
use kinamoci_ipc::settings::{self, Loaded, Settings, Warning};
use kinamoci_ipc::timefmt::format_utc_rfc3339;
use serde_json::Value;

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

pub struct ServerState {
    version: String,
    started: Instant,
    settings_path: Option<PathBuf>,
    inner: Mutex<Inner>,
    shutdown: AtomicBool,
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
            shutdown: AtomicBool::new(false),
        }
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

    /// `format`・`version` つきの、いま使っている設定(`GetEffectiveSettings` の `settings`)。
    pub fn effective_settings(&self) -> Value {
        self.settings().to_value()
    }

    /// `GetStatus` の結果。
    pub fn status(&self) -> Status {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Status {
            server_version: self.version.clone(),
            uptime_secs: self.started.elapsed().as_secs(),
            // PR 3 までは、サーバーが動いていれば "running"(エンジンは、まだ載っていない)
            engine: EngineState::Running,
            dictionaries: Vec::<DictionaryInfo>::new(),
            learned_words: None,
            settings: SettingsStatus {
                path: self
                    .settings_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                loaded_at: format_utc_rfc3339(inner.loaded_at),
                warnings: inner.loaded.warnings.clone(),
            },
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

    #[test]
    fn missing_file_means_defaults_without_warnings() {
        let dir = temp_dir("missing");
        let state = ServerState::new("1.2.3", Some(dir.join("settings.json")));
        assert_eq!(state.settings(), Settings::default());
        let status = state.status();
        assert_eq!(status.server_version, "1.2.3");
        assert!(status.settings.warnings.is_empty());
        assert_eq!(status.engine, EngineState::Running);
        assert!(status.dictionaries.is_empty());
        assert_eq!(status.learned_words, None);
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

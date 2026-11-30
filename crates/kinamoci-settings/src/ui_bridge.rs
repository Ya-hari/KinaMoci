//! 画面(Slint)と、設定・サーバーの結線。画面の値の読み書きと、ワーカー(`worker.rs`)との受け渡し。
//!
//! 画面のスレッドでは、ファイルもパイプも触らない(重い処理は、すべてワーカー)。

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use kinamoci_ipc::settings::{self, Settings};
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use crate::model::{self, AppearanceView};
use crate::worker::{Command, Event, SaveOutcome, StatusView, Worker};
use crate::{App, DictionaryRow, Ui};

/// ライセンス。ワークスペースの `license`(`Cargo.toml`)と同じもの。
const LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// ワーカーのスレッドを、終わりまで見届ける。
pub struct Bridge {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Bridge {
    /// 溜まっている保存を済ませさせて、ワーカーを止める。画面を閉じたあとに呼ぶ。
    pub fn finish(mut self) {
        let _ = self.commands.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn local_app_data_dir(leaf: &str) -> String {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| {
            PathBuf::from(dir)
                .join("KinaMoci")
                .join(leaf)
                .display()
                .to_string()
        })
        .unwrap_or_default()
}

fn ui_view(ui: &Ui<'_>) -> AppearanceView {
    AppearanceView {
        theme: ui.get_theme(),
        accent_index: ui.get_accent_index(),
        smooth: ui.get_smooth(),
        corner_radius: ui.get_corner_radius(),
        font_size: ui.get_font_size(),
        page_size: ui.get_page_size(),
        glass: ui.get_glass(),
        reading: ui.get_reading(),
    }
}

fn show_appearance(ui: &Ui<'_>, settings: &Settings) {
    let v = model::view_of(settings);
    ui.set_theme(v.theme);
    ui.set_accent_index(v.accent_index);
    ui.set_smooth(v.smooth);
    ui.set_corner_radius(v.corner_radius);
    ui.set_font_size(v.font_size);
    ui.set_page_size(v.page_size);
    ui.set_glass(v.glass);
    ui.set_reading(v.reading);
    if let Some((r, g, b)) = model::parse_hex(&settings.appearance.accent) {
        ui.set_custom_accent(Color::from_rgb_u8(r, g, b));
    }
}

fn show_status(ui: &Ui<'_>, s: StatusView) {
    ui.set_engine_kind(s.engine_kind);
    ui.set_engine_text(s.engine_text.into());
    ui.set_server_version(s.server_version.into());
    ui.set_uptime(s.uptime.into());
    ui.set_dictionary_summary(
        s.dictionaries
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
            .into(),
    );
    let rows: Vec<DictionaryRow> = s
        .dictionaries
        .into_iter()
        .map(|(id, name)| DictionaryRow {
            id: id.into(),
            name: name.into(),
        })
        .collect();
    ui.set_dictionaries(ModelRc::new(VecModel::from(rows)));
    ui.set_learned_words(s.learned_words.into());
    ui.set_settings_path(s.settings_path.into());
    set_warnings(ui, s.warnings);
}

fn set_warnings(ui: &Ui<'_>, warnings: Vec<String>) {
    let items: Vec<SharedString> = warnings.into_iter().map(Into::into).collect();
    ui.set_warnings(ModelRc::new(VecModel::from(items)));
}

fn show_save(ui: &Ui<'_>, outcome: SaveOutcome) {
    ui.set_save_note(outcome.note.into());
    ui.set_save_failed(outcome.failed);
    if let Some(warnings) = outcome.warnings {
        set_warnings(ui, warnings);
    }
}

/// サーバーにつなぐ(挨拶まで)。
#[cfg(windows)]
fn connect() -> Result<
    kinamoci_ipc::client::ControlClient<kinamoci_ipc::pipe_stream::PipeStream>,
    kinamoci_ipc::client::ClientError,
> {
    let mut client = kinamoci_ipc::client::ControlClient::connect()
        .map_err(kinamoci_ipc::client::ClientError::Io)?;
    client.hello("kinamoci-settings", env!("CARGO_PKG_VERSION"))?;
    Ok(client)
}

/// Windows 以外には、管理用パイプがない(いつも、サーバーは停止中)。
#[cfg(not(windows))]
fn connect() -> Result<
    kinamoci_ipc::client::ControlClient<std::io::Cursor<Vec<u8>>>,
    kinamoci_ipc::client::ClientError,
> {
    Err(kinamoci_ipc::client::ClientError::Io(std::io::Error::from(
        std::io::ErrorKind::Unsupported,
    )))
}

/// 画面に、設定とサーバーをつなぐ。
pub fn install(app: &App) -> Bridge {
    let ui = app.global::<Ui>();
    let path = settings::default_path();

    // 初期の値
    let loaded = path
        .as_deref()
        .map(settings::load)
        .unwrap_or_else(|| settings::Loaded {
            settings: Settings::default(),
            warnings: Vec::new(),
        });
    let accents: Vec<Color> = model::ACCENTS
        .iter()
        .filter_map(|hex| model::parse_hex(hex))
        .map(|(r, g, b)| Color::from_rgb_u8(r, g, b))
        .collect();
    ui.set_accents(ModelRc::new(VecModel::from(accents)));
    show_appearance(&ui, &loaded.settings);
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    ui.set_license(LICENSE.into());
    ui.set_settings_dir(
        path.as_deref()
            .and_then(|p| p.parent())
            .map(|p| p.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    ui.set_log_dir(local_app_data_dir("log").into());
    ui.set_settings_path(
        path.as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    set_warnings(&ui, super::worker::format_warnings(&loaded.warnings));

    // ワーカー
    let (commands, receiver) = mpsc::channel();
    let weak = app.as_weak();
    let thread = std::thread::Builder::new()
        .name("kinamoci-control".into())
        .spawn(move || {
            Worker::new(path, connect).run(receiver, move |event| {
                let _ = weak.upgrade_in_event_loop(move |app| {
                    let ui = app.global::<Ui>();
                    match event {
                        Event::Status(status) => show_status(&ui, status),
                        Event::Saved(outcome) => show_save(&ui, outcome),
                    }
                });
            });
        })
        .expect("スレッドを作れる");

    // 画面 → 設定
    let current = Rc::new(RefCell::new(loaded.settings));
    {
        let (weak, current, commands) = (app.as_weak(), current.clone(), commands.clone());
        ui.on_appearance_changed(move || {
            let Some(app) = weak.upgrade() else { return };
            let mut settings = current.borrow_mut();
            model::apply(&mut settings, &ui_view(&app.global::<Ui>()));
            let _ = commands.send(Command::Save(settings.clone()));
        });
    }
    {
        let (weak, current, commands) = (app.as_weak(), current, commands.clone());
        ui.on_reset_appearance(move || {
            let Some(app) = weak.upgrade() else { return };
            let mut settings = current.borrow_mut();
            model::reset_appearance(&mut settings);
            show_appearance(&app.global::<Ui>(), &settings);
            let _ = commands.send(Command::Save(settings.clone()));
        });
    }
    {
        let commands = commands.clone();
        ui.on_restart_engine(move || {
            let _ = commands.send(Command::Restart);
        });
    }

    Bridge {
        commands,
        thread: Some(thread),
    }
}

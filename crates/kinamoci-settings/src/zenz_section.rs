//! 「変換」のページの、zenz の補正の欄。オン・オフ、途中の補正、モデルのダウンロードと削除。
//! 補正の動きは docs/dev/ime.md、ダウンロードの決まりは docs/dev/update.md。
//!
//! - 既定はオン。モデルは KinaMoci と一緒に入る。入っていない版では、ここからダウンロードする
//! - CPU が合わなければ、オフと見せて、押せなくする(設定ファイルは変えない。サーバーも、同じ見分けで動かさない)
//! - モデルがないままオンにすると、ダウンロードして確かめ、**置き終わってから**、設定をオンにする
//! - 設定ファイルに書くのは `worker.rs`(`Command::SaveZenz`)

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

use futures::StreamExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use kinamoci_ipc::protocol::ZenzState;
use kinamoci_ipc::settings;
use kinamoci_update::{Model, model};

use crate::controls::{self, Click};
use crate::download::{self, State, Step};
use crate::theme;
use crate::window::{group, note, row};
use crate::worker::Command;

const NAME: &str = "zenz の補正";
const UNSUPPORTED: &str = "この PC の CPU では動かないので、自動でオフにしています(AVX2 などの命令が要ります)。ほかの変換は、いつもどおり使えます";
const FAILED: &str = "続けて失敗したので、止めています。オフにして、オンにし直すと、また試します";

/// モデルが、KinaMoci と一緒に入っているか(サーバーは、こちらを先に使う)。
fn bundled() -> bool {
    let model = settings::installed_data_dir().join(settings::ZENZ_MODEL_FILE);
    model.is_file() && model.with_extension("gguf.meta.json").is_file()
}

/// 補正のプログラムが、この版に入っているか(サーバーと同じく、自分の隣を見る)。
pub fn available() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.with_file_name(format!("kinamoci-zenz{}", std::env::consts::EXE_SUFFIX))
            .is_file()
    })
}

pub struct ZenzSection {
    enabled: bool,
    /// ライブ変換の途中でも補正するか
    live: bool,
    /// この CPU で動くか
    supported: bool,
    bundled: bool,
    /// サーバーから見た状態(止まっている・古いサーバーなら `None`)
    server: Option<ZenzState>,
    model: Model,
    /// モデルの置き場所(サーバーが読む場所と同じ)
    dir: Option<PathBuf>,
    state: State,
    confirm_remove: bool,
    error: Option<String>,
    commands: Sender<Command>,
}

impl ZenzSection {
    pub fn new(
        conversion: &settings::Conversion,
        commands: Sender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // ほかの設定画面で置いたり消したりして戻ったときに、見直す
        cx.observe_window_activation(window, |section, window, cx| {
            if window.is_window_active() {
                section.look_at_model();
                cx.notify();
            }
        })
        .detach();
        let mut section = Self {
            enabled: conversion.zenz,
            live: conversion.zenz_live,
            server: None,
            supported: settings::zenz_cpu_supported(),
            bundled: false,
            state: State::Missing(0),
            model: Model::zenz(),
            dir: settings::zenz_model_dir(),
            confirm_remove: false,
            error: None,
            commands,
        };
        section.look_at_model();
        section
    }

    /// ほかのページに移った(ダウンロードは続ける)。
    pub fn leave(&mut self) {
        self.confirm_remove = false;
    }

    /// サーバーの状態が届いた。
    pub fn set_server(&mut self, server: Option<ZenzState>, cx: &mut Context<Self>) {
        if self.server != server {
            self.server = server;
            cx.notify();
        }
    }

    fn look_at_model(&mut self) {
        if self.state.busy() {
            return;
        }
        self.bundled = bundled();
        self.state = if self.bundled {
            State::Installed
        } else {
            State::look(&self.model, self.dir.as_deref())
        };
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let _ = self.commands.send(Command::SaveZenz {
            enabled: self.enabled,
            live: self.live,
        });
        cx.notify();
    }

    /// オン・オフのスイッチ。モデルがなければ、オンにする前にダウンロードする。
    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.confirm_remove = false;
        match &self.state {
            State::Downloading { cancel, .. } => cancel.store(true, Ordering::Relaxed),
            State::Removing => {}
            State::Missing(_) if !self.enabled => self.download(cx),
            State::Missing(_) | State::Installed => {
                self.enabled = !self.enabled;
                self.save(cx);
            }
        }
        cx.notify();
    }

    fn download(&mut self, cx: &mut Context<Self>) {
        if self.state.busy() {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            self.error = Some("置き場所(LOCALAPPDATA)が分かりません".into());
            cx.notify();
            return;
        };
        self.error = None;
        let (state, mut incoming) = download::start(&self.model, dir);
        self.state = state;
        cx.spawn(async move |section, cx| {
            while let Some(step) = incoming.next().await {
                let updated = section.update(cx, |section, cx| {
                    section.receive(step, cx);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn receive(&mut self, step: Step, cx: &mut Context<Self>) {
        match (step, &mut self.state) {
            (Step::Got(n), State::Downloading { got, .. }) => *got = n,
            (Step::Got(_), _) => {}
            (Step::Done(result), _) => {
                self.state = State::look(&self.model, self.dir.as_deref());
                match result {
                    // 置いてから、オンにして保存する。サーバーは、読み直すだけで使い始められる
                    Ok(()) => {
                        self.enabled = true;
                        self.save(cx);
                    }
                    Err(e) => self.error = download::failure(NAME, &e),
                }
            }
        }
    }

    /// モデル(途中まで取ったものも)を消す。補正もオフにする。
    fn remove(&mut self, cx: &mut Context<Self>) {
        self.confirm_remove = false;
        self.error = None;
        let Some(dir) = self.dir.clone().filter(|_| !self.state.busy()) else {
            return;
        };
        if self.enabled {
            self.enabled = false;
            self.save(cx);
        }
        self.state = State::Removing;
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(model::remove(&dir));
        });
        cx.spawn(async move |section, cx| {
            let Ok(result) = result.await else {
                return;
            };
            let _ = section.update(cx, |section, cx| {
                section.state = State::look(&section.model, section.dir.as_deref());
                section.error = result
                    .err()
                    .as_ref()
                    .and_then(|e| download::failure(NAME, e));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn tap(
        cx: &mut Context<Self>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        enabled.then(|| -> Click { Box::new(cx.listener(move |section, _, _, cx| f(section, cx))) })
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let buttons = h_flex().flex_none().gap(px(8.));
        // 一緒に入ったモデルは、ここでは消さない
        if self.bundled {
            return buttons;
        }
        if self.confirm_remove {
            return buttons
                .child(controls::button(
                    "zenz-model-keep",
                    "やめる",
                    false,
                    Self::tap(cx, true, |section, cx| {
                        section.confirm_remove = false;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "zenz-model-remove",
                    "消す",
                    true,
                    Self::tap(cx, true, |section, cx| section.remove(cx)),
                ));
        }
        match &self.state {
            State::Downloading { .. } => buttons.child(controls::button(
                "zenz-model-cancel",
                "やめる",
                false,
                Self::tap(cx, true, |section, cx| section.toggle(cx)),
            )),
            State::Removing => buttons,
            State::Installed | State::Missing(_) => {
                let missing = matches!(self.state, State::Missing(_));
                let something = !matches!(self.state, State::Missing(0));
                buttons
                    .children(something.then(|| {
                        controls::button(
                            "zenz-model-ask",
                            "消す…",
                            false,
                            Self::tap(cx, true, |section, cx| {
                                section.confirm_remove = true;
                                cx.notify();
                            }),
                        )
                    }))
                    // 設定はオンなのに、モデルがない(消えた、新しい版になった)とき
                    .children((missing && self.enabled && self.supported).then(|| {
                        controls::button(
                            "zenz-model-get",
                            "ダウンロード",
                            true,
                            Self::tap(cx, true, |section, cx| section.download(cx)),
                        )
                    }))
            }
        }
    }
}

impl Render for ZenzSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let downloading = matches!(self.state, State::Downloading { .. });
        let mut rows = vec![
            group("zenz の補正"),
            row(
                "zenz で補正する",
                "変換のすぐあとに、小さな言語モデル(zenz)の直しを出す。文字は、この PC の外に出ません",
                controls::switch(
                    "zenz-enabled",
                    self.supported && (self.enabled || downloading),
                    Self::tap(
                        cx,
                        self.supported && !matches!(self.state, State::Removing),
                        |section, cx| section.toggle(cx),
                    ),
                ),
            ),
            row(
                "ライブ変換の途中でも補正する",
                "打つ手が少し止まったときにも、直しを出す。オフでも、Space のあとの補正は出る",
                controls::switch(
                    "zenz-live",
                    self.live,
                    Self::tap(cx, self.supported && self.enabled, |section, cx| {
                        section.live = !section.live;
                        section.save(cx);
                    }),
                ),
            ),
            row(
                "補正のモデル",
                if self.bundled {
                    "KinaMoci と一緒に入っています".into()
                } else if !self.supported && matches!(self.state, State::Missing(0)) {
                    "この PC では使わないので、入れる必要はありません".into()
                } else if self.confirm_remove {
                    "補正をオフにして、モデルを消します。使うときは、またダウンロードします".into()
                } else {
                    download::model_text(NAME, &self.state, self.model.size(), self.enabled)
                },
                self.buttons(cx),
            ),
        ];
        if downloading {
            rows.push(line(
                "ほかのページを開いても続きます。設定画面を閉じると止まり、次は続きから始めます",
                theme::text_sub(),
            ));
        }
        if let Some(error) = &self.error {
            rows.push(line(error.clone(), theme::bad()));
        }
        if !self.supported {
            rows.insert(2, line(UNSUPPORTED, theme::caution()));
        } else if self.enabled && self.server == Some(ZenzState::Failed) {
            rows.push(line(FAILED, theme::caution()));
        }
        rows.push(line(
            "モデルは zenz-v3.2-xsmall(Keita Miwa、CC BY-SA 4.0)です。文によっては、かえって間違えることがあります。元の変換は、候補に残ります",
            theme::text_sub(),
        ));
        v_flex().w_full().gap(px(4.)).children(rows)
    }
}

/// 行の下に出す文(長ければ折り返す)。
fn line(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .px(px(10.))
        .child(note(text, color))
        .into_any_element()
}

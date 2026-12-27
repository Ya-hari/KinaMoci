//! 「ユーザー辞書」のページ。一覧(読み・表記・品詞)、選んで削除、表記の直し、取り込み。
//!
//! パイプの呼び出しとファイルの読み込みは、別のスレッドでする(`user_words.rs`)。

use std::collections::HashSet;
use std::io::Read as _;
use std::path::Path;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kinamoci_ipc::protocol::{UserWordInfo, UserWordKey};

use crate::controls::{self, Click};
use crate::user_words::{self, Plan};
use crate::{theme, window::connect};

const ROW_HEIGHT: f32 = 30.;
const NOT_RUNNING: &str =
    "サーバーが動いていません。何か 1 文字入力してから「読み直す」を押してください";

type Key = (String, String);

fn key_of(word: &UserWordInfo) -> Key {
    (word.reading.clone(), word.surface.clone())
}

/// 操作の結果。画面の下の一言と、新しい一覧。
struct Outcome {
    message: Option<Result<String, String>>,
    words: Result<Vec<UserWordInfo>, &'static str>,
}

pub struct UserWordsPage {
    words: Vec<UserWordInfo>,
    selected: HashSet<Key>,
    /// 一覧が取れていないときの理由
    unavailable: Option<&'static str>,
    message: Option<Result<String, String>>,
    busy: bool,
    /// 表記を直している語
    editing: Option<UserWordInfo>,
    surface: Entity<InputState>,
    confirm_remove: bool,
    /// 取り込む前の確認
    plan: Option<Plan>,
    scroll: UniformListScrollHandle,
}

impl UserWordsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 登録の窓などで増えたぶんは、この窓に戻ったときに読み直す
        cx.observe_window_activation(window, |page, window, cx| {
            if window.is_window_active() {
                page.reload(cx);
            }
        })
        .detach();
        Self {
            words: Vec::new(),
            selected: HashSet::new(),
            unavailable: None,
            message: None,
            busy: false,
            editing: None,
            surface: cx.new(|cx| InputState::new(window, cx)),
            confirm_remove: false,
            plan: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// 一覧を読み直す。
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.run(cx, |client| Outcome {
            message: None,
            words: user_words::list(client),
        });
    }

    /// 別のスレッドでサーバーに頼んで、終わったら画面に反映する。
    fn run<F>(&mut self, cx: &mut Context<Self>, job: F)
    where
        F: FnOnce(&mut Client) -> Outcome + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let outcome = match connect() {
                Ok(mut client) => job(&mut client),
                Err(_) => Outcome {
                    message: None,
                    words: Err(NOT_RUNNING),
                },
            };
            let _ = done.send(outcome);
        });
        cx.spawn(async move |page, cx| {
            let Ok(outcome) = result.await else {
                return;
            };
            let _ = page.update(cx, |page, cx| {
                page.receive(outcome);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn receive(&mut self, outcome: Outcome) {
        self.busy = false;
        if outcome.message.is_some() {
            self.message = outcome.message;
        }
        match outcome.words {
            Ok(words) => {
                let present: HashSet<Key> = words.iter().map(key_of).collect();
                self.selected.retain(|k| present.contains(k));
                if self
                    .editing
                    .as_ref()
                    .is_some_and(|w| !present.contains(&key_of(w)))
                {
                    self.editing = None;
                }
                self.words = words;
                self.unavailable = None;
            }
            Err(reason) => {
                self.words.clear();
                self.selected.clear();
                self.editing = None;
                self.unavailable = Some(reason);
            }
        }
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(word) = self.words.get(index) else {
            return;
        };
        let key = key_of(word);
        if !self.selected.remove(&key) {
            self.selected.insert(key);
        }
        self.editing = None;
        self.confirm_remove = false;
        self.message = None;
        cx.notify();
    }

    fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(word) = self
            .words
            .iter()
            .find(|w| self.selected.contains(&key_of(w)))
            .cloned()
        else {
            return;
        };
        self.surface.update(cx, |state, cx| {
            state.set_value(word.surface.clone(), window, cx);
            state.focus(window, cx);
        });
        self.editing = Some(word);
        self.message = None;
        cx.notify();
    }

    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.editing.clone() else {
            return;
        };
        let surface = self.surface.read(cx).value();
        match user_words::check_rename(&self.words, &old, &surface) {
            Err(reason) => self.message = Some(Err(reason.into())),
            Ok(None) => self.editing = None,
            Ok(Some(new)) => {
                self.editing = None;
                self.selected = HashSet::from([key_of(&new)]);
                self.run(cx, move |client| {
                    let message = match user_words::rename(client, &old, new) {
                        Ok(()) => Ok("表記を直しました".into()),
                        Err(reason) => Err(reason.into()),
                    };
                    Outcome {
                        message: Some(message),
                        words: user_words::list(client),
                    }
                });
            }
        }
        cx.notify();
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        self.confirm_remove = false;
        let keys: Vec<UserWordKey> = self
            .selected
            .iter()
            .map(|(reading, surface)| UserWordKey {
                reading: reading.clone(),
                surface: surface.clone(),
            })
            .collect();
        self.run(cx, move |client| {
            let message = match user_words::remove(client, keys) {
                Ok(n) => Ok(format!("{n} 語を削除しました")),
                Err(reason) => Err(reason.into()),
            };
            Outcome {
                message: Some(message),
                words: user_words::list(client),
            }
        });
    }

    /// ファイルを選んでもらって、取り込む内容を確かめる画面を出す。
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        self.plan = None;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("取り込む".into()),
        });
        let existing = self.words.clone();
        cx.spawn(async move |page, cx| {
            // 選ばずに閉じたときは、何もしない
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let plan = cx
                .background_executor()
                .spawn(async move { read_plan(&path, &existing) })
                .await;
            let _ = page.update(cx, |page, cx| {
                match plan {
                    Ok(plan) => page.plan = Some(plan),
                    Err(reason) => page.message = Some(Err(reason.into())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.take() else {
            return;
        };
        self.run(cx, move |client| {
            let message = match user_words::import(client, &plan.words) {
                Ok(n) => Ok(format!("{n} 語を取り込みました")),
                Err((n, reason)) => {
                    Err(format!("{n} 語を取り込んだところで失敗しました: {reason}"))
                }
            };
            Outcome {
                message: Some(message),
                words: user_words::list(client),
            }
        });
    }

    fn tap(
        cx: &mut Context<Self>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        enabled.then(|| -> Click {
            Box::new(cx.listener(move |page, _, window, cx| f(page, window, cx)))
        })
    }

    /// 一覧の上の、ボタンの帯。直している間・確かめている間は、それ用の帯になる。
    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let ready = !self.busy && self.unavailable.is_none();
        let bar = h_flex().flex_none().h(px(34.)).gap(px(8.));
        let label = |text: String| div().flex_1().min_w_0().text_size(px(13.)).child(text);
        if let Some(word) = &self.editing {
            return bar
                .child(
                    div()
                        .text_size(px(13.))
                        .child(format!("「{}」の表記", word.reading)),
                )
                .child(div().flex_1().child(Input::new(&self.surface)))
                .child(controls::button(
                    "edit-cancel",
                    "やめる",
                    false,
                    Self::tap(cx, true, |page, _, cx| {
                        page.editing = None;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "edit-save",
                    "保存",
                    true,
                    Self::tap(cx, ready, |page, _, cx| page.save_edit(cx)),
                ))
                .into_any_element();
        }
        if let Some(plan) = &self.plan {
            let mut text = format!("{} 語を取り込みます", plan.words.len());
            for (n, what) in [
                (plan.already, "登録済み"),
                (plan.skipped, "読めない行"),
                (plan.pos_defaulted, "品詞を名詞にする語"),
            ] {
                if n > 0 {
                    text.push_str(&format!("・{what} {n}"));
                }
            }
            return bar
                .child(label(text))
                .child(controls::button(
                    "import-cancel",
                    "やめる",
                    false,
                    Self::tap(cx, true, |page, _, cx| {
                        page.plan = None;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "import-apply",
                    "取り込む",
                    true,
                    Self::tap(cx, ready && !plan.words.is_empty(), |page, _, cx| {
                        page.import(cx)
                    }),
                ))
                .into_any_element();
        }
        if self.confirm_remove {
            return bar
                .child(label(format!(
                    "選んだ {} 語を削除します。元に戻せません",
                    self.selected.len()
                )))
                .child(controls::button(
                    "remove-cancel",
                    "やめる",
                    false,
                    Self::tap(cx, true, |page, _, cx| {
                        page.confirm_remove = false;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "remove-confirm",
                    "削除する",
                    true,
                    Self::tap(cx, ready, |page, _, cx| page.remove_selected(cx)),
                ))
                .into_any_element();
        }
        let status = if self.selected.is_empty() {
            format!("{} 語", self.words.len())
        } else {
            format!("{} 語(選択 {})", self.words.len(), self.selected.len())
        };
        bar.child(label(status))
            .child(controls::button(
                "words-reload",
                "読み直す",
                false,
                Self::tap(cx, !self.busy, |page, _, cx| {
                    page.message = None;
                    page.reload(cx);
                }),
            ))
            .child(controls::button(
                "words-add",
                "追加…",
                false,
                Self::tap(cx, ready, |_, _, _| open_register_window()),
            ))
            .child(controls::button(
                "words-import",
                "取り込み…",
                false,
                Self::tap(cx, ready, |page, _, cx| page.choose_file(cx)),
            ))
            .child(controls::button(
                "words-edit",
                "表記を直す",
                false,
                Self::tap(cx, ready && self.selected.len() == 1, |page, window, cx| {
                    page.start_edit(window, cx)
                }),
            ))
            .child(controls::button(
                "words-remove",
                "削除",
                false,
                Self::tap(cx, ready && !self.selected.is_empty(), |page, _, cx| {
                    page.confirm_remove = true;
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn columns(reading: String, surface: String, pos: String) -> Div {
        let cell = |text: String| {
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(text)
        };
        h_flex()
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(12.))
            .gap(px(12.))
            .text_size(px(13.))
            .child(cell(reading).flex_1())
            .child(cell(surface).flex_1())
            .child(cell(pos).w(px(90.)).flex_none())
    }
}

#[cfg(windows)]
pub type Client = kinamoci_ipc::client::ControlClient<kinamoci_ipc::pipe_stream::PipeStream>;
#[cfg(not(windows))]
pub type Client = kinamoci_ipc::client::ControlClient<std::io::Cursor<Vec<u8>>>;

fn read_plan(path: &Path, existing: &[UserWordInfo]) -> Result<Plan, &'static str> {
    const UNREADABLE: &str = "このファイルは開けませんでした";
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(user_words::MAX_FILE_BYTES + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|_| UNREADABLE)?;
    if bytes.len() as u64 > user_words::MAX_FILE_BYTES {
        return Err("ファイルが大きすぎます");
    }
    user_words::plan_import(&bytes, existing)
}

/// 単語の登録の窓(`--register-word`)を開く。
fn open_register_window() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .arg("--register-word")
            .spawn();
    }
}

impl Render for UserWordsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = match self.unavailable {
            Some(reason) => Some(reason),
            None if self.busy && self.words.is_empty() => Some("読み込み中…"),
            None if self.words.is_empty() => Some("登録した語はありません"),
            None => None,
        };
        let list = uniform_list(
            "user-words",
            self.words.len(),
            cx.processor(|page, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| page.words.get(i).map(|w| (i, w)))
                    .map(|(i, word)| {
                        let selected = page.selected.contains(&key_of(word));
                        Self::columns(word.reading.clone(), word.surface.clone(), word.pos.clone())
                            .id(i)
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(selected, |row| row.bg(theme::field_hover()))
                            .when(!selected, |row| row.hover(|s| s.bg(theme::hover())))
                            .on_click(cx.listener(move |page, _, _, cx| page.toggle(i, cx)))
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();

        v_flex()
            .size_full()
            .gap(px(8.))
            // 表記を直しているときの Enter・Esc。変換の途中は、IME のものなので、何もしない
            .capture_key_down(cx.listener(|page, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if page.editing.is_none() || (key != "enter" && key != "escape") {
                    return;
                }
                let input = page.surface.read(cx);
                if input.is_composing() {
                    return;
                }
                if key == "escape" {
                    page.editing = None;
                    cx.notify();
                } else if input.focus_handle(cx).is_focused(window) {
                    page.save_edit(cx);
                }
            }))
            .child(self.toolbar(cx))
            .child(
                Self::columns("読み".into(), "表記".into(), "品詞".into())
                    .flex_none()
                    .text_color(theme::text_sub())
                    .border_b_1()
                    .border_color(theme::border()),
            )
            .map(|page| match empty {
                Some(text) => page.child(
                    div()
                        .flex_1()
                        .px(px(12.))
                        .text_size(px(13.))
                        .text_color(theme::text_sub())
                        .child(text),
                ),
                None => page.child(list),
            })
            .child(div().flex_none().h(px(18.)).text_size(px(12.)).map(
                |line| match &self.message {
                    Some(Ok(text)) => line.child(text.clone()),
                    Some(Err(text)) => line.text_color(theme::bad()).child(text.clone()),
                    None => line,
                },
            ))
    }
}

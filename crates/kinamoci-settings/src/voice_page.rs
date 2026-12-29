//! 「音声入力」のページ(実験的)。オン・オフ、モデルのダウンロードと削除、キー、省く機能、マイク。
//! 決まりは docs/dev/voice-input.md。
//!
//! - モデルがないままオンにすると、ダウンロードして確かめ、**置き終わってから**、設定をオンにする
//! - マイクを開くのは、「確かめる」を押したときだけ。ページを離れるか、1 分たつと止める
//! - 設定ファイルに書くのは `worker.rs`(`Command::SaveVoice`)

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use kinamoci_ipc::settings::{self, Voice, VoiceKey};
use kinamoci_update::{Model, model};

use crate::controls::{self, Click};
use crate::download::{self, State, Step};
use crate::theme;
use crate::voice::{self, Meter, Mic, Problem, Sound};
use crate::voice_key::{self, Pressed};
use crate::window::{group, note, row};
use crate::worker::Command;

/// 音の大きさを見せる時間の上限(0.1 秒ごとの回数)。止め忘れても、マイクを開いたままにしない
const METER_LIMIT: u32 = 600;
const METER_WIDTH: f32 = 180.;
const NAME: &str = "音声入力";

/// 押しても、設定画面には届かないキー(変換・無変換)と、もとからあるキー。ボタンで選ぶ。
const KEYS: [(&str, &str, VoiceKey); 3] = [
    ("voice-key-henkan", "Ctrl+変換", VoiceKey::CtrlHenkan),
    ("voice-key-muhenkan", "Ctrl+無変換", VoiceKey::CtrlMuhenkan),
    ("voice-key-space", "Ctrl+Space", VoiceKey::CtrlSpace),
];

/// 決まったことを出しておく時間
const CHOSEN_SHOWN: Duration = Duration::from_secs(3);

/// 始めるキーを、押して決めているところ。
#[derive(Default)]
struct Choosing {
    /// いま押している修飾キー
    held: Vec<&'static str>,
    /// 使えなかったキーと、そのわけ。次に押し始めるまで出す
    refused: Option<(Vec<String>, &'static str)>,
}

/// 音の大きさを見せているところ。
struct Listening {
    _meter: Meter,
    level: f32,
    count: u32,
}

pub struct VoicePage {
    voice: Voice,
    /// 音声入力のプログラムが、この版に入っているか
    available: bool,
    model: Model,
    /// モデルの置き場所(サーバーが読む場所と同じ)
    dir: Option<PathBuf>,
    state: State,
    confirm_remove: bool,
    /// モデルのことで、うまくいかなかったわけ
    error: Option<String>,
    mics: Vec<Mic>,
    mics_loaded: bool,
    listening: Option<Listening>,
    /// 何番目の測り始めか(止めたあとに届いた、前の知らせを捨てるため)
    meter_number: u64,
    mic_problem: Option<Problem>,
    /// 始めるキーを、押して決めているところ
    choosing: Option<Choosing>,
    /// 決まったばかりか(「決めました」を出す)
    key_chosen: bool,
    /// 何回目に決めたか(前に決めたときの時間切れで、新しい知らせを消さないため)
    chosen_number: u64,
    /// 決めている間、キーを受け取る
    focus: FocusHandle,
    /// このページを開いているか
    shown: bool,
    commands: Sender<Command>,
}

impl VoicePage {
    pub fn new(
        voice: Voice,
        commands: Sender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // マイクをつないだり、Windows の設定を変えたりして戻ったときに、見直す
        cx.observe_window_activation(window, |page, window, cx| {
            if window.is_window_active() && page.shown {
                page.refresh(cx);
            }
            // 窓が手前でない間に離したキーは、知らせが来ない
            if let Some(choosing) = &mut page.choosing {
                choosing.held.clear();
                cx.notify();
            }
        })
        .detach();
        let mut page = Self {
            voice,
            available: voice::program().is_some(),
            model: Model::voice(),
            dir: settings::voice_model_dir(),
            state: State::Missing(0),
            confirm_remove: false,
            error: None,
            mics: Vec::new(),
            mics_loaded: false,
            listening: None,
            meter_number: 0,
            mic_problem: None,
            choosing: None,
            key_chosen: false,
            chosen_number: 0,
            focus: cx.focus_handle(),
            shown: false,
            commands,
        };
        page.look_at_model();
        page
    }

    /// ページを開いた。
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.shown = true;
        self.refresh(cx);
    }

    /// ほかのページに移った。マイクを止める(ダウンロードは続ける)。
    pub fn leave(&mut self) {
        self.shown = false;
        self.confirm_remove = false;
        self.choosing = None;
        self.key_chosen = false;
        self.listening = None;
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.look_at_model();
        cx.notify();
        if !self.available {
            return;
        }
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(voice::list_mics());
        });
        cx.spawn(async move |page, cx| {
            let Ok(result) = result.await else {
                return;
            };
            let _ = page.update(cx, |page, cx| {
                match result {
                    Ok(mics) => {
                        page.mics = mics;
                        page.mics_loaded = true;
                    }
                    Err(problem) => page.mic_problem = Some(problem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn look_at_model(&mut self) {
        if self.state.busy() {
            return;
        }
        self.state = State::look(&self.model, self.dir.as_deref());
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let _ = self.commands.send(Command::SaveVoice(self.voice.clone()));
        cx.notify();
    }

    /// オン・オフのスイッチ。モデルがなければ、オンにする前にダウンロードする。
    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        match &self.state {
            State::Downloading { cancel, .. } => cancel.store(true, Ordering::Relaxed),
            State::Removing => {}
            State::Missing(_) if !self.voice.enabled => self.download(cx),
            State::Missing(_) | State::Installed => {
                self.voice.enabled = !self.voice.enabled;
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
        cx.spawn(async move |page, cx| {
            while let Some(step) = incoming.next().await {
                let updated = page.update(cx, |page, cx| {
                    page.receive(step, cx);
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
                self.state = State::Missing(0);
                self.look_at_model();
                match result {
                    // 置いてから、オンにして保存する。サーバーは、読み直すだけで使い始められる
                    Ok(()) => {
                        self.voice.enabled = true;
                        self.save(cx);
                    }
                    Err(e) => self.error = download::failure(NAME, &e),
                }
            }
        }
    }

    /// モデル(途中まで取ったものも)を消す。音声入力もオフにする。
    fn remove(&mut self, cx: &mut Context<Self>) {
        self.confirm_remove = false;
        self.error = None;
        let Some(dir) = self.dir.clone().filter(|_| !self.state.busy()) else {
            return;
        };
        if self.voice.enabled {
            self.voice.enabled = false;
            self.save(cx);
        }
        self.state = State::Removing;
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(model::remove(&dir));
        });
        cx.spawn(async move |page, cx| {
            let Ok(result) = result.await else {
                return;
            };
            let _ = page.update(cx, |page, cx| {
                page.state = State::Missing(0);
                page.look_at_model();
                page.error = result
                    .err()
                    .as_ref()
                    .and_then(|e| download::failure(NAME, e));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_mic(&mut self, mic: Option<String>, cx: &mut Context<Self>) {
        if self.voice.mic == mic {
            return;
        }
        self.voice.mic = mic;
        self.mic_problem = None;
        self.save(cx);
        if self.listening.is_some() {
            self.listen(cx);
        }
    }

    /// マイクを開いて、音の大きさを見せる。
    fn listen(&mut self, cx: &mut Context<Self>) {
        self.listening = None; // 前のマイクを、先に止める
        self.mic_problem = None;
        self.meter_number += 1;
        let number = self.meter_number;
        let (sounds, mut incoming) = futures::channel::mpsc::unbounded::<Sound>();
        let meter = Meter::start(self.voice.mic.as_deref(), move |sound| {
            let _ = sounds.unbounded_send(sound);
        });
        match meter {
            Ok(meter) => {
                self.listening = Some(Listening {
                    _meter: meter,
                    level: 0.,
                    count: 0,
                });
            }
            Err(problem) => self.mic_problem = Some(problem),
        }
        cx.spawn(async move |page, cx| {
            while let Some(sound) = incoming.next().await {
                let updated = page.update(cx, |page, cx| {
                    page.hear(number, sound);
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

    fn hear(&mut self, number: u64, sound: Sound) {
        let Some(listening) = self
            .listening
            .as_mut()
            .filter(|_| number == self.meter_number)
        else {
            return;
        };
        match sound {
            Ok(level) => {
                listening.level = level;
                listening.count += 1;
                if listening.count >= METER_LIMIT {
                    self.listening = None;
                }
            }
            Err(problem) => {
                self.listening = None;
                self.mic_problem = Some(problem);
            }
        }
    }

    fn tap(
        cx: &mut Context<Self>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        enabled.then(|| -> Click { Box::new(cx.listener(move |page, _, _, cx| f(page, cx))) })
    }

    fn main_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let usable = self.available && !matches!(self.state, State::Removing);
        let on = self.voice.enabled || matches!(self.state, State::Downloading { .. });
        let mut rows = vec![
            group("音声入力(実験的)"),
            row(
                "音声入力を使う",
                "話した言葉を、文字にして入れる。声も文字も、この PC の外に出ません",
                controls::switch(
                    "voice-enabled",
                    on,
                    Self::tap(cx, usable, |page, cx| page.toggle(cx)),
                ),
            ),
            row(
                "音声認識のモデル",
                if self.confirm_remove {
                    "音声入力をオフにして、モデルを消します。使うときは、またダウンロードします"
                        .into()
                } else {
                    download::model_text(NAME, &self.state, self.model.size(), self.voice.enabled)
                },
                self.model_buttons(cx),
            ),
        ];
        if matches!(self.state, State::Downloading { .. }) {
            rows.push(line(
                "ほかのページを開いても続きます。設定画面を閉じると止まり、次は続きから始めます",
                theme::text_sub(),
            ));
        }
        if let Some(error) = &self.error {
            rows.push(line(error.clone(), theme::bad()));
        }
        rows
    }

    fn model_buttons(&self, cx: &mut Context<Self>) -> Div {
        let buttons = h_flex().flex_none().gap(px(8.));
        if self.confirm_remove {
            return buttons
                .child(controls::button(
                    "voice-model-keep",
                    "やめる",
                    false,
                    Self::tap(cx, true, |page, cx| {
                        page.confirm_remove = false;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "voice-model-remove",
                    "消す",
                    true,
                    Self::tap(cx, true, |page, cx| page.remove(cx)),
                ));
        }
        match &self.state {
            State::Downloading { .. } => buttons.child(controls::button(
                "voice-model-cancel",
                "やめる",
                false,
                Self::tap(cx, true, |page, cx| page.toggle(cx)),
            )),
            State::Removing => buttons,
            State::Installed | State::Missing(_) => {
                let missing = matches!(self.state, State::Missing(_));
                let something = !matches!(self.state, State::Missing(0));
                buttons
                    .children(something.then(|| {
                        controls::button(
                            "voice-model-ask",
                            "消す…",
                            false,
                            Self::tap(cx, true, |page, cx| {
                                page.confirm_remove = true;
                                cx.notify();
                            }),
                        )
                    }))
                    // 設定はオンなのに、モデルがない(消えた、新しい版になった)とき
                    .children((missing && self.voice.enabled).then(|| {
                        controls::button(
                            "voice-model-get",
                            "ダウンロード",
                            true,
                            Self::tap(cx, self.available, |page, cx| page.download(cx)),
                        )
                    }))
            }
        }
    }

    /// 始めるキーを決めて、保存する。決まったことを、しばらく出す。
    fn set_key(&mut self, key: VoiceKey, cx: &mut Context<Self>) {
        self.choosing = None;
        self.voice.key = key;
        self.key_chosen = true;
        self.chosen_number += 1;
        let number = self.chosen_number;
        cx.spawn(async move |page, cx| {
            cx.background_executor().timer(CHOSEN_SHOWN).await;
            let _ = page.update(cx, |page, cx| {
                if page.chosen_number == number {
                    page.key_chosen = false;
                    cx.notify();
                }
            });
        })
        .detach();
        self.save(cx);
    }

    /// キーを決めている間に、押している修飾キーが変わった。
    fn modifiers_changed(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        let Some(choosing) = &mut self.choosing else {
            return;
        };
        let m = event.modifiers;
        let held = voice_key::held(m.control, m.alt, m.shift, m.platform);
        // 押し始めたら、前のわけを消す(離している間は、読めるように残す)
        if held.len() > choosing.held.len() {
            choosing.refused = None;
        }
        choosing.held = held;
        cx.notify();
    }

    /// キーを決めている間に、押されたキー。Esc は、やめる。
    fn key_pressed(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(choosing) = &mut self.choosing else {
            return;
        };
        cx.stop_propagation();
        let m = event.keystroke.modifiers;
        let digit = voice_key::held_digit().map(String::from);
        let pressed = Pressed {
            key: digit.as_deref().unwrap_or(&event.keystroke.key),
            ctrl: m.control,
            alt: m.alt,
            // Shift と数字では、GPUI が Shift を記号に含めて、外してしまう
            shift: m.shift
                || digit
                    .as_deref()
                    .is_some_and(|digit| digit != event.keystroke.key),
            win: m.platform,
            types_text: m.control && m.alt && event.keystroke.key_char.is_some(),
        };
        if pressed.key == "escape" && !pressed.ctrl && !pressed.alt && !pressed.shift {
            self.choosing = None;
        } else {
            match voice_key::choose(pressed) {
                Ok(key) => return self.set_key(key, cx),
                Err(why) => choosing.refused = Some((voice_key::names(pressed), why)),
            }
        }
        cx.notify();
    }

    /// 「変更」を押したあとの枠。押しているキーを、その場で出す。
    fn choosing_box(&self, choosing: &Choosing, cx: &mut Context<Self>) -> AnyElement {
        let refused = choosing.refused.as_ref();
        let pressed: AnyElement = if let Some((names, _)) = refused {
            keycaps(names, false)
        } else if choosing.held.is_empty() {
            div()
                .text_size(px(16.))
                .text_color(theme::text_sub())
                .child("キーを待っています…")
                .into_any_element()
        } else {
            keycaps(&choosing.held, true)
        };
        let help = match refused {
            Some((_, why)) => note(*why, theme::bad()),
            None => note(
                "Ctrl+Shift か Ctrl+Alt と、文字・数字・F1〜F12 を一緒に押す",
                theme::text_sub(),
            ),
        };
        let current = match self.voice.key {
            VoiceKey::None => "キーはなしのまま".to_owned(),
            key => format!("{key} のまま"),
        };
        v_flex()
            .w_full()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(8.))
            .border_2()
            .border_color(theme::accent())
            .bg(theme::field())
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("使いたいキーを押してください"),
            )
            .child(
                h_flex()
                    .w_full()
                    .h(px(36.))
                    .justify_center()
                    .items_center()
                    .child(pressed),
            )
            .child(help)
            .child(note("次のキーは、ここから選べます", theme::text_sub()))
            .child(h_flex().gap(px(8.)).children(KEYS.map(|(id, label, key)| {
                controls::button(
                    id,
                    label,
                    false,
                    Self::tap(cx, true, move |page, cx| page.set_key(key, cx)),
                )
            })))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(note(
                        format!("Esc で取り消し(今の {current})"),
                        theme::text_sub(),
                    ))
                    .child(controls::button(
                        "voice-key-cancel",
                        "やめる",
                        false,
                        Self::tap(cx, true, |page, cx| {
                            page.choosing = None;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    fn key_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(choosing) = &self.choosing {
            return vec![self.choosing_box(choosing, cx)];
        }
        let change: Click = Box::new(cx.listener(|page, _, window, cx| {
            page.choosing = Some(Choosing::default());
            page.key_chosen = false;
            page.focus.focus(window, cx);
            cx.notify();
        }));
        let current = self.voice.key;
        let default = VoiceKey::default();
        let name = current.to_string();
        let names: Vec<&str> = name.split('+').collect();
        let buttons = h_flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .child(if current == VoiceKey::None {
                div().text_size(px(13.)).child(name).into_any_element()
            } else {
                keycaps(&names, false)
            })
            .child(controls::button(
                "voice-key-change",
                "変更",
                false,
                Some(change),
            ))
            .children((current != VoiceKey::None).then(|| {
                controls::button(
                    "voice-key-none",
                    "なしにする",
                    false,
                    Self::tap(cx, true, |page, cx| page.set_key(VoiceKey::None, cx)),
                )
            }))
            .children((current != default).then(|| {
                controls::button(
                    "voice-key-default",
                    "既定に戻す",
                    false,
                    Self::tap(cx, true, move |page, cx| page.set_key(default, cx)),
                )
            }));
        let mut rows = vec![row(
            "始めるキー",
            "もう一度押すと終わる。Enter で確定、Esc で取り消し",
            buttons,
        )];
        if self.key_chosen {
            let text = match current {
                VoiceKey::None => "✓ 始めるキーをなしにしました".to_owned(),
                key => format!("✓ {key} に決めました"),
            };
            rows.push(line(text, theme::ok()));
        }
        if let Some(clash) = voice_key::clash(current) {
            rows.push(line(
                format!("{clash}と同じキーです。文字を打つ所では、音声入力が先になります。"),
                theme::text_sub(),
            ));
        }
        rows
    }

    fn way_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![group("話し方")];
        rows.extend(self.key_rows(cx));
        rows.extend([
            line(
                "タスクバーの「あ」「A」の右クリックからも始められます。",
                theme::text_sub(),
            ),
            row(
                "「えー」や言い直しを省く",
                "話し言葉の、間をつなぐ言葉や言い直しを、文字にしない",
                controls::switch(
                    "voice-clean",
                    self.voice.clean,
                    Self::tap(cx, true, |page, cx| {
                        page.voice.clean = !page.voice.clean;
                        page.save(cx);
                    }),
                ),
            ),
        ]);
        rows
    }

    fn mic_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![group("マイク")];
        let choices = mic_choices(&self.mics, self.mics_loaded, self.voice.mic.as_deref());
        for (i, (id, label)) in choices.into_iter().enumerate() {
            let chosen = id == self.voice.mic;
            rows.push(
                div()
                    .px(px(10.))
                    .child(controls::radio(
                        ("voice-mic", i),
                        label,
                        chosen,
                        Self::tap(cx, true, move |page, cx| page.choose_mic(id.clone(), cx)),
                    ))
                    .into_any_element(),
            );
        }
        let level = self.listening.as_ref().map(|l| l.level);
        rows.push(row(
            "音の大きさ",
            "「確かめる」を押すと、1 分まで、マイクを使います。音は残しません",
            h_flex()
                .flex_none()
                .gap(px(10.))
                .children(level.map(meter_bar))
                .child(controls::button(
                    "voice-meter",
                    if level.is_some() {
                        "止める"
                    } else {
                        "確かめる"
                    },
                    false,
                    Self::tap(cx, self.available, |page, cx| {
                        if page.listening.take().is_none() {
                            page.listen(cx);
                        }
                        cx.notify();
                    }),
                )),
        ));
        if let Some(problem) = &self.mic_problem {
            rows.push(line(problem.message.clone(), theme::bad()));
            if problem.in_windows_settings {
                rows.push(
                    h_flex()
                        .px(px(10.))
                        .child(controls::button(
                            "voice-mic-settings",
                            "Windows の設定を開く",
                            false,
                            Self::tap(cx, true, |_, _| voice::open_mic_settings()),
                        ))
                        .into_any_element(),
                );
            }
        }
        rows
    }
}

impl Render for VoicePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = Vec::new();
        if !self.available {
            rows.push(controls::notice(
                "音声入力のプログラムが、この版に入っていないので、使えません。",
            ));
        }
        rows.extend(self.main_rows(cx));
        rows.extend(self.way_rows(cx));
        rows.extend(self.mic_rows(cx));
        v_flex()
            .w_full()
            .gap(px(4.))
            .track_focus(&self.focus)
            .on_modifiers_changed(
                cx.listener(|page, event, _, cx| page.modifiers_changed(event, cx)),
            )
            .capture_key_down(cx.listener(|page, event, _, cx| page.key_pressed(event, cx)))
            .children(rows)
    }
}

/// 行の下に出す文(長ければ折り返す)。
fn line(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .px(px(10.))
        .child(note(text, color))
        .into_any_element()
}

/// キーの名前を、キーの形の枠で並べる。`more` なら、続きを待っている「…」を付ける。
fn keycaps(names: &[impl AsRef<str>], more: bool) -> AnyElement {
    let mut caps = h_flex().flex_none().items_center().gap(px(5.));
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            caps = caps.child(note("+", theme::text_sub()));
        }
        caps = caps.child(
            div()
                .px(px(7.))
                .py(px(2.))
                .rounded(px(5.))
                .border_1()
                .border_color(theme::control_border())
                .bg(theme::control_face())
                .text_size(px(13.))
                .child(name.as_ref().to_owned()),
        );
    }
    if more {
        caps = caps.child(note("+ …", theme::text_sub()));
    }
    caps.into_any_element()
}

fn meter_bar(level: f32) -> Div {
    div()
        .flex_none()
        .w(px(METER_WIDTH))
        .h(px(6.))
        .rounded(px(3.))
        .bg(theme::control_off())
        .child(
            div()
                .w(px(METER_WIDTH * level))
                .h_full()
                .rounded(px(3.))
                .bg(theme::accent()),
        )
}

/// マイクの選択肢(id と名前)。選んであるマイクが一覧になければ、それも出す。
fn mic_choices(mics: &[Mic], loaded: bool, chosen: Option<&str>) -> Vec<(Option<String>, String)> {
    let mut choices = vec![(None, "Windows の既定のマイク".to_owned())];
    choices.extend(mics.iter().map(|m| (Some(m.id.clone()), m.name.clone())));
    if let Some(id) = chosen.filter(|id| mics.iter().all(|m| m.id != *id)) {
        let label = if loaded {
            "選んであるマイク(つながっていません)"
        } else {
            "選んであるマイク"
        };
        choices.push((Some(id.into()), label.into()));
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::mic_choices;
    use crate::voice::Mic;

    #[test]
    fn 選んであるマイクは_外れていても出す() {
        let mics = [Mic {
            id: "a".into(),
            name: "マイク A".into(),
        }];
        assert_eq!(mic_choices(&mics, true, None).len(), 2);
        assert_eq!(mic_choices(&mics, true, Some("a")).len(), 2);
        let lost = mic_choices(&mics, true, Some("b"));
        assert_eq!(lost.len(), 3);
        assert_eq!(lost[2].0.as_deref(), Some("b"));
        assert!(lost[2].1.contains("つながっていません"));
        // 一覧を読み終わる前は、外れているとは言わない
        assert!(
            !mic_choices(&[], false, Some("b"))[1]
                .1
                .contains("つながって")
        );
    }
}

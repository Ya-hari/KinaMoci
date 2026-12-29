//! ユーザー辞書の「単語を登録する」窓(`--register-word <読み>`)。設定の画面は出さない、小さな窓。

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kinamoci_ipc::settings::{self, Theme};

use crate::add_word::{self, PARTS, Request, Word};
use crate::{theme, window::connect};

/// 登録できたあと、一言を読めるだけ待って、窓を閉じる。
const CLOSE_AFTER: Duration = Duration::from_millis(900);

/// 窓を出して、閉じられるまで動かす。
pub fn run(request: Request) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            let options = theme::window_options(
                "単語を登録",
                size(px(440.), px(360.)),
                size(px(380.), px(340.)),
                cx,
            );
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| AddWordView::new(&request, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

struct AddWordView {
    reading: Entity<InputState>,
    surface: Entity<InputState>,
    part: usize,
    /// 画面の下に出す一言(登録の結果。`Err` は、登録できなかった理由)
    message: Option<Result<&'static str, &'static str>>,
    /// 登録を送っている、または登録できて閉じるのを待っている(二重に送らない)
    busy: bool,
}

impl AddWordView {
    fn new(request: &Request, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 配色は、設定のとおり(読めなければ、ライト)
        let loaded = settings::default_path().map(|path| settings::load(&path).settings);
        let appearance = loaded.map(|s| s.appearance).unwrap_or_default();
        let dark = match appearance.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        theme::set(dark, &appearance.accent, cx);

        let reading = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("例: きなこ")
                .default_value(request.reading.clone())
        });
        let surface = cx.new(|cx| InputState::new(window, cx).placeholder("例: 黄粉"));
        // 読みが入っているときは、表記から。なければ、読みから打ち始める
        let first = if request.reading.is_empty() {
            &reading
        } else {
            &surface
        };
        first.update(cx, |state, cx| state.focus(window, cx));

        Self {
            reading,
            surface,
            part: 0,
            message: None,
            busy: false,
        }
    }

    /// どちらかの入力欄が、変換の途中(下線つきの文字がある)か。
    fn composing(&self, cx: &App) -> bool {
        self.reading.read(cx).is_composing() || self.surface.read(cx).is_composing()
    }

    /// どちらかの入力欄に、キーボードの焦点があるか(ボタンに焦点があるときの Enter は、ボタンのもの)。
    fn input_focused(&self, window: &Window, cx: &App) -> bool {
        [&self.reading, &self.surface]
            .iter()
            .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    fn register(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let reading = self.reading.read(cx).value();
        let surface = self.surface.read(cx).value();
        match add_word::check(&reading, &surface, self.part) {
            Ok(word) => self.send(word, window, cx),
            Err(reason) => self.message = Some(Err(reason)),
        }
        cx.notify();
    }

    /// サーバーへ送る。パイプの呼び出しは、画面のスレッドではしない(`docs/dev/ipc.md`)。
    fn send(&mut self, word: Word, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.message = None;
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let result = match connect() {
                Ok(mut client) => add_word::submit(&mut client, &word),
                Err(_) => Err(add_word::NOT_RUNNING),
            };
            let _ = done.send(result);
        });
        cx.spawn_in(window, async move |view, cx| {
            let Ok(result) = result.await else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                view.message = Some(result);
                view.busy = result.is_ok();
                cx.notify();
            });
            if result.is_ok() {
                cx.background_executor().timer(CLOSE_AFTER).await;
                let _ = view.update_in(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    fn labelled(label: &'static str, input: &Entity<InputState>) -> impl IntoElement {
        v_flex()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_sub())
                    .child(label),
            )
            .child(Input::new(input))
    }
}

impl Render for AddWordView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chips = PARTS.iter().enumerate().map(|(i, name)| {
            let selected = i == self.part;
            div()
                .id(("part", i))
                .h(px(26.))
                .px(px(10.))
                .rounded(px(13.))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(px(12.))
                .border_1()
                .border_color(if selected {
                    theme::accent()
                } else {
                    theme::border()
                })
                .when(selected, |chip| {
                    chip.bg(theme::accent()).text_color(theme::on_accent())
                })
                .child(*name)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.part = i;
                    cx.notify();
                }))
        });
        v_flex()
            .size_full()
            .p(px(20.))
            .gap(px(14.))
            .bg(theme::main())
            .text_color(theme::text())
            // Enter・Esc は、変換の途中(入力欄が下線つきの文字を持っている間)は、IME のものなので、何もしない。
            // 入力欄の `PressEnter` は、変換の確定の Enter でも出うるので使わず、キーが来た時点の様子で決める
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if (key != "enter" && key != "escape") || view.composing(cx) {
                    return;
                }
                if key == "escape" {
                    window.remove_window();
                } else if view.input_focused(window, cx) {
                    view.register(window, cx);
                }
            }))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("単語を登録する"),
            )
            .child(Self::labelled("読み", &self.reading))
            .child(Self::labelled("表記", &self.surface))
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::text_sub())
                            .child("品詞"),
                    )
                    .child(h_flex().flex_wrap().gap(px(6.)).children(chips)),
            )
            .child(
                div()
                    .h(px(18.))
                    .text_size(px(12.))
                    .text_color(match self.message {
                        Some(Ok(_)) => theme::text(),
                        _ => theme::bad(),
                    })
                    .children(self.message.map(|m| m.unwrap_or_else(|reason| reason))),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("cancel")
                            .label("キャンセル")
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        Button::new("register")
                            .label("登録")
                            .primary()
                            .on_click(cx.listener(|view, _, window, cx| view.register(window, cx))),
                    ),
            )
    }
}

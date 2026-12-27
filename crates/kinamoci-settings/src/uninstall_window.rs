//! 解除の画面。上に今の段階、進み具合、下に記録の欄。中身は `uninstall::Screen`。
//!
//! 最初に「解除する・やめる」と「データも消す」を聞く。解除(スクリプト)は別のスレッドで動かし、
//! 「解除する」を押したら始める。画面を作れないときは、聞かずに解除する(学習の記録・打ち間違いの記録・ユーザー辞書は残す)。
//! 始めたあとで画面が落ちても、解除は最後まで行って、結果をメッセージで出す。

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedReceiver};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::theme;
use crate::trace;
use crate::uninstall::{self, Kind, Screen, UI_TIMEOUT};

enum Message {
    Line(String),
    Finished(String, Kind),
}

/// 画面とスレッドで共有する印。
#[derive(Default)]
struct Flags {
    /// 画面が、解除するかを聞くところまで出た
    asked: AtomicBool,
    /// 「解除する」が押されて、解除を始めた
    started: AtomicBool,
    /// 解除が終わった(画面を閉じてよい)
    finished: AtomicBool,
    /// 画面が結果を受け取った
    received: AtomicBool,
}

/// 解除のスレッド。返すのは、結果の文と種類。
type Worker = JoinHandle<(String, Kind)>;

/// 解除して、終了コードを返す。
pub fn run(root: PathBuf, english: bool) -> i32 {
    let flags = Arc::new(Flags::default());
    let worker: Rc<RefCell<Option<Worker>>> = Rc::default();
    // GPUI は、画面を作れないと panic することがある。そのときも、解除はする
    let shown = catch_unwind(AssertUnwindSafe(|| {
        show_window(&root, english, &flags, &worker)
    }));
    trace::log(format!(
        "window: the app loop ended (panicked={}) worker_started={}",
        shown.is_err(),
        worker.borrow().is_some()
    ));
    let worker = worker.borrow_mut().take();
    let (text, kind) = match worker {
        Some(worker) => match worker.join() {
            Ok(result) => result,
            Err(_) => return 1,
        },
        // 聞く画面が出たのに始めていない = やめた。何も変更しない
        None if flags.asked.load(Ordering::SeqCst) => return 0,
        // 画面が出せなかったので、聞かずに解除する(学習の記録・打ち間違いの記録・ユーザー辞書は残す)
        None => uninstall::uninstall(&root, english, false, |_| {}),
    };
    let received = flags.received.load(Ordering::SeqCst);
    trace::log(format!(
        "window: finishing received={received} kind={kind:?}"
    ));
    if !received {
        uninstall::show(&text, kind);
    }
    i32::from(kind == Kind::Failed)
}

fn show_window(
    root: &Path,
    english: bool,
    flags: &Arc<Flags>,
    worker: &Rc<RefCell<Option<Worker>>>,
) {
    let (root, flags, worker) = (root.to_owned(), Arc::clone(flags), Rc::clone(worker));
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            let options = theme::window_options(
                "KinaMoci",
                size(px(560.), px(400.)),
                size(px(420.), px(300.)),
                cx,
            );
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                // 解除を始めたら、終わるまで閉じられない
                let closable = Arc::clone(&flags);
                window.on_window_should_close(cx, move |_, _| {
                    let allowed = closable.finished.load(Ordering::SeqCst)
                        || !closable.started.load(Ordering::SeqCst);
                    trace::log(format!("ui: close requested allowed={allowed}"));
                    allowed
                });
                let (sender, receiver) = mpsc::unbounded();
                let pending = Pending {
                    root,
                    sender,
                    worker,
                };
                cx.new(|cx| UninstallView::new(english, flags, pending, receiver, cx))
            });
            cx.spawn(async move |cx| {
                if opened.await.is_err() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}

fn start(
    root: PathBuf,
    english: bool,
    remove_data: bool,
    flags: Arc<Flags>,
    sender: mpsc::UnboundedSender<Message>,
) -> Worker {
    std::thread::spawn(move || {
        let (text, kind) = uninstall::uninstall(&root, english, remove_data, |line| {
            let _ = sender.unbounded_send(Message::Line(line.to_owned()));
        });
        trace::log(format!("worker: the script ended kind={kind:?}"));
        flags.finished.store(true, Ordering::SeqCst);
        if sender
            .unbounded_send(Message::Finished(text.clone(), kind))
            .is_ok()
        {
            let deadline = Instant::now() + UI_TIMEOUT;
            while !flags.received.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(100));
            }
            trace::log(format!(
                "worker: waited for the screen received={}",
                flags.received.load(Ordering::SeqCst)
            ));
            if !flags.received.load(Ordering::SeqCst) {
                // 画面が固まっている。結果はメッセージで出して、終える(閉じられない画面を残さない)
                uninstall::show(&text, kind);
                std::process::exit(i32::from(kind == Kind::Failed));
            }
        }
        (text, kind)
    })
}

/// 「解除する」を押したときに、始めるのに要るもの。
struct Pending {
    root: PathBuf,
    sender: mpsc::UnboundedSender<Message>,
    worker: Rc<RefCell<Option<Worker>>>,
}

struct UninstallView {
    screen: Screen,
    flags: Arc<Flags>,
    /// 始める前だけ、ある
    pending: Option<Pending>,
    /// 学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・ダウンロードしたモデルも消す(既定はオフ)
    remove_data: bool,
    scroll: ScrollHandle,
}

impl UninstallView {
    fn new(
        english: bool,
        flags: Arc<Flags>,
        pending: Pending,
        mut messages: UnboundedReceiver<Message>,
        cx: &mut Context<Self>,
    ) -> Self {
        if trace::enabled() {
            // 画面のスレッドが動いているかを、1 秒ごとに記録する(止まったら、記録も止まる)
            cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    trace::log("ui: tick");
                }
            })
            .detach();
        }
        let received = Arc::clone(&flags);
        cx.spawn(async move |this, cx| {
            while let Some(message) = messages.next().await {
                let updated = this.update(cx, |view, cx| {
                    match message {
                        Message::Line(line) => {
                            trace::log("ui: got a line");
                            view.screen.apply(&line);
                        }
                        Message::Finished(text, kind) => {
                            trace::log("ui: got the result");
                            view.screen.finish(&text, kind);
                            received.received.store(true, Ordering::SeqCst);
                        }
                    }
                    // 新しい行が見えるように、いちばん下まで送る
                    view.scroll.scroll_to_bottom();
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            screen: Screen::new(english),
            flags,
            pending: Some(pending),
            remove_data: false,
            scroll: ScrollHandle::new(),
        }
    }
}

impl UninstallView {
    fn begin(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.flags.started.store(true, Ordering::SeqCst);
        *pending.worker.borrow_mut() = Some(start(
            pending.root,
            self.screen.english,
            self.remove_data,
            Arc::clone(&self.flags),
            pending.sender,
        ));
        cx.notify();
    }

    /// 始める前の画面。
    fn ask(&self, cx: &mut Context<Self>) -> Div {
        let text = |japanese: &'static str, english: &'static str| {
            if self.screen.english {
                english
            } else {
                japanese
            }
        };
        v_flex()
            .size_full()
            .p(px(16.))
            .gap(px(14.))
            .bg(theme::main())
            .text_color(theme::text())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text("KinaMoci を解除しますか?", "Uninstall KinaMoci?")),
            )
            .child(
                Checkbox::new("remove-data")
                    .label(text(
                        "データも消す",
                        "Also delete my data",
                    ))
                    .checked(self.remove_data)
                    .on_click(cx.listener(|view, checked: &bool, _, cx| {
                        view.remove_data = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(theme::text_sub())
                    .child(text(
                        "消すもの: 学習の記録、打ち間違いの記録、ユーザー辞書、取り込んだ辞書、ダウンロードしたモデル。元に戻せません。設定は残ります。",
                        "This deletes the learning data, typo log, user dictionary and downloaded models. They cannot be restored. Your settings are kept.",
                    )),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("cancel")
                            .label(text("やめる", "Cancel"))
                            .on_click(|_, _, cx| cx.quit()),
                    )
                    .child(
                        Button::new("uninstall")
                            .primary()
                            .label(text("解除する", "Uninstall"))
                            .on_click(cx.listener(|view, _, _, cx| view.begin(cx))),
                    ),
            )
    }
}

impl Render for UninstallView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending.is_some() {
            let screen = self.ask(cx);
            self.flags.asked.store(true, Ordering::SeqCst);
            return screen;
        }
        let close = if self.screen.english {
            "Close"
        } else {
            "閉じる"
        };
        v_flex()
            .size_full()
            .p(px(16.))
            .gap(px(10.))
            .bg(theme::main())
            .text_color(theme::text())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.screen.headline.clone()),
            )
            .child(Progress::new("progress").value(self.screen.progress * 100.))
            .child(
                div()
                    .id("log")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .border_1()
                    .border_color(theme::border())
                    .rounded(px(6.))
                    .bg(theme::control_face())
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .children(
                        self.screen
                            .lines
                            .iter()
                            .map(|line| div().child(line.clone())),
                    ),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("close")
                        .primary()
                        .label(close)
                        .disabled(!self.screen.finished)
                        .on_click(|_, _, cx| cx.quit()),
                ),
            )
    }
}

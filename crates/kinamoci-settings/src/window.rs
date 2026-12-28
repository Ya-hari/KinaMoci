//! 設定の画面。左にページの一覧、右にページ、下にステータスバー。
//!
//! 画面のスレッドでは、パイプは触らない(`worker.rs` のスレッドから、状態を受け取る)。

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kinamoci_ipc::settings::{self, InitialMode, Punctuation, Settings, SpaceWidth, Theme};
use serde_json::json;

use crate::controls::{self, Click};
use crate::imported_section::ImportedSection;
use crate::model::{self, AppearanceView};
use crate::open::{self, Page};
use crate::pack_section::PackSection;
use crate::theme;
use crate::update_page::UpdatePage;
use crate::user_words_page::UserWordsPage;
use crate::voice_page::VoicePage;
use crate::worker::{self, Command, Event, StatusView, Worker};
use crate::zenz_section::{self, ZenzSection};

/// サーバーにつなぐ(挨拶まで)。
#[cfg(windows)]
pub(crate) fn connect() -> Result<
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
pub(crate) fn connect() -> Result<
    kinamoci_ipc::client::ControlClient<std::io::Cursor<Vec<u8>>>,
    kinamoci_ipc::client::ClientError,
> {
    Err(kinamoci_ipc::client::ClientError::Io(std::io::Error::from(
        std::io::ErrorKind::Unsupported,
    )))
}

/// 画面を出して、閉じられるまで動かす。
pub fn run(page: Page) {
    let path = settings::default_path();
    let (commands, receiver) = mpsc::channel();
    let (events, incoming) = futures::channel::mpsc::unbounded();
    let thread = {
        let path = path.clone();
        std::thread::Builder::new()
            .name("kinamoci-control".into())
            .spawn(move || {
                Worker::new(path, connect).run(receiver, move |event| {
                    let _ = events.unbounded_send(event);
                });
            })
            .expect("スレッドを作れる")
    };

    let for_view = commands.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            let options = theme::window_options(
                "KinaMoci の設定",
                size(px(1152.), px(712.)),
                size(px(900.), px(600.)),
                cx,
            );
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| SettingsView::new(page, path, for_view, incoming, window, cx))
            })
            .detach_and_log_err(cx);
        });

    // 溜まっている保存を済ませさせて、ワーカーを止める
    let _ = commands.send(Command::Quit);
    let _ = thread.join();
}

struct SettingsView {
    page: Page,
    status: StatusView,
    /// 操作の結果(ステータスバーの右)
    note: String,
    note_failed: bool,
    settings_path: Option<PathBuf>,
    recovery: Option<PathBuf>,
    /// 使い方の「打って試す」欄
    trial: Entity<TextareaState>,
    commands: Sender<Command>,
    /// 今の設定(見た目は保存する。変換のオン・オフは、保存の対応ができるまで、この画面の中だけ)
    settings: Settings,
    /// 2 つのスライダーが、描かれた場所(押した位置を、スライダーの中の位置にするため)
    radius_bounds: Rc<Cell<Bounds<Pixels>>>,
    font_bounds: Rc<Cell<Bounds<Pixels>>>,
    review_delay_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// 学習を消すボタンを押して、確認を出しているか
    confirm_clear: bool,
    /// 打ち間違いの記録を消すボタンを押して、確認を出しているか
    confirm_clear_typo: bool,
    user_words: Entity<UserWordsPage>,
    update: Entity<UpdatePage>,
    voice: Entity<VoicePage>,
    /// 音声入力のプログラムが入っていない版では、一覧に「音声入力」を出さない
    voice_available: bool,
    /// zenz の補正の欄。補正のプログラムが入っていない版では、`None`
    zenz: Option<Entity<ZenzSection>>,
    /// 「辞書パック」のページの、パックを確かめる・入れる・消すところ
    packs: Entity<PackSection>,
    /// 「辞書パック」のページの、取り込んだ辞書の欄
    imported: Entity<ImportedSection>,
    /// 色の一式に反映した、(ダークか、アクセントの色)
    applied: Option<(bool, String)>,
}

impl SettingsView {
    fn new(
        page: Page,
        settings_path: Option<PathBuf>,
        commands: Sender<Command>,
        mut events: UnboundedReceiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let updated = this.update(cx, |view, cx| {
                    view.receive(event, cx);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let path_text = settings_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let mut status = StatusView::stopped(&path_text);
        if let Some(path) = &settings_path {
            status.warnings = worker::format_warnings(&settings::load(path).warnings);
        }
        let settings = settings_path
            .as_ref()
            .map(|path| settings::load(path).settings)
            .unwrap_or_default();
        // 「OS に合わせる」のとき、OS の配色が変わったら描き直す
        window
            .observe_window_appearance(|window, _| window.refresh())
            .detach();
        let user_words = cx.new(|cx| UserWordsPage::new(window, cx));
        if page == Page::UserWords {
            user_words.update(cx, |p, cx| p.reload(cx));
        }
        // 新しい版が見つかったら、左の一覧とホームも描き直す
        let update = cx.new(|cx| UpdatePage::new(commands.clone(), window, cx));
        cx.observe(&update, |_, _, cx| cx.notify()).detach();
        let voice = cx.new(|cx| {
            let mut voice = VoicePage::new(settings.voice.clone(), commands.clone(), window, cx);
            if page == Page::Voice {
                voice.open(cx);
            }
            voice
        });
        let zenz = zenz_section::available().then(|| {
            cx.new(|cx| ZenzSection::new(&settings.conversion, commands.clone(), window, cx))
        });
        // パックの行は、この画面が描く
        let packs = cx.new(|cx| PackSection::new(commands.clone(), window, cx));
        cx.observe(&packs, |_, _, cx| cx.notify()).detach();
        Self {
            page,
            zenz,
            packs,
            imported: cx.new(|_| ImportedSection::new()),
            user_words,
            update,
            voice,
            voice_available: crate::voice::program().is_some(),
            settings,
            radius_bounds: Rc::default(),
            font_bounds: Rc::default(),
            review_delay_bounds: Rc::default(),
            applied: None,
            confirm_clear: false,
            confirm_clear_typo: false,
            status,
            note: String::new(),
            note_failed: false,
            settings_path,
            recovery: open::recovery_script(),
            trial: cx.new(|cx| TextareaState::new(window, cx).rows(4)),
            commands,
        }
    }

    fn receive(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Status(status) => {
                if let Some(zenz) = &self.zenz {
                    zenz.update(cx, |z, cx| z.set_server(status.zenz, cx));
                }
                self.packs
                    .update(cx, |p, cx| p.set_server(&status.dictionaries, cx));
                self.imported
                    .update(cx, |s, cx| s.set_list(status.imported.clone(), cx));
                self.status = status;
            }
            Event::Saved(outcome) => {
                self.note = outcome.note;
                self.note_failed = outcome.failed;
                if let Some(warnings) = outcome.warnings {
                    self.status.warnings = warnings;
                }
            }
        }
    }

    /// 設定を保存する(書くのは、ワーカーのスレッド)。
    fn commit(&mut self, cx: &mut Context<Self>) {
        let _ = self.commands.send(Command::Save(self.settings.clone()));
        cx.notify();
    }

    /// 見た目の値を直して、保存する。
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut AppearanceView)) {
        let mut view = model::view_of(&self.settings);
        edit(&mut view);
        model::apply(&mut self.settings, &view);
        self.commit(cx);
    }

    /// 見た目を初期値に戻す。
    fn reset_appearance(&mut self, cx: &mut Context<Self>) {
        model::reset_appearance(&mut self.settings);
        self.commit(cx);
    }

    /// 押されたときに、画面の値を変える処理を作る。
    fn tap(
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        Some(Box::new(cx.listener(move |view, _, _, cx| f(view, cx))))
    }

    /// スライダーを動かしたときに、見た目の値を変える処理を作る。
    fn slide(
        cx: &mut Context<Self>,
        set: impl Fn(&mut AppearanceView, i32) + 'static,
    ) -> controls::Change {
        Box::new(cx.listener(move |view, value: &i32, _, cx| {
            let value = *value;
            // 同じ値のままなら、保存しない(動かし続ける間に、同じ値で何度も書かない)
            if set_would_change(&view.settings, &set, value) {
                view.change(cx, |a| set(a, value));
            }
        }))
    }

    /// 設定の配色(ライト・ダーク・OS に合わせる)から、今がダークかを決める。
    fn wants_dark(&self, window: &Window) -> bool {
        match self.settings.appearance.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let update_found = self.update.read(cx).announced().is_some();
        v_flex()
            .w(px(210.))
            .flex_none()
            .px(px(8.))
            .gap(px(1.))
            .child(
                h_flex()
                    .h(px(48.))
                    .px(px(12.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("KinaMoci"),
            )
            .children(
                Page::ALL
                    .into_iter()
                    .filter(|page| *page != Page::Voice || self.voice_available)
                    .map(|page| {
                        let selected = page == self.page;
                        h_flex()
                            .id(page.title())
                            .h(px(34.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(selected, |item| {
                                item.bg(theme::nav_selected())
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!selected, |item| item.hover(|s| s.bg(theme::hover())))
                            .child(page.title())
                            .when(page == Page::Update && update_found, |item| {
                                item.child(div().flex_1())
                                    .child(div().size(px(6.)).rounded(px(3.)).bg(theme::accent()))
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if view.page == Page::Voice && page != Page::Voice {
                                    view.voice.update(cx, |p, _| p.leave());
                                }
                                if let Some(zenz) = &view.zenz {
                                    zenz.update(cx, |z, _| z.leave());
                                }
                                view.packs.update(cx, |p, _| p.leave());
                                view.imported.update(cx, |s, _| s.leave());
                                view.page = page;
                                view.confirm_clear = false;
                                if page == Page::Voice {
                                    view.voice.update(cx, |p, cx| p.open(cx));
                                }
                                if page == Page::UserWords {
                                    view.user_words.update(cx, |p, cx| p.reload(cx));
                                }
                                cx.notify();
                            }))
                    }),
            )
    }

    fn home(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = &self.status;
        let running = s.engine_kind != 0;
        let mut rows = Vec::new();
        let found = self.update.read(cx).announced().map(ToString::to_string);
        if let Some(version) = found {
            rows.push(group("更新"));
            rows.push(row(
                format!("新しい版 {version} があります"),
                "",
                controls::button(
                    "home-update",
                    "見る",
                    false,
                    Self::tap(cx, |view, cx| {
                        view.page = Page::Update;
                        cx.notify();
                    }),
                ),
            ));
        }
        rows.push(group("エンジン"));
        rows.push(info("状態", s.engine_text.clone()));
        if running {
            rows.push(info("サーバーの版", s.server_version.clone()));
            rows.push(info("稼働時間", s.uptime.clone()));
        }
        rows.push(info("設定ファイル", s.settings_path.clone()));
        rows.push(row(
            "エンジンを再起動",
            "止めたあと、次のキー入力で起動し直す",
            controls::button(
                "restart",
                "再起動",
                false,
                running
                    .then(|| {
                        Self::tap(cx, |view, _| {
                            let _ = view.commands.send(Command::Restart);
                        })
                    })
                    .flatten(),
            ),
        ));
        rows.push(group("辞書パック"));
        let mut used = s.dictionaries.iter().filter(|d| d.enabled).peekable();
        if used.peek().is_none() {
            let reason = if running {
                "ありません"
            } else {
                "サーバーが停止中のため、取得できません"
            };
            rows.push(info_colored("読み込み中の辞書", reason, theme::text_sub()));
        }
        for d in used {
            rows.push(info(d.id.clone(), d.name.clone()));
        }
        rows.push(group("学習"));
        rows.push(info("学習した語", s.learned_words.clone()));
        if !s.warnings.is_empty() {
            rows.push(group("設定ファイルの警告"));
            for warning in &s.warnings {
                rows.push(info_colored("", warning.clone(), theme::caution()));
            }
        }
        rows
    }

    fn appearance(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let v = model::view_of(&self.settings);
        let theme_radio = |cx: &mut Context<Self>, id: &'static str, label, value: i32| {
            controls::radio(
                id,
                label,
                v.theme == value,
                Self::tap(cx, move |view, cx| view.change(cx, |a| a.theme = value)),
            )
        };
        let dots = model::ACCENTS.iter().enumerate().map(|(i, hex)| {
            let (r, g, b) = model::parse_hex(hex).unwrap_or((0x8A, 0x3B, 0x3B));
            let color: Hsla = rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into();
            let index = i as i32;
            controls::color_dot(
                ("accent", i),
                color,
                v.accent_index == index,
                Self::tap(cx, move |view, cx| {
                    view.change(cx, |a| a.accent_index = index)
                }),
            )
        });
        let dots: Vec<AnyElement> = dots.collect();
        vec![
            group("テーマ"),
            row(
                "配色",
                "",
                h_flex()
                    .gap(px(18.))
                    .child(theme_radio(cx, "theme-light", "ライト", 0))
                    .child(theme_radio(cx, "theme-dark", "ダーク", 1))
                    .child(theme_radio(cx, "theme-system", "OSに合わせる", 2)),
            ),
            row("アクセントの色", "", h_flex().gap(px(8.)).children(dots)),
            group("候補ウィンドウ"),
            row(
                "角の丸さ",
                "候補ウィンドウの角の丸み",
                h_flex()
                    .gap(px(10.))
                    .child(controls::value_text(format!("{} px", v.corner_radius)))
                    .child(controls::slider(
                        "radius",
                        v.corner_radius,
                        0,
                        16,
                        self.radius_bounds.clone(),
                        Self::slide(cx, |a, v| a.corner_radius = v),
                    )),
            ),
            row(
                "文字の大きさ",
                "候補の文字の大きさ",
                h_flex()
                    .gap(px(10.))
                    .child(controls::value_text(format!("{} px", v.font_size)))
                    .child(controls::slider(
                        "font-size",
                        v.font_size,
                        12,
                        22,
                        self.font_bounds.clone(),
                        Self::slide(cx, |a, v| a.font_size = v),
                    )),
            ),
            row(
                "一度に出す候補の数",
                "数字キーの 1〜5 か 1〜9 で選べる数",
                controls::segmented(
                    "page-size",
                    vec![
                        (
                            "5 件",
                            Self::tap(cx, |view, cx| view.change(cx, |a| a.page_size = 5)),
                        ),
                        (
                            "9 件",
                            Self::tap(cx, |view, cx| view.change(cx, |a| a.page_size = 9)),
                        ),
                    ],
                    usize::from(v.page_size != 5),
                ),
            ),
            row(
                "半透明",
                "候補ウィンドウの後ろが透けて見える。Windows の「透明効果」がオフなら、透けない",
                controls::switch(
                    "glass",
                    v.glass,
                    Self::tap(cx, move |view, cx| view.change(cx, |a| a.glass = !a.glass)),
                ),
            ),
            row(
                "候補の横に読みを出す",
                "同じ読みの漢字が多いときに区別しやすくする",
                controls::switch(
                    "reading",
                    v.reading,
                    Self::tap(cx, move |view, cx| {
                        view.change(cx, |a| a.reading = !a.reading)
                    }),
                ),
            ),
            group("動き"),
            row(
                "なめらかな動き",
                "開くときと、選択を移すとき。Windows の「アニメーション効果」がオフなら、動かさない",
                controls::switch(
                    "smooth",
                    v.smooth,
                    Self::tap(cx, move |view, cx| {
                        view.change(cx, |a| a.smooth = !a.smooth)
                    }),
                ),
            ),
        ]
    }

    /// `Settings` の保存では書かれない値を 1 つ、すぐ書く。
    fn save_value(
        &mut self,
        section: &'static str,
        key: &'static str,
        value: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        let _ = self.commands.send(Command::SaveValue {
            section,
            key,
            value,
        });
        cx.notify();
    }

    fn input(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mode = |cx: &mut Context<Self>, label, mode: InitialMode| {
            (
                label,
                Self::tap(cx, move |view, cx| {
                    view.settings.default_initial_mode = mode;
                    view.save_value("", "default_initial_mode", json!(mode), cx);
                }),
            )
        };
        let space = |cx: &mut Context<Self>, label, width: SpaceWidth| {
            (
                label,
                Self::tap(cx, move |view, cx| {
                    view.settings.conversion.space_width = width;
                    view.save_value("conversion", "space_width", json!(width), cx);
                }),
            )
        };
        let marks = |cx: &mut Context<Self>, label, punctuation: Punctuation| {
            (
                label,
                Self::tap(cx, move |view, cx| {
                    view.settings.conversion.punctuation = punctuation;
                    view.save_value("conversion", "punctuation", json!(punctuation), cx);
                }),
            )
        };
        vec![
            group("入力モード"),
            row(
                "起動時の入力モード",
                "次に開いたアプリから効く。ターミナルや開発用のエディターなどは、いつも英数から始まる",
                controls::segmented(
                    "initial-mode",
                    vec![
                        mode(cx, "ひらがな", InitialMode::Hiragana),
                        mode(cx, "英数", InitialMode::Direct),
                    ],
                    usize::from(self.settings.default_initial_mode == InitialMode::Direct),
                ),
            ),
            group("文字の扱い"),
            row(
                "句読点",
                "「、」と「。」を打ったときに入る文字。変換の結果は変わらない",
                controls::segmented(
                    "punctuation",
                    vec![
                        marks(cx, "、。", Punctuation::TenMaru),
                        marks(cx, "，．", Punctuation::CommaPeriod),
                        marks(cx, "、．", Punctuation::TenPeriod),
                        marks(cx, "，。", Punctuation::CommaMaru),
                    ],
                    match self.settings.conversion.punctuation {
                        Punctuation::TenMaru => 0,
                        Punctuation::CommaPeriod => 1,
                        Punctuation::TenPeriod => 2,
                        Punctuation::CommaMaru => 3,
                    },
                ),
            ),
            row(
                "スペース",
                "入力モードに合わせると、ひらがなでは全角、英数では半角。Shift を押すと逆になる",
                controls::segmented(
                    "space",
                    vec![
                        space(cx, "入力モードに合わせる", SpaceWidth::Follow),
                        space(cx, "いつも半角", SpaceWidth::Half),
                    ],
                    usize::from(self.settings.conversion.space_width == SpaceWidth::Half),
                ),
            ),
        ]
    }

    /// 変換の値を直して、保存する。
    fn change_conversion(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut model::ConversionView),
    ) {
        let mut view = model::conversion_view_of(&self.settings);
        edit(&mut view);
        model::apply_conversion(&mut self.settings, view);
        self.commit(cx);
    }

    fn conversion(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = model::conversion_view_of(&self.settings);
        let space = |cx: &mut Context<Self>, label, index: i32| {
            (
                label,
                // ライブ変換がオフのときは、選べない
                c.live
                    .then(|| {
                        Self::tap(cx, move |view, cx| {
                            view.change_conversion(cx, |v| v.live_space = index)
                        })
                    })
                    .flatten(),
            )
        };
        let c_typo_record = self.settings.typo_record.enabled;
        // サーバーが止まっているときは、消せない
        let can_clear_typo = self.status.engine_kind != 0;
        let clear_typo = if self.confirm_clear_typo {
            h_flex()
                .gap(px(8.))
                .child(controls::button(
                    "typo-log-cancel",
                    "やめる",
                    false,
                    Self::tap(cx, |view, cx| {
                        view.confirm_clear_typo = false;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "typo-log-confirm",
                    "全部消す",
                    true,
                    can_clear_typo
                        .then(|| {
                            Self::tap(cx, |view, cx| {
                                view.confirm_clear_typo = false;
                                let _ = view.commands.send(Command::ClearTypoLog);
                                cx.notify();
                            })
                        })
                        .flatten(),
                ))
                .into_any_element()
        } else {
            controls::button(
                "typo-log-clear",
                "消去…",
                false,
                can_clear_typo
                    .then(|| {
                        Self::tap(cx, |view, cx| {
                            view.confirm_clear_typo = true;
                            cx.notify();
                        })
                    })
                    .flatten(),
            )
        };
        let mut rows = vec![
            group("ライブ変換"),
            row(
                "ライブ変換",
                "打っている途中から、変換して見せる",
                controls::switch(
                    "live",
                    c.live,
                    Self::tap(cx, |view, cx| {
                        view.change_conversion(cx, |v| v.live = !v.live)
                    }),
                ),
            ),
            row(
                "ライブ変換中の Space で選ぶ文節",
                "Space を押したとき、最初に直せる文節",
                controls::segmented(
                    "live-space",
                    vec![space(cx, "末尾", 0), space(cx, "最初", 1)],
                    usize::from(c.live_space == 1),
                ),
            ),
            group("予測変換"),
            row(
                "予測変換",
                "入力中に、変換の候補と続きの予測を出す。Tab で予測を選ぶ",
                controls::switch(
                    "prediction",
                    c.prediction,
                    Self::tap(cx, |view, cx| {
                        view.change_conversion(cx, |v| v.prediction = !v.prediction)
                    }),
                ),
            ),
            group("打ち間違い"),
            row(
                "打ち間違いを直して変換する",
                "打ち間違いと思われるところを直した変換を、候補の 1 番目に出す。打ったとおりの変換も、候補に残る",
                controls::switch(
                    "typo-absorption",
                    c.typo_absorption,
                    Self::tap(cx, |view, cx| {
                        view.change_conversion(cx, |v| v.typo_absorption = !v.typo_absorption)
                    }),
                ),
            ),
            row(
                "打ち間違いの記録",
                "テストセットを集めるための記録。この PC の中にだけ残ります。外には送りません。パスワード欄では記録しません",
                controls::switch(
                    "typo-record",
                    c_typo_record,
                    Self::tap(cx, |view, cx| {
                        view.settings.typo_record.enabled = !view.settings.typo_record.enabled;
                        view.commit(cx);
                    }),
                ),
            ),
            row(
                "打ち間違いの記録を全部消す",
                if self.confirm_clear_typo {
                    "記録がすべて消えます。元には戻せません"
                } else {
                    "オフにしても、溜まった記録は消えません"
                },
                clear_typo,
            ),
            group("日本語と英語"),
            row(
                "日本語と英語を自動で見分ける",
                "半角/全角を押さなくても、英単語は英字のまま確定します。日本語だけの入力は変わりません",
                controls::switch(
                    "english-detect",
                    c.english_detect,
                    Self::tap(cx, |view, cx| {
                        view.change_conversion(cx, |v| v.english_detect = !v.english_detect)
                    }),
                ),
            ),
            group("送る前の誤変換の知らせ"),
            row(
                "送る前の誤変換の知らせ",
                "手が止まったとき、間違っていそうな文節の下線を変えて知らせる。候補の順は変わらない",
                controls::switch(
                    "review-notice",
                    c.review_notice,
                    Self::tap(cx, |view, cx| {
                        view.change_conversion(cx, |v| v.review_notice = !v.review_notice)
                    }),
                ),
            ),
            row(
                "知らせるまでの時間",
                "手が止まってから、印を出すまで",
                h_flex()
                    .gap(px(10.))
                    .child(controls::value_text(model::review_delay_text(
                        c.review_delay_ms,
                    )))
                    .child(if c.review_notice {
                        controls::slider(
                            "review-delay",
                            model::review_delay_step(c.review_delay_ms),
                            model::REVIEW_DELAY_STEPS.0,
                            model::REVIEW_DELAY_STEPS.1,
                            self.review_delay_bounds.clone(),
                            Box::new(cx.listener(|view, step: &i32, _, cx| {
                                let step = *step;
                                let now = model::conversion_view_of(&view.settings).review_delay_ms;
                                // 同じ目盛りのままなら、保存しない(手で書いた 850 なども、動かすまで残す)
                                if model::review_delay_step(now) != step {
                                    view.change_conversion(cx, |v| v.review_delay_ms = step * 100);
                                }
                            })),
                        )
                    } else {
                        // オフのときは、動かせない
                        controls::static_slider(
                            model::review_delay_step(c.review_delay_ms),
                            model::REVIEW_DELAY_STEPS.0,
                            model::REVIEW_DELAY_STEPS.1,
                        )
                    }),
            ),
        ];
        rows.extend(self.zenz.clone().map(IntoElement::into_any_element));
        rows
    }

    fn dictionaries(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![group("辞書パック")];
        for pack in model::pack_rows(&self.status.dictionaries, |id| {
            self.packs.read(cx).shows(id)
        }) {
            let control = match self.settings.packs.get(pack.id) {
                Some(on) => {
                    let id = pack.id;
                    controls::switch(
                        id,
                        on,
                        Self::tap(cx, move |view, cx| {
                            if let Some(value) = view.settings.packs.slot(id) {
                                *value = !*value;
                                view.commit(cx);
                            }
                        }),
                    )
                }
                None => controls::value_text(if pack.id.starts_with("english") {
                    if self.settings.conversion.english_detect {
                        "オン(「変換」のページで決める)"
                    } else {
                        "オフ(「変換」のページで決める)"
                    }
                } else {
                    "いつもオン"
                }),
            };
            let on = self.settings.packs.get(pack.id).unwrap_or(true);
            let mut detail = pack.detail;
            if let Some(more) = self.packs.read(cx).detail(pack.id) {
                detail.push_str(&format!("\n{more}"));
            }
            let buttons = self.packs.update(cx, |p, cx| p.buttons(pack.id, on, cx));
            let controls = h_flex()
                .flex_none()
                .gap(px(8.))
                .children(buttons)
                .child(control);
            rows.push(row(pack.name, detail, controls));
        }
        rows.push(note(
            "オンオフは、次に打つキーから効きます。許諾の全文は、それぞれの辞書のファイルに入っています。",
            theme::text_sub(),
        ));
        rows.extend(self.packs.update(cx, |p, cx| p.footer(cx)));
        rows.push(self.imported.clone().into_any_element());
        rows
    }

    fn learning(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let enabled = self.settings.learning.enabled;
        // 数が分からないとき(サーバーが止まっている・古い)は、消せない
        let can_clear = self.status.learned_words != "—";
        let clear = if self.confirm_clear {
            h_flex()
                .gap(px(8.))
                .child(controls::button(
                    "forget-cancel",
                    "やめる",
                    false,
                    Self::tap(cx, |view, cx| {
                        view.confirm_clear = false;
                        cx.notify();
                    }),
                ))
                .child(controls::button(
                    "forget-confirm",
                    "全部消す",
                    true,
                    can_clear
                        .then(|| {
                            Self::tap(cx, |view, cx| {
                                view.confirm_clear = false;
                                let _ = view.commands.send(Command::ClearLearning);
                                cx.notify();
                            })
                        })
                        .flatten(),
                ))
                .into_any_element()
        } else {
            controls::button(
                "forget",
                "消去…",
                false,
                can_clear
                    .then(|| {
                        Self::tap(cx, |view, cx| {
                            view.confirm_clear = true;
                            cx.notify();
                        })
                    })
                    .flatten(),
            )
        };
        vec![
            group("学習"),
            row(
                "変換の学習を使う",
                "選んだ候補を覚えて、次から先に出す。オフの間も、覚えた内容は消えない",
                controls::switch(
                    "learning",
                    enabled,
                    Self::tap(cx, |view, cx| {
                        view.settings.learning.enabled = !view.settings.learning.enabled;
                        let _ = view
                            .commands
                            .send(Command::SaveLearning(view.settings.clone()));
                        cx.notify();
                    }),
                ),
            ),
            row(
                "学習した語の数",
                "",
                h_flex().child(self.status.learned_words.clone()),
            ),
            group("データ"),
            row(
                "学習の内容を消す",
                if self.confirm_clear {
                    "覚えた内容がすべて消えます。元には戻せません"
                } else {
                    "学習データは、この PC の中だけに保存される"
                },
                clear,
            ),
        ]
    }

    /// 右に出す、候補ウィンドウの見本。見た目ページの値に、その場で追従する(寸法は DLL の `candidate_look.rs` と同じ)。
    fn preview(&self) -> impl IntoElement {
        // 「きなこもち」の候補。漢字を含むものには文節の読みを出し、かなだけのものには出さない(DLL と同じ)
        const SAMPLES: [(&str, &str); 9] = [
            ("きな粉餅", "きなこもち"),
            ("きなこもち", ""),
            ("黄な粉餅", "きなこもち"),
            ("キナコモチ", ""),
            ("きな粉もち", "きなこもち"),
            ("黄粉もち", "きなこもち"),
            ("黄粉餅", "きなこもち"),
            ("キナ粉餅", "きなこもち"),
            ("きなこ餅", "きなこもち"),
        ];
        const WINDOW_LEFT: f32 = 66.;
        let w = &self.settings.appearance.candidate_window;
        let radius = f32::from(w.corner_radius);
        let font = f32::from(w.font_size);
        let shown = usize::from(w.page_size);
        let row_height = font + 12.;
        let rows = SAMPLES
            .iter()
            .take(shown)
            .enumerate()
            .map(|(i, (word, reading))| {
                let first = i == 0;
                let sub = if first {
                    theme::on_accent()
                } else {
                    theme::text_sub()
                };
                h_flex()
                    .h(px(row_height))
                    .px(px(10.))
                    .rounded(px((radius - 4.).max(0.)))
                    .when(first, |r| r.bg(theme::accent()))
                    .child(
                        div()
                            .w(px(12.))
                            .mr(px(10.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(sub)
                            .child(format!("{}", i + 1)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(font))
                            .text_color(if first {
                                theme::on_accent()
                            } else {
                                theme::text()
                            })
                            .child(*word),
                    )
                    .when(w.show_reading && !reading.is_empty(), |r| {
                        r.child(
                            div()
                                .ml_auto()
                                .pl(px(12.))
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(sub)
                                .child(*reading),
                        )
                    })
            });
        // 1 ページに入りきらないときだけ、下に「何番目/全部」を出す
        let footer = (SAMPLES.len() > shown).then(|| {
            h_flex()
                .h(px(24.))
                .px(px(10.))
                .justify_end()
                .text_size(px(12.))
                .text_color(theme::text_sub())
                .child(format!("候補 1/{}", SAMPLES.len()))
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(px(8.))
            .bg(theme::preview_bg())
            .child(
                div()
                    .absolute()
                    .left(px(16.))
                    .top(px(12.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_sub())
                    .child("プレビュー"),
            )
            .child(
                // 入力中の文。下線は、「きなこもち」の下
                h_flex()
                    .absolute()
                    .left(px(18.))
                    .top(px(50.))
                    .h(px(26.))
                    .text_size(px(16.))
                    .child("今日は")
                    .child(
                        div().relative().child("きなこもち").child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom(px(1.))
                                .h(px(2.))
                                .bg(theme::accent()),
                        ),
                    )
                    .child("を食べた"),
            )
            .child(
                // 候補ウィンドウは、いちばん長い行に合わせた幅。右に入らないときは、左へ寄せる
                h_flex()
                    .absolute()
                    .left_0()
                    .right(px(12.))
                    .top(px(84.))
                    .items_start()
                    .child(div().w(px(WINDOW_LEFT)).min_w_0())
                    .child(
                        // 影が付くのは、ここだけ
                        v_flex()
                            .flex_none()
                            .min_w(px(56. + font * 6.))
                            .max_w(px(600.))
                            .p(px(4.))
                            .rounded(px(radius))
                            .bg(theme::candidate_bg())
                            .border_1()
                            .border_color(theme::candidate_border())
                            .shadow(vec![BoxShadow {
                                color: theme::candidate_shadow(),
                                offset: point(px(0.), px(6.)),
                                blur_radius: px(16.),
                                spread_radius: px(0.),
                                inset: false,
                            }])
                            .children(rows)
                            .children(footer),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(16.))
                    .bottom(px(12.))
                    .text_size(px(12.))
                    .text_color(theme::text_sub())
                    .child("変更はすぐ反映されます"),
            )
    }

    fn usage(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let recovery_sub = if self.recovery.is_some() {
            "状態を表示します。手順を選ぶまで、何も変えません"
        } else {
            "インストールした KinaMoci の設定画面から開けます"
        };
        vec![
            group_h(32., "最初に"),
            note(
                "Win+Space(Windows キーを押しながら Space)を押して、「日本語 - KinaMoci」を選びます。",
                theme::text(),
            ),
            group_h(32., "基本の操作"),
            keys("変換する・次の候補にする", "", &["Space"]),
            keys("確定する", "", &["Enter"]),
            keys(
                "移動する",
                "打っている途中はカーソル、変換中は文節",
                &["←", "→"],
            ),
            keys("変換中の文節を、短く・長くする", "", &["Shift + ← →"]),
            keys("候補を番号で選ぶ", "", &["1 〜 9"]),
            keys("ひらがなと英数を切り替える", "", &["半角/全角"]),
            group_h(32., "困ったとき"),
            note(
                "うまく打てないときは、Win+Space で「Microsoft IME」に切り替えます。",
                theme::text(),
            ),
            row(
                "KinaMoci の復旧",
                recovery_sub,
                controls::button(
                    "recovery",
                    "開く",
                    false,
                    self.recovery
                        .is_some()
                        .then(|| {
                            Self::tap(cx, |view, _| {
                                if let Some(script) = &view.recovery {
                                    open::run_like_a_double_click(script);
                                }
                            })
                        })
                        .flatten(),
                ),
            ),
            group_h(32., "打って試す"),
            note(
                "例: kyouhaiitenkidesune と打って Space → ← → で文節を移動 → Space で別の候補 → Enter",
                theme::text(),
            ),
            div()
                .flex_none()
                .h(px(90.))
                .child(Textarea::new(&self.trial).h_full())
                .into_any_element(),
        ]
    }

    fn about(&self) -> Vec<AnyElement> {
        let settings_dir = self
            .settings_path
            .as_deref()
            .and_then(|p| p.parent())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let log_dir = std::env::var_os("LOCALAPPDATA")
            .map(|dir| {
                PathBuf::from(dir)
                    .join("KinaMoci")
                    .join("log")
                    .display()
                    .to_string()
            })
            .unwrap_or_default();
        vec![
            group("KinaMoci"),
            info("概要", "Windows 用の日本語入力(IME)"),
            info("版", env!("CARGO_PKG_VERSION")),
            info("ライセンス", env!("CARGO_PKG_LICENSE")),
            info("設定フォルダ", settings_dir),
            info("ログフォルダ", log_dir),
            group("使っているもの"),
            info("GPUI", "この設定画面の土台(Apache-2.0)"),
            info("gpui-component", "この設定画面の部品(Apache-2.0)"),
            info("Mozc", "辞書の元データ(BSD-3-Clause ほか)"),
            info("SudachiDict", "辞書の元データ(Apache-2.0 ほか)"),
            info("Wikipedia 日本語版", "言語モデルの元データ(CC BY-SA 4.0)"),
            div()
                .text_size(px(12.))
                .text_color(theme::text_sub())
                .child("それぞれの著作権表示と許諾の全文は、辞書パックに同梱しています。")
                .into_any_element(),
        ]
    }

    fn status_bar(&self) -> impl IntoElement {
        let s = &self.status;
        let dot = match s.engine_kind {
            3 => theme::ok(),
            1 | 2 => theme::caution(),
            4 => theme::bad(),
            _ => theme::idle(),
        };
        let dictionaries = s
            .dictionaries
            .iter()
            .filter(|d| d.enabled)
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        h_flex()
            .h(px(30.))
            .flex_none()
            .px(px(28.))
            .gap(px(14.))
            .text_size(px(12.))
            .text_color(theme::text_sub())
            .child(div().size(px(6.)).rounded(px(3.)).bg(dot))
            .child(s.engine_text.clone())
            .when(!dictionaries.is_empty(), |bar| {
                bar.child("·").child(format!("辞書: {dictionaries}"))
            })
            .when(self.settings.typo_record.enabled, |bar| {
                bar.child("·").child(
                    h_flex()
                        .gap(px(6.))
                        .text_color(theme::caution())
                        .child(div().size(px(6.)).rounded(px(3.)).bg(theme::caution()))
                        .child("打ち間違いを記録中"),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .when(self.note_failed, |note| note.text_color(theme::bad()))
                    .child(self.note.clone()),
            )
            .child(env!("CARGO_PKG_VERSION"))
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 配色とアクセントの色が変わっていたら、色の一式を作り直す(描く前に)
        let key = (
            self.wants_dark(window),
            self.settings.appearance.accent.clone(),
        );
        if self.applied.as_ref() != Some(&key) {
            theme::set(key.0, &key.1, cx);
            self.applied = Some(key);
        }
        let rows = match self.page {
            Page::Home => self.home(cx),
            Page::Usage => self.usage(cx),
            Page::Appearance => self.appearance(cx),
            Page::Input => self.input(cx),
            Page::Conversion => self.conversion(cx),
            Page::Voice => vec![self.voice.clone().into_any_element()],
            Page::Dictionaries => self.dictionaries(cx),
            Page::UserWords => vec![self.user_words.clone().into_any_element()],
            Page::Learning => self.learning(cx),
            Page::Update => vec![self.update.clone().into_any_element()],
            Page::About => self.about(),
        };
        let reset = (self.page == Page::Appearance).then(|| {
            controls::button(
                "reset-appearance",
                "初期値に戻す",
                false,
                Self::tap(cx, |view, cx| view.reset_appearance(cx)),
            )
        });
        let list = div()
            // ページごとの id にして、スクロールの位置を持ち越さない
            .id(self.page.title())
            .flex_1()
            .min_w_0()
            .min_h_0()
            // ユーザー辞書は、一覧の部分だけを自分でスクロールする
            .when(self.page != Page::UserWords, |list| {
                list.overflow_y_scroll()
            })
            .px(px(28.))
            .pt(px(4.))
            .pb(px(12.))
            // 見出しや行の間は、ページによって 4px あける
            .when(
                matches!(
                    self.page,
                    Page::Usage
                        | Page::Input
                        | Page::Conversion
                        | Page::Dictionaries
                        | Page::Learning
                ),
                |list| list.flex().flex_col().gap(px(4.)),
            )
            .children(rows);
        h_flex()
            .size_full()
            .items_stretch()
            .bg(theme::sidebar())
            .text_color(theme::text())
            .child(self.sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .mt(px(8.))
                    .bg(theme::main())
                    .border_1()
                    .border_color(theme::border())
                    .rounded_tl(px(8.))
                    .child(
                        h_flex()
                            .pl(px(28.))
                            .pr(px(20.))
                            .pt(px(20.))
                            .pb(px(4.))
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(30.))
                                    .flex()
                                    .items_center()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.page.title()),
                            )
                            .child(controls::disabled_search("設定を検索(準備中)"))
                            .children(reset),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .items_stretch()
                            .child(list)
                            .when(self.page == Page::Appearance, |body| {
                                // 右の欄: 幅 320px、余白は上 14・右 20・下 12
                                body.child(
                                    v_flex()
                                        .w(px(320.))
                                        .flex_none()
                                        .pt(px(14.))
                                        .pr(px(20.))
                                        .pb(px(12.))
                                        .child(self.preview()),
                                )
                            }),
                    )
                    .child(self.status_bar()),
            )
    }
}

/// まとまりの見出し。
pub(crate) fn group(text: &'static str) -> AnyElement {
    group_h(40., text)
}

/// 高さを決めた見出し。
fn group_h(height: f32, text: &'static str) -> AnyElement {
    h_flex()
        .h(px(height))
        .items_end()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text_sub())
        .child(text)
        .into_any_element()
}

/// 名前と値を並べるだけの行(読み取り専用)。
fn info(label: impl Into<SharedString>, value: impl Into<SharedString>) -> AnyElement {
    info_colored(label, value, theme::text())
}

/// 値の色を決めた、名前と値の行。
fn info_colored(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    color: Hsla,
) -> AnyElement {
    info_row(label, theme::text_sub(), value, color)
}

/// 名前と値の、どちらの色も決めた行。
pub(crate) fn info_row(
    label: impl Into<SharedString>,
    label_color: Hsla,
    value: impl Into<SharedString>,
    color: Hsla,
) -> AnyElement {
    h_flex()
        .h(px(34.))
        .px(px(10.))
        .gap(px(16.))
        .rounded(px(6.))
        .hover(|s| s.bg(theme::hover()))
        .child(
            div()
                .w(px(160.))
                .flex_none()
                .truncate()
                .text_color(label_color)
                .child(label.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color)
                .child(value.into()),
        )
        .into_any_element()
}

/// 左に名前と説明、右に操作の部品。
pub(crate) fn row(
    label: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    row_h(None, label, sub, control)
}

/// 高さを決めた行(決めないと、説明がなければ 42px、あれば 52px)。説明が長いときは、折り返して、行を高くする。
fn row_h(
    height: Option<f32>,
    label: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    let sub: SharedString = sub.into();
    h_flex()
        .flex_none()
        .min_h(px(height.unwrap_or(if sub.is_empty() { 42. } else { 52. })))
        .py(px(4.))
        .px(px(10.))
        .gap(px(10.))
        .rounded(px(6.))
        .hover(|s| s.bg(theme::hover()))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .justify_center()
                .child(label.into())
                .when(!sub.is_empty(), |texts| {
                    texts.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::text_sub())
                            .child(sub),
                    )
                }),
        )
        .child(control)
        .into_any_element()
}

/// キーの表示がある行。
fn keys(label: &'static str, sub: &'static str, keys: &[&'static str]) -> AnyElement {
    row_h(
        Some(if sub.is_empty() { 34. } else { 46. }),
        label,
        sub,
        h_flex().gap(px(10.)).children(keys.iter().map(|key| {
            h_flex()
                .h(px(24.))
                .px(px(8.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme::border())
                .bg(theme::field())
                .text_size(px(12.))
                .child(*key)
        })),
    )
}

/// 折り返す、説明の文。
pub(crate) fn note(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .text_size(px(13.))
        .text_color(color)
        .child(text.into())
        .into_any_element()
}

/// `set` で `value` を入れると、見た目の値が変わるか。
fn set_would_change(
    settings: &Settings,
    set: &impl Fn(&mut AppearanceView, i32),
    value: i32,
) -> bool {
    let before = model::view_of(settings);
    let mut after = before.clone();
    set(&mut after, value);
    before != after
}

//! 「更新」のページ。確かめるかどうか、知らせる版、今すぐ確かめる、新しい版の説明、ダウンロードして入れる。
//! 決まりは docs/dev/update.md。
//!
//! - つなぐのは別のスレッド。設定画面を開いたときの確かめは、1 日 1 回まで(サインインのときの確かめと合わせて)
//! - 確かめるかどうかはレジストリの `UpdateCheck`、知らせる版は settings.json の `update.channel`(書くのは `worker.rs`)
//! - setup.exe を動かすのは、「ダウンロードして入れる」を押して、本物かの確かめが通ったときだけ

use std::sync::mpsc::Sender;

use futures::StreamExt as _;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use kinamoci_update::{Candidate, Channel, State, UpdateError, Version};

use crate::controls::{self, Click};
use crate::theme;
use crate::update_check::{self, InstallError};
use crate::window::{group, info_row, note, row};
use crate::worker::Command;

/// ページに出す、リリースの説明文の見出し。`scripts/release/build-notes.sh` が作る見出しと同じにする
const SHOWN_SECTIONS: [&str; 3] = ["新しいもの", "直したもの", "気をつけてください"];
/// Alpha の変更の一覧の見出し(「v0.5.2 からの変更」)の終わり。`scripts/release/prerelease-notes.sh` と同じにする
const ALPHA_CHANGES: &str = " からの変更";

/// 新しい版の説明の欄の高さ。はじめの窓の大きさで、ページをスクロールしなくても全部見える
const NOTES_HEIGHT: f32 = 240.;

/// 入れるまでの進み具合。
enum Install {
    Idle,
    /// ダウンロード中(受け取ったバイト数)
    Downloading(u64),
    /// 受け取り終えて、本物かを確かめている
    Verifying,
    /// インストーラーを開いた
    Opened,
    Failed(Failure),
}

/// 入れられなかったわけ。
#[derive(Debug, PartialEq, Eq)]
struct Failure {
    text: String,
    /// 「手で入れてください」と、リリースのページを案内するか
    manual: bool,
}

enum Step {
    Received(u64),
    Done(Result<(), Failure>),
}

pub struct UpdatePage {
    enabled: bool,
    channel: Channel,
    /// 確かめた記録(`update-state.json`)
    state: State,
    checking: bool,
    /// 確かめた結果の一言
    message: Option<Result<String, String>>,
    install: Install,
    commands: Sender<Command>,
}

impl UpdatePage {
    /// 設定画面を開いたときに作る。もう入れた版の setup.exe を消す。
    /// 確かめる設定で、前の確かめから 1 日たっていれば、ここで確かめる。
    pub fn new(commands: Sender<Command>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 通知の「あとで」などで記録が変わったぶんは、この窓に戻ったときに読み直す
        cx.observe_window_activation(window, |page, window, cx| {
            if window.is_window_active() && !page.busy() {
                page.state = load_state();
                cx.notify();
            }
        })
        .detach();
        std::thread::spawn(update_check::remove_old_setups);
        let mut page = Self {
            enabled: update_check::enabled(),
            channel: update_check::channel(),
            state: load_state(),
            checking: false,
            message: None,
            install: Install::Idle,
            commands,
        };
        if page.enabled && page.state.check_due(update_check::now()) {
            page.check(cx);
        }
        page
    }

    /// 今より新しい、見つけてある版。
    fn found(&self) -> Option<&Candidate> {
        self.state
            .known(&kinamoci_update::current_version(), self.channel)
    }

    /// ほかのページでも知らせる版(「あとで」を押した版は、知らせない)。
    pub fn announced(&self) -> Option<&Version> {
        self.found()
            .map(|c| &c.version)
            .filter(|v| self.state.show_in_settings(v))
    }

    /// 確かめている間と、ダウンロードしている間。この間は、ほかの操作を受けない。
    fn busy(&self) -> bool {
        self.checking || matches!(self.install, Install::Downloading(_) | Install::Verifying)
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.checking = true;
        self.message = None;
        self.install = Install::Idle;
        let channel = self.channel;
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(update_check::refresh(channel));
        });
        cx.spawn(async move |page, cx| {
            let Ok(result) = result.await else {
                return;
            };
            let _ = page.update(cx, |page, cx| {
                page.checking = false;
                match result {
                    Ok(state) => {
                        page.state = state;
                        if page.found().is_none() {
                            page.message = Some(Ok("新しい版はありません".into()));
                        }
                    }
                    Err(e) => page.message = Some(Err(format!("確かめられませんでした: {e}"))),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        match update_check::set_enabled(!self.enabled) {
            Ok(()) => {
                self.enabled = !self.enabled;
                self.message = None;
            }
            Err(e) => self.message = Some(Err(format!("設定を変えられませんでした: {e}"))),
        }
        cx.notify();
    }

    fn choose(&mut self, channel: Channel, cx: &mut Context<Self>) {
        if self.channel == channel {
            return;
        }
        self.channel = channel;
        self.message = Some(Ok("「確かめる」を押すと、選んだ版で確かめます".into()));
        self.install = Install::Idle;
        let _ = self.commands.send(Command::SaveChannel(channel));
        cx.notify();
    }

    /// 「あとで」。次の版が出るまで、知らせない。
    fn snooze(&mut self, cx: &mut Context<Self>) {
        let Some(version) = self.found().map(|c| c.version.clone()) else {
            return;
        };
        update_check::snooze(&version);
        self.state.snooze(&version);
        cx.notify();
    }

    /// ダウンロードして、本物かを確かめて、通ったらインストーラーを開く。
    /// 途中で設定画面を閉じると、プロセスごと終わるので、インストーラーは開かない。
    fn install(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(candidate) = self.found().cloned() else {
            return;
        };
        self.install = Install::Downloading(0);
        let total = candidate.setup.size;
        let (steps, mut incoming) = futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let mut shown = 0;
            let result = update_check::download_and_open(&candidate, &mut |received| {
                // 描き直しは、1 MB ごと
                if received == total || megabytes(received) != megabytes(shown) {
                    shown = received;
                    let _ = steps.unbounded_send(Step::Received(received));
                }
            });
            let _ = steps.unbounded_send(Step::Done(result.map_err(|e| failure(&e))));
        });
        cx.spawn(async move |page, cx| {
            while let Some(step) = incoming.next().await {
                let updated = page.update(cx, |page, cx| {
                    page.install = match step {
                        Step::Received(n) if n >= total => Install::Verifying,
                        Step::Received(n) => Install::Downloading(n),
                        Step::Done(Ok(())) => Install::Opened,
                        Step::Done(Err(failure)) => Install::Failed(failure),
                    };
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

    fn tap(
        cx: &mut Context<Self>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        enabled.then(|| -> Click { Box::new(cx.listener(move |page, _, _, cx| f(page, cx))) })
    }

    fn check_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let idle = !self.busy();
        let mut items = Vec::new();
        for (label, channel) in [
            ("Stable", Channel::Stable),
            ("RC", Channel::Rc),
            ("Alpha", Channel::Alpha),
        ] {
            let on = Self::tap(cx, idle, move |page, cx| page.choose(channel, cx));
            items.push((label, on));
        }
        let current = match self.channel {
            Channel::Stable => 0,
            Channel::Rc => 1,
            Channel::Alpha => 2,
        };
        let status = match &self.message {
            _ if self.checking => "確かめています…".into(),
            Some(Ok(text)) => text.clone(),
            _ => last_check_text(&self.state, update_check::now()),
        };
        let mut rows = vec![
            group("更新の確かめ"),
            row(
                "更新を確かめる",
                "サインインしたときと、この画面を開いたときに、GitHub のリリース一覧を読む(1 日 1 回まで)",
                controls::switch(
                    "update-check",
                    self.enabled,
                    Self::tap(cx, true, |page, cx| page.toggle(cx)),
                ),
            ),
            row(
                "知らせる版",
                channel_text(self.channel),
                controls::segmented("update-channel", items, current),
            ),
            row(
                "今すぐ確かめる",
                status,
                controls::button(
                    "update-now",
                    "確かめる",
                    false,
                    Self::tap(cx, idle, |page, cx| page.check(cx)),
                ),
            ),
        ];
        if let Some(Err(error)) = &self.message {
            rows.push(error_note(error.clone()));
        }
        // ほかの行の名前と同じ色にする
        rows.push(info_row(
            "今の版",
            theme::text(),
            kinamoci_update::current_version().to_string(),
            theme::text(),
        ));
        rows
    }

    fn version_rows(&self, c: &Candidate, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let idle = !self.busy();
        let version = c.version.clone();
        let page = controls::button(
            "update-page",
            "GitHub で見る",
            false,
            Self::tap(cx, true, move |_, _| {
                update_check::open_release_page(&version);
            }),
        );
        let later = self.state.show_in_settings(&c.version).then(|| {
            controls::button(
                "update-later",
                "あとで",
                false,
                Self::tap(cx, idle, |page, cx| page.snooze(cx)),
            )
        });
        let install = controls::button(
            "update-install",
            "ダウンロードして入れる",
            true,
            Self::tap(cx, idle, |page, cx| page.install(cx)),
        );
        let mut rows = vec![
            group("新しい版"),
            row(
                format!("KinaMoci {}", c.version),
                install_text(&self.install, c.setup.size),
                h_flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(page)
                    .children(later)
                    .child(install),
            ),
        ];
        // 行の説明は 1 行だけなので、長い文は行の下に出す
        match &self.install {
            Install::Idle => {}
            Install::Downloading(_) | Install::Verifying => {
                rows.push(hint("この画面を閉じると、やめます"));
            }
            Install::Opened => rows.push(hint("終わったら、設定画面を開き直してください")),
            Install::Failed(failure) if failure.manual => rows.push(error_note(format!(
                "{}「GitHub で見る」から、手で入れてください。",
                failure.text
            ))),
            Install::Failed(failure) => rows.push(error_note(failure.text.clone())),
        }
        let notes = shown_notes(&c.notes);
        if !notes.is_empty() {
            let id = SharedString::from(format!("update-notes-{}", c.version));
            rows.push(
                div()
                    .id(id.clone())
                    .mx(px(10.))
                    .mt(px(6.))
                    .h(px(NOTES_HEIGHT))
                    .flex_none()
                    .px(px(12.))
                    .py(px(8.))
                    .overflow_y_scroll()
                    // この上でホイールを回したとき、後ろのページまで一緒に動かさない
                    .occlude()
                    .border_1()
                    .border_color(theme::border())
                    .rounded(px(6.))
                    .bg(theme::control_face())
                    .text_size(px(13.))
                    .child(TextView::markdown(id, notes).selectable(true))
                    .into_any_element(),
            );
        }
        rows
    }
}

impl Render for UpdatePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = self.check_rows(cx);
        if let Some(candidate) = self.found().cloned() {
            rows.extend(self.version_rows(&candidate, cx));
        }
        v_flex().w_full().gap(px(4.)).children(rows)
    }
}

/// 行の下に出す、失敗の文(長ければ折り返す)。
fn error_note(text: String) -> AnyElement {
    div()
        .px(px(10.))
        .child(note(text, theme::bad()))
        .into_any_element()
}

/// 行の下に出す、補足の文。
fn hint(text: &'static str) -> AnyElement {
    div()
        .px(px(10.))
        .child(note(text, theme::text_sub()))
        .into_any_element()
}

fn load_state() -> State {
    update_check::state_path()
        .map(|path| State::load(&path))
        .unwrap_or_default()
}

fn channel_text(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => "正式な版だけを知らせる",
        Channel::Rc => {
            "正式な版と、その候補(RC)を知らせる。候補は、機能がそろい、最後の確かめをしている版です"
        }
        Channel::Alpha => {
            "正式な版と候補(RC)に加えて、作りかけの版(Alpha)も知らせる。うまく動かないことがあります"
        }
    }
}

fn last_check_text(state: &State, now: u64) -> String {
    match state.last_check {
        Some(at) => format!("前に確かめたのは、{}", ago(at, now)),
        None => "まだ確かめていません".into(),
    }
}

/// `at` が `now` のどれくらい前か(時計が戻っていたら「さっき」)。
fn ago(at: u64, now: u64) -> String {
    match now.saturating_sub(at) {
        s if s < 60 => "さっき".into(),
        s if s < 3_600 => format!("{} 分前", s / 60),
        s if s < 86_400 => format!("{} 時間前", s / 3_600),
        s => format!("{} 日前", s / 86_400),
    }
}

fn megabytes(bytes: u64) -> u64 {
    bytes / 1_000_000
}

fn install_text(install: &Install, total: u64) -> String {
    let total = megabytes(total);
    match install {
        Install::Idle | Install::Failed(_) => {
            format!("約 {total} MB。本物か確かめてから、インストーラーを開きます")
        }
        Install::Downloading(n) => {
            format!("ダウンロードしています… {} / {total} MB", megabytes(*n))
        }
        Install::Verifying => "本物か確かめています…".into(),
        Install::Opened => "インストーラーを開きました".into(),
    }
}

/// 失敗を、画面の文にする。確かめられなかったファイルは、`download_and_verify` が消している。
fn failure(error: &InstallError) -> Failure {
    let manual = matches!(error, InstallError::Update(e) if e.suggests_manual_install());
    let text = match error {
        InstallError::Update(_) if manual => {
            "確かめるための鍵が古いようで、本物か確かめられませんでした。ファイルは消しました。"
                .into()
        }
        InstallError::Update(UpdateError::Verify(e)) => {
            format!("本物だと確かめられなかったので、入れずに、ファイルを消しました({e})")
        }
        InstallError::Update(e) => format!("ダウンロードできませんでした: {e}"),
        InstallError::NoFolder => {
            "ダウンロードできませんでした: 置き場所(LOCALAPPDATA)が分かりません".into()
        }
        InstallError::Open(e) => format!("インストーラーを開けませんでした: {e}"),
    };
    Failure { text, manual }
}

/// リリースの説明文から、ページに出すところ(はじめの文と、`SHOWN_SECTIONS`・`ALPHA_CHANGES` の節)だけを取り出す。
fn shown_notes(notes: &str) -> String {
    let mut shown = true;
    let mut out = String::new();
    for line in notes.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            let title = title.trim();
            shown = SHOWN_SECTIONS.contains(&title) || title.ends_with(ALPHA_CHANGES);
        } else if line.starts_with("# ") {
            // 題は「KinaMoci 0.6.0」。行の名前と同じなので出さない
            continue;
        }
        if shown {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        ALPHA_CHANGES, Install, SHOWN_SECTIONS, ago, failure, install_text, last_check_text,
        shown_notes,
    };
    use crate::update_check::InstallError;
    use kinamoci_update::{State, UpdateError, VerifyError};

    #[test]
    fn 説明文は要るところだけ出す() {
        let notes = "# KinaMoci 0.6.0\r\n\r\nはじめの文。\r\n\r\n## 新しいもの\r\n\r\n- あ\r\n\r\n## 直したもの\r\n\r\n- い\r\n\r\n## 気をつけてください\r\n\r\n- う\r\n\r\n## この版に関わった人\r\n\r\n@x\r\n\r\n## 入れ方\r\n1. え\r\n";
        assert_eq!(
            shown_notes(notes),
            "はじめの文。\n\n## 新しいもの\n\n- あ\n\n## 直したもの\n\n- い\n\n## 気をつけてください\n\n- う"
        );
        assert_eq!(shown_notes(""), "");
        assert_eq!(shown_notes("見出しのない文"), "見出しのない文");
    }

    #[test]
    fn alpha_の変更の一覧も出す() {
        let notes = "# KinaMoci 0.6.0-alpha.2\n\n> **これは先行版(Alpha)です。**\n\n## v0.6.0-alpha.1 からの変更\n\n- fix: あ (#1)\n\n## 気をつけてください\n\n- い\n\n## 入れ方\n1. う\n\n## 変更の一覧\n[CHANGELOG](x)\n";
        assert_eq!(
            shown_notes(notes),
            "> **これは先行版(Alpha)です。**\n\n## v0.6.0-alpha.1 からの変更\n\n- fix: あ (#1)\n\n## 気をつけてください\n\n- い"
        );
    }

    #[test]
    fn 見出しは説明文を作るスクリプトと同じ() {
        // スクリプトの見出しを変えたときに、ページから抜けたままにしない
        let stable = include_str!("../../../scripts/release/build-notes.sh");
        for title in SHOWN_SECTIONS {
            assert!(stable.contains(&format!("echo '## {title}'")), "{title}");
        }
        let alpha = include_str!("../../../scripts/release/prerelease-notes.sh");
        assert!(alpha.contains(&format!("echo \"## $previous{ALPHA_CHANGES}\"")));
        assert!(alpha.contains("echo '## 気をつけてください'"));
    }

    #[test]
    fn 前に確かめた時刻の書き方() {
        assert_eq!(ago(100, 130), "さっき");
        assert_eq!(ago(0, 125), "2 分前");
        assert_eq!(ago(0, 3 * 3_600 + 5), "3 時間前");
        assert_eq!(ago(0, 2 * 86_400), "2 日前");
        // 時計が戻った
        assert_eq!(ago(500, 100), "さっき");
        assert_eq!(
            last_check_text(&State::default(), 100),
            "まだ確かめていません"
        );
    }

    #[test]
    fn 手で入れる案内は鍵が古いときだけ() {
        let verify = |e| failure(&InstallError::Update(UpdateError::Verify(e)));
        assert!(verify(VerifyError::TrustRootOutdated("x".into())).manual);
        for f in [
            verify(VerifyError::HashMismatch),
            verify(VerifyError::Forged("x".into())),
        ] {
            assert!(!f.manual);
            assert!(f.text.contains("ファイルを消しました"));
        }
        let f = failure(&InstallError::Update(UpdateError::Parse("x".into())));
        assert!(!f.manual && f.text.starts_with("ダウンロードできませんでした"));
    }

    #[test]
    fn 進み具合の文() {
        let text = install_text(&Install::Downloading(34_500_000), 82_000_000);
        assert!(text.contains("34 / 82 MB"), "{text}");
    }
}

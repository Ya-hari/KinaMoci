//! 「辞書パック」のページの、パックを新しくするところ。確かめる・入れる・消す(設計は docs/dev/pkg.md)。
//!
//! - つなぐのは、ボタンを押したときだけ。ページを開いただけでは、つながない。新しい版があることも、自分からは知らせない
//! - pkg.kinamoci.app につながらなければ、「GitHub から取る」のボタンを見せる。勝手には切り替えない
//! - 本体に入っているパックと、あとから入れたパックは、版の新しいほうをサーバーが使う。消せるのは、あとから入れたものだけ
//! - サーバーがパックを読むのは起動のときだけなので、入れたあとに止める(次に打つキーで起動する)。ほかのアプリで打っている
//!   途中に止めないように、この画面が前に出ているときだけ。そうでなければ「使う」のボタンを見せる

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::*;
use kinamoci_dict::{Connection, Dictionary};
use kinamoci_ipc::protocol::{DictionaryInfo, pack_version};
use kinamoci_ipc::settings;
use kinamoci_update::http::HttpError;
use kinamoci_update::pack::{self, Host, Index, Pack, PackError, Source, Track};
use kinamoci_update::{ModelError, VerifyError};

use crate::controls::{self, Click};
use crate::theme;
use crate::window::{connect, note, row};
use crate::worker::Command;

/// 入れ替えられるパック(サーバーの `REPLACEABLE_PACKS` と同じ)と、画面の名前
const PACKS: [(&str, &str); 6] = [
    ("names", "固有名詞"),
    ("literature", "文学"),
    ("otaku", "オタク"),
    ("law", "法律"),
    ("it", "IT"),
    ("medical", "医療"),
];
/// サーバーを止めてから、パックのファイルを放すまで待つ時間
const RELEASE_WAIT: Duration = Duration::from_secs(5);

/// この PC にあるパックの版
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Local {
    /// KinaMoci と一緒に入ったもの
    bundled: Option<u32>,
    /// あとから入れたもの
    installed: Option<u32>,
}

impl Local {
    fn look(data_dir: &Path, packs_dir: Option<&Path>, id: &str) -> Self {
        let bundled = Dictionary::open_without_surface_check(&data_dir.join(format!("{id}.kmdic")))
            .ok()
            .map(|d| pack_version(&serde_json::from_str(d.meta_json()).unwrap_or_default()));
        Self {
            bundled,
            installed: packs_dir.and_then(|dir| pack::installed_version(dir, id)),
        }
    }

    fn newest(&self) -> Option<u32> {
        self.bundled.max(self.installed)
    }

    /// 入れてあるのに、動いているサーバーが、まだ使っていないか。`server` は、サーバーが使っている版(止まっていれば `None`、読んでいなければ 0)
    fn waiting(&self, server: Option<u32>) -> bool {
        self.installed > self.bundled && server.is_some_and(|v| Some(v) < self.installed)
    }

    /// 今の版の説明。何もなければ `None`
    fn text(&self, server: Option<u32>) -> Option<String> {
        Some(match (self.bundled, self.installed) {
            (None, None) => return None,
            (Some(b), None) => format!("版 {b}(KinaMoci に入っているもの)"),
            (_, Some(i)) if self.waiting(server) => format!(
                "あとから入れた版 {i} は、まだ使っていません。「使う」を押しても変わらなければ、消してください"
            ),
            (Some(b), Some(i)) if i <= b => {
                format!(
                    "版 {b}(KinaMoci に入っているもの)。あとから入れた版 {i} は、もう使いません"
                )
            }
            (Some(b), Some(i)) => {
                format!("版 {i}(あとから入れたもの)。KinaMoci に入っているのは版 {b}")
            }
            (None, Some(i)) => format!("版 {i}(あとから入れたもの)"),
        })
    }

    fn remove_text(&self) -> String {
        match self.bundled {
            Some(b) => {
                format!("あとから入れたものを消します。KinaMoci に入っている版 {b} は残ります")
            }
            None => "このパックを消します。使うときは、また入れてください".into(),
        }
    }
}

/// いましていること(1 度に 1 つ)
enum Work {
    Idle,
    Checking,
    Getting {
        id: &'static str,
        got: u64,
        total: u64,
        cancel: Arc<AtomicBool>,
    },
    Removing(&'static str),
}

enum Step {
    Got(u64),
    Done(Result<(), PackError>),
}

/// 確かめの結果
struct Checked {
    index: Index,
    source: Source,
    offers: Vec<Pack>,
}

pub struct PackSection {
    packs_dir: Option<PathBuf>,
    local: [Local; PACKS.len()],
    /// サーバーが使っている版。止まっていれば `None`
    server: Option<[u32; PACKS.len()]>,
    work: Work,
    checked: Option<Checked>,
    confirm_remove: Option<&'static str>,
    message: Option<String>,
    error: Option<String>,
    /// 「GitHub から取る」を見せるか
    github: bool,
    /// この画面が前に出ているか
    active: bool,
    commands: Sender<Command>,
}

impl PackSection {
    pub fn new(commands: Sender<Command>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // ほかの設定画面で入れたり消したりして戻ったときに、見直す
        cx.observe_window_activation(window, |section, window, cx| {
            section.active = window.is_window_active();
            if section.active {
                section.look();
                cx.notify();
            }
        })
        .detach();
        let mut section = Self {
            packs_dir: settings::packs_dir(),
            local: Default::default(),
            server: None,
            work: Work::Idle,
            checked: None,
            confirm_remove: None,
            message: None,
            error: None,
            github: false,
            active: window.is_window_active(),
            commands,
        };
        section.look();
        section
    }

    fn look(&mut self) {
        let data_dir = settings::installed_data_dir();
        self.local = PACKS.map(|(id, _)| Local::look(&data_dir, self.packs_dir.as_deref(), id));
    }

    /// ほかのページに移った(ダウンロードは続ける)。
    pub fn leave(&mut self) {
        self.confirm_remove = None;
        self.message = None;
    }

    /// サーバーの状態が届いた。
    pub fn set_server(&mut self, dictionaries: &[DictionaryInfo], cx: &mut Context<Self>) {
        let server = (!dictionaries.is_empty()).then(|| {
            PACKS.map(|(id, _)| {
                dictionaries
                    .iter()
                    .find(|d| d.id == id)
                    .map_or(0, |d| d.pack_version)
            })
        });
        if self.server != server {
            self.server = server;
            cx.notify();
        }
    }

    fn at(&self, id: &str) -> Option<(usize, &'static str)> {
        let i = PACKS.iter().position(|p| p.0 == id)?;
        Some((i, PACKS[i].1))
    }

    /// 一覧にある、今より新しいもの
    fn offer(&self, id: &str) -> Option<&Pack> {
        let (i, _) = self.at(id)?;
        self.checked
            .as_ref()?
            .offers
            .iter()
            .find(|p| p.id == id && Some(p.pack_version) > self.local[i].newest())
    }

    /// サーバーが読んでいなくても、一覧に行を出すか(入れられる、または、消せるパック)
    pub fn shows(&self, id: &str) -> bool {
        self.offer(id).is_some()
            || self
                .at(id)
                .is_some_and(|(i, _)| self.local[i].installed.is_some())
    }

    /// パックの行の、説明の下に足す文。
    pub fn detail(&self, id: &str) -> Option<String> {
        let (i, _) = self.at(id)?;
        let local = &self.local[i];
        match &self.work {
            Work::Getting {
                id: getting,
                got,
                total,
                cancel,
            } if *getting == id => {
                return Some(getting_text(*got, *total, cancel.load(Ordering::Relaxed)));
            }
            Work::Removing(removing) if *removing == id => return Some("消しています…".into()),
            _ => {}
        }
        if self.confirm_remove == Some(PACKS[i].0) {
            return Some(local.remove_text());
        }
        let offer = self.offer(id).map(offer_text);
        let lines: Vec<_> = local
            .text(self.server.map(|s| s[i]))
            .into_iter()
            .chain(offer)
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// パックの行の右に出すボタン。`on` は、そのパックのスイッチ。
    pub fn buttons(&self, id: &str, on: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((i, _)) = self.at(id) else {
            return Vec::new();
        };
        let id = PACKS[i].0;
        let key = |what: &str| SharedString::from(format!("pack-{what}-{id}"));
        if let Work::Getting {
            id: getting,
            cancel,
            ..
        } = &self.work
            && *getting == id
        {
            let cancel = Arc::clone(cancel);
            return vec![controls::button(
                key("cancel"),
                "やめる",
                false,
                Self::tap(cx, true, move |_, cx| {
                    cancel.store(true, Ordering::Relaxed);
                    cx.notify();
                }),
            )];
        }
        let idle = matches!(self.work, Work::Idle);
        if self.confirm_remove == Some(id) {
            return vec![
                controls::button(
                    key("keep"),
                    "やめる",
                    false,
                    Self::tap(cx, true, |section, cx| {
                        section.confirm_remove = None;
                        cx.notify();
                    }),
                ),
                controls::button(
                    key("remove"),
                    "消す",
                    true,
                    Self::tap(cx, idle, move |section, cx| section.remove(id, cx)),
                ),
            ];
        }
        let mut buttons = Vec::new();
        if self.local[i].installed.is_some() {
            buttons.push(controls::button(
                key("ask"),
                "消す…",
                false,
                Self::tap(cx, idle, move |section, cx| {
                    section.confirm_remove = Some(id);
                    cx.notify();
                }),
            ));
        }
        if self.local[i].waiting(self.server.map(|s| s[i])) {
            buttons.push(controls::button(
                key("use"),
                "使う",
                false,
                Self::tap(cx, idle, |section, cx| {
                    section.message = None;
                    let _ = section.commands.send(Command::Restart);
                    cx.notify();
                }),
            ));
        }
        if self.offer(id).is_some() {
            let label = match self.local[i].newest() {
                Some(_) => "新しくする",
                None => "入れる",
            };
            buttons.push(controls::button(
                key("get"),
                label,
                true,
                Self::tap(cx, idle, move |section, cx| section.install(id, on, cx)),
            ));
        }
        buttons
    }

    /// パックの行の下に出す、「確かめる」の行と、結果の文。
    pub fn footer(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // ダウンロードの部品は、Windows だけで動く(Linux のパックは、本体の更新で新しくなる)
        if !cfg!(windows) {
            return Vec::new();
        }
        let idle = matches!(self.work, Work::Idle);
        let text = if matches!(self.work, Work::Checking) {
            "確かめています…".to_string()
        } else if let Some(checked) = &self.checked {
            let new = PACKS.iter().filter(|p| self.offer(p.0).is_some()).count();
            checked_text(new, checked.source, checked.index.generated())
        } else {
            "固有名詞・文学・オタクの新しい版を、pkg.kinamoci.app で確かめる。押したときだけ、つなぎます".into()
        };
        let mut rows = vec![row(
            "新しいパックを確かめる",
            text,
            controls::button(
                "packs-check",
                "確かめる",
                false,
                Self::tap(cx, idle, |section, cx| section.check(Source::Pkg, cx)),
            ),
        )];
        if let Some(error) = &self.error {
            rows.push(line(error.clone(), theme::bad()));
        }
        if self.github {
            rows.push(row(
                "GitHub から取る",
                "同じパックを、GitHub のリリースから取ります。本物かどうかは、同じように確かめます",
                controls::button(
                    "packs-github",
                    "GitHub から取る",
                    false,
                    Self::tap(cx, idle, |section, cx| section.check(Source::GitHub, cx)),
                ),
            ));
        }
        if let Some(message) = &self.message {
            rows.push(line(message.clone(), theme::text_sub()));
        }
        if matches!(self.work, Work::Getting { .. }) {
            rows.push(line(
                "ほかのページを開いても続きます。設定画面を閉じると止まり、次は続きから始めます",
                theme::text_sub(),
            ));
        }
        rows
    }

    fn tap(
        cx: &mut Context<Self>,
        enabled: bool,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Option<Click> {
        enabled.then(|| -> Click { Box::new(cx.listener(move |section, _, _, cx| f(section, cx))) })
    }

    /// 始める前に、前の結果の文を片付けて、置き場所を返す。ほかのことをしていれば `None`
    fn begin(&mut self, cx: &mut Context<Self>) -> Option<PathBuf> {
        if !matches!(self.work, Work::Idle) {
            return None;
        }
        self.confirm_remove = None;
        self.message = None;
        self.error = None;
        self.github = false;
        if self.packs_dir.is_none() {
            self.error = Some("置き場所(LOCALAPPDATA)が分かりません".into());
        }
        cx.notify();
        self.packs_dir.clone()
    }

    fn fail(&mut self, source: Source, error: &PackError) {
        self.error = explain(source, error);
        self.github = source == Source::Pkg && error.suggests_github();
    }

    fn check(&mut self, source: Source, cx: &mut Context<Self>) {
        let Some(dir) = self.begin(cx) else {
            return;
        };
        self.checked = None;
        self.work = Work::Checking;
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(fetch(source, &dir));
        });
        cx.spawn(async move |section, cx| {
            let result = result.await;
            let _ = section.update(cx, |section, cx| {
                section.work = Work::Idle;
                section.look();
                match result {
                    Ok(Ok(checked)) => section.checked = Some(checked),
                    Ok(Err(e)) => section.fail(source, &e),
                    Err(_) => section.error = Some("確かめられませんでした".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install(&mut self, id: &'static str, on: bool, cx: &mut Context<Self>) {
        let Some(pack) = self.offer(id).cloned() else {
            return;
        };
        let Some(checked) = &self.checked else {
            return;
        };
        let (index, source) = (checked.index.clone(), checked.source);
        let Some(dir) = self.begin(cx) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.work = Work::Getting {
            id,
            got: 0,
            total: pack.size,
            cancel: Arc::clone(&cancel),
        };
        let version = pack.pack_version;
        let (steps, mut incoming) = unbounded();
        std::thread::spawn(move || {
            let mut shown = 0;
            let result = index.install(&pack, &dir, &cancel, &mut |got| {
                // 描き直しは、0.5 MB ごとと、取り終わったとき
                if got / 500_000 != shown / 500_000 || got == pack.size {
                    shown = got;
                    let _ = steps.unbounded_send(Step::Got(got));
                }
            });
            let _ = steps.unbounded_send(Step::Done(result.map(|_| ())));
        });
        cx.spawn(async move |section, cx| {
            let mut finished = false;
            while let Some(step) = incoming.next().await {
                finished |= matches!(step, Step::Done(_));
                let updated = section.update(cx, |section, cx| {
                    match step {
                        Step::Got(n) => {
                            if let Work::Getting { got, .. } = &mut section.work {
                                *got = n;
                            }
                        }
                        Step::Done(result) => section.installed(id, version, on, source, result),
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }
            // 途中で止まってしまっても、ボタンを押せるように戻す
            if !finished {
                let _ = section.update(cx, |section, cx| {
                    section.work = Work::Idle;
                    section.error = Some("入れられませんでした".into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn installed(
        &mut self,
        id: &'static str,
        version: u32,
        on: bool,
        source: Source,
        result: Result<(), PackError>,
    ) {
        self.work = Work::Idle;
        self.look();
        if let Err(e) = result {
            self.fail(source, &e);
            return;
        }
        let name = self.at(id).map_or(id, |(_, name)| name);
        if self.active {
            let _ = self.commands.send(Command::Restart);
        }
        self.message = Some(installed_text(name, version, on, self.active));
    }

    fn remove(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let Some(dir) = self.begin(cx) else {
            return;
        };
        self.work = Work::Removing(id);
        let (done, result) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(remove_with(
                || pack::remove(&dir, id),
                || {
                    let _ = connect().and_then(|mut client| client.shutdown());
                },
                RELEASE_WAIT,
            ));
        });
        cx.spawn(async move |section, cx| {
            let result = result.await;
            let _ = section.update(cx, |section, cx| {
                section.work = Work::Idle;
                section.look();
                match result {
                    Ok(Ok(())) => {
                        let name = section.at(id).map_or(id, |(_, name)| name);
                        section.message = Some(format!("あとから入れた{name}のパックを消しました"));
                    }
                    Ok(Err(e)) => section.error = explain(Source::Pkg, &e),
                    Err(_) => section.error = Some("消せませんでした".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// 消す。サーバーが使っていれば、止めて(`release`)、放すのを待ってから消す。
fn remove_with(
    remove: impl Fn() -> Result<(), PackError>,
    release: impl Fn(),
    wait: Duration,
) -> Result<(), PackError> {
    let in_use = |r: &Result<(), PackError>| matches!(r, Err(PackError::Fetch(ModelError::InUse)));
    let mut result = remove();
    if in_use(&result) {
        release();
        let started = Instant::now();
        while in_use(&result) && started.elapsed() < wait {
            std::thread::sleep(Duration::from_millis(100));
            result = remove();
        }
    }
    result
}

/// 一覧を取って確かめ、この PC で使えるものを選ぶ(つなぐので、画面のスレッドでは呼ばない)。
fn fetch(source: Source, packs_dir: &Path) -> Result<Checked, PackError> {
    // つなぐ前に、この PC の品詞の体系を読む
    let connection = Connection::open(&settings::installed_data_dir().join("mozc.kmcon"))
        .map_err(|e| PackError::BadPack(format!("KinaMoci の連接表を開けません: {e}")))?;
    let host = Host {
        version: kinamoci_update::current_version(),
        pos_system_id: connection.pos_system_id(),
    };
    let index = Index::fetch(source, Track::of(&host.version), packs_dir)?;
    let offers = index
        .offers(&PACKS.map(|p| p.0), &host)
        .into_iter()
        .cloned()
        .collect();
    Ok(Checked {
        index,
        source,
        offers,
    })
}

fn site(source: Source) -> &'static str {
    match source {
        Source::Pkg => "pkg.kinamoci.app",
        Source::GitHub => "GitHub",
    }
}

fn size_text(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{} KB", bytes.div_ceil(1000))
    } else {
        format!("{} MB", (bytes + 500_000) / 1_000_000)
    }
}

fn getting_text(got: u64, total: u64, cancelled: bool) -> String {
    if cancelled {
        "やめています…".into()
    } else if got >= total {
        "本物か確かめています…".into()
    } else {
        format!(
            "ダウンロードしています… {} / {}",
            size_text(got),
            size_text(total)
        )
    }
}

fn offer_text(pack: &Pack) -> String {
    let mut text = format!(
        "新しい版 {} があります({}。ライセンス: {}",
        pack.pack_version,
        size_text(pack.size),
        pack.license
    );
    if !pack.sources.is_empty() {
        let names: Vec<_> = pack.sources.iter().map(|s| s.name.as_str()).collect();
        text.push_str(&format!("。出どころ: {}", names.join("、")));
    }
    text + ")"
}

fn checked_text(new: usize, source: Source, generated: &str) -> String {
    let found = match new {
        0 => "新しいパックはありません".to_string(),
        n => format!("新しいパックが {n} つあります"),
    };
    // 2027-01-10T00:00:00Z の、日付だけ
    let date = generated.get(..10).unwrap_or(generated);
    format!("{found}({} の {date} の一覧)", site(source))
}

fn installed_text(name: &str, version: u32, on: bool, restarted: bool) -> String {
    let next = match (restarted, on) {
        (false, _) => "「使う」を押すと、使い始めます",
        (true, true) => "次に打つキーから使います",
        (true, false) => "使うときは、スイッチをオンにしてください",
    };
    format!("{name}の版 {version} を入れました。{next}")
}

/// できなかったわけを、画面の文にする。やめたときは `None`。
fn explain(source: Source, error: &PackError) -> Option<String> {
    let site = site(source);
    Some(match error {
        PackError::Fetch(e) => match e {
            ModelError::Cancelled => return None,
            ModelError::Http(HttpError::Network(_)) => {
                format!("{site} につながりません。今あるパックは、そのまま使えます")
            }
            ModelError::Http(HttpError::Status(s)) => {
                format!("{site} から受け取れませんでした(応答 {s})。今あるパックは、そのまま使えます")
            }
            ModelError::Http(e) => format!("{site} から受け取れませんでした({e})"),
            ModelError::Verify(VerifyError::TrustRootOutdated(_)) => {
                "確かめるための鍵が古いようで、本物か確かめられませんでした。KinaMoci を新しい版にしてから、もう一度試してください".into()
            }
            ModelError::Verify(e) => {
                format!("本物だと確かめられなかったので、使いません({e})")
            }
            ModelError::DiskFull => {
                "ディスクの空きが足りません。空きを増やしてから、もう一度試してください".into()
            }
            ModelError::InUse => {
                "パックを使っている最中です。少し待ってから、もう一度試してください".into()
            }
            ModelError::Busy => "ほかの設定画面で、ダウンロードしています".into(),
            ModelError::Io(e) => format!("ファイルを変えられませんでした: {e}"),
        },
        PackError::BadIndex(e) => format!("パックの一覧を読めないので、使いません({e})"),
        PackError::NewerFormat => {
            "この版の KinaMoci では、パックの一覧を読めません。KinaMoci を新しい版にしてください"
                .into()
        }
        PackError::Stale => {
            "前に見たものより古い一覧が届いたので、使いません。しばらくしてから、もう一度試してください"
                .into()
        }
        PackError::NoRelease => "GitHub に、パックがまだありません".into(),
        PackError::BadPack(e) => format!("この PC では使えないので、入れませんでした({e})"),
    })
}

/// 行の下に出す文(長ければ折り返す)。
fn line(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .px(px(10.))
        .child(note(text, color))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // GPUI の `test` と名前がぶつかるので、使うものだけを読み込む
    use std::cell::Cell;
    use std::time::Duration;

    use super::{
        HttpError, Local, ModelError, PackError, Source, VerifyError, checked_text, explain,
        getting_text, installed_text, remove_with, size_text,
    };

    fn local(bundled: Option<u32>, installed: Option<u32>) -> Local {
        Local { bundled, installed }
    }

    #[cfg(windows)]
    #[test]
    fn サーバーが入れ替えられるパックと同じ() {
        assert_eq!(
            super::PACKS.map(|p| p.0),
            kinamoci_server::engine::REPLACEABLE_PACKS
        );
    }

    #[test]
    fn 版の見せ方() {
        let text = |b, i, server| local(b, i).text(server).unwrap_or_default();
        assert_eq!(text(None, None, None), "");
        assert_eq!(
            text(Some(1), None, Some(1)),
            "版 1(KinaMoci に入っているもの)"
        );
        // あとから入れたほうが新しい。止まっているサーバーは、次に起動すると使う
        for server in [None, Some(2)] {
            let newer = text(Some(1), Some(2), server);
            assert!(newer.starts_with("版 2(あとから入れたもの)"), "{newer}");
            assert!(newer.ends_with("版 1"), "{newer}");
        }
        // 動いているサーバーが、まだ前の版か、読んでいない
        assert!(text(Some(1), Some(2), Some(1)).contains("まだ使っていません"));
        assert!(text(None, Some(1), Some(0)).contains("まだ使っていません"));
        // 本体を新しくして、追い付いた・追い越した
        for bundled in [2, 3] {
            let older = text(Some(bundled), Some(2), Some(bundled));
            assert!(older.contains("KinaMoci に入っているもの"), "{older}");
            assert!(older.contains("もう使いません"), "{older}");
            assert!(!local(Some(bundled), Some(2)).waiting(Some(bundled)));
        }
        assert!(
            local(Some(1), Some(2))
                .remove_text()
                .contains("版 1 は残ります")
        );
        assert!(!local(None, Some(2)).remove_text().contains("残ります"));
    }

    #[test]
    fn 進みと結果の文() {
        assert_eq!(size_text(1_760), "2 KB");
        assert_eq!(size_text(12_075_921), "12 MB");
        assert!(getting_text(3_000_000, 12_000_000, false).contains("3 MB / 12 MB"));
        assert!(getting_text(12_000_000, 12_000_000, false).contains("確かめています"));
        assert!(getting_text(1, 2, true).contains("やめています"));
        assert_eq!(
            checked_text(2, Source::Pkg, "2027-01-10T00:00:00Z"),
            "新しいパックが 2 つあります(pkg.kinamoci.app の 2027-01-10 の一覧)"
        );
        assert!(checked_text(0, Source::GitHub, "").starts_with("新しいパックはありません"));
        assert!(installed_text("文学", 2, true, true).contains("次に打つキー"));
        assert!(installed_text("文学", 2, false, true).contains("スイッチ"));
        assert!(installed_text("文学", 2, true, false).contains("「使う」"));
    }

    #[test]
    fn できなかったときの文() {
        let pkg = |e: ModelError| explain(Source::Pkg, &e.into());
        assert_eq!(pkg(ModelError::Cancelled), None);
        let network = || ModelError::Http(HttpError::Network("x".into()));
        assert!(pkg(network()).unwrap().starts_with("pkg.kinamoci.app に"));
        let github = explain(Source::GitHub, &network().into()).unwrap();
        assert!(github.starts_with("GitHub に"), "{github}");
        let forged = ModelError::Verify(VerifyError::HashMismatch);
        assert!(pkg(forged).unwrap().contains("使いません"));
        let old = ModelError::Verify(VerifyError::TrustRootOutdated("x".into()));
        assert!(pkg(old).unwrap().contains("新しい版"));
    }

    #[test]
    fn 使っているパックは_サーバーを止めてから消す() {
        let in_use = || Err(PackError::Fetch(ModelError::InUse));
        let (tries, stopped) = (Cell::new(0), Cell::new(0));
        let run = |busy: u32, wait| {
            tries.set(0);
            stopped.set(0);
            let remove = || {
                tries.set(tries.get() + 1);
                if tries.get() <= busy {
                    in_use()
                } else {
                    Ok(())
                }
            };
            remove_with(remove, || stopped.set(stopped.get() + 1), wait)
        };
        // 使っていなければ、止めない
        assert!(run(0, Duration::from_secs(5)).is_ok());
        assert_eq!((tries.get(), stopped.get()), (1, 0));
        assert!(run(2, Duration::from_secs(5)).is_ok());
        assert_eq!((tries.get(), stopped.get()), (3, 1));
        assert!(run(u32::MAX, Duration::from_millis(150)).is_err());
        assert_eq!(stopped.get(), 1);
    }
}

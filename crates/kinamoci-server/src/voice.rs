//! 音声入力のプロセス(`kinamoci-voice`)の起動・見張り・やり取り(`docs/dev/voice-input.md`)。
//!
//! - 使うときだけ起動する。使わなくなれば、プロセスが自分で終わる(メモリも戻る)
//! - 頼む側([`Voice::start`]・[`Ticket`])は、待たない。やり取りは専用のスレッドが行い、様子は [`Ticket::view`] で見る
//! - マイクは 1 つなので、音声入力は、全部のアプリを合わせて 1 つだけ。新しく始めると、前のものは、そこまでの文で終わる
//! - [`Ticket`] を捨てると、録音も認識もやめる(アプリが閉じた・切り替わったときに、マイクが残らないように)
//!
//! **認識した文は、ログに書かない。**

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::log;
use crate::zenz::Launch;

/// DLL が、様子を聞きに来る間隔(ミリ秒)。
pub const POLL_MS: u32 = 100;

/// 聞き始めてから最初の文字が出るまでの、聞きに来る間隔(ミリ秒)。早く見せるため、短くする。
pub const FIRST_POLL_MS: u32 = 30;

/// マイクの音が、これより長く届かなければ、あきらめる。
const START_LIMIT: Duration = Duration::from_secs(30);

/// 話し終わってから、これより長く終わらなければ、固まったとみなす(モデルの読み込みを待つ時間も入る)。
const FINISH_LIMIT: Duration = Duration::from_secs(90);

const NOT_INSTALLED: &str = "音声入力のモデルがありません";
const BROKEN: &str = "音声入力が止まりました。もう一度試してください";

/// `exe` で、`model`(フォルダ)を使う。
pub fn launch(exe: PathBuf, model: &Path) -> Launch {
    Launch {
        needs: [
            "config.json",
            "encoder.onnx",
            "encoder_weights.bin",
            "decoder_step.onnx",
            "decoder_joint.onnx",
            "mel_window.f32",
            "mel_filterbank.f32",
            "tokenizer.json",
            "vocab.json",
        ]
        .map(|name| model.join(name))
        .into_iter()
        .chain([exe.with_file_name("onnxruntime.dll")])
        .collect(),
        program: exe,
        args: vec!["--model".into(), model.into()],
        envs: Vec::new(),
    }
}

/// どこまで進んだか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// マイクを開いている
    Preparing,
    /// 聞いている
    Listening,
    /// 話し終わった。残りを文にしている
    Finishing,
    Done,
}

/// いまの様子。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub stage: Stage,
    /// モデルの読み込みが終わったか(終わるまで、文は出ない)
    pub ready: bool,
    /// ここまでの文
    pub text: String,
    /// うまくいかなかった理由(使う人に見せる)
    pub problem: Option<String>,
}

struct Progress {
    view: View,
    /// いまの段階になった時刻
    since: Instant,
}

impl Progress {
    fn enter(&mut self, stage: Stage) {
        self.view.stage = stage;
        self.since = Instant::now();
    }

    fn fail(&mut self, problem: &str) {
        if self.view.stage != Stage::Done {
            self.view.problem.get_or_insert_with(|| problem.to_string());
            self.enter(Stage::Done);
        }
    }
}

type Shared = Arc<Mutex<Progress>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// いまの音声入力(番号と様子)。
type Current = Arc<Mutex<Option<(u64, Shared)>>>;

struct Start {
    id: u64,
    progress: Shared,
    launch: Launch,
    mic: Option<String>,
    clean: bool,
}

enum Order {
    Start(Start),
    Stop(u64),
    Cancel(u64),
    /// 固まったので、止める
    Kill(u64),
    /// この番号のプロセスが終わった
    Lost(u64),
    Quit,
}

/// 音声入力の、管理の窓口。
#[derive(Default)]
pub struct Voice {
    inner: Mutex<Inner>,
    current: Current,
}

#[derive(Default)]
struct Inner {
    launch: Option<Launch>,
    orders: Option<Sender<Order>>,
    last_id: u64,
}

impl Drop for Voice {
    fn drop(&mut self) {
        if let Some(orders) = &lock(&self.inner).orders {
            let _ = orders.send(Order::Quit);
        }
    }
}

/// 始めた音声入力。捨てると、やめる。
pub struct Ticket {
    id: u64,
    progress: Shared,
    orders: Option<Sender<Order>>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.order(Order::Cancel(self.id));
    }
}

impl Ticket {
    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
        }
    }

    /// 話し終わり。残りを文にしてから、終わる。
    pub fn stop(&self) {
        let mut progress = lock(&self.progress);
        if matches!(progress.view.stage, Stage::Preparing | Stage::Listening) {
            progress.enter(Stage::Finishing);
            self.order(Order::Stop(self.id));
        }
    }

    pub fn view(&self) -> View {
        let mut progress = lock(&self.progress);
        let limit = match progress.view.stage {
            Stage::Preparing => START_LIMIT,
            Stage::Finishing => FINISH_LIMIT,
            Stage::Listening | Stage::Done => Duration::MAX,
        };
        if progress.since.elapsed() > limit {
            log!("voice: no answer; stopping the process");
            progress.fail(BROKEN);
            self.order(Order::Kill(self.id));
        }
        progress.view.clone()
    }
}

impl Voice {
    /// 動かすプログラムを決める(まだ動かさない)。
    pub fn configure(&self, launch: Launch) {
        lock(&self.inner).launch = Some(launch);
    }

    /// 音声入力を始める。待たない。始められなければ、理由の入った、終わったものを返す。
    pub fn start(&self, mic: Option<String>, clean: bool) -> Ticket {
        let mut inner = lock(&self.inner);
        inner.last_id += 1;
        let id = inner.last_id;
        let progress = Arc::new(Mutex::new(Progress {
            view: View {
                stage: Stage::Preparing,
                ready: false,
                text: String::new(),
                problem: None,
            },
            since: Instant::now(),
        }));
        let Some(launch) = inner.launch.clone().filter(Launch::installed) else {
            lock(&progress).fail(NOT_INSTALLED);
            return Ticket {
                id,
                progress,
                orders: None,
            };
        };
        let old = lock(&self.current).replace((id, Arc::clone(&progress)));
        if let Some((_, old)) = old {
            let mut old = lock(&old);
            if old.view.stage != Stage::Done {
                old.enter(Stage::Done);
            }
        }
        let orders = inner
            .orders
            .get_or_insert_with(|| {
                let (send, receive) = channel();
                let (own, current) = (send.clone(), Arc::clone(&self.current));
                std::thread::spawn(move || work(&receive, &own, &current));
                send
            })
            .clone();
        let _ = orders.send(Order::Start(Start {
            id,
            progress: Arc::clone(&progress),
            launch,
            mic,
            clean,
        }));
        Ticket {
            id,
            progress,
            orders: Some(orders),
        }
    }
}

/// 動いているプロセス。捨てると、止める。
struct Running {
    /// 何番目に起動したものか
    number: u64,
    child: Child,
    stdin: ChildStdin,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Running {
    fn start(
        launch: &Launch,
        number: u64,
        orders: &Sender<Order>,
        current: &Current,
    ) -> std::io::Result<Running> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .envs(launch.envs.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows::Win32::System::Threading::{
                BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW,
            };
            command.creation_flags((CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS).0);
        }
        let mut child = command.spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(std::io::Error::other("no pipes"));
        };
        let (orders, current) = (orders.clone(), Arc::clone(current));
        std::thread::spawn(move || {
            let mut ready = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(event) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                ready |= event["event"] == "ready";
                let now = lock(&current).clone();
                if let Some((id, progress)) = now {
                    receive(&event, id, ready, &mut lock(&progress));
                }
            }
            let _ = orders.send(Order::Lost(number));
        });
        Ok(Running {
            number,
            child,
            stdin,
        })
    }

    fn say(&mut self, value: &Value) -> std::io::Result<()> {
        writeln!(self.stdin, "{value}")?;
        self.stdin.flush()
    }
}

/// プロセスの答えを、いまの音声入力(番号 `id`)の様子に反映する。
fn receive(event: &Value, id: u64, ready: bool, progress: &mut Progress) {
    // 前の音声入力への答え。番号のないもの(読み込みの終わり、失敗)は、いまのものに当てる
    if event["id"].as_u64().is_some_and(|i| i != id) || progress.view.stage == Stage::Done {
        return;
    }
    progress.view.ready = ready;
    if let Some(text) = event["text"].as_str() {
        // 改行などが混ざっても、入力欄の動きを変えないように
        progress.view.text = text.chars().filter(|c| !c.is_control()).collect();
    }
    match event["event"].as_str() {
        Some("listening") if progress.view.stage == Stage::Preparing => {
            progress.enter(Stage::Listening);
        }
        Some("done") => progress.enter(Stage::Done),
        Some("error") => {
            let code = event["code"].as_str().unwrap_or("?");
            log!("voice: error {code}");
            if code.starts_with("mic_") {
                // このあと、そこまでに話した分の文と、done が来る
                progress.view.problem = event["message"].as_str().map(str::to_string);
            } else {
                progress.fail("音声入力を始められませんでした。モデルが壊れているかもしれません");
            }
        }
        _ => {}
    }
}

/// 専用のスレッド。プロセスを起動し、頼みを渡す。
fn work(orders: &Receiver<Order>, own: &Sender<Order>, current: &Current) {
    let mut running: Option<Running> = None;
    let mut job: Option<Start> = None;
    let mut launched = 0;
    // 起動してから渡すまでを、もう一度だけやり直せる(使い終わって自分で終わるところに、頼みが重なることがある)
    let mut retried = false;
    while let Ok(order) = orders.recv() {
        let begin = match order {
            Order::Quit => return,
            Order::Start(start) => {
                job = Some(start);
                retried = false;
                true
            }
            Order::Stop(id) => {
                if job.as_ref().is_some_and(|j| j.id == id)
                    && let Some(r) = running.as_mut()
                {
                    // 渡せなければ、このあと Lost が来る
                    let _ = r.say(&json!({"cmd": "stop", "id": id}));
                }
                false
            }
            Order::Cancel(id) => {
                if job.take_if(|j| j.id == id).is_some()
                    && let Some(r) = running.as_mut()
                {
                    let _ = r.say(&json!({"cmd": "cancel", "id": id}));
                }
                false
            }
            Order::Kill(id) => {
                if job.take_if(|j| j.id == id).is_some() {
                    running = None;
                }
                false
            }
            Order::Lost(number) => {
                if !running.as_ref().is_some_and(|r| r.number == number) {
                    continue;
                }
                running = None;
                let Some(start) = &job else { continue };
                let mut progress = lock(&start.progress);
                if progress.view.stage == Stage::Preparing
                    && progress.view.problem.is_none()
                    && !retried
                {
                    retried = true;
                    true
                } else {
                    if progress.view.stage != Stage::Done {
                        log!("voice: the process ended");
                    }
                    progress.fail(BROKEN);
                    false
                }
            }
        };
        let Some(start) = job.as_ref().filter(|_| begin) else {
            continue;
        };
        let request =
            json!({"cmd": "start", "id": start.id, "mic": start.mic, "clean": start.clean});
        if running.as_mut().is_some_and(|r| r.say(&request).is_ok()) {
            continue;
        }
        launched += 1;
        // 前のものを、先に止める
        running = None;
        match Running::start(&start.launch, launched, own, current) {
            Ok(mut new) => {
                let _ = new.say(&request);
                running = Some(new);
            }
            Err(e) => {
                log!("voice: cannot start ({e})");
                lock(&start.progress).fail(BROKEN);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) use crate::zenz::tests::wait_for as wait;
    use std::ffi::OsString;
    use wait as wait_for;

    const FAKE: &str = "KINAMOCI_FAKE_VOICE";

    /// にせの `kinamoci-voice`。このテストの実行ファイル自身を、環境変数を付けて動かす。
    /// マイクの id で、動きを変える。
    #[test]
    fn fake_child() {
        let Ok(mode) = std::env::var(FAKE) else {
            return;
        };
        // 1 回だけ、頼みを受け取ってすぐに終わる(使い終わって終わるところに、頼みが重なったとき)
        let once = PathBuf::from(&mode);
        println!("\n{}", json!({"event": "ready"}));
        let mut slow = false;
        for line in std::io::stdin().lock().lines() {
            let order: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let id = order["id"].as_u64().unwrap();
            if order["cmd"] == "start" {
                slow = order["mic"] == "slow";
            } else if order["cmd"] == "stop" && slow {
                std::thread::sleep(Duration::from_millis(1500));
            }
            match (order["cmd"].as_str().unwrap(), order["mic"].as_str()) {
                ("start", Some("once")) if !once.exists() => {
                    std::fs::write(&once, "").unwrap();
                    std::process::exit(0);
                }
                ("start", Some("crash")) => std::process::exit(3),
                ("start", Some("blocked")) => {
                    println!(
                        "{}",
                        json!({"event": "error", "id": id, "code": "mic_blocked", "message": "許可がない"})
                    );
                    println!(
                        "{}",
                        json!({"event": "done", "id": id, "text": "", "reason": "mic"})
                    );
                }
                ("start", _) => {
                    println!("{}", json!({"event": "listening", "id": id}));
                    let text = if order["clean"] == json!(true) {
                        "今日は"
                    } else {
                        "えー今日は"
                    };
                    println!(
                        "{}",
                        json!({"event": "text", "id": id, "text": text, "fixed": 0})
                    );
                }
                ("stop", _) => println!(
                    "{}",
                    json!({"event": "done", "id": id, "text": "今日は晴れです。", "reason": "stop"})
                ),
                _ => {}
            }
        }
        std::process::exit(0);
    }

    pub(crate) fn fake(once: &Path) -> Launch {
        Launch {
            program: std::env::current_exe().unwrap(),
            args: ["--exact", "voice::tests::fake_child", "--nocapture"]
                .map(OsString::from)
                .to_vec(),
            envs: vec![(FAKE.into(), once.into())],
            needs: Vec::new(),
        }
    }

    fn voice() -> Voice {
        let voice = Voice::default();
        voice.configure(fake(Path::new("unused")));
        voice
    }

    fn wait_text(ticket: &Ticket, text: &str) {
        wait_for(text, || ticket.view().text == text);
    }

    #[test]
    fn it_listens_until_stopped_and_starts_again_in_the_same_process() {
        let voice = voice();
        for _ in 0..2 {
            let ticket = voice.start(None, true);
            wait_text(&ticket, "今日は");
            assert_eq!(ticket.view().stage, Stage::Listening);
            ticket.stop();
            wait_for("done", || ticket.view().stage == Stage::Done);
            assert_eq!(ticket.view().text, "今日は晴れです。");
            assert_eq!(ticket.view().problem, None);
        }
        let ticket = voice.start(None, false);
        wait_text(&ticket, "えー今日は");
    }

    #[test]
    fn a_new_one_ends_the_old_one_with_its_text() {
        let voice = voice();
        let old = voice.start(None, true);
        wait_text(&old, "今日は");
        let new = voice.start(None, false);
        assert_eq!(old.view().stage, Stage::Done);
        assert_eq!(old.view().text, "今日は");
        // 前のものを捨てても、新しいものは続く
        drop(old);
        wait_text(&new, "えー今日は");
        new.stop();
        wait_text(&new, "今日は晴れです。");
    }

    #[test]
    fn a_blocked_microphone_tells_why() {
        let voice = voice();
        let ticket = voice.start(Some("blocked".into()), true);
        wait_for("done", || ticket.view().stage == Stage::Done);
        assert_eq!(ticket.view().problem.as_deref(), Some("許可がない"));
    }

    #[test]
    fn a_process_that_was_just_ending_is_started_again_once() {
        let once = std::env::temp_dir().join(format!("kinamoci-voice-once-{}", std::process::id()));
        let _ = std::fs::remove_file(&once);
        let voice = Voice::default();
        voice.configure(fake(&once));
        let ticket = voice.start(Some("once".into()), true);
        wait_text(&ticket, "今日は");
        let _ = std::fs::remove_file(&once);
        // いつも落ちるなら、あきらめて知らせる。次は、また始められる
        let ticket = voice.start(Some("crash".into()), true);
        wait_for("gives up", || ticket.view().stage == Stage::Done);
        assert_eq!(ticket.view().problem.as_deref(), Some(BROKEN));
        let ticket = voice.start(None, true);
        wait_text(&ticket, "今日は");
    }

    #[test]
    fn without_the_files_it_says_so() {
        let voice = Voice::default();
        let missing = |t: &Ticket| t.view().problem.as_deref() == Some(NOT_INSTALLED);
        assert!(missing(&voice.start(None, true)));
        voice.configure(launch("no-such.exe".into(), Path::new("no-such-model")));
        assert!(missing(&voice.start(None, true)));
    }
}

//! 少し遅れて出る補正(zenz)を作る、別のプロセス(`kinamoci-zenz`)の起動・見張り・やり取り
//! (`docs/plans/zenz-correction-plan.md`)。
//!
//! **変換を待たせない・止めない**ことを、いちばん大事にする:
//! - プロセスとのやり取りは、専用のスレッドだけが行う。頼む側([`Zenz::request`])は、置いて戻るだけ
//! - 答えは [`Ticket::poll`] で見る。待たない
//! - プロセスが落ちても、固まっても、いまの変換は続く。落ちたら立て直し、続けて失敗したらやめる
//! - 新しい頼みが来たら、まだ渡していない古い頼みは捨てる
//!
//! やり取り(1 行ずつ。UTF-8): 頼みは `<番号>\t<読み>`、答えは `<番号>\t=<表記>` か `<番号>\t-`(作れない)。
//! 作っている途中の頼みをやめさせるときは、番号のない行(`cancel`)を渡す。
//! 準備ができたら、最初に `ready`。標準入力が閉じたら、プロセスは終わる。
//!
//! **読みと答えは、ログに書かない。**

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use kinamoci_ipc::protocol::ZenzState;
use kinamoci_ipc::settings::zenz_cpu_supported;

use crate::log;

/// 変換してから、補正を出してよい時間。過ぎた補正は出さない(持ち主の決定、2026-12-24)。
pub const LIMIT: Duration = Duration::from_millis(300);

/// ライブ変換の途中で、手が止まったとみなす時間(ミリ秒。持ち主の決定、2026-12-24)。
pub const PAUSE_MS: u32 = 250;

/// ライブ変換の途中の補正を、頼んでから出してよい時間。
pub const LIVE_LIMIT: Duration = Duration::from_millis(250);

/// DLL が、最初に聞きに来るまでと、もう一度聞きに来るまでの時間(ミリ秒)。
pub const POLL_MS: u32 = 30;

/// 続けてこの回数だけ失敗したら、やめる。
const MAX_FAILURES: u32 = 3;

/// 頼みに、これより長く答えがなければ、固まったとみなして立て直す。
const STUCK: Duration = Duration::from_secs(5);

/// 動かすプログラムと引数。
#[derive(Debug, Clone)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub envs: Vec<(OsString, OsString)>,
    /// あることを確かめるファイル(プログラムのほか)
    pub needs: Vec<PathBuf>,
}

impl Launch {
    /// `exe` で、`model` を動かす。
    pub fn new(exe: PathBuf, model: &Path) -> Launch {
        let mut meta = model.as_os_str().to_owned();
        meta.push(".meta.json");
        Launch {
            program: exe,
            args: vec!["--model".into(), model.into()],
            envs: Vec::new(),
            needs: vec![model.to_path_buf(), meta.into()],
        }
    }

    pub(crate) fn installed(&self) -> bool {
        self.program.is_file() && self.needs.iter().all(|f| f.is_file())
    }
}

/// 答えの置き場所。外側の `None` は、まだ。内側の `None` は、補正なし。
type Answer = Arc<Mutex<Option<Option<String>>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// 頼んだ補正の、受け取り札。
#[derive(Debug)]
pub struct Ticket {
    /// 頼んだ読み
    pub reading: String,
    asked: Instant,
    /// 頼んでから、答えを使ってよい時間
    limit: Duration,
    answer: Answer,
}

/// [`Ticket::poll`] の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// まだ。もう一度聞く
    Waiting,
    Done(String),
    /// 補正はない(作れなかった、時間を過ぎた、プロセスが落ちた)
    Nothing,
}

impl Ticket {
    /// 答えが来たか。時間の限りを過ぎていたら、来ていても使わない。
    pub fn poll(&self) -> Poll {
        if self.asked.elapsed() > self.limit {
            return Poll::Nothing;
        }
        match &*lock(&self.answer) {
            None => Poll::Waiting,
            Some(Some(text)) => Poll::Done(text.clone()),
            Some(None) => Poll::Nothing,
        }
    }
}

struct Job {
    reading: String,
    answer: Answer,
}

struct Slot {
    /// 動かし方の候補(モデルの場所ごと。先にあるものを使う)
    launches: Vec<Launch>,
    /// オンにしたときに選んだもの
    launch: Option<Launch>,
    on: bool,
    /// オンにした直後(専用のスレッドが、失敗の回数を 0 に戻して、起動し直す)
    fresh: bool,
    quit: bool,
    state: ZenzState,
    /// まだプロセスに渡していない頼み(いちばん新しい 1 つだけ)
    job: Option<Job>,
    /// 作っている途中の補正を、やめさせる
    cancel: bool,
    /// 専用のスレッドを作ったか
    working: bool,
}

struct Shared {
    slot: Mutex<Slot>,
    changed: Condvar,
}

/// 補正を作るプロセスの、管理の窓口。
pub struct Zenz {
    shared: Arc<Shared>,
}

impl Default for Zenz {
    fn default() -> Zenz {
        Zenz {
            shared: Arc::new(Shared {
                slot: Mutex::new(Slot {
                    launches: Vec::new(),
                    launch: None,
                    on: false,
                    fresh: false,
                    quit: false,
                    state: ZenzState::Off,
                    job: None,
                    cancel: false,
                    working: false,
                }),
                changed: Condvar::new(),
            }),
        }
    }
}

impl Drop for Zenz {
    fn drop(&mut self) {
        lock(&self.shared.slot).quit = true;
        self.shared.changed.notify_all();
    }
}

impl Zenz {
    /// 動かすプログラムの候補を決める(まだ動かさない)。ファイルがそろっている、最初のものを使う。
    pub fn configure(&self, launches: Vec<Launch>) {
        lock(&self.shared.slot).launches = launches;
    }

    /// 設定に合わせて、動かす・止める。何度呼んでもよい(動かせなかったときは、ファイルを見直す)。
    pub fn set_enabled(&self, enabled: bool) {
        let mut slot = lock(&self.shared.slot);
        if !enabled {
            if slot.on {
                slot.on = false;
                self.shared.changed.notify_all();
            }
            slot.state = ZenzState::Off;
            return;
        }
        if slot.on {
            return;
        }
        let before = slot.state;
        slot.state = if !zenz_cpu_supported() {
            ZenzState::UnsupportedCpu
        } else if let Some(launch) = slot.launches.iter().find(|l| l.installed()).cloned() {
            slot.launch = Some(launch);
            slot.on = true;
            slot.fresh = true;
            ZenzState::Starting
        } else {
            ZenzState::NotInstalled
        };
        if slot.state != before {
            log!("zenz: {:?}", slot.state);
        }
        if !slot.on {
            return;
        }
        if !slot.working {
            slot.working = true;
            let shared = Arc::clone(&self.shared);
            std::thread::spawn(move || work(&shared));
        }
        self.shared.changed.notify_all();
    }

    pub fn state(&self) -> ZenzState {
        lock(&self.shared.slot).state
    }

    /// 頼んだ補正が、もう要らない(キーが来た)。作っている途中なら、やめさせる。待たない。
    pub fn cancel(&self, ticket: &Ticket) {
        if lock(&ticket.answer).is_some() {
            return;
        }
        let mut slot = lock(&self.shared.slot);
        match &slot.job {
            // まだ渡していない
            Some(job) if Arc::ptr_eq(&job.answer, &ticket.answer) => slot.job = None,
            // もっと新しい頼みがある。渡せば、古いものは止まる
            Some(_) => {}
            None => {
                slot.cancel = true;
                self.shared.changed.notify_all();
            }
        }
    }

    /// 補正を頼む。答えは、`limit` の間だけ使える。使えないときは `None`。待たない。
    pub fn request(&self, reading: &str, limit: Duration) -> Option<Ticket> {
        let mut slot = lock(&self.shared.slot);
        if !slot.on || !matches!(slot.state, ZenzState::Ready | ZenzState::Starting) {
            return None;
        }
        // 1 行で渡すので、改行や区切りのある読みは頼まない
        if reading.is_empty() || reading.contains(char::is_control) {
            return None;
        }
        let answer = Answer::default();
        let old = slot.job.replace(Job {
            reading: reading.to_string(),
            answer: Arc::clone(&answer),
        });
        if let Some(old) = old {
            *lock(&old.answer) = Some(None);
        }
        self.shared.changed.notify_all();
        Some(Ticket {
            reading: reading.to_string(),
            asked: Instant::now(),
            limit,
            answer,
        })
    }
}

/// 渡して、答えを待っている頼み(番号の順)。
#[derive(Default)]
struct Waiting {
    jobs: BTreeMap<u64, (Instant, Answer)>,
    /// 1 度でも答えたか(続けて失敗した回数を、数え直すため)
    answered: bool,
    /// 標準出力が閉じた(プロセスが終わった)
    closed: bool,
}

/// 動いているプロセス。捨てると、止める。
struct Running {
    child: Child,
    stdin: ChildStdin,
    waiting: Arc<Mutex<Waiting>>,
    next_id: u64,
}

impl Running {
    fn start(launch: &Launch, shared: &Arc<Shared>) -> io::Result<Running> {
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
            // 窓を出さない。打鍵の邪魔をしないように、優先度を下げる
            command.creation_flags((CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS).0);
        }
        let mut child = command.spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(io::Error::other("no pipes"));
        };
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        let reader = Arc::clone(&waiting);
        let shared = Arc::clone(shared);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line == "ready" {
                    let mut slot = lock(&shared.slot);
                    if slot.on && slot.state == ZenzState::Starting {
                        slot.state = ZenzState::Ready;
                        log!("zenz: ready");
                    }
                } else if let Some((id, answer)) = parse_answer(&line) {
                    let mut waiting = lock(&reader);
                    waiting.answered = true;
                    if let Some((_, slot)) = waiting.jobs.remove(&id) {
                        *lock(&slot) = Some(answer);
                    }
                }
            }
            {
                let mut waiting = lock(&reader);
                waiting.closed = true;
                for (_, answer) in std::mem::take(&mut waiting.jobs).into_values() {
                    *lock(&answer) = Some(None);
                }
            }
            // 管理のスレッドを起こす(ロックを取ってから知らせる。見たあと・眠る前に来た知らせを、落とさない)
            let _slot = lock(&shared.slot);
            shared.changed.notify_all();
        });
        Ok(Running {
            child,
            stdin,
            waiting,
            next_id: 1,
        })
    }

    fn closed(&self) -> bool {
        lock(&self.waiting).closed
    }

    fn stuck(&self) -> bool {
        let waiting = lock(&self.waiting);
        waiting
            .jobs
            .first_key_value()
            .is_some_and(|(_, (asked, _))| asked.elapsed() > STUCK)
    }

    /// 作っている途中なら、やめさせる(番号のない行は、頼みではないが、新しい行が来ると、古い生成は止まる)。
    fn cancel(&mut self) -> io::Result<()> {
        if lock(&self.waiting).jobs.is_empty() {
            return Ok(());
        }
        self.stdin.write_all(b"cancel\n")?;
        self.stdin.flush()
    }

    /// 頼みを渡す。渡せなければ、プロセスは使えない。
    fn ask(&mut self, job: Job) -> io::Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        {
            let mut waiting = lock(&self.waiting);
            if waiting.closed {
                *lock(&job.answer) = Some(None);
                return Ok(());
            }
            waiting.jobs.insert(id, (Instant::now(), job.answer));
        }
        self.stdin
            .write_all(format!("{id}\t{}\n", job.reading).as_bytes())?;
        self.stdin.flush()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse_answer(line: &str) -> Option<(u64, Option<String>)> {
    let (id, answer) = line.split_once('\t')?;
    let answer = match answer.strip_prefix('=') {
        Some(text) => Some(text.to_string()),
        None if answer == "-" => None,
        None => return None,
    };
    Some((id.parse().ok()?, answer))
}

/// 専用のスレッド。プロセスを起動し、頼みを渡し、落ちたら立て直す。
fn work(shared: &Arc<Shared>) {
    enum Step {
        Start(Launch),
        Stop,
        Lost,
        Cancel,
        Ask(Job),
    }
    let mut running: Option<Running> = None;
    let mut failures = 0;
    loop {
        let step = {
            let mut slot = lock(&shared.slot);
            loop {
                if slot.quit {
                    return;
                }
                if std::mem::take(&mut slot.fresh) {
                    failures = 0;
                    // 切ってすぐに入れ直した
                    if running.is_some() {
                        break Step::Stop;
                    }
                }
                if !slot.on {
                    if let Some(job) = slot.job.take() {
                        *lock(&job.answer) = Some(None);
                    }
                    if running.is_some() {
                        break Step::Stop;
                    }
                } else if running.as_ref().is_some_and(Running::closed) {
                    break Step::Lost;
                } else if running.is_none() && failures < MAX_FAILURES {
                    if let Some(launch) = slot.launch.clone() {
                        slot.state = ZenzState::Starting;
                        break Step::Start(launch);
                    }
                } else if let Some(job) = slot.job.take() {
                    // 新しい頼みを渡せば、古い生成は止まる
                    slot.cancel = false;
                    break Step::Ask(job);
                } else if std::mem::take(&mut slot.cancel) {
                    break Step::Cancel;
                }
                slot = shared.changed.wait(slot).unwrap_or_else(|e| e.into_inner());
            }
        };
        let lost = match step {
            Step::Stop => {
                running = None;
                log!("zenz: stopped");
                false
            }
            Step::Start(launch) => match Running::start(&launch, shared) {
                Ok(started) => {
                    running = Some(started);
                    false
                }
                Err(e) => {
                    log!("zenz: cannot start ({e})");
                    true
                }
            },
            Step::Lost => true,
            Step::Cancel => running.as_mut().is_some_and(|r| r.cancel().is_err()),
            Step::Ask(job) => match running.as_mut() {
                Some(r) if !r.stuck() => r.ask(job).is_err(),
                // 固まっている
                Some(_) => {
                    *lock(&job.answer) = Some(None);
                    true
                }
                None => {
                    *lock(&job.answer) = Some(None);
                    false
                }
            },
        };
        if !lost {
            continue;
        }
        if running.take().is_some_and(|r| lock(&r.waiting).answered) {
            failures = 0;
        }
        failures += 1;
        let mut slot = lock(&shared.slot);
        if failures >= MAX_FAILURES && slot.on {
            slot.state = ZenzState::Failed;
            log!("zenz: failed {failures} times in a row; giving up");
        } else {
            log!("zenz: the process ended; starting it again");
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const FAKE: &str = "KINAMOCI_FAKE_ZENZ";

    /// にせの `kinamoci-zenz`。このテストの実行ファイル自身を、環境変数を付けて動かす
    /// (テストの枠組みが出す行は、読む側が無視する)。環境変数がなければ、何もしない。
    #[test]
    fn fake_child() {
        let Ok(mode) = std::env::var(FAKE) else {
            return;
        };
        if mode == "crash" {
            std::process::exit(3);
        }
        println!("\nready");
        // 答えていない頼み(取り消しで `-` を返す)
        let mut silent = None;
        for line in io::stdin().lock().lines() {
            let line = line.unwrap();
            let Some((id, reading)) = line.split_once('\t') else {
                assert_eq!(line, "cancel");
                if let Some(id) = silent.take() {
                    println!("{id}\t-");
                }
                continue;
            };
            match reading {
                "おちる" => std::process::exit(3),
                "だまる" => silent = Some(id.to_string()),
                "きょうと" => println!("{id}\t=今日と"),
                "きょうはいいてんきですね" => println!("{id}\t=きょうはいい天気ですね"),
                "ない" => println!("{id}\t-"),
                _ => println!("{id}\t={reading}!"),
            }
        }
        std::process::exit(0);
    }

    pub(crate) fn fake(mode: &str) -> Launch {
        Launch {
            program: std::env::current_exe().unwrap(),
            args: ["--exact", "zenz::tests::fake_child", "--nocapture"]
                .map(OsString::from)
                .to_vec(),
            envs: vec![(FAKE.into(), mode.into())],
            needs: Vec::new(),
        }
    }

    pub(crate) fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn started() -> Zenz {
        let zenz = Zenz::default();
        zenz.configure(vec![fake("echo")]);
        zenz.set_enabled(true);
        wait_for("ready", || zenz.state() == ZenzState::Ready);
        zenz
    }

    fn ask(zenz: &Zenz, reading: &str) -> Option<String> {
        answer(&zenz.request(reading, LIMIT).unwrap())
    }

    /// 答え(時間の限りは見ない。混んだ機械でも通るように)。
    fn answer(ticket: &Ticket) -> Option<String> {
        wait_for("answer", || lock(&ticket.answer).is_some());
        lock(&ticket.answer).clone().unwrap()
    }

    #[test]
    fn answers_come_back_for_each_request() {
        if !zenz_cpu_supported() {
            return;
        }
        let zenz = started();
        assert_eq!(ask(&zenz, "あ").as_deref(), Some("あ!"));
        assert_eq!(ask(&zenz, "ない"), None);
        assert!(zenz.request("あ\nい", LIMIT).is_none());
        zenz.set_enabled(false);
        assert_eq!(zenz.state(), ZenzState::Off);
        assert!(zenz.request("あ", LIMIT).is_none());
        // もう一度オンにすると、動く
        zenz.set_enabled(true);
        assert_eq!(ask(&zenz, "い").as_deref(), Some("い!"));
    }

    #[test]
    fn a_cancelled_request_stops_and_the_next_one_works() {
        if !zenz_cpu_supported() {
            return;
        }
        let zenz = started();
        let ticket = zenz.request("だまる", LIMIT).unwrap();
        // プロセスに渡るまで待つ(渡す前なら、渡さないだけ)
        wait_for("asked", || lock(&zenz.shared.slot).job.is_none());
        std::thread::sleep(Duration::from_millis(50));
        zenz.cancel(&ticket);
        assert_eq!(answer(&ticket), None);
        assert_eq!(ask(&zenz, "あ").as_deref(), Some("あ!"));
        // 答えたあとの取り消しは、何もしない
        let done = zenz.request("い", LIMIT).unwrap();
        assert_eq!(answer(&done).as_deref(), Some("い!"));
        zenz.cancel(&done);
        assert!(!lock(&zenz.shared.slot).cancel);
    }

    #[test]
    fn a_crash_loses_only_that_answer() {
        if !zenz_cpu_supported() {
            return;
        }
        let zenz = started();
        for _ in 0..MAX_FAILURES + 1 {
            assert_eq!(ask(&zenz, "あ").as_deref(), Some("あ!"));
            assert_eq!(ask(&zenz, "おちる"), None);
            wait_for("restart", || zenz.state() == ZenzState::Ready);
            // 落ちたことに気づく前に頼んだものは、なくなることがある
            wait_for("works again", || {
                zenz.request("い", LIMIT)
                    .is_some_and(|t| answer(&t).as_deref() == Some("い!"))
            });
        }
    }

    #[test]
    fn it_gives_up_after_failing_in_a_row_and_tries_again_when_switched_on() {
        if !zenz_cpu_supported() {
            return;
        }
        let zenz = Zenz::default();
        zenz.configure(vec![fake("crash")]);
        zenz.set_enabled(true);
        wait_for("failed", || zenz.state() == ZenzState::Failed);
        assert!(zenz.request("あ", LIMIT).is_none());
        zenz.set_enabled(true);
        assert_eq!(zenz.state(), ZenzState::Failed);
        zenz.configure(vec![fake("echo")]);
        zenz.set_enabled(false);
        zenz.set_enabled(true);
        wait_for("ready", || zenz.state() == ZenzState::Ready);
    }

    #[test]
    fn missing_files_are_reported_and_checked_again() {
        if !zenz_cpu_supported() {
            return;
        }
        let zenz = Zenz::default();
        zenz.set_enabled(true);
        assert_eq!(zenz.state(), ZenzState::NotInstalled);
        let mut launch = fake("echo");
        launch.needs = vec!["no-such-model.gguf".into()];
        zenz.configure(vec![launch.clone()]);
        zenz.set_enabled(true);
        assert_eq!(zenz.state(), ZenzState::NotInstalled);
        // 1 つ目の場所になければ、次の場所を使う
        zenz.configure(vec![launch, fake("echo"), fake("crash")]);
        zenz.set_enabled(true);
        wait_for("ready", || zenz.state() == ZenzState::Ready);
    }

    #[test]
    fn a_late_answer_is_not_used() {
        let ticket = |ago: Duration, answer: Option<Option<&str>>| Ticket {
            reading: "あ".into(),
            asked: Instant::now().checked_sub(ago).unwrap(),
            limit: LIMIT,
            answer: Arc::new(Mutex::new(answer.map(|a| a.map(str::to_string)))),
        };
        let (now, late) = (Duration::ZERO, LIMIT + Duration::from_millis(1));
        assert_eq!(ticket(now, None).poll(), Poll::Waiting);
        assert_eq!(ticket(now, Some(None)).poll(), Poll::Nothing);
        assert_eq!(
            ticket(now, Some(Some("亜"))).poll(),
            Poll::Done("亜".into())
        );
        assert_eq!(ticket(late, Some(Some("亜"))).poll(), Poll::Nothing);
        assert_eq!(ticket(late, None).poll(), Poll::Nothing);
    }
}

//! 「アプリと機能」の「アンインストール」から呼ばれる、解除のモード(`--uninstall`)。設定画面の代わりに、段階・進み具合・記録の欄の
//! 小さい画面(`uninstall_window.rs`)を出す。ここは、画面の部品に依存しない処理。
//!
//! 画面は、始める前に「解除する・やめる」と「データも消す(学習の記録・打ち間違いの記録・ユーザー辞書・ダウンロードしたモデル)」(既定はオフ)を聞く。画面を作れなければ、
//! 聞かずに解除して、学習の記録・打ち間違いの記録・ユーザー辞書・モデルは残す。
//!
//! 流れ:
//! 1. インストール先の exe(`--uninstall --lang ja|en`)は、自分を一時フォルダにコピーして起動し、すぐ終わる。
//!    解除がインストール先を消すとき、この exe が使用中にならないようにするため。
//! 2. コピー(`--uninstall --root <インストール先> --lang …`)は、インストール先の `scripts\uninstall.ps1` を窓を出さずに動かし、
//!    出力の「##種類 値」の行を画面に流し、終了コードと合わせて、結果の文を作る。画面を作れなければ、結果をメッセージで出す。
//!
//! この exe は自分では昇格しない(昇格は、管理者だけが書ける場所の uninstall.ps1 が行う)。ただし、Windows の側が、はじめから
//! 管理者権限で起動することがある。そのときは、一時フォルダ(本人の権限で書き換えられる)から動かすと危ないので、コピーは
//! `Program Files` の下に作り、次の再起動で消えるようにする。
//!
//! どんな失敗でも、必ず終わって閉じられるようにする:
//! - スクリプトには時間切れ(`SCRIPT_TIMEOUT`)がある。過ぎたら止めて、失敗として出す
//! - スクリプトが終わったら、出力の残りは少しだけ(`DRAIN_TIMEOUT`)待つ(出力の管を、ほかのプロセスが持ったままでも進む)
//! - 画面が結果を受け取らない(固まった)ときは、`UI_TIMEOUT` のあとで、結果をメッセージで出して、プロセスを終える
//! - この画面には、入力メソッドを読み込ませない。解除する KinaMoci の DLL が、この画面の中で使用中にならないようにするため

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::trace;

/// 一時フォルダに作る、コピー先のフォルダの名前の頭。
const COPY_PREFIX: &str = "KinaMoci-uninstall-";
const EXE_NAME: &str = "kinamoci-settings.exe";
/// 進み具合のバーの目盛りの数。
const STEPS: u8 = 9;
/// スクリプト全体の時間切れ(管理者の確認を待つ時間も含む。ふつうは 30 秒もかからない)。
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// スクリプトが終わったあと、出力の残りを待つ時間。
const DRAIN_TIMEOUT: Duration = Duration::from_secs(3);
/// 結果を送ってから、画面が受け取るのを待つ時間。
pub const UI_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq)]
pub struct Request {
    /// インストール先。あれば、一時フォルダのコピーとして解除を行う
    root: Option<PathBuf>,
    english: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Done,
    Warning,
    Failed,
}

/// 引数(プログラム名を除く)が `--uninstall` で始まれば、解除の指示を返す。
pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Option<Request> {
    let mut args = args.into_iter();
    if args.next()? != "--uninstall" {
        return None;
    }
    let mut request = Request {
        root: None,
        english: false,
    };
    while let Some(arg) = args.next() {
        if arg == "--root" {
            request.root = args.next().map(PathBuf::from);
        } else if arg == "--lang" {
            request.english = args.next().is_some_and(|v| v == "en");
        }
    }
    Some(request)
}

/// 終了コードを返す(0 = 解除した、または、コピーに引き継いだ)。
pub fn run(request: &Request) -> i32 {
    let english = request.english;
    trace::install_panic_hook();
    trace::log(format!(
        "start mode={}",
        if request.root.is_some() {
            "run"
        } else {
            "relaunch"
        }
    ));
    let Some(root) = &request.root else {
        return match relaunch(english) {
            Ok(()) => 0,
            Err(error) => {
                show(&start_failure(&error, english), Kind::Failed);
                1
            }
        };
    };
    disable_input_method();
    delete_own_copy_on_restart();
    crate::uninstall_window::run(root.clone(), english)
}

/// 解除して、結果の文を返す。`on_line` には、スクリプトの出力が 1 行ずつ届く。
/// `remove_data` なら、学習の記録・打ち間違いの記録・ユーザー辞書・ダウンロードしたモデルも消す。
pub fn uninstall(
    root: &Path,
    english: bool,
    remove_data: bool,
    on_line: impl FnMut(&str),
) -> (String, Kind) {
    match run_script(root, remove_data, SCRIPT_TIMEOUT, on_line) {
        Ok((output, code)) => result_message(&output, code, english),
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            (timeout_message(english), Kind::Failed)
        }
        Err(error) => (start_failure(&error, english), Kind::Failed),
    }
}

/// 画面に出すもの。描くのは `uninstall_window.rs`。
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub headline: String,
    /// 進み具合(0〜1)
    pub progress: f32,
    pub lines: Vec<String>,
    /// 解除が終わるまで、閉じられない
    pub finished: bool,
    pub english: bool,
}

impl Screen {
    pub fn new(english: bool) -> Self {
        Self {
            headline: if english {
                "Uninstalling KinaMoci..."
            } else {
                "KinaMoci を解除しています…"
            }
            .into(),
            progress: 0.0,
            lines: Vec::new(),
            finished: false,
            english,
        }
    }

    /// スクリプトの出力の 1 行を反映する。「##」で始まらない行と、知らないコードは、何もしない。
    pub fn apply(&mut self, line: &str) {
        if let Some(code) = line.strip_prefix("##STEP ") {
            if let Some((position, text)) = step_text(code, self.english) {
                self.headline = text.into();
                self.progress = f32::from(position) / f32::from(STEPS);
            }
        } else if let Some(report) = line.strip_prefix("##LOG ")
            && let Some(text) = log_text(report, self.english)
        {
            self.lines.push(text);
        }
    }

    pub fn finish(&mut self, text: &str, kind: Kind) {
        let headline = match (kind, self.english) {
            (Kind::Done, false) => "KinaMoci を解除しました",
            (Kind::Done, true) => "KinaMoci was uninstalled",
            (Kind::Warning, false) => "解除しました(注意があります)",
            (Kind::Warning, true) => "Uninstalled, with warnings",
            (Kind::Failed, false) => "解除できませんでした",
            (Kind::Failed, true) => "Could not uninstall",
        };
        self.headline = headline.into();
        if kind != Kind::Failed {
            self.progress = 1.0;
        }
        self.lines.extend(
            text.lines()
                .filter(|line| !line.is_empty())
                .map(str::to_owned),
        );
        self.finished = true;
    }
}

/// 段階の(進み具合の目盛り、文)。
fn step_text(code: &str, english: bool) -> Option<(u8, &'static str)> {
    let (position, japanese, in_english) = match code {
        "check" => (1, "この PC の状態を確かめています…", "Checking this PC..."),
        "stopserver" => (2, "サーバーを止めています…", "Stopping the server..."),
        "admin" => (
            3,
            "管理者の確認を待っています…",
            "Waiting for administrator permission...",
        ),
        "unregister" => (
            4,
            "IME の登録を消しています…",
            "Removing the input method...",
        ),
        "remove" => (6, "ファイルを消しています…", "Deleting files..."),
        "verify" => (8, "解除のあとの確認をしています…", "Verifying..."),
        _ => return None,
    };
    Some((position, if english { in_english } else { japanese }))
}

/// 「コード 名前」から、記録の欄の 1 行を作る。
fn log_text(report: &str, english: bool) -> Option<String> {
    let (code, name) = report.split_once(' ').unwrap_or((report, ""));
    let (japanese, in_english) = match code {
        "check-ime" => (
            "確認: ほかに使える日本語の入力方式があります",
            "Check: another Japanese input method is available",
        ),
        "server-stopped" => ("サーバーを止めました", "Stopped the server"),
        "admin-ok" => (
            "管理者の確認が許可されました",
            "Administrator permission granted",
        ),
        "unregistered" => (
            "登録を消しました: 入力方式(COM と TSF)",
            "Removed the input method registration (COM and TSF)",
        ),
        "task-removed" => ("ログオン時の起動を外しました", "Removed start at sign-in"),
        "update-removed" => ("更新の確かめの登録を外しました", "Removed the update check"),
        "shortcuts-removed" => (
            "スタートメニューから消しました",
            "Removed the Start menu shortcuts",
        ),
        "removed" => ("削除: ", "Deleted: "),
        "kept" => ("使用中のため残しました: ", "In use, left in place: "),
        "entry-removed" => (
            "「インストールされているアプリ」から消しました",
            "Removed from Installed apps",
        ),
        "data-removed" => (
            "学習の記録・打ち間違いの記録・ユーザー辞書・モデルを消しました",
            "Deleted the learning data, typo log, user dictionary and models",
        ),
        "selected-ok" => (
            "確認: 選択中の入力方式は使えます",
            "Check: the selected input method is usable",
        ),
        _ => return None,
    };
    let text = if english { in_english } else { japanese };
    Some(format!("{text}{name}"))
}

fn relaunch(english: bool) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    // <インストール先>\<ハッシュ>\kinamoci-settings.exe
    let root = exe
        .parent()
        .and_then(Path::parent)
        .filter(|root| script_path(root).is_file())
        .ok_or_else(|| std::io::Error::other("scripts\\uninstall.ps1 が見つかりません"))?;
    let temp = std::env::temp_dir();
    remove_old_copies(&temp);
    let base = copy_base(root, &temp, is_elevated());
    if base != temp {
        remove_old_copies(&base);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = base.join(format!("{COPY_PREFIX}{}-{nanos}", std::process::id()));
    // 同じ名前があれば失敗する(ほかのファイルが混じったフォルダからは、起動しない)
    std::fs::create_dir(&dir)?;
    let copy = dir.join(EXE_NAME);
    std::fs::copy(&exe, &copy)?;
    let child = Command::new(&copy)
        .arg("--uninstall")
        .arg("--root")
        .arg(root)
        .args(["--lang", if english { "en" } else { "ja" }])
        // カレントフォルダがインストール先だと、消せなくなる
        .current_dir(&dir)
        .spawn()?;
    trace::log(format!("relaunch: started the copy pid={}", child.id()));
    Ok(())
}

/// コピーを作る場所。管理者権限で動いているときは、管理者だけが書ける、インストール先の隣(`Program Files`)。
fn copy_base(root: &Path, temp: &Path, elevated: bool) -> PathBuf {
    match root.parent() {
        Some(program_files) if elevated => program_files.to_owned(),
        _ => temp.to_owned(),
    }
}

#[cfg(windows)]
fn is_elevated() -> bool {
    use windows::Win32::UI::Shell::IsUserAnAdmin;
    // SAFETY: 引数はなく、このプロセスの権限を読むだけ
    unsafe { IsUserAnAdmin() }.as_bool()
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    false
}

/// 管理者権限で動くコピーは `Program Files` の下にあるので、次の再起動で消えるように Windows に頼む(管理者だけができる)。
/// 自分がコピー(名前が `COPY_PREFIX` で始まるフォルダ)でなければ、何もしない。
#[cfg(windows)]
fn delete_own_copy_on_restart() {
    use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    use windows::core::{HSTRING, PCWSTR};

    if !is_elevated() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent().filter(|dir| is_copy_dir(dir)) else {
        return;
    };
    // ファイル、フォルダの順(消すのもこの順)
    for path in [exe.as_path(), dir] {
        let path = HSTRING::from(path.as_os_str());
        // SAFETY: 渡す文字列は、呼び出しの間生きている、NUL で終わる UTF-16。移し先なし(削除)
        // 失敗しても、次の解除のときに消す
        let _ = unsafe { MoveFileExW(&path, PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    }
}

#[cfg(not(windows))]
fn delete_own_copy_on_restart() {}

fn is_copy_dir(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(COPY_PREFIX))
}

/// 前の解除で残ったコピーを消す。使用中などで消せなければ、そのままにする。
fn remove_old_copies(temp: &Path) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        if is_copy_dir(&entry.path()) && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let dir = entry.path();
            // 中身が exe 1 つだけの前提で、それだけを消す
            let _ = std::fs::remove_file(dir.join(EXE_NAME));
            let _ = std::fs::remove_dir(dir);
        }
    }
}

/// PowerShell の起動の指定(`-File` の次に、スクリプトの場所が来る)。`-NonInteractive` は、入力を待つ場面で、止まらずに失敗にするため。
const POWERSHELL_ARGS: [&str; 5] = [
    "-NoProfile",
    "-NonInteractive",
    "-ExecutionPolicy",
    "Bypass",
    "-File",
];

fn script_path(root: &Path) -> PathBuf {
    root.join("scripts").join("uninstall.ps1")
}

/// uninstall.ps1 に渡す引数。
fn script_args(remove_data: bool) -> &'static [&'static str] {
    if remove_data {
        &["-Clean", "-Report", "-RemoveUserData"]
    } else {
        &["-Clean", "-Report"]
    }
}

fn run_script(
    root: &Path,
    remove_data: bool,
    timeout: Duration,
    on_line: impl FnMut(&str),
) -> std::io::Result<(String, Option<i32>)> {
    let system = std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
    let mut command = Command::new(system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command
        .args(POWERSHELL_ARGS)
        .arg(script_path(root))
        .args(script_args(remove_data))
        .current_dir(&system);
    run_with_timeout(command, timeout, on_line)
}

/// 窓を出さずに動かし、出力を 1 行ずつ `on_line` に渡す。`timeout` を過ぎたら止めて、`TimedOut` のエラーを返す。
fn run_with_timeout(
    mut command: Command,
    timeout: Duration,
    mut on_line: impl FnMut(&str),
) -> std::io::Result<(String, Option<i32>)> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    trace::log(format!("script: spawned child pid={}", child.id()));
    // 読むのは別のスレッド。出力の管が閉じなくても(子が管を持ったまま残る、など)、ここは時間で進める
    let (sender, receiver) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut bytes = Vec::new();
            let mut count = 0_u32;
            // 日本語の行は UTF-8 ではないことがあるので、バイトで読む(使う「##」の行は ASCII)
            let end = loop {
                match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) => break "eof".to_owned(),
                    Ok(n) => {
                        count += 1;
                        trace::log(format!("reader: line {count} bytes={n}"));
                    }
                    Err(error) => break format!("error {error}"),
                }
                let line = String::from_utf8_lossy(&bytes).trim_end().to_owned();
                if sender.send(line).is_err() {
                    break "receiver gone".to_owned();
                }
                bytes.clear();
            };
            trace::log(format!("reader: end after {count} lines ({end})"));
        });
    }
    let started = Instant::now();
    let deadline = started + timeout;
    let mut output = String::new();
    let mut reading = true;
    let mut exited: Option<(Option<i32>, Instant)> = None;
    let (mut delivered, mut last_line, mut last_beat) = (0_u32, started, started);
    loop {
        if trace::enabled() && last_beat.elapsed() >= Duration::from_secs(1) {
            last_beat = Instant::now();
            trace::log(format!(
                "main: tick reading={reading} exited={} delivered={delivered} idle={:.1}s",
                exited.is_some(),
                last_line.elapsed().as_secs_f32()
            ));
        }
        if reading {
            match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => {
                    delivered += 1;
                    last_line = Instant::now();
                    trace::log(format!("main: deliver line {delivered}"));
                    on_line(&line);
                    output.push_str(&line);
                    output.push('\n');
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    trace::log("main: reader channel closed");
                    reading = false;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        } else {
            std::thread::sleep(Duration::from_millis(100));
        }
        if exited.is_none()
            && let Some(status) = child.try_wait()?
        {
            trace::log(format!("main: child exited code={:?}", status.code()));
            exited = Some((status.code(), Instant::now()));
        }
        if let Some((code, at)) = exited
            && (!reading || at.elapsed() >= DRAIN_TIMEOUT)
        {
            trace::log(format!(
                "main: return code={code:?} reading={reading} delivered={delivered}"
            ));
            return Ok((output, code));
        }
        if Instant::now() >= deadline {
            trace::log("main: timeout, killing the script");
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::from(std::io::ErrorKind::TimedOut));
        }
    }
}

/// この画面に、入力メソッド(KinaMoci を含む)を読み込ませない。文字を打つ場所はないので、困らない。
/// 失敗しても、続ける。
#[cfg(windows)]
fn disable_input_method() {
    use windows::Win32::UI::Input::Ime::ImmDisableIME;
    // SAFETY: このプロセスの全スレッドの入力メソッドを止めるだけで、ポインタは渡さない。ウィンドウを作る前に呼ぶ
    let _ = unsafe { ImmDisableIME(u32::MAX) };
}

#[cfg(not(windows))]
fn disable_input_method() {}

fn timeout_message(english: bool) -> String {
    let minutes = SCRIPT_TIMEOUT.as_secs() / 60;
    if english {
        format!(
            "Uninstalling did not finish within {minutes} minutes, so it was stopped. Part of it may have been done.\n\nSign out or restart, then uninstall again. If you cannot type, press Win+Space and choose another input method.\n\nDetails (in Japanese): %TEMP%\\KinaMoci-uninstall.log"
        )
    } else {
        format!(
            "解除が {minutes} 分たっても終わらなかったので、止めました。途中まで進んでいるかもしれません。\n\nサインアウトか再起動のあとで、もう一度アンインストールしてください。打てないときは、Win+Space で別の入力メソッドを選んでください。\n\n詳しい記録: %TEMP%\\KinaMoci-uninstall.log"
        )
    }
}

fn start_failure(error: &std::io::Error, english: bool) -> String {
    if english {
        format!(
            "Uninstalling could not be started. Nothing was changed.\n\n{error}\n\nYou can also run scripts\\uninstall.ps1 in the KinaMoci folder under Program Files."
        )
    } else {
        format!(
            "解除を始められませんでした。何も変更していません。\n\n{error}\n\nProgram Files の KinaMoci フォルダにある scripts\\uninstall.ps1 でも解除できます。"
        )
    }
}

/// uninstall.ps1 の出力と終了コードから、見せる文を作る。
fn result_message(output: &str, code: Option<i32>, english: bool) -> (String, Kind) {
    let reports = |prefix: &'static str| {
        output
            .lines()
            .filter_map(move |line| line.trim().strip_prefix(prefix))
    };
    let error = reports("##ERROR ").next_back();
    // 0 = 消えた、2 = 消えたが注意がある
    if error.is_some() || !matches!(code, Some(0 | 2)) {
        let text = error_text(error.unwrap_or("unknown"), english);
        let log = if english {
            "Details (in Japanese):"
        } else {
            "詳しい記録:"
        };
        return (
            format!("{text}\n\n{log} %TEMP%\\KinaMoci-uninstall.log"),
            Kind::Failed,
        );
    }
    let mut warnings: Vec<&str> = reports("##WARN ")
        .filter_map(|code| warning_text(code, english))
        .collect();
    if code == Some(2) && warnings.is_empty() {
        warnings.extend(warning_text("selected", english));
    }
    let mut text = String::from(if english {
        "KinaMoci was uninstalled.\n\nYour settings (%APPDATA%\\KinaMoci) were kept."
    } else {
        "KinaMoci を解除しました。\n\n設定(%APPDATA%\\KinaMoci)は残しています。"
    });
    let kind = if warnings.is_empty() {
        Kind::Done
    } else {
        Kind::Warning
    };
    for warning in warnings {
        text.push_str("\n\n・");
        text.push_str(warning);
    }
    (text, kind)
}

fn error_text(code: &str, english: bool) -> &'static str {
    match (code, english) {
        ("noime", false) => {
            "KinaMoci 以外に使える日本語の入力メソッドがないので、解除していません(何も変更していません)。\n\n先に、「設定 > 時刻と言語 > 言語と地域 > 日本語 > 言語のオプション > キーボードの追加」で、Microsoft IME を追加してください。"
        }
        ("noime", true) => {
            "There is no other Japanese input method, so nothing was changed.\n\nFirst add Microsoft IME under Settings > Time & language > Language & region > Japanese > Language options > Add a keyboard."
        }
        ("uac", false) => "管理者の確認が取れなかったので、解除していません。",
        ("uac", true) => {
            "Administrator permission was not granted, so KinaMoci was not uninstalled."
        }
        ("register", false) => {
            "入力メソッドの登録を消しきれませんでした。サインアウトしてから、もう一度アンインストールしてください。\n\n打てないときは、Win+Space で別の入力メソッドを選ぶか、スタートメニューの「KinaMoci の復旧」を使ってください。"
        }
        ("register", true) => {
            "The input method could not be fully removed. Sign out, then uninstall again.\n\nIf you cannot type, press Win+Space and choose another input method, or use the KinaMoci recovery shortcut in the Start menu."
        }
        (_, false) => "解除できませんでした。",
        (_, true) => "KinaMoci could not be uninstalled.",
    }
}

/// 知らない注意は、出さない。
fn warning_text(code: &str, english: bool) -> Option<&'static str> {
    Some(match (code, english) {
        ("selected", false) => {
            "選択中の入力メソッドの記録が、使えないものを指しています。打てないときは、Win+Space で選び直すか、Win+R で ctfmon を実行してください。"
        }
        ("selected", true) => {
            "The selected input method may be unusable. If you cannot type, press Win+Space to choose one, or press Win+R and run ctfmon."
        }
        ("leftover", false) => {
            "使用中のファイルが、Program Files の KinaMoci フォルダに残りました。サインアウトか再起動のあとで、消せます。"
        }
        ("leftover", true) => {
            "Some files in use were left in the KinaMoci folder under Program Files. You can delete them after signing out or restarting."
        }
        ("serverstop", false) => {
            "KinaMoci のサーバーを止められませんでした。タスクマネージャーで kinamoci-server を終了してください。"
        }
        ("serverstop", true) => {
            "The KinaMoci server could not be stopped. End kinamoci-server in Task Manager."
        }
        ("datakept", false) => {
            "学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・辞書パック・モデルのどれかを消せませんでした。%LOCALAPPDATA%\\KinaMoci の中の learning・typo-log・dictionaries・packs・voice-model・zenz-model フォルダと、%APPDATA%\\KinaMoci\\user-dictionary.tsv を、手で消してください。"
        }
        ("datakept", true) => {
            "The learning data, typo log, user dictionary, imported dictionaries, dictionary packs or models could not be deleted. Delete the learning, typo-log, dictionaries, packs, voice-model and zenz-model folders in %LOCALAPPDATA%\\KinaMoci and %APPDATA%\\KinaMoci\\user-dictionary.tsv yourself."
        }
        ("task", false) => {
            "ログオンのときの起動のタスクを消せませんでした。タスクスケジューラの KinaMoci フォルダから消してください。"
        }
        ("task", true) => {
            "The sign-in task could not be deleted. Delete it from the KinaMoci folder in Task Scheduler."
        }
        ("startmenu", false) => "スタートメニューのショートカットを消せませんでした。",
        ("startmenu", true) => "The Start menu shortcuts could not be removed.",
        ("entry", false) => "「インストールされているアプリ」の項目を消せませんでした。",
        ("entry", true) => "KinaMoci could not be removed from Installed apps.",
        ("update", false) => "更新の確かめの登録を消せませんでした。",
        ("update", true) => "The update check could not be removed.",
        _ => return None,
    })
}

#[cfg(windows)]
pub fn show(text: &str, kind: Kind) {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };
    use windows::core::{HSTRING, w};

    let icon = match kind {
        Kind::Done => MB_ICONINFORMATION,
        Kind::Warning => MB_ICONWARNING,
        Kind::Failed => MB_ICONERROR,
    };
    // SAFETY: このプロセスの設定を変えるだけで、ポインタは渡さない。ウィンドウを作る前に呼ぶ
    // 失敗しても、文字がぼやけるだけ
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // SAFETY: 渡す文字列は、呼び出しの間生きている、NUL で終わる UTF-16。親のウィンドウはない
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("KinaMoci"),
            MB_OK | MB_SETFOREGROUND | icon,
        );
    }
}

#[cfg(not(windows))]
pub fn show(text: &str, _kind: Kind) {
    eprintln!("{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<Request> {
        from_args(args.iter().map(OsString::from))
    }

    #[test]
    fn only_uninstall_as_the_first_argument() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["--page", "--uninstall"]), None);
        assert_eq!(
            parse(&["--uninstall"]),
            Some(Request {
                root: None,
                english: false
            })
        );
        assert_eq!(
            parse(&[
                "--uninstall",
                "--root",
                r"C:\Program Files\KinaMoci",
                "--lang",
                "en"
            ]),
            Some(Request {
                root: Some(PathBuf::from(r"C:\Program Files\KinaMoci")),
                english: true
            })
        );
    }

    #[test]
    fn success_with_and_without_warnings() {
        let (text, kind) = result_message("登録を消しました\r\n", Some(0), false);
        assert_eq!(kind, Kind::Done);
        assert!(text.starts_with("KinaMoci を解除しました。"));

        let output = "##WARN leftover\r\n##WARN unknown-code\r\n##WARN task\r\n";
        let (text, kind) = result_message(output, Some(0), true);
        assert_eq!(kind, Kind::Warning);
        assert_eq!(text.matches('・').count(), 2);

        // 終了コード 2 は、行がなくても注意を出す
        assert_eq!(result_message("", Some(2), false).1, Kind::Warning);
    }

    #[test]
    fn failures() {
        let (text, kind) = result_message("##ERROR uac\r\n", Some(1), false);
        assert_eq!(kind, Kind::Failed);
        assert!(text.starts_with("管理者の確認が取れなかった"));
        assert!(text.contains(r"%TEMP%\KinaMoci-uninstall.log"));
        // 行を出さずに失敗した(スクリプトが動かなかった、など)
        for code in [Some(1), None] {
            let (text, kind) = result_message("", code, true);
            assert_eq!(kind, Kind::Failed);
            assert!(text.starts_with("KinaMoci could not be uninstalled."));
        }
    }

    #[test]
    fn steps_and_log_lines() {
        assert_eq!(step_text("admin", true).map(|s| s.0), Some(3));
        assert_eq!(step_text("no-such", false), None);
        assert!(step_text("verify", false).is_some_and(|s| s.0 < STEPS));
        assert_eq!(
            log_text("removed data", false).as_deref(),
            Some("削除: data")
        );
        assert_eq!(
            log_text("task-removed", true).as_deref(),
            Some("Removed start at sign-in")
        );
        assert_eq!(log_text("no-such x", false), None);
    }

    #[test]
    fn user_data_is_removed_only_when_asked() {
        assert_eq!(script_args(false), ["-Clean", "-Report"]);
        assert!(script_args(true).contains(&"-RemoveUserData"));
        assert!(log_text("data-removed", false).is_some());
        let (text, kind) = result_message("##WARN datakept\r\n", Some(0), false);
        assert_eq!(kind, Kind::Warning);
        assert!(text.contains("user-dictionary.tsv"));
    }

    #[test]
    fn powershell_is_started_without_waiting_for_input() {
        // `-File` が最後(次の引数が、スクリプトの場所)で、入力を待たない指定がある
        assert_eq!(POWERSHELL_ARGS.last(), Some(&"-File"));
        assert!(POWERSHELL_ARGS.contains(&"-NonInteractive"));
        assert!(!POWERSHELL_ARGS.iter().any(|arg| arg.is_empty()));
    }

    #[test]
    fn the_screen_follows_the_script_output() {
        let mut screen = Screen::new(false);
        screen.apply("##STEP remove");
        screen.apply("##LOG removed data");
        screen.apply("ただの出力の行");
        assert_eq!(screen.headline, "ファイルを消しています…");
        assert_eq!(screen.progress, 6.0 / 9.0);
        assert_eq!(screen.lines, ["削除: data"]);
        assert!(!screen.finished);

        // 失敗したら、進み具合は止まったところのまま
        screen.finish("だめでした\n\n詳しい記録", Kind::Failed);
        assert_eq!(screen.progress, 6.0 / 9.0);
        assert_eq!(screen.lines, ["削除: data", "だめでした", "詳しい記録"]);
        assert!(screen.finished);
    }

    #[cfg(windows)]
    fn cmd(line: &str) -> Command {
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/c", line]);
        command
    }

    #[cfg(windows)]
    #[test]
    fn script_output_and_exit_code_are_returned() {
        let mut seen = Vec::new();
        let (output, code) = run_with_timeout(
            cmd("echo ##STEP check& echo ##LOG check-ime& exit 3"),
            Duration::from_secs(30),
            |line| seen.push(line.to_owned()),
        )
        .unwrap();
        assert_eq!(seen, ["##STEP check", "##LOG check-ime"]);
        assert_eq!(output, "##STEP check\n##LOG check-ime\n");
        assert_eq!(code, Some(3));
    }

    #[cfg(windows)]
    #[test]
    fn a_script_that_does_not_end_is_stopped() {
        let started = Instant::now();
        let error = run_with_timeout(
            cmd("echo ##STEP check& ping -n 30 127.0.0.1 >nul"),
            Duration::from_secs(1),
            |_| {},
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(
            timeout_message(false).contains("KinaMoci-uninstall.log")
                && timeout_message(true).contains("5 minutes")
        );
    }

    #[cfg(windows)]
    #[test]
    fn it_does_not_wait_for_a_process_that_keeps_the_output_open() {
        // cmd は終わるが、start /b の ping が出力の管を持ったまま残る
        let started = Instant::now();
        let (output, code) = run_with_timeout(
            cmd("start /b ping -n 12 127.0.0.1 >nul& echo ##LOG done& exit 0"),
            Duration::from_secs(60),
            |_| {},
        )
        .unwrap();
        assert!(output.contains("##LOG done"));
        assert_eq!(code, Some(0));
        assert!(started.elapsed() < Duration::from_secs(9));
    }

    #[test]
    fn an_elevated_copy_goes_next_to_the_install_folder() {
        let root = Path::new("pf").join("KinaMoci");
        let temp = Path::new("temp");
        assert_eq!(copy_base(&root, temp, false), temp);
        assert_eq!(copy_base(&root, temp, true), Path::new("pf"));
        assert!(is_copy_dir(&Path::new("pf").join("KinaMoci-uninstall-1-2")));
        assert!(!is_copy_dir(&root));
    }

    #[test]
    fn old_copies_are_removed_and_nothing_else() {
        let temp = std::env::temp_dir().join(format!("kinamoci-copies-{}", std::process::id()));
        let old = temp.join(format!("{COPY_PREFIX}1-2"));
        let other = temp.join("other");
        for dir in [&old, &other] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(EXE_NAME), b"x").unwrap();
        }
        std::fs::write(temp.join(format!("{COPY_PREFIX}log")), b"x").unwrap();
        remove_old_copies(&temp);
        assert!(!old.exists());
        assert!(other.join(EXE_NAME).exists());
        assert!(temp.join(format!("{COPY_PREFIX}log")).exists());
        std::fs::remove_dir_all(temp).unwrap();
    }
}

//! `kinamoci-ctl`: サーバーの状態を見る・止める、コンソール用のコマンド(Windows)。`install.ps1`・`uninstall.ps1`・`status.ps1` が使う。
//!
//! サーバー本体(`kinamoci-server.exe`)は、コンソールの窓を出さない作りなので、PowerShell から呼んでも、出力と終了コードを、
//! 確実には受け取れない。そこで、別の実行ファイルにした。
//!
//! ```text
//! kinamoci-ctl status [--json] [--pipe <管理用パイプの名前>]
//! kinamoci-ctl stop [--wait-ms 5000] [--pipe <管理用パイプの名前>]
//! ```
//!
//! 出力は、スクリプトが読みやすいよう、ASCII だけ(文字コードの違いで、化けないため)。**打った文字や設定のパスは、出さない。**
//!
//! 終了コード:
//! - `status`: 0 = 動いている / 3 = 動いていない / 1 = 失敗(つながったが、答えない、など)
//! - `stop`: 0 = 止まった、または、もともと動いていない / 1 = 止められなかった(答えない、終わらない)
//! - どちらも: 2 = 使い方の間違い

use std::time::{Duration, Instant};

use kinamoci_ipc::client::{ClientError, ControlClient};
use kinamoci_ipc::pipe::control_pipe_path;
use kinamoci_ipc::pipe_stream::PipeStream;
use serde_json::json;

use crate::single::{is_running, mutex_name_for};

/// 1 回の読み書きの時間切れ。固まったサーバーのとき、これだけで諦める。
const IO_TIMEOUT: Duration = Duration::from_secs(2);

/// 止まったかを、確かめる間隔。
const POLL: Duration = Duration::from_millis(50);

/// 止めるのを待つ、既定の時間(ミリ秒)。
const DEFAULT_WAIT_MS: u64 = 5000;

fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// つながったか、サーバーがいないか、それ以外の失敗か。
enum Connected {
    Client(ControlClient<PipeStream>),
    NotRunning,
    Failed(String),
}

fn is_not_running(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

fn connect(pipe: &str) -> Connected {
    match PipeStream::connect_to(pipe, IO_TIMEOUT) {
        Ok(stream) => Connected::Client(ControlClient::new(stream)),
        Err(e) if is_not_running(&e) => Connected::NotRunning,
        Err(e) => Connected::Failed(format!("cannot connect: {e}")),
    }
}

fn describe(e: &ClientError) -> String {
    if e.is_timeout() {
        "the server does not answer (it may be stuck)".to_string()
    } else {
        e.to_string()
    }
}

/// 使い方を出して、終了コード 2 を返す。
fn usage() -> i32 {
    eprintln!("usage: kinamoci-ctl status [--json] [--pipe NAME]");
    eprintln!("       kinamoci-ctl stop [--wait-ms N] [--pipe NAME]");
    2
}

/// 引数(実行ファイル名を除く)で動かして、終了コードを返す。
pub fn run(args: &[String]) -> i32 {
    let Some(command) = args.first().map(String::as_str) else {
        return usage();
    };
    let pipe = match value_of(args, "--pipe") {
        Some(path) => path.to_string(),
        None => match control_pipe_path() {
            Ok(path) => path,
            Err(e) => {
                eprintln!("error: cannot determine the pipe name: {e}");
                return 1;
            }
        },
    };
    match command {
        "status" => status(&pipe, args.iter().any(|a| a == "--json")),
        "stop" => {
            let wait_ms = match value_of(args, "--wait-ms") {
                Some(text) => match text.parse::<u64>() {
                    Ok(ms) => ms,
                    Err(_) => return usage(),
                },
                None => DEFAULT_WAIT_MS,
            };
            stop(&pipe, Duration::from_millis(wait_ms))
        }
        _ => usage(),
    }
}

fn status(pipe: &str, as_json: bool) -> i32 {
    let mut client = match connect(pipe) {
        Connected::Client(client) => client,
        Connected::NotRunning => {
            if as_json {
                println!("{}", json!({ "state": "not_running" }));
            } else {
                println!("not running");
            }
            return 3;
        }
        Connected::Failed(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    let result = client
        .hello("kinamoci-ctl", env!("CARGO_PKG_VERSION"))
        .and_then(|_| client.get_status());
    let status = match result {
        Ok(status) => status,
        Err(e) => {
            eprintln!("error: {}", describe(&e));
            return 1;
        }
    };
    let engine = serde_json::to_value(status.engine)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let dictionaries: Vec<&str> = status
        .dictionaries
        .iter()
        .filter(|d| d.enabled)
        .map(|d| d.id.as_str())
        .collect();
    if as_json {
        println!(
            "{}",
            json!({
                "state": "running",
                "server_version": status.server_version,
                "engine": engine,
                "uptime_secs": status.uptime_secs,
                "dictionaries": dictionaries,
            })
        );
    } else {
        println!(
            "running version={} engine={engine} uptime_secs={} dictionaries={}",
            status.server_version,
            status.uptime_secs,
            dictionaries.join(",")
        );
    }
    0
}

fn stop(pipe: &str, wait: Duration) -> i32 {
    let mut client = match connect(pipe) {
        Connected::Client(client) => client,
        Connected::NotRunning => {
            println!("not running");
            return 0;
        }
        Connected::Failed(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    let asked = client
        .hello("kinamoci-ctl", env!("CARGO_PKG_VERSION"))
        .and_then(|_| client.shutdown());
    if let Err(e) = asked {
        eprintln!("error: {}", describe(&e));
        return 1;
    }
    drop(client);

    // 止まるまで待つ: パイプにつながらなくなり、かつ、ミューテックス(=プロセス)も消える
    let name = mutex_name_for(pipe);
    let deadline = Instant::now() + wait;
    loop {
        let pipe_gone = matches!(
            PipeStream::connect_to(pipe, Duration::from_millis(100)),
            Err(ref e) if is_not_running(e)
        );
        if pipe_gone && !is_running(&name) {
            println!("stopped");
            return 0;
        }
        if Instant::now() >= deadline {
            eprintln!(
                "error: the server was asked to stop, but it is still running after {} ms",
                wait.as_millis()
            );
            return 1;
        }
        std::thread::sleep(POLL);
    }
}

//! 返事をしないサーバーに対して、クライアントが、固まらずに時間切れで戻ることを、本物の名前付きパイプで確かめる(Windows のみ)。

#![cfg(windows)]

use std::fs::File;
use std::io::Read;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::time::{Duration, Instant};

use kinamoci_ipc::client::{ClientError, ControlClient};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::PCWSTR;

/// 要求を 1 つ読んだあと、`hold` の間、何も返さずに黙っているサーバー。パイプが作られたら、`ready` に知らせる。
fn silent_server(
    path: String,
    hold: Duration,
    ready: std::sync::mpsc::Sender<()>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` は 0 で終わる文字列。そのほかは、値の引数だけ
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                None,
            )
        };
        ready.send(()).unwrap();
        // SAFETY: `handle` は、いま作ったパイプのハンドル
        let _ = unsafe { ConnectNamedPipe(handle, None) };
        // SAFETY: `handle` は、つながったパイプのハンドル。ここで、`File` が持ち主になる
        let mut file = unsafe { File::from_raw_handle(handle.0 as RawHandle) };
        let mut buffer = [0u8; 4096];
        let _ = file.read(&mut buffer); // 要求を読んで、そのあとは、黙る
        std::thread::sleep(hold);
    })
}

#[test]
fn a_silent_server_causes_a_timeout_instead_of_a_hang() {
    let path = format!(r"\\.\pipe\kinamoci-ipc-test-{}-silent", std::process::id());
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let server = silent_server(path.clone(), Duration::from_millis(2500), ready_tx);
    ready_rx.recv().unwrap();

    let mut client = ControlClient::connect_to(&path).unwrap();
    assert_eq!(client.timeout(), Duration::from_secs(3), "既定は 3 秒");
    client.set_timeout(Duration::from_millis(300));

    let started = Instant::now();
    let result = client.get_status();
    let elapsed = started.elapsed();
    assert!(matches!(result, Err(ClientError::Timeout)), "{result:?}");
    assert!(
        elapsed >= Duration::from_millis(250),
        "時間切れより早く戻った: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_millis(2000),
        "固まりかけた: {elapsed:?}"
    );

    // 時間切れのあとは、この接続は使えない
    assert!(matches!(
        client.get_status(),
        Err(ClientError::Disconnected)
    ));
    drop(client);
    server.join().unwrap();
}

#[test]
fn connecting_to_a_missing_pipe_fails_fast_with_not_found() {
    let path = format!(r"\\.\pipe\kinamoci-ipc-test-{}-missing", std::process::id());
    let started = Instant::now();
    let error = ControlClient::connect_to(&path)
        .err()
        .expect("つながらないはず");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(started.elapsed() < Duration::from_millis(400));
}

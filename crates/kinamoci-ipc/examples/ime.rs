//! IME 用パイプを手で試す、小さなコマンド(DLL をつなぐ前の、動作確認用)。
//!
//! ```text
//! cargo run -p kinamoci-ipc --example ime -- kyouhaiitenkidesune          # 打って、Space で変換して、結果を見る
//! cargo run -p kinamoci-ipc --example ime -- kyouha --next 2 --commit     # 候補を 2 つ進めて、Enter で確定する
//! ```
//!
//! 先に `cargo run -p kinamoci-server -- --data-dir build` を動かしておくこと。名前を指定するときは、最後に `--pipe \\.\pipe\名前` を付ける。

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    use kinamoci_ipc::ime::{ImeClient, Key, Modifiers};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or_else(|| "kyouha".to_string());
    let value_of = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let next: usize = value_of("--next").and_then(|v| v.parse().ok()).unwrap_or(0);
    let commit = args.iter().any(|a| a == "--commit");

    let connected = match value_of("--pipe") {
        Some(path) => ImeClient::connect_to(&path, Duration::from_secs(3)),
        None => ImeClient::connect(Duration::from_secs(3)),
    };
    let mut client = connected.unwrap_or_else(|e| {
        eprintln!("サーバーにつながりません(動いていますか?): {e}");
        std::process::exit(1);
    });
    let fail = |e: kinamoci_ipc::client::ClientError| -> ! {
        eprintln!("失敗しました: {e}");
        std::process::exit(1);
    };
    let hello = client
        .hello("ime-example", env!("CARGO_PKG_VERSION"), Some("ime.exe"))
        .unwrap_or_else(|e| fail(e));
    eprintln!(
        "つなぎました(サーバー {}、engine = {:?})",
        hello.server_version, hello.engine
    );
    let session = client.create_session().unwrap_or_else(|e| fail(e));

    let show = |label: &str, output: &kinamoci_ipc::ime::Output| {
        println!("{label:<10} {}", serde_json::to_string(output).unwrap());
    };
    let mut last = None;
    for c in text.chars() {
        last = Some(
            client
                .send_key(session, Key::Char { ch: c }, Modifiers::default())
                .unwrap_or_else(|e| fail(e)),
        );
    }
    if let Some(output) = &last {
        show("入力", output);
    }
    let converted = client
        .send_key(session, Key::Space, Modifiers::default())
        .unwrap_or_else(|e| fail(e));
    show("Space", &converted);
    for _ in 0..next {
        let output = client
            .send_key(session, Key::Space, Modifiers::default())
            .unwrap_or_else(|e| fail(e));
        show("Space", &output);
    }
    if commit {
        let output = client
            .send_key(session, Key::Enter, Modifiers::default())
            .unwrap_or_else(|e| fail(e));
        show("Enter", &output);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("IME 用パイプは、Windows でだけ動きます");
    std::process::exit(1);
}

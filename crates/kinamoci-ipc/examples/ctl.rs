//! 管理用パイプを手で試す、小さなコマンド(設定画面を作る前の、動作確認用)。
//!
//! ```text
//! cargo run -p kinamoci-ipc --example ctl -- status      # サーバーの状態
//! cargo run -p kinamoci-ipc --example ctl -- settings    # サーバーがいま使っている設定
//! cargo run -p kinamoci-ipc --example ctl -- reload      # settings.json の読み直しを頼む
//! cargo run -p kinamoci-ipc --example ctl -- shutdown    # サーバーを終了する
//! ```
//!
//! 名前を指定してつなぐときは、最後に `--pipe \\.\pipe\名前` を付ける。

#[cfg(windows)]
fn main() {
    use kinamoci_ipc::client::ControlClient;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("status");
    let pipe = args
        .iter()
        .position(|a| a == "--pipe")
        .and_then(|i| args.get(i + 1))
        .cloned();

    let mut client = match &pipe {
        Some(path) => ControlClient::connect_to(path),
        None => ControlClient::connect(),
    }
    .unwrap_or_else(|e| {
        eprintln!("サーバーにつながりません(動いていますか?): {e}");
        std::process::exit(1);
    });
    let run = |client: &mut ControlClient<kinamoci_ipc::pipe_stream::PipeStream>| -> Result<(), kinamoci_ipc::client::ClientError> {
        let hello = client.hello("ctl", env!("CARGO_PKG_VERSION"))?;
        eprintln!("つなぎました(サーバー {}、protocol {})", hello.server_version, hello.protocol);
        match command {
            "status" => println!("{}", serde_json::to_string_pretty(&client.get_status()?).unwrap()),
            "settings" => {
                let loaded = client.get_effective_settings()?;
                println!("{}", serde_json::to_string_pretty(&loaded.settings.to_value()).unwrap());
            }
            "reload" => println!("{}", serde_json::to_string_pretty(&client.reload_settings()?).unwrap()),
            "shutdown" => {
                client.shutdown()?;
                println!("終了を頼みました");
            }
            other => {
                eprintln!("知らないコマンドです: {other}(status / settings / reload / shutdown)");
                std::process::exit(2);
            }
        }
        Ok(())
    };
    if let Err(e) = run(&mut client) {
        eprintln!("失敗しました: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("管理用パイプは、Windows でだけ動きます");
    std::process::exit(1);
}

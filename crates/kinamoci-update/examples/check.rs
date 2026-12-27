//! 手で試す: GitHub のリリースの一覧を読み、知らせる版を選び、ダウンロードして確かめる。
//!
//! cargo run -p kinamoci-update --example check -- [今の版] [stable|beta|alpha] [ダウンロード先]
//! 通道は、設定に書く文字で指定する(beta は RC)。
//! ダウンロード先を省くと、選ぶところまで。setup.exe は動かさない。
use kinamoci_update::{Channel, Version, check, current_version, download_and_verify};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let current = args
        .first()
        .map(|s| Version::parse(s).expect("版"))
        .unwrap_or_else(current_version);
    let channel = args
        .get(1)
        .map(|s| Channel::parse(s).expect("通道"))
        .unwrap_or_default();
    let t = std::time::Instant::now();
    let found = match check(&current, channel) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("確かめられません: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "今 {current}、通道 {}: {:?}({} ms)",
        channel.as_str(),
        found.as_ref().map(|c| c.version.to_string()),
        t.elapsed().as_millis()
    );
    let (Some(c), Some(dir)) = (found, args.get(2)) else {
        return;
    };
    let t = std::time::Instant::now();
    match download_and_verify(&c, std::path::Path::new(dir), &mut |_| {}) {
        Ok(p) => println!("確かめた: {}({} ms)", p.display(), t.elapsed().as_millis()),
        Err(e) => {
            eprintln!("NG: {e}(手で入れる案内: {})", e.suggests_manual_install());
            std::process::exit(1);
        }
    }
}

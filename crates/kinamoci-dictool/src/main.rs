//! 辞書を作るツール。取り込み処理は PR3(Mozc)と PR7(SudachiDict)で実装する。

fn main() {
    // `env!` はコンパイル時に環境変数を文字列として埋め込むマクロ。
    // CARGO_PKG_VERSION は Cargo が自動で設定する(Cargo.toml の version)
    println!(
        "kinamoci-dictool {}(まだ何もできません)",
        env!("CARGO_PKG_VERSION")
    );
}

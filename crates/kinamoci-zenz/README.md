# kinamoci-zenz

変換のあと、少し遅れて出す補正(zenz)を作る実行ファイルです。`kinamoci-server` が起動します。作りは [docs/dev/zenz-correction-pr3.md](../../docs/dev/zenz-correction-pr3.md)。

- ビルドに **cmake と libclang** が要るので、workspace の外にあります
- C ランタイムを静的に取り込む指定が [.cargo/config.toml](.cargo/config.toml) にあるので、**このフォルダに移ってから**ビルドします(`--manifest-path` では読まれません)。環境変数 `RUSTFLAGS` は設定しません

```sh
cd crates/kinamoci-zenz && cargo build --release
```

- モデル(CC BY-SA 4.0)は、リポジトリに入れません。隣に META(`<ファイル名>.meta.json`)がないモデルは、動かしません

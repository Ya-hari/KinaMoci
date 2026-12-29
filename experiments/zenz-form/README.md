# zenz-form

zenz を「サーバーに入れる」形と「別の実行ファイル(`kinamoci-zenz`)」の形で比べる実験です。製品にはつながりません。結果は [docs/plans/zenz-correction-plan.md](../../docs/plans/zenz-correction-plan.md) の「PR 1 の結果」。

- **モデルの重みは、リポジトリに入れません**(`work/models/`。CC BY-SA 4.0)
- ビルドに **cmake と libclang** が要るので、workspace の外に置いてあります(CI はビルドしません)
- Windows では、C ランタイムも静的に取り込みます。指定は [.cargo/config.toml](.cargo/config.toml) にあるので、**このフォルダに移ってから**ビルドします(`--manifest-path` では読まれません)。環境変数 `RUSTFLAGS` は設定しません
- 出すのは数だけです。テストセットの文字は出しません

```sh
cd experiments/zenz-form && cargo build --release   # 最初は、N100 で約 9 分
cd ../..
B=experiments/zenz-form/target/release/form-bench
C="--dict build/base-mozc.kmdic --dict build/sudachi.kmdic --connection build/mozc.kmcon --lm build/lm.kmlm"
M=work/models/zenz-v3.2-xsmall-gguf/ggml-model-Q5_K_M.gguf
$B work/eval-private/my.tsv $C --zenz $M --form child             # 時間とメモリ(inproc なら、サーバーに入れる形)
$B work/eval-private/my.tsv $C --zenz $M --form child --quality   # 正しさ(このときのメモリの値は使わない)
$B work/eval-private/my.tsv $C --zenz $M --form child --every 6 --busy 7   # zenz が動き続ける間の、今の変換の時間
$B work/eval-private/my.tsv $C --zenz $M --form child --every 20 --kill    # 途中で止めて、立て直す
```

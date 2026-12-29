# ビルドと開発

ソースから作って試すための説明です。参加のしかたは [CONTRIBUTING.md](../../CONTRIBUTING.md) にあります。

## 構成

| クレート | 役割 |
|---|---|
| [`kinamoci-dict`](../../crates/kinamoci-dict) | 辞書形式の読み書き、ダブル配列トライ |
| [`kinamoci-core`](../../crates/kinamoci-core) | ローマ字変換、ラティス、ビタビ探索、N-best、公開 API |
| [`kinamoci-dictool`](../../crates/kinamoci-dictool) | 元データ(Mozc・SudachiDict など)から辞書を作るツール |
| [`kinamoci-cli`](../../crates/kinamoci-cli) | ターミナルで試す CLI(`kinamoci` コマンド) |
| [`kinamoci-eval`](../../crates/kinamoci-eval) | 変換の正解率を測る評価ツール |
| [`kinamoci-corpus`](../../crates/kinamoci-corpus) | Wikipedia などから、コーパス・評価セット・n-gram を作るツール |
| [`kinamoci-ipc`](../../crates/kinamoci-ipc) | 設定ファイルと、プロセス間の通信(Windows は名前付きパイプ、Linux は Unix ドメインソケット)の型とクライアント |
| [`kinamoci-server`](../../crates/kinamoci-server) | 変換エンジンを持つ別プロセス。状態の表示と停止の `kinamoci-ctl` も入る |
| [`kinamoci-tsf`](../../crates/kinamoci-tsf) | Windows の入力メソッド(TSF の DLL) |
| [`kinamoci-settings`](../../crates/kinamoci-settings) | 設定画面(GPUI) |

Linux の入力メソッド(fcitx5 のアドオン、C++)は [`frontends/fcitx5/`](../../frontends/fcitx5) にあります。

`data/` には、リポジトリに入れる小さいデータ(ローマ字表、品詞の対応表、テスト用の辞書、評価用のテストセット)を置きます。
辞書の元データや生成した辞書は大きいのでリポジトリに入れず、`work/` と `build/` に置きます(どちらも `.gitignore` で除外)。

辞書は `.kmdic`、連接表は `.kmcon` という独自のバイナリ形式です。形式の説明は [docs/dev/format.md](format.md) にあります。

今後の予定は [ROADMAP.md](../../ROADMAP.md) にあります。

## ビルド

Rust 1.95 以降(edition 2024)が必要です。設定画面(`kinamoci-settings`)だけは、1.100 以降が必要です。Linux では、設定画面のビルドに `libfontconfig1-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libzstd-dev libssl-dev`(Ubuntu の名前)も要ります。

```sh
cargo build
cargo test
```

## 辞書を作る

辞書の元データはリポジトリに入れず、取得スクリプトで `work/sources/` に取得します。取得するバージョンとライセンスは [sources.toml](../../sources.toml)、ファイルごとの sha256 は `scripts/fetch/*.sha256` にあります。

```sh
scripts/fetch/mozc.sh                                    # Mozc の辞書を取得(約 93MB。bash・curl が必要)
cargo run --release -p kinamoci-dictool -- import-mozc   # build/base-mozc.kmdic と build/mozc.kmcon を作る
cargo run --release -p kinamoci-dictool -- lookup build/base-mozc.kmdic きょう --connection build/mozc.kmcon
```

SudachiDict の名詞(基本の辞書にない語)は、別の辞書パック `build/sudachi.kmdic` にします。基本の辞書と連接表を先に作ってください。

```sh
scripts/fetch/sudachi.sh                                    # SudachiDict(core)を取得(約 35MB。展開すると約 270MB)
cargo run --release -p kinamoci-dictool -- import-sudachi   # build/sudachi.kmdic を作る(約 78 万語)
cargo run --release -p kinamoci-cli -- convert --dict build/base-mozc.kmdic --dict build/sudachi.kmdic mokushoku
```

`--dict` を2回渡すと、2つの辞書を合わせて変換します。

Windows では、取得スクリプトは Git Bash で、`cargo` は PowerShell で実行してください。

## 変換を試す

辞書を作ったら、ローマ字かひらがなを変換できます。

```sh
cargo run --release -p kinamoci-cli -- convert kyouhaiitenkidesune          # 今日はいい天気ですね
cargo run --release -p kinamoci-cli -- convert --segments きょうはいいてんき  # 語の区切り・品詞・コストも表示
cargo run --release -p kinamoci-cli -- convert -n 5 kisya                   # 上位5件の候補
cargo run --release -p kinamoci-cli -- interactive                          # 対話モード
```

対話モードでは、1行入れて Enter を押すたびに候補を出します。`:s 番号` でその候補の語の区切りと品詞、`:n 数` で候補の数の変更、`:q` で終わります。

Mozc の辞書を取得しなくても、テスト用のミニ辞書(`data/testdict/`、34語)で試せます。

```sh
cargo run --release -p kinamoci-dictool -- build-connection data/testdict/mini-connection.tsv -o build/mini.kmcon
cargo run --release -p kinamoci-dictool -- build data/testdict/mini.tsv -o build/mini.kmdic --name mini --connection build/mini.kmcon
cargo run --release -p kinamoci-cli -- convert --dict build/mini.kmdic --connection build/mini.kmcon kyoutoasobu
```

## Windows で使う(開発版)

配布版(zip)の入れ方は [docs/guide/windows.md](../guide/windows.md)、リリースの作り方は [docs/dev/release.md](release.md) です。以下は、ソースから作って使う手順です。

登録や解除の失敗で、日本語が入力できなくなるおそれがあります。先に [docs/guide/recovery.md](../guide/recovery.md)(戻し方)を読んでください。Microsoft IME が日本語の言語リストにないと、登録は止まります。

上の「辞書を作る」で `build/` に辞書を作ってから、PowerShell で実行します。

```powershell
cargo build --release -p kinamoci-tsf -p kinamoci-server
scripts\windows\install.ps1      # 登録する(管理者権限。昇格を求められる)
scripts\windows\status.ps1       # 状態を調べる
scripts\windows\uninstall.ps1    # 登録を消す
```

登録しても、既定の入力方式は変わりません。Win+Space で「日本語 - KinaMoci」に切り替えます。詳しくは [docs/dev/windows.md](windows.md) です。

## Linux で使う(開発版)

配布版の入れ方は [packaging/linux/README.md](../../packaging/linux/README.md) です。ソースから作って入れる手順(`scripts/linux/install.sh`)と、Arch 系で使える `packaging/arch/PKGBUILD` は、[docs/dev/build-linux.md](build-linux.md) にあります。

## 評価

テストセット(`data/eval/*.tsv`)を変換して、1位の正解率・N位以内の正解率などを測ります。形式・指標・基準値は [data/eval/README.md](../../data/eval/README.md) にあります。

```sh
cargo run --release -p kinamoci-eval -- --failures --compare data/eval/baseline/mozc.json
```

## コーパスを作る

Wikipedia 日本語版を Sudachi で解析し、KinaMoci の語の単位に区切り直したコーパスと、評価セットを作ります。語のつながりの統計(n-gram)と連接コストの数え直しに使います。重い処理なので Linux の VM で動かす想定で、作り方は [docs/dev/corpus.md](corpus.md) にあります。

Wikipedia の文章は CC BY-SA 4.0 なので、作ったもの(`work/corpus/`)はリポジトリに入れません。

## 名前の書き方

| 表記 | 使う場面 |
|---|---|
| **KinaMoci** | 固有名詞として呼ぶとき(文章の中、リポジトリ名など)。読みは「きなもち」 |
| **KinaMoci-IME** | 何のソフトかを示したいとき(説明文、OS の入力方式の一覧に出す名前など) |
| `kinamoci` | コードやコマンドの中(クレート名 `kinamoci-*`、実行ファイル名 `kinamoci`) |

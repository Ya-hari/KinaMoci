# KinaMoci

KinaMoci-IME(きなもち)は、Rust で一から書いている日本語入力(IME)です。変換エンジンも自作で、Mozc のフォークではありません。

いまはフェーズ1(エンジン単体)の開発中です。OS への組み込みはまだありません。

## 名前

| 表記 | 使う場面 |
|---|---|
| **KinaMoci** | 固有名詞として呼ぶとき(文章の中、リポジトリ名など)。読みは「きなもち」 |
| **KinaMoci-IME** | 何のソフトかを示したいとき(説明文、OS の入力方式の一覧に出す名前など) |
| `kinamoci` | コードやコマンドの中(クレート名 `kinamoci-*`、実行ファイル名 `kinamoci`) |

## 構成

| クレート | 役割 |
|---|---|
| [`kinamoci-dict`](crates/kinamoci-dict) | 辞書形式の読み書き、ダブル配列トライ |
| [`kinamoci-core`](crates/kinamoci-core) | ローマ字変換、ラティス、ビタビ探索、N-best、公開 API |
| [`kinamoci-dictool`](crates/kinamoci-dictool) | 元データ(Mozc・SudachiDict など)から辞書を作るツール |
| [`kinamoci-cli`](crates/kinamoci-cli) | ターミナルで試す CLI(`kinamoci` コマンド) |
| [`kinamoci-eval`](crates/kinamoci-eval) | 変換の正解率を測る評価ツール |

`data/` には、リポジトリに入れる小さいデータ(ローマ字表、品詞の対応表、テスト用の辞書、評価用のテストセット)を置きます。
辞書の元データや生成した辞書は大きいのでリポジトリに入れず、`work/` と `build/` に置きます(どちらも `.gitignore` で除外)。

辞書は `.kmdic`、連接表は `.kmcon` という独自のバイナリ形式です。形式の説明は [docs/format.md](docs/format.md) にあります。

今後の予定は [ROADMAP.md](ROADMAP.md) にあります。

## ビルド

Rust 1.85 以降(edition 2024)が必要です。

```sh
cargo build
cargo test
```

## 辞書を作る

辞書の元データはリポジトリに入れず、取得スクリプトで `work/sources/` に取得します。取得するバージョンとライセンスは [sources.toml](sources.toml)、ファイルごとの sha256 は `scripts/fetch/*.sha256` にあります。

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

## 評価

テストセット(`data/eval/*.tsv`)を変換して、1位の正解率・N位以内の正解率などを測ります。形式・指標・基準値は [data/eval/README.md](data/eval/README.md) にあります。

```sh
cargo run --release -p kinamoci-eval -- --failures --compare data/eval/baseline/mozc.json
```

## コーパスを作る

Wikipedia 日本語版を Sudachi で解析し、KinaMoci の語の単位に区切り直したコーパスと、評価セットを作ります。語のつながりの統計(n-gram)と連接コストの数え直しに使います。重い処理なので Linux の VM で動かす想定で、作り方は [docs/corpus.md](docs/corpus.md) にあります。

Wikipedia の文章は CC BY-SA 4.0 なので、作ったもの(`work/corpus/`)はリポジトリに入れません。

## フェーズ1の予定

| PR | 内容 |
|---|---|
| 0 | ワークスペースの雛形、CI |
| 1 | ローマ字 → ひらがな |
| 2 | 辞書形式 v0(独自バイナリ + mmap、ダブル配列トライ) |
| 3 | Mozc の辞書の取り込み、連接表、ライセンスの記録 |
| 4 | ラティスとビタビ探索(1位) |
| 5 | N-best、対話型 CLI |
| 6 | 評価ツールと最初のテストセット |
| 7 | SudachiDict の取り込み |
| 8 | 辞書パックのオンオフ、ライセンス一覧 |
| 9 | `Session` と差分でのラティス更新 |

## ライセンス

コードは **LGPL-3.0-or-later**(GNU Lesser General Public License のバージョン 3、または、それ以降のバージョン)に、**リンク例外**(`LGPL-3.0-linking-exception`)を加えたものです。SPDX の書き方では `LGPL-3.0-or-later WITH LGPL-3.0-linking-exception` です。著作権は ya-hari にあります。

| ファイル | 中身 |
|---|---|
| [COPYING](COPYING) | GNU General Public License バージョン 3(LGPL の土台) |
| [COPYING.LESSER](COPYING.LESSER) | GNU Lesser General Public License バージョン 3(GPL-3.0 に上乗せする条件) |
| [COPYING.EXCEPTION](COPYING.EXCEPTION) | リンク例外(SPDX の `LGPL-3.0-linking-exception` の文面) |

ざっくりした意味です(正確な条件は、上の文面で決まります)。

- **KinaMoci 自体を改造して配る**ときは、改造した KinaMoci のソースを、LGPL-3.0 で公開してください
- **KinaMoci を組み込んだアプリやシステム**(KinaMoci のライブラリを、リンクして使うもの)は、そのアプリ自身のソースを公開しなくてかまいません。リンク例外があるので、静的にリンクしたときも、LGPL が通常求める、アプリ側のソースの提供や、KinaMoci を差し替えられるようにするための情報の提供(LGPL-3.0 第 4 条の d・e)は、要りません。ただし、KinaMoci が使われていることと、そのライセンスの表示、GPL と LGPL の文面の添付(第 4 条の a〜c)は必要です。LGPL のそれ以外の条項も、そのまま適用されます
- **辞書やデータのパック**(辞書パック・n-gram など)には、コードのライセンスは及びません。それぞれの元データのライセンスに従います(下の表)

リポジトリに入れている自作のテストデータ(`data/eval/sample.tsv`、`data/romaji/`、`data/testdict/` など)も、コードと同じライセンスです。ただし、`data/eval/sudachi-sample.tsv`(SudachiDict の語)と、その語を含む `data/eval/baseline/` の評価結果は、元データである SudachiDict(Apache-2.0)のライセンスに従います([data/eval/README.md](data/eval/README.md))。

辞書データには、それぞれの出典のライセンスが適用されます。出典とライセンスは [sources.toml](sources.toml) にまとめてあり、辞書ファイルの META にも同梱が必要な文書ごと入ります。一覧を出力するコマンドは、辞書パックのオンオフと一緒に作ります。
| 出典 | ライセンス | 備考 |
|---|---|---|
| Mozc の辞書(`src/data/dictionary_oss`) | BSD-3-Clause、NAIST-2003(IPAdic)、沖縄辞書(パブリックドメイン) | 配布するときは、Mozc の LICENSE と dictionary_oss/README.txt の文面を同梱する |
| SudachiDict(core の small_lex・core_lex) | Apache-2.0(UniDic の一部は BSD-3-Clause) | 配布するときは、LICENSE-2.0.txt と LEGAL の文面を同梱する。LEGAL には UniDic・NEologd とその元データ(はてなキーワード・郵便番号データなど)の表示がある |
| Wikipedia 日本語版(CirrusSearch のダンプ) | CC-BY-SA-4.0 | ここから作るデータ(n-gram など)も CC BY-SA として扱い、base とは別のパックにする。コーパスと評価セットは、リポジトリに入れない。配布するときは、執筆者の表示(sources.toml の attribution)を同梱する |

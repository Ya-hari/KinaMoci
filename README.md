<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/banner-dark.svg">
  <img alt="KinaMoci — きなこもち？いや KinaMoci" src="assets/brand/banner-light.svg">
</picture>

# KinaMoci

KinaMoci-IME(きなもち)は、Windows と Linux(fcitx5・実験的)の日本語入力(IME)です。「急いで打っても、ちゃんとした文になる」を目指しています。Rust で一から書いていて、変換エンジンも自作です(Mozc のフォークではありません)。無料で、ソースはすべて公開しています。

公式サイト: <https://kinamoci.app>

## English

KinaMoci (KinaMoci-IME) is a free, open-source Japanese input method (IME) for Windows, with experimental support for Linux (fcitx5), written from scratch in Rust (it is not a fork of Mozc). Its goal is that your text comes out right even when you type in a hurry: it fixes common typos, keeps English words typed in romaji as English, and learns the words you choose. Conversion runs entirely on your PC, and what you type is never sent anywhere.

- **Download:** from the [latest release](https://github.com/Ya-hari/KinaMoci-ime/releases/latest)
  - Windows: `KinaMoci-<version>-setup.exe` (the installer is available in Japanese and English)
  - Linux (experimental): `kinamoci-<version>-linux-x86_64.tar.zst`, version 0.6.1 or later. Extract it and run `./install.sh`; see [packaging/linux/README.md](packaging/linux/README.md) (in Japanese)
- **Requirements:**
  - Windows: 64-bit (x64) Windows 10 or 11, with Microsoft IME in the Japanese language list
  - Linux: an x86_64 PC with fcitx5. The prebuilt add-on needs glibc 2.38 or later (for example Debian 13, Ubuntu 24.04 or later, Fedora 45, Arch Linux, openSUSE Tumbleweed)
- **Status:** stable (1.x) on Windows. Linux support and voice input are experimental. The files are not code-signed yet; see the [code signing policy](#コード署名の方針-code-signing-policy) below
- **Privacy:** [PRIVACY.md](PRIVACY.md) (in Japanese)

## ダウンロードと入れ方

### Windows

1. [最新のリリース](https://github.com/Ya-hari/KinaMoci-ime/releases/latest)から `KinaMoci-<版>-setup.exe` をダウンロードします(公式サイトのボタンからも同じものを取得できます)
2. `setup.exe` を開きます。管理者の確認が出たら「はい」を選びます
3. Win+Space で「日本語 - KinaMoci」を選びます。サインアウトは要りません

- **必要なもの:** 64 ビット(x64)の Windows 10・11(ARM64 は対象外)。日本語の言語リストに Microsoft IME があること(なければ、何も変えずに止まります)
- **署名:** ファイルには、まだコード署名がありません(下の[コード署名の方針](#コード署名の方針-code-signing-policy)。申請の準備をしています)。Windows が警告を出すことがあります。ダウンロードしたものは、`SHA256SUMS.txt` のハッシュと、ビルドの証明(GitHub の attestation)で確かめられます
- **打てなくなったら:** Win+Space で Microsoft IME に戻すか、スタートメニューの「KinaMoci の復旧」を使います([docs/guide/recovery.md](docs/guide/recovery.md))
- **解除:** 「設定 > アプリ > インストールされているアプリ」で、KinaMoci の「アンインストール」

zip 版、ハッシュの確かめ方、更新と解除の詳しいことは [docs/guide/windows.md](docs/guide/windows.md) にあります。

### Linux(fcitx5・実験的)

1. [最新のリリース](https://github.com/Ya-hari/KinaMoci-ime/releases/latest)から `kinamoci-<版>-linux-x86_64.tar.zst` をダウンロードして、展開します(`tar --zstd -xf …`)
2. 展開したフォルダで `./install.sh` を動かします。`~/.local` に入り、sudo は要りません
3. `install.sh` が最後に表示する環境変数の行(`FCITX_ADDON_DIRS=…`)を、ログインのときの環境変数に書き写して、ログインし直します
4. `fcitx5-configtool` で、入力メソッドの一覧に **KinaMoci** を足します

- **必要なもの:** x86_64 の PC と fcitx5。作り済みのアドオンには glibc 2.38 以上が要ります。Debian 13、Ubuntu 24.04・26.04、Fedora 45、Arch Linux、openSUSE Tumbleweed で、fcitx5 が読み込めることを確かめています(コンテナの中で。デスクトップで文字を打つところまでは、まだ確かめていません)。Debian 12・Ubuntu 22.04 では使えないので、ソースからビルドしてください
- **版:** 0.6.1 以降を使ってください。0.6.0 の Linux 版には、入れるスクリプトが入っていません
- **解除:** `~/.local/share/kinamoci/uninstall.sh`

更新のしかたや、うまく動かないときのことは [packaging/linux/README.md](packaging/linux/README.md)(配布物の中の `README-linux.md`)にあります。

## できること

1.0.0 でできることです。ライブ変換、予測変換、打ち間違いの吸収、日本語と英語の見分け、zenz の補正、学習は、設定画面でオフにできます。

- **変換:** ローマ字で打って、Space で文節ごとに変換します。← → で文節を移り、Shift+← → で文節の長さを変えます。候補は数字キー(1〜9)でも選べます
- **ライブ変換と予測変換:** 打った端から変換して見せます。入力中に予測の候補を出し、Tab で選びます
- **打ち間違いの吸収:** 隣のキー・抜け・余計な 1 文字・入れ替えを、前後の言葉から直して変換します。Esc で、打ったとおりに戻せます
- **送る前の誤変換の知らせ:** 手が止まったとき、間違って変換されていそうな文節の下に波線を出し、「もしかして」の候補から選んで直せます
- **zenz の補正:** 変換のあと、PC の中で動く小さな言語モデル(zenz)が、直しの候補を出します
- **音声入力(実験的):** 話した言葉を、PC の中で文字にします。はじめはオフで、使うにはモデルのダウンロードが要ります
- **日本語と英語の見分け:** ローマ字のまま打った英単語は、英字のまま残します。切り替えのキーを押さずに、混ぜて打てます
- **学習とユーザー辞書:** 選んだ候補を覚えて、次から上に出します。Ctrl+F7 で、語を登録できます。パスワードの欄などでは、学習しません
- **候補:** Space で変換したときの候補に、同じ読みの言葉、半角カタカナ、記号・絵文字・顔文字、難しい漢字や旧字体、打ったローマ字の英数字も出します
- **辞書:** Mozc の辞書に、SudachiDict の名詞、ふつうの言葉(JMdict)、地名(郵便番号データ)、英単語(EJDict-hand と、英語版の Wikipedia と Wiktionary の語)を足しています
- **入力モード:** 半角/全角キー、ひらがなキー、英数キー、変換キー(日本語)・無変換キー(英語)で切り替えます。ターミナルや VSCode などでは、英数から始まります
- **設定画面:** 見た目、変換、ユーザー辞書、学習などを変えられます
- **更新の知らせ:** 新しい版が出たら知らせます。設定画面の「更新」のページで、説明を読んでそのまま入れられます(入れるのは、ボタンを押したときだけ)
- **Linux(fcitx5):** 実験的に使えます(上の「ダウンロードと入れ方」)

まだないもの: コード署名、ユーザー辞書の検索と書き出し。今後の予定は [ROADMAP.md](ROADMAP.md) にあります。

## プライバシー

変換は、すべて PC の中で動きます。入力した内容も、利用状況も、外に送りません。学習の記録とユーザー辞書は、PC の中にだけ残します。

0.6.0 から(先行版を含む)は、新しい版を確かめるために、設定画面のプログラムが GitHub のリリース一覧を読みます。送るものはありません。インストールのときと設定画面で、止められます。

詳しくは [PRIVACY.md](PRIVACY.md)(公式サイトの[プライバシーポリシー](https://kinamoci.app/privacy)と同じもの)にあります。

## いまの段階

正式版(1.0.0)です。1.x の間に守る約束は、[ROADMAP.md](ROADMAP.md) の「1.0.0 で守る約束」にあります。対象は、Windows の 64 ビットのアプリです。Linux(fcitx5)と音声入力は「実験的」な機能で、動かないことや、途中で変わることがあります。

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
| [`kinamoci-corpus`](crates/kinamoci-corpus) | Wikipedia などから、コーパス・評価セット・n-gram を作るツール |
| [`kinamoci-ipc`](crates/kinamoci-ipc) | 設定ファイルと、プロセス間の通信(Windows は名前付きパイプ、Linux は Unix ドメインソケット)の型とクライアント |
| [`kinamoci-server`](crates/kinamoci-server) | 変換エンジンを持つ別プロセス。状態の表示と停止の `kinamoci-ctl` も入る |
| [`kinamoci-tsf`](crates/kinamoci-tsf) | Windows の入力メソッド(TSF の DLL) |
| [`kinamoci-settings`](crates/kinamoci-settings) | 設定画面(GPUI) |

Linux の入力メソッド(fcitx5 のアドオン、C++)は [`frontends/fcitx5/`](frontends/fcitx5) にあります。

`data/` には、リポジトリに入れる小さいデータ(ローマ字表、品詞の対応表、テスト用の辞書、評価用のテストセット)を置きます。
辞書の元データや生成した辞書は大きいのでリポジトリに入れず、`work/` と `build/` に置きます(どちらも `.gitignore` で除外)。

辞書は `.kmdic`、連接表は `.kmcon` という独自のバイナリ形式です。形式の説明は [docs/dev/format.md](docs/dev/format.md) にあります。

今後の予定は [ROADMAP.md](ROADMAP.md) にあります。

## ビルド

Rust 1.95 以降(edition 2024)が必要です。設定画面(`kinamoci-settings`)だけは、1.100 以降が必要です。Linux では、設定画面のビルドに `libfontconfig1-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libzstd-dev libssl-dev`(Ubuntu の名前)も要ります。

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

## Windows で使う(開発版)

配布版(zip)の入れ方は [docs/guide/windows.md](docs/guide/windows.md)、リリースの作り方は [docs/dev/release.md](docs/dev/release.md) です。以下は、ソースから作って使う手順です。

登録や解除の失敗で、日本語が入力できなくなるおそれがあります。先に [docs/guide/recovery.md](docs/guide/recovery.md)(戻し方)を読んでください。Microsoft IME が日本語の言語リストにないと、登録は止まります。

上の「辞書を作る」で `build/` に辞書を作ってから、PowerShell で実行します。

```powershell
cargo build --release -p kinamoci-tsf -p kinamoci-server
scripts\windows\install.ps1      # 登録する(管理者権限。昇格を求められる)
scripts\windows\status.ps1       # 状態を調べる
scripts\windows\uninstall.ps1    # 登録を消す
```

登録しても、既定の入力方式は変わりません。Win+Space で「日本語 - KinaMoci」に切り替えます。詳しくは [docs/dev/windows.md](docs/dev/windows.md) です。

## Linux で使う(開発版)

配布版の入れ方は、上の「ダウンロードと入れ方」です。ソースから作って入れる手順(`scripts/linux/install.sh`)と、Arch 系で使える `packaging/arch/PKGBUILD` は、[docs/dev/build-linux.md](docs/dev/build-linux.md) にあります。

## 評価

テストセット(`data/eval/*.tsv`)を変換して、1位の正解率・N位以内の正解率などを測ります。形式・指標・基準値は [data/eval/README.md](data/eval/README.md) にあります。

```sh
cargo run --release -p kinamoci-eval -- --failures --compare data/eval/baseline/mozc.json
```

## コーパスを作る

Wikipedia 日本語版を Sudachi で解析し、KinaMoci の語の単位に区切り直したコーパスと、評価セットを作ります。語のつながりの統計(n-gram)と連接コストの数え直しに使います。重い処理なので Linux の VM で動かす想定で、作り方は [docs/dev/corpus.md](docs/dev/corpus.md) にあります。

Wikipedia の文章は CC BY-SA 4.0 なので、作ったもの(`work/corpus/`)はリポジトリに入れません。

## 貢献

Issue と Pull Request を歓迎します。貢献は、MIT OR Apache-2.0 で受け取ります。詳しくは [CONTRIBUTING.md](CONTRIBUTING.md) です。参加するときは、[行動規範](CODE_OF_CONDUCT.md)を守ってください。脆弱性は、[SECURITY.md](SECURITY.md) の非公開の報告で受けます。

## ライセンス

コードは **MIT OR Apache-2.0** です。[LICENSE-MIT](LICENSE-MIT) と [LICENSE-APACHE](LICENSE-APACHE) の、どちらか好きな方の条件で使えます。著作権は ya-hari にあります。

第三者の著作物の表示は [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) にあります。組み込みのローマ字表(`data/romaji/default.tsv`)は、Mozc の表(BSD-3-Clause)をもとにしています。

**辞書やデータのパック**(辞書パック・n-gram など)には、コードのライセンスは及びません。それぞれの元データのライセンスに従います(下の表)。

リポジトリに入れている自作のテストデータ(`data/eval/sample.tsv`、`data/testdict/` など)も、コードと同じ MIT OR Apache-2.0 です。ただし、`data/eval/sudachi-sample.tsv`(SudachiDict の語)と、その語を含む `data/eval/baseline/` の評価結果は、元データである SudachiDict(Apache-2.0)のライセンスに従います([data/eval/README.md](data/eval/README.md))。

辞書データには、それぞれの出典のライセンスが適用されます。出典とライセンスは [sources.toml](sources.toml) にまとめてあり、辞書ファイルの META にも同梱が必要な文書ごと入ります。パックごとのライセンスの一覧は、`kinamoci-dictool licenses <ファイル>` で出せます(使い方は [docs/dev/packs.md](docs/dev/packs.md))。

| 出典 | ライセンス | 備考 |
|---|---|---|
| Mozc の辞書(`src/data/dictionary_oss`) | BSD-3-Clause、NAIST-2003(IPAdic)、沖縄辞書(パブリックドメイン) | 配布するときは、Mozc の LICENSE と dictionary_oss/README.txt の文面を同梱する |
| SudachiDict(core の small_lex・core_lex) | Apache-2.0(UniDic の一部は BSD-3-Clause) | 配布するときは、LICENSE-2.0.txt と LEGAL の文面を同梱する。LEGAL には UniDic・NEologd とその元データ(はてなキーワード・郵便番号データなど)の表示がある |
| Wikipedia 英語版(語の一覧とつづりの表) | CC-BY-SA-4.0 | よく使われる語の一覧(`data/english/wikipedia-words.tsv`)と、その辞書パック `english-wiki`、英語のつづりの表(`data/english/wikipedia-spellings.tsv`。日本語版の題も使う)。コードや、ほかの英単語の辞書とは別のファイルにする |
| JMdict(EDRDG) | CC-BY-SA-4.0 | ふつうの言葉の一覧(`data/packs/jmdict.tsv`)と IT の言葉の一覧(`data/packs/it.tsv`)と、その辞書パック `jmdict`・`it`。ほかの辞書とは別のファイルにする |
| Wikidata・一般名処方マスタ・万病辞書 | CC0-1.0・PDL1.0・CC-BY-4.0 | JMdict の医学の語と合わせた一覧(`data/packs/medical.tsv`)と、その辞書パック `medical`。パックの全体は CC BY-SA 4.0 で配る |
| 法令用語日英標準対訳辞書(法務省) | PDL1.0(公共データ利用規約) | JMdict の法律の語と合わせた一覧(`data/packs/law.tsv`)と、その辞書パック `law`。パックの全体は CC BY-SA 4.0 で配る |
| Wiktionary 英語版(英単語の一覧) | CC-BY-SA-4.0 | ふつうの英単語と変化形の一覧(`data/english/wiktionary-words.tsv`)と、その辞書パック `english-wiktionary`。ほかの英単語の辞書とは別のファイルにする |
| Wikipedia 日本語版(CirrusSearch のダンプ) | CC-BY-SA-4.0 | ここから作るデータ(n-gram、固有名詞パックなど)も CC BY-SA として扱い、base とは別のパックにする。コーパスと評価セットは、リポジトリに入れない。配布するときは、執筆者の表示(sources.toml の attribution)を同梱する |

## コード署名の方針 (Code signing policy)

**今の状態: 申請の準備をしています。** [SignPath Foundation](https://signpath.org) に、オープンソース向けの無償のコード署名を申請する準備をしています。今、配っているファイルには、まだ署名がありません。承認されたら、次の方針で署名します。

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)

- **署名するもの:** Windows 版のインストーラー(`setup.exe`)と、KinaMoci の実行ファイル・DLL
- **署名するのは、このリポジトリのソースから、GitHub Actions でビルドしたものだけです。** 手元でビルドしたものや、ほかの人が作ったものには署名しません
- **ほかのプロジェクトが作ったファイル**(同梱するライブラリの DLL など)には、KinaMoci の署名を付けません
- **秘密鍵:** 署名に使う証明書は SignPath Foundation のもので、秘密鍵は SignPath が HSM(鍵を外に取り出せないようにする専用の装置)で保管します。KinaMoci のプロジェクトは、秘密鍵を持ちません
- **署名の前に、毎回、承認する人が確かめます**
- **役割:**
  - 書く人とレビューする人(Committers and reviewers): [Ya-hari](https://github.com/Ya-hari)
  - 署名を承認する人(Approvers): [Ya-hari](https://github.com/Ya-hari)
  - ほかの人からの変更(Pull Request)は、レビューしてから入れます
  - メンバーは全員、GitHub と SignPath で二段階認証を使います
- **プライバシー:** [PRIVACY.md](PRIVACY.md)(プライバシーポリシー)。変換は PC の中だけで動き、入力した内容も利用状況も送りません。0.6.0 からは、新しい版を確かめるために GitHub のリリース一覧を読みます(インストールのときと設定画面で止められます)

In English: we are preparing to apply to SignPath Foundation for free code signing, and **the files are not signed yet**. Once accepted, only installers (`setup.exe`), executables and DLLs built by GitHub Actions from the source in this repository will be signed, and every signing request is approved manually. Binaries from other projects are not signed with this certificate. The certificate is issued to SignPath Foundation, and its private key is kept on SignPath's hardware security module (HSM); this project never holds the key. All team members use multi-factor authentication for GitHub and SignPath. Committers, reviewers and approvers: [Ya-hari](https://github.com/Ya-hari); pull requests from others are reviewed before merging. Privacy policy: [PRIVACY.md](PRIVACY.md). KinaMoci never sends what you type or how you use it; starting with 0.6.0, the settings app reads the GitHub release list to check for updates, which can be turned off in the installer and in the settings app.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/banner-dark.svg">
  <img alt="KinaMoci — きなこもち？いや KinaMoci" src="assets/brand/banner-light.svg">
</picture>

# KinaMoci

急いで打っても、ちゃんとした文になる日本語入力(IME)。Windows と Linux(fcitx5・実験的)で使えます。読みは「きなもち」。

**[ダウンロード](https://github.com/Ya-hari/KinaMoci-ime/releases/latest)** ・ [使い方](docs/guide/README.md) ・ [公式サイト](https://kinamoci.app) ・ [不具合の報告](https://github.com/Ya-hari/KinaMoci-ime/issues) ・ [English](#english)

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/hero-dark.png"><img alt="キーを打ち間違えても「今日はいい天気ですね」に変換され、候補を選んで確定するまでの 3 つの場面" src="assets/readme/hero-light.png" width="100%"></picture>

## できること

画像を押すと、使い方のページが開きます。

<p align="center">
  <a href="docs/guide/corrections.md#打ち間違いを直す"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/typo-dark.png"><img alt="osewaninarimsu と打ち間違えても「お世話になります」になる" src="assets/readme/typo-light.png" width="49%"></picture></a>
  <a href="docs/guide/corrections.md#日本語と英語の見分け"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/english-dark.png"><img alt="ローマ字の中の merge が、英字のまま残って「会議が終わったらmergeします」になる" src="assets/readme/english-light.png" width="49%"></picture></a>
  <a href="docs/guide/typing.md#ライブ変換"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/live-dark.png"><img alt="打っている途中で漢字に変わり、続きの予測「お疲れ様」が出ている" src="assets/readme/live-light.png" width="49%"></picture></a>
  <a href="docs/guide/corrections.md#送る前の誤変換の知らせ"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/notice-dark.png"><img alt="「熱い本を読む」の「熱い」に波線が付き、「もしかして 厚い」と出ている" src="assets/readme/notice-light.png" width="49%"></picture></a>
  <a href="docs/guide/dictionaries.md#辞書パック"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/packs-dark.png"><img alt="固有名詞パックがあると、「手島美術館」ではなく「豊島美術館」になる" src="assets/readme/packs-light.png" width="49%"></picture></a>
  <a href="docs/guide/voice.md"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/voice-dark.png"><img alt="Ctrl+Alt+H で始めると、カーソルのそばに「聞いています」と出る" src="assets/readme/voice-light.png" width="49%"></picture></a>
</p>

ほかにも、次のことができます。

- **[予測変換](docs/guide/typing.md#予測変換):** 打ちはじめから続きの言葉を出し、Tab で選びます
- **[学習とユーザー辞書](docs/guide/data.md#学習):** 選んだ候補を覚えます。Ctrl+F7 で語を登録できます
- **[zenz の補正](docs/guide/corrections.md#zenz-の補正):** PC の中で動く小さな言語モデルが、直しの候補を出します
- **[入力モード](docs/guide/modes.md):** ひらがなと英数の切り替えは、キーを変えられます。ターミナルなどは英数から始まります

変換エンジンは Rust で一から書いていて、Mozc のフォークではありません。無料で、ソースはすべて公開しています。

## 入れる

### Windows

1. [最新のリリース](https://github.com/Ya-hari/KinaMoci-ime/releases/latest)から `KinaMoci-<版>-setup.exe` をダウンロードします
2. `setup.exe` を開きます。管理者の確認が出たら「はい」を選びます
3. Win+Space で「日本語 - KinaMoci」を選びます。サインアウトは要りません

64 ビット(x64)の Windows 10・11 が対象です。日本語の言語リストに Microsoft IME が必要です。ファイルには、まだコード署名がないので、Windows が警告を出すことがあります([コード署名の方針](#コード署名の方針-code-signing-policy))。

打てなくなったら、Win+Space で Microsoft IME に戻してください([復旧の手順](docs/guide/recovery.md))。zip 版、ファイルの確かめ方、更新と解除は [Windows での入れ方](docs/guide/windows.md) にあります。

### Linux(fcitx5・実験的)

Debian・Ubuntu(x86_64):

```bash
sudo curl -fsSL -o /usr/share/keyrings/kinamoci-archive-keyring.gpg \
  https://pkg.kinamoci.app/keys/kinamoci-archive-keyring.gpg
sudo tee /etc/apt/sources.list.d/kinamoci.sources >/dev/null <<'EOF'
Types: deb
URIs: https://pkg.kinamoci.app/apt
Suites: stable
Components: main
Architectures: amd64
Signed-By: /usr/share/keyrings/kinamoci-archive-keyring.gpg
EOF
sudo apt update
sudo apt install kinamoci-ime
```

Fedora(x86_64):

```bash
sudo curl -fsSL -o /etc/yum.repos.d/kinamoci.repo https://pkg.kinamoci.app/rpm/kinamoci.repo
sudo dnf install kinamoci-ime
```

入れたらログインし直し、`fcitx5-configtool` で **KinaMoci** を足します。fcitx5 と glibc 2.38 以上が要ります(Debian 13、Ubuntu 24.04 以降など)。更新は、`apt upgrade`・`dnf upgrade` で届きます。やめるときは、パッケージと一緒に、置き場所の設定(`kinamoci.sources` か `kinamoci.repo`)も消してください。署名の鍵の指紋は `F7BA A111 CC03 2A4A 459A  C829 D9A6 F9FE BB67 DFDF` です。

ほかのディストリや、`tar.zst` で入れる方法は [Linux 版の説明](packaging/linux/README.md) にあります。Linux 版には、送る前の誤変換の知らせ、zenz の補正、音声入力、設定画面がありません([違うところ](docs/guide/linux.md))。

## プライバシー

変換は、すべて PC の中で動きます。打った文字、学習の記録、ユーザー辞書、設定、利用状況は、外に送りません。通信するのは、次のときだけです。どれも、通信のしくみ上、IP アドレスなどが相手に届きます。

| いつ | つなぐ先 |
|---|---|
| 新しい版の確認(設定で止められます) | GitHub |
| 音声入力のモデルのダウンロード(オンにしたとき)。zenz のモデルが見つからないときの入れ直し | GitHub |
| 辞書パックを「確かめる」「入れる」とき | pkg.kinamoci.app(「GitHub から取る」なら GitHub) |
| Linux で apt・dnf が一覧とパッケージを受け取るとき | pkg.kinamoci.app |

pkg.kinamoci.app では、辞書パックと Linux のパッケージが落とされた回数を、ファイルごとに数えます(だれが落としたかは残しません)。公式サイトの扱いを含めた全体は [PRIVACY.md](PRIVACY.md) にあります。

## English

KinaMoci is a free, open-source Japanese input method for Windows, with experimental support for Linux (fcitx5), written from scratch in Rust. It fixes common typos, keeps English words typed in romaji as English, and learns the words you choose. Conversion runs entirely on your PC, and what you type is never sent anywhere.

Download it from the [latest release](https://github.com/Ya-hari/KinaMoci-ime/releases/latest) (64-bit Windows 10 or 11; the installer is available in English). For Linux, use the apt or dnf commands above. The files are not code-signed yet. The documentation is in Japanese.

## 作る人向け

[ビルドと開発](docs/dev/build.md) ・ [文書の一覧](docs/README.md) ・ [今後の予定](ROADMAP.md) ・ [貢献のしかた](CONTRIBUTING.md) ・ [行動規範](CODE_OF_CONDUCT.md) ・ [脆弱性の報告](SECURITY.md)

## ライセンス

コードは **MIT OR Apache-2.0** です([LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE))。辞書とデータは、元データごとのライセンスです([詳しい説明](docs/dev/licenses.md)、[第三者の表示](THIRD-PARTY-NOTICES.md))。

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

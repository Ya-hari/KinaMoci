# KinaMoci の Linux 版(fcitx5)

**状態: 実験的です。** 動かないことや、版によって変わることがあります。困ったときは、[Issue](https://github.com/Ya-hari/KinaMoci-ime/issues) で知らせてください。

この配布物には、作り済みのファイル(`usr/` の下)と、入れるスクリプト・解除のスクリプトが入っています。ビルドは要りません。

## 必要なもの

- x86_64 の PC
- fcitx5(ディストリのパッケージ。設定の画面の `fcitx5-configtool` も)
- systemd のユーザーセッション(なくても使えます。そのときは、サーバーを自分で起動します)

fcitx5 の入れ方の例:

```bash
# Debian / Ubuntu
sudo apt install fcitx5 fcitx5-config-qt fcitx5-frontend-gtk3 fcitx5-frontend-qt5

# Fedora
sudo dnf install fcitx5 fcitx5-configtool fcitx5-gtk fcitx5-qt

# Arch Linux
sudo pacman -S fcitx5 fcitx5-configtool fcitx5-gtk fcitx5-qt
```

### 作り済みのアドオンが使えるディストリ

作り済みのアドオンには、glibc 2.38 以上と、GCC 13.2 以上の libstdc++ が要ります。コンテナの中で、fcitx5 が KinaMoci を読み込めるかを確かめた結果です(2026-12-24)。デスクトップで文字を打つところまでは、確かめていません。

| ディストリ | fcitx5 の版 | 結果 |
|---|---|---|
| Debian 13 | 5.1.12 | 使えます |
| Ubuntu 24.04 | 5.1.7 | 使えます |
| Ubuntu 26.04 | 5.1.19 | 使えます |
| Fedora 45 | 5.1.25 | 使えます |
| Arch Linux | 5.1.25 | 使えます |
| openSUSE Tumbleweed | 5.1.23 | 使えます |
| Debian 12、Ubuntu 22.04 | 5.0 系 | **使えません**(glibc と libstdc++ が古いため)。ソースからビルドしてください |

使えないディストリでは、`install.sh` が、何も入れずに理由を出して止まります。

## 入れる

```bash
tar --zstd -xf kinamoci-<版>-linux-x86_64.tar.zst
cd kinamoci-<版>-linux-x86_64
./install.sh
```

`~/.local` に入り、systemd のユーザーサービス(`kinamoci-server.service`)を有効にして、サーバーを起動します。sudo は要りません。

- 別の場所に入れるときは `--prefix` を付けます(例: `sudo ./install.sh --prefix /usr/local`)。root で入れたときは、サービスは `/etc/systemd/user/` に置くだけなので、使う人ごとに `systemctl --user enable --now kinamoci-server.service` を動かします
- systemd を使わないときは `--no-systemd` を付けます。サーバーは `~/.local/bin/kinamoci-server &` で起動します

### 環境変数を足す

fcitx5 は、ディストリの場所にあるアドオンしか読みません。`~/.local` に入れたアドオンを読ませるため、ログインのときの環境変数に `FCITX_ADDON_DIRS` を足します。`install.sh` が、この PC に合う行を最後に表示するので、それを書き写してください。

たとえば Debian・Ubuntu では、`~/.config/environment.d/kinamoci.conf` に次の 1 行を書きます(Fedora は `/usr/lib64/fcitx5`、Arch は `/usr/lib/fcitx5` になります):

```text
FCITX_ADDON_DIRS=/home/<名前>/.local/lib/fcitx5:/usr/lib/x86_64-linux-gnu/fcitx5
```

`~/.local` 以外に入れたときは、`XDG_DATA_DIRS` の行も表示されます。`~/.profile` に書くときは、行の頭に `export` を付けます。

### KinaMoci を足す

1. ログインし直します(環境変数を読み直すため)
2. `fcitx5-configtool` を開き、入力メソッドの一覧から **KinaMoci** を足します

### 候補の窓の見た目を選ぶ(好みで)

fcitx5 の候補の窓は、fcitx5 が描きます。KinaMoci の色のテーマを 2 つ(明るい・暗い)入れてあるので、使うときは、fcitx5 の設定で選びます。

1. `fcitx5-configtool` の「アドオン」から、「クラシックユーザーインターフェース」の設定を開きます
2. 「テーマ」で **KinaMoci** か **KinaMoci Dark** を選びます

背景は少し透けていて、KDE では後ろがぼけます(すりガラス)。ぼけるかどうかは、デスクトップと fcitx5 の版によります。GNOME など、候補の窓をデスクトップが描く環境では、テーマは効きません。窓が動くアニメーションは、fcitx5 にはありません。

**実際のデスクトップでの見た目は、まだ確かめていません。**

### 句読点を変える(好みで)

「，．」などを使うときは、`~/.config/kinamoci/settings.json` に書きます。値は `"、。"`(既定)・`"，．"`・`"、．"`・`"，。"` のどれかです。保存すると、1 秒ほどで効きます。

```json
{ "format": "kinamoci-settings", "version": 1, "conversion": { "punctuation": "，．" } }
```

すでに設定ファイルがあるときは、`"conversion"` の中に `"punctuation"` の行だけを足してください。

## 更新する

新しい版の配布物を展開して、同じように `./install.sh` を動かします(`--prefix` を付けて入れたときは、同じものを付けます)。サーバーを止めて、入れ直して、起動し直します。設定・ユーザー辞書・学習のデータは残ります。

## 状態を見る

```bash
~/.local/bin/kinamoci-ctl status
systemctl --user status kinamoci-server.service
```

## 解除する

```bash
~/.local/share/kinamoci/uninstall.sh
```

展開したフォルダの `./uninstall.sh` でも同じです。設定・ユーザー辞書・学習のデータは残ります。それも消すときは `--remove-user-data` を付けます。入れるときに足した環境変数は、手で消してください。

## ファイルの場所

| 種類 | 場所 |
|---|---|
| サーバー | `~/.local/bin/kinamoci-server`、`kinamoci-ctl` |
| 辞書と言語モデル | `~/.local/share/kinamoci/data/` |
| fcitx5 のアドオン | `~/.local/lib/fcitx5/kinamoci.so`、`~/.local/share/fcitx5/{addon,inputmethod}/kinamoci.conf` |
| fcitx5 のテーマ | `~/.local/share/fcitx5/themes/{kinamoci,kinamoci-dark}/` |
| サービス | `~/.config/systemd/user/kinamoci-server.service` |
| 設定 | `~/.config/kinamoci/settings.json` |
| ユーザー辞書 | `~/.config/kinamoci/user-dictionary.tsv` |
| 学習のデータ | `~/.local/share/kinamoci/learning/` |
| ログ | `~/.local/state/kinamoci/log/server.log` |
| ライセンス | `~/.local/share/licenses/kinamoci/`(配布物の中では `usr/share/licenses/kinamoci/`) |

## うまく動かないとき

- **KinaMoci が一覧に出ない:** 環境変数を足してから、ログインし直したかを確かめます。`fcitx5 -r -d --verbose='*=5'` で起動し直すと、アドオンを読んだかがログに出ます
- **「準備中」のまま変わらない:** `kinamoci-ctl status` でサーバーが動いているかを見ます。動いていなければ、`~/.local/state/kinamoci/log/server.log` を見てください
- **作り済みのアドオンが読めない(上の表にないディストリ):** ソースからビルドしてください。手順は [docs/dev/build-linux.md](https://github.com/Ya-hari/KinaMoci-ime/blob/main/docs/dev/build-linux.md) にあります。Arch 系では、`packaging/arch/PKGBUILD` でもビルドできます

## ソースとライセンス

ソースコードの場所は `SOURCE.txt` にあります。KinaMoci のコードは MIT OR Apache-2.0、辞書と言語モデルは元のデータごとのライセンスです(`usr/share/licenses/kinamoci/` を見てください)。

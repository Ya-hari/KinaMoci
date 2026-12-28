# Linux で KinaMoci を使う(fcitx5・ソースからビルドする)

このページは、リポジトリからビルドして入れる人向けです。リリースの配布物(`kinamoci-<版>-linux-x86_64.tar.zst`)を入れるだけなら、ビルドは要りません。展開して `./install.sh` を動かします。説明は、配布物の中の `README-linux.md`(元は [packaging/linux/README.md](../packaging/linux/README.md))にあります。

**状態: 実験的(X11 / Wayland の実機デスクトップでの確認はこれから)。**
変換エンジン本体(`kinamoci-server`)は Windows と共通で、Linux では Unix ドメインソケットで通信し、fcitx5 アドオン(`frontends/fcitx5/`)から使います。

## 必要なもの

- Rust ツールチェーン(1.95 以上)
- C++20 コンパイラ(`g++` など)、`cmake`、`pkg-config`
- fcitx5 の開発パッケージと `nlohmann-json`
- 辞書ファイル(`base-mozc.kmdic`、`mozc.kmcon` など。リポジトリの `build/` に用意するか、`--data-dir` で指定)

主なディストリビューションでのパッケージ例:

```bash
# Ubuntu / Debian
sudo apt install cmake g++ pkg-config fcitx5 libfcitx5core-dev fcitx5-modules-dev nlohmann-json3-dev

# Fedora
sudo dnf install cmake gcc-c++ pkgconf-pkg-config fcitx5 fcitx5-devel json-devel

# Arch Linux
sudo pacman -S cmake gcc pkgconf fcitx5 nlohmann-json
```

## インストールと起動

### 1. ユーザー領域に入れる(既定: `~/.local`)

```bash
scripts/linux/install.sh
```

辞書ファイルが別の場所にあるときは `--data-dir /path/to/data` を付けます。
サーバーだけを先に試したいときは `--skip-fcitx5` を付けます。

`~/.local` に入れた場合、fcitx5 がアドオンを見つけられるように、ログイン時の環境変数(`~/.profile` や `~/.config/environment.d/kinamoci.conf` など)に次を追加してから fcitx5 を再起動します。

```bash
export FCITX_ADDON_DIRS="$HOME/.local/lib/fcitx5:/usr/lib/x86_64-linux-gnu/fcitx5:/usr/lib/fcitx5"
export XDG_DATA_DIRS="$HOME/.local/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
```

### 2. Arch 系 OS(Arch Linux / EndeavourOS / Manjaro / CachyOS など)

`packaging/arch/PKGBUILD` を使って `pacman` 管理下で導入できます。fcitx5 アドオンもその環境の最新 `fcitx5` に合わせてネイティブビルドされます。

```bash
cd packaging/arch
makepkg -si
```

### 3. システム領域に入れる(`/usr/local` など)

```bash
# 先に通常ユーザーで Rust バイナリをビルドし、fcitx5 のみシステム側へ入れることもできます
scripts/linux/install.sh --prefix /usr/local --skip-systemd
```

### 4. fcitx5 で KinaMoci を追加する

1. `fcitx5 -r` で fcitx5 を再起動します
2. `fcitx5-configtool` を開き、入力メソッド一覧から **KinaMoci** を追加します

### 5. 候補の窓の見た目と、句読点(好みで)

fcitx5 用のテーマを 2 つ(`kinamoci`・`kinamoci-dark`)入れます。選び方と、句読点の変え方は、[配布物の説明](../packaging/linux/README.md)と同じです。
設定の「半透明」と「なめらかな動き」は Windows 版の候補ウィンドウの設定で、Linux では使いません(窓は fcitx5 が描くため。透けとぼかしは、テーマで決まります)。

## サーバーの管理

インストールすると、systemd ユーザーサービス(`~/.config/systemd/user/kinamoci-server.service`)が登録されます。

```bash
# 状態の確認
scripts/linux/status.sh
kinamoci-ctl status

# サーバーの再起動・停止
systemctl --user restart kinamoci-server.service
systemctl --user stop kinamoci-server.service
```

systemd を使わない環境では、`kinamoci-server` をバックグラウンドで起動し、止めるときは `kinamoci-ctl stop` を使います。

## ファイルの場所(XDG 準拠)

| 種類 | 場所 |
|---|---|
| 設定ファイル | `$XDG_CONFIG_HOME/kinamoci/settings.json` (既定: `~/.config/kinamoci/settings.json`) |
| ユーザー辞書 | `$XDG_CONFIG_HOME/kinamoci/user-dictionary.tsv` |
| 学習データ | `$XDG_DATA_HOME/kinamoci/learning/learning.tsv` (既定: `~/.local/share/kinamoci/...`) |
| 取り込んだ辞書 | `$XDG_DATA_HOME/kinamoci/dictionaries/` |
| あとから入れた辞書パック | `$XDG_DATA_HOME/kinamoci/packs/` |
| 打ち間違いの記録 | `$XDG_DATA_HOME/kinamoci/typo-log/typo-log.tsv` |
| ログ | `$XDG_STATE_HOME/kinamoci/log/server.log` (既定: `~/.local/state/kinamoci/log/server.log`) |
| 通信用ソケット | `$XDG_RUNTIME_DIR/kinamoci/{control,ime}.sock` (未設定時は `${TMPDIR:-/tmp}/kinamoci-<uid>/`) |

ソケットのディレクトリは `0700`、ソケットファイルは `0600` で作成され、他のユーザーからは接続できません。

## アプリごとの最初の入力モード

ターミナル(`alacritty`・`kitty`・`konsole`・`gnome-terminal`・`wezterm`・`foot`・`ghostty` など)とコードエディタ(`code`・`cursor`・`zed` など)では、既定で直接入力から始まります。
fcitx5 はアプリのプログラム名を `app:<小文字の名前>` としてサーバーに送るため、`settings.json` の `app_modes` で上書きできます。

## アンインストール

```bash
scripts/linux/uninstall.sh
```

設定・ユーザー辞書・学習データは残ります。学習・記録・ユーザー辞書も消したいときは `--remove-user-data` を付けます。

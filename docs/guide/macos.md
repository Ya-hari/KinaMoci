# macOS で KinaMoci を使う

KinaMoci-IME の macOS ネイティブ版（実験的、InputMethodKit アプリ `KinaMoci.app`）です。Apple Silicon (arm64) と Intel (x86_64) の両方に対応するユニバーサルバイナリとしてビルドでき、変換サーバー（`kinamoci-server`）と基本辞書（Mozc 辞書）を `.app` 内に同梱しています。

## 動作環境

- macOS 12 (Monterey) 以降（Apple Silicon / Intel 両対応）

## インストール方法（`.dmg` / `.zip`）

1. ソースからビルドして作成した `dist/KinaMoci-<version>-macos-*.dmg`（または `.zip`）を開きます。
2. 中の **`KinaMoci.app`** をダブルクリックして起動します。
   - 未署名（ad-hoc 署名）アプリのため、初回起動時に Gatekeeper の警告が出た場合は、**Control キーを押しながら `KinaMoci.app` をクリック →「開く」**（または「システム設定」→「プライバシーとセキュリティ」→「このまま開く」）を選んでください。
3. セットアップ画面が表示されたら **「インストールして有効化」** を押します。
   - `KinaMoci.app` が `~/Library/Input Methods/KinaMoci.app` にコピーされ、日本語入力メソッドとして登録されます。
4. メニューバーの入力メニューから **KinaMoci-IME** を選びます。
   - 入力メニューに出てこない場合は、「システム設定」→「キーボード」→「テキスト入力」→「入力ソース」の「編集」から「日本語」→「KinaMoci-IME」を追加してください（反映されない場合は一度ログアウトして再ログインしてください）。

## 主な操作

| キー | 動作 |
|---|---|
| ローマ字入力 → `Space` | 文節ごとに変換、もう一度押すと次の候補 |
| `1`〜`9` | 変換中の候補を番号で選択 |
| `←` / `→` | 文節の移動 |
| `Shift+←` / `Shift+→` | 文節の長さの変更 |
| `Enter` | 確定 |
| `Esc` | 変換や入力の取り消し |
| `かな` / `英数` (JIS キーボード) | ひらがな入力 / 直接入力の切り替え |
| `Ctrl+Space` | 入力モードの切り替え（設定 `keys.ctrl_space` がオンのとき） |
| `Ctrl+Delete` (`Ctrl+Fn+Delete`) (変換中) | 学習で上位に上がった候補の学習を取り消す |

ターミナル（Terminal.app / iTerm2 / WezTerm / Ghostty / Alacritty / Kitty / Warp）やコードエディター（VS Code / Cursor / Zed / Xcode）では、既定で直接入力から始まります。

## ファイルの場所

| 種類 | 場所 |
|---|---|
| アプリ本体 | `~/Library/Input Methods/KinaMoci.app` |
| 設定ファイル | `~/Library/Application Support/KinaMoci/settings.json` |
| ユーザー辞書 | `~/Library/Application Support/KinaMoci/user-dictionary.tsv` |
| 学習データ | `~/Library/Application Support/KinaMoci/learning/learning.tsv` |
| 打ち間違いの記録 | `~/Library/Application Support/KinaMoci/typo-log/typo-log.tsv` |
| ログ | `~/Library/Logs/KinaMoci/log/server.log` |
| 通信用ソケット | `/tmp/kinamoci-<uid>/{control,ime}.sock` |

ソケットのディレクトリは `0700`、ソケットファイルは `0600` で作成され、他のユーザーからは接続できません。

## アンインストール

配布版の `KinaMoci.app` を開いて **「アンインストール」** を押すか、以下のコマンドで削除できます。

```bash
~/Library/Input\ Methods/KinaMoci.app/Contents/MacOS/kinamoci-ctl stop 2>/dev/null || true
rm -rf ~/Library/Input\ Methods/KinaMoci.app
```

設定・ユーザー辞書・学習データは `~/Library/Application Support/KinaMoci/` に残ります。完全に消したい場合はそのフォルダも削除してください。

## ソースからビルドする

macOS 上で Xcode Command Line Tools と Rust ツールチェーン（1.95 以降）を用意して実行します。

```bash
# ユニバーサルバイナリ用ターゲットを追加
rustup target add x86_64-apple-darwin aarch64-apple-darwin

# 辞書データを作成
scripts/fetch/mozc.sh
cargo run --release -p kinamoci-dictool -- import-mozc

# KinaMoci.app・.dmg・.zip を dist/ に作成
bash scripts/macos/package.sh
```

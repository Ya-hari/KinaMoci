# Linux で違うこと

Linux 版(fcitx5)は**実験的**です。変換のエンジンと辞書は Windows 版と同じですが、使えない機能があります。入れ方、更新、解除は [Linux 版の説明](../../packaging/linux/README.md) にあります。

| 機能 | Linux |
|---|---|
| 変換、ライブ変換、予測変換 | 使えます |
| 打ち間違いの直し、日本語と英語の見分け | 使えます |
| 学習、ユーザー辞書 | 使えます。候補の登録(変換中の Ctrl+F7)はできますが、登録の窓は開きません |
| 送る前の誤変換の知らせ、zenz の補正、音声入力 | 使えません |
| 設定画面 | 入っていません。設定ファイルを手で書きます |

## キー

- モードの切り替えは、**半角/全角**と**英数**キーです。どちらも、押すたびに切り替わります
- ひらがなキー、変換キー、無変換キーには、まだ働きがありません
- 変換中のキーは、[打ち方と変換](typing.md#キーの一覧) と同じです(変換キーと無変換キーを除く)
- 候補の窓は fcitx5 が描きます。見た目は、fcitx5 のテーマ(`kinamoci`・`kinamoci-dark`)で選びます。設定の「半透明」と「なめらかな動き」は使いません

## 設定する

`~/.config/kinamoci/settings.json` に書きます。保存すると、1 秒ほどで効きます。次の例は、ライブ変換をオフにします。

```json
{ "format": "kinamoci-settings", "version": 1, "conversion": { "live": false } }
```

よく使う項目:

| したいこと | `"conversion"` の中に書くもの |
|---|---|
| ライブ変換を使わない | `"live": false` |
| 予測変換を使わない | `"prediction": false` |
| 打ち間違いを直さない | `"typo_absorption": false` |
| 英語を見分けない | `"english_detect": false` |
| Space をいつも半角にする | `"space_width": "half"` |
| 「，．」を使う | `"punctuation": "，．"` |

全部の項目は [設定ファイルの説明](../dev/settings.md) にあります。

アプリごとのはじめのモードは、[入力モード](modes.md#アプリごとのはじめのモード) と同じ `app_modes` で変えます。Linux では `exe:` の代わりに `app:` と、小文字にしたプログラムの名前を書きます(`"app:kitty"`)。

登録した言葉は `~/.config/kinamoci/user-dictionary.tsv` に入ります。

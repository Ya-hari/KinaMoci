# 設定ファイル(settings.json)

**状態: 案(PR 2 で決める)。** 設定画面(Slint の GPLv3 版。設定画面も GPL-3.0-or-later)と、サーバー(`kinamoci-server`)の間の約束です。形の変更は、この文書を先に直します。
型の定義は、`kinamoci-ipc` クレート(設定画面からそのまま依存して使える)にあります(PR 2 で作る)。

## 場所と、だれが書くか

- 場所: `%APPDATA%\KinaMoci\settings.json`(Roaming。小さく、PC を移っても持ち越したい設定だけを置く)
- **書くのは、設定画面だけ。** サーバーは、読むだけで、ファイルを書き換えない(壊れていても、直さずに、既定値で動く)。書いたら、ReloadSettings で知らせる
- 学習データ(`%LOCALAPPDATA%\KinaMoci\learning\`)・ログ(`%LOCALAPPDATA%\KinaMoci\log\`)は、別の場所(Local。PC ごと)
- 文字コードは UTF-8(BOM なし)、JSON

## 書き込みと反映

**設定画面が `settings.json` を書き換えたあとは、必ず、管理用パイプ([ipc.md](ipc.md))に `ReloadSettings` を送る。** 反映の本筋は、これ。

1. 設定画面は、同じフォルダに一時ファイル(`settings.json.tmp`)を書いてから、`settings.json` に置き換える(途中の状態を、サーバーに読ませない)
2. **そのあと、`ReloadSettings` を送る。** サーバーは、ファイルを読み直して、すぐ反映する(候補ウィンドウは、次に開くときから。開いているものは、その場で)。応答の `warnings` に、捨てた項目が入る
3. サーバーが動いていなくて、パイプが開けないときは、`ReloadSettings` は送れない。ファイルだけ書いておけば、サーバーが、次に起動したときに読む
4. 保険として、サーバーは、`settings.json` の更新時刻を 1 秒ごとに調べて、変わっていたら読み直す。`ReloadSettings` を送り忘れても、手でファイルを書き換えても、最大 1 秒ほどで反映される。**ただし、これは保険。設定画面は、`ReloadSettings` に頼ること**(応答で、反映できたか・捨てた項目があるかが分かる)
5. 「変更はすぐ反映されます」(プレビューの下の文)は、1〜2 を、変更ごとに(200 ミリ秒まとめて)行うこと
## 形(version 1)

```json
{
  "format": "kinamoci-settings",
  "version": 1,
  "appearance": {
    "theme": "light",
    "accent": "#8A3B3B",
    "smooth_motion": true,
    "candidate_window": {
      "corner_radius": 8,
      "font_size": 17,
      "page_size": 9,
      "frosted_glass": true,
      "show_reading": false
    }
  }
}
```

| キー | 型 | 範囲・値 | 既定値 | 設定画面の項目 |
|---|---|---|---|---|
| `appearance.theme` | 文字列 | `"light"` / `"dark"` / `"system"` | `"light"` | 見た目 > テーマ > 配色 |
| `appearance.accent` | 文字列 | `#RRGGBB`(大文字・小文字どちらも) | `"#8A3B3B"`(小豆色) | 見た目 > テーマ > アクセントの色 |
| `appearance.smooth_motion` | 真偽 | | `true` | 見た目 > 動き > なめらかな動き |
| `appearance.candidate_window.corner_radius` | 整数 | 0〜16(px) | `8` | 見た目 > 候補ウィンドウ > 角の丸さ |
| `appearance.candidate_window.font_size` | 整数 | 12〜22(px) | `17` | 見た目 > 候補ウィンドウ > 文字の大きさ |
| `appearance.candidate_window.page_size` | 整数 | `5` か `9` | `9` | 見た目 > 候補ウィンドウ > 一度に出す候補の数 |
| `appearance.candidate_window.frosted_glass` | 真偽 | | `true` | 見た目 > 候補ウィンドウ > すりガラス |
| `appearance.candidate_window.show_reading` | 真偽 | | `false` | 見た目 > 候補ウィンドウ > 候補の横に読みを出す |

- `frosted_glass` は、ぼかしの PR(最後)まで、効かない(値は、いまから読み書きできる)
- アクセントの色の選択肢(赤茶 `#8A3B3B`・緑 `#5E7A3E`・茶 `#8C5A33`・青 `#2F4F7A`・灰 `#4A4440`)は、設定画面の見た目の話で、ファイルには、色の値だけを入れる(ほかの色も、手で書ける)

### これから足す項目(予約)

設定画面の「入力」「変換」「辞書パック」「学習」「ショートカット」は、対応する機能ができたときに、トップのキーとして足す
(`input`・`conversion`・`dictionaries`・`learning`・`shortcuts`)。**キーを足すだけなら、`version` は上げない。**
たとえば、ショートカットは `"shortcuts": { "<操作の名前>": ["Ctrl+Space", ...] }` の形を考えているが、IME のオン・オフを作るときに決める。

## 読み込みの決まり(サーバー側)

- **ないキーは、既定値。** 空の `{}` でも、ファイルがなくても、既定値で動く
- **知らないキーは、無視する**(読み飛ばすだけで、エラーにしない)
- **範囲外・型違いの値は、その項目だけ既定値にして、ほかの項目は使う。** どの項目を捨てたかは、`GetStatus` の `settings.warnings` で返す(設定画面の下のステータスバーに出せる)
- **JSON として読めないファイルは、全部を既定値にする。** これも、`warnings` で返す
- **`version` が、サーバーの知っているより大きいときは、既定値で動く**(新しい設定画面が書いたファイルを、古いサーバーが、中途半端に読まない)。`warnings` で返す
- **`format` が違う、または、ないときは、読み込まない**(別のファイルを、間違えて読まない)

## 設定画面側の決まり

- **知らないキーを、消さない。** 読んだ JSON を値のまま(`serde_json::Value`)覚えておいて、自分の知っているキーだけを書き換えて、書き戻す(新しいサーバーが足したキーを、古い設定画面が消さないため)
- 書き込む前に、範囲を直す(スライダーなどで、範囲外にならないようにする)
- 「初期値に戻す」は、そのページのキーを消す(既定値になる)か、既定値を書く。どちらでもよい
- ファイルが壊れていたら、上書きする前に、`settings.json.bak` に退避する

## バージョンの上げ方

- キーの追加(既定値つき)・範囲を広げる: `version` は同じ
- キーの名前・意味・型の変更、範囲を狭める: `version` を上げる。サーバーは、古い version のファイルを読んで、新しい形に直す(書き戻さない)。設定画面が、次に保存するときに、新しい形になる
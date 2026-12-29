# 設定ファイル(settings.json)

**状態: 作った。** 設定画面(`kinamoci-settings`)と、サーバー(`kinamoci-server`)の間の約束です。形の変更は、この文書を先に直します。
型の定義は、`kinamoci-ipc` クレート(設定画面からそのまま依存して使える)にあります。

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
    "mode_popup": true,
    "candidate_window": {
      "corner_radius": 16,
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
| `appearance.mode_popup` | 真偽 | | `true` | 見た目 > 入力モード > 切り替えたときに「あ」「A」を出す(設定画面の項目は、まだない) |
| `appearance.candidate_window.corner_radius` | 整数 | 0〜16(px) | `16` | 見た目 > 候補ウィンドウ > 角の丸さ |
| `appearance.candidate_window.font_size` | 整数 | 12〜22(px) | `17` | 見た目 > 候補ウィンドウ > 文字の大きさ |
| `appearance.candidate_window.page_size` | 整数 | `5` か `9` | `9` | 見た目 > 候補ウィンドウ > 一度に出す候補の数 |
| `appearance.candidate_window.frosted_glass` | 真偽 | | `true` | 見た目 > 候補ウィンドウ > 半透明 |
| `appearance.candidate_window.show_reading` | 真偽 | | `false` | 見た目 > 候補ウィンドウ > 候補の横に読みを出す(漢字などを含む候補にだけ出す。ひらがな・カタカナだけの候補と、英字の候補には出さない) |

- `frosted_glass` は、Windows の候補の窓の背景を透かす(ぼかしは付けない)。Windows の「透明効果」がオフのときと、ハイコントラストでは、透けない窓になる
- `smooth_motion` は、Windows の候補の窓を出すとき(0.1 秒)と、選択を移すとき(0.08 秒)の動き。Windows の「アニメーション効果」がオフのときは、動かさない
- どちらも、入力モードの「あ」「A」の窓には付けない。Linux では使わない(窓は fcitx5 が描く。[linux.md](build-linux.md))
- アクセントの色の選択肢(赤茶 `#8A3B3B`・緑 `#5E7A3E`・茶 `#8C5A33`・青 `#2F4F7A`・灰 `#4A4440`)は、設定画面の見た目の話で、ファイルには、色の値だけを入れる(ほかの色も、手で書ける)

### 学習

```json
{ "learning": { "enabled": true } }
```

| キー | 型・値 | 既定値 |
|---|---|---|
| `learning.enabled` | 真偽。選んだ候補を覚えて、次から上に出す(書かなければオン、`false` でオフ) | `true` |

- オフの間は、覚えず、覚えたものも使わない(消さない)。次のキーから効く
- 保存先は `%LOCALAPPDATA%\KinaMoci\learning\learning.tsv`(中身と考え方は [learning.md](learning.md))
- 設定画面に編集の項目ができるまで、**保存の処理(`apply_to`)は、`learning` を書き換えない**(手で書いた内容を消さないため)

### 打ち間違いの記録

```json
{ "typo_record": { "enabled": false } }
```

| キー | 型・値 | 既定値 |
|---|---|---|
| `typo_record.enabled` | 真偽。打ち間違いを直したときの出来事を、この PC の中に記録する(テストセットを作る材料。[typo-record.md](typo-record.md)) | `false` |

- 既定はオフ。オンにしたときだけ記録する。パスワードなど、学習しない欄では、オンでも記録しない
- 保存先は `%LOCALAPPDATA%\KinaMoci\typo-log\typo-log.tsv`。外には送らない
- 設定画面から、全部消せる(サーバーの `ClearTypoLog`)

### 変換

```json
{
  "conversion": { "live": true, "live_space": "last", "space_width": "follow", "punctuation": "、。", "prediction": true, "typo_absorption": true, "english_detect": true, "review_notice": true, "review_delay_ms": 800 }
}
```

| キー | 型・値 | 既定値 |
|---|---|---|
| `conversion.live` | 真偽。ライブ変換(打っている途中の読みを、変換して見せる) | `true` |
| `conversion.live_space` | `"last"` / `"first"`。ライブ変換中の Space で、最初に選ぶ文節 | `"last"` |
| `conversion.space_width` | `"follow"` / `"half"`。入力していないときの Space の幅。`"follow"` は入力モードに従う(ひらがなは全角、直接入力は半角。Shift+Space で逆)。`"half"` はいつも半角。設定画面の「入力」のページで変えられる | `"follow"` |
| `conversion.punctuation` | `"、。"` / `"，．"` / `"、．"` / `"，。"`。「、」「。」を打ったときに入る文字。画面に出すときと確定するときにだけ変えるので、変換の結果と学習は変わらない。辞書の語が持っている「。」(「モーニング娘。」など)は変えない。設定画面の「入力」のページで変えられる | `"、。"` |
| `conversion.prediction` | 真偽。予測変換(入力中に、変換候補と予測を出し、Tab で選ぶ) | `true` |
| `conversion.typo_absorption` | 真偽。打ち間違いを直して変換する(隣のキー・抜け・余計な 1 文字・入れ替えを直した読みも試す。[ime.md](ime.md)) | `true` |
| `conversion.english_detect` | 真偽。日本語と英語の自動の見分け(ローマ字のまま打った英単語を、英語のまま残す。英単語の辞書 `english.kmdic` と `english-wiki.kmdic` を使う。[ime.md](ime.md)) | `true` |
| `conversion.review_notice` | 真偽。送る前の誤変換の知らせ(手が止まったら、間違っていそうな文節の下線を変える。[misconversion-notice-plan.md](../plans/misconversion-notice-plan.md)) | `true` |
| `conversion.review_delay_ms` | 整数 200〜5000。手が止まってから、知らせるまでの時間(ミリ秒) | `800` |
| `conversion.review_margin` | 整数 0〜5000。知らせる境目(1 位と、近い候補の点の差がこれより小さい文節に印を付ける。小さいほど、印が少ない)。**設定画面には出さない裏の値**で、保存しても書き換えない | `800` |
| `conversion.zenz` | 真偽。Space で変換したあと、少し遅れて zenz の補正を出す([ime.md](ime.md) の `Correct`)。`kinamoci-zenz`(サーバーの隣)とモデル(`zenz.gguf`。インストール先の `data` にあればそれを、なければ `%LOCALAPPDATA%\KinaMoci\zenz-model` を使う。サーバーの `--zenz-model` で変えられる)がなければ、オンでも何もしない。AVX2 などがない CPU でも動かさず、設定画面に理由を出す(この値は変えない)。設定画面では「変換」のページにある(`kinamoci-zenz` が入っている版だけ) | `true` |
| `conversion.zenz_live` | 真偽。ライブ変換の途中で、手が 0.25 秒止まったときにも、zenz の補正を出す。`conversion.zenz` と `conversion.live` がオンのときだけ効く。オフにしても、Space のあとの補正は出る。設定画面では「変換」のページにある(`kinamoci-zenz` が入っている版だけ) | `true` |
| `voice.enabled` | 真偽。実験的。音声入力([voice-input.md](voice-input.md))。`voice` の 4 つは、設定画面の「音声入力」のページで変えられる(音声入力のプログラムが入っている版だけ。ほかのページの保存では書き換えない) | `false` |
| `voice.key` | `"ctrl+shift+"` か `"ctrl+alt+"` に、`a`〜`z`・`0`〜`9`・`f1`〜`f12` を続けたもの、`"ctrl_henkan"`・`"ctrl_muhenkan"`・`"ctrl_space"`(`keys.ctrl_space` より先)・`"none"`。音声入力を呼び出すキー | `"ctrl+alt+h"` |
| `voice.clean` | 真偽。「えー」や言い直しを省く | `true` |
| `voice.mic` | 文字列か `null`。マイクの id(`kinamoci-voice --list-mics` で出るもの)。`null` は Windows の既定 | `null` |

- 次のキーから効く
- 設定画面の「変換」のページで変えられる(`space_width` と `punctuation` は「入力」のページ)。保存の処理(`apply_to`)は、ここに書いたキーだけを書き換える

### 辞書パック

```json
{ "packs": { "sudachi": true, "jmdict": true, "zipcode": true, "names": true, "literature": false, "otaku": true, "law": false, "it": false, "medical": false } }
```

| キー | 型・値 | 既定値 |
|---|---|---|
| `packs.sudachi` | 真偽。Sudachi の名詞(`sudachi.kmdic`)を使う | `true` |
| `packs.jmdict` | 真偽。ふつうの言葉のパック(`jmdict.kmdic`。JMdict から選んだ、ほかの辞書にない言葉。[packs.md](packs.md))を使う。設定ファイルに書いていなければオン | `true` |
| `packs.zipcode` | 真偽。地名パック(`zipcode.kmdic`。郵便番号データ)を使う | `true` |
| `packs.names` | 真偽。固有名詞パック(`names.kmdic`。Wikipedia の人名・地名・作品名など。[packs.md](packs.md))を使う。設定ファイルに書いていなければオン | `true` |
| `packs.literature` | 真偽。文学パック(`literature.kmdic`。青空文庫のルビから作った、小説の古い表記。[packs.md](packs.md))を使う。小説を書く人向け | `false` |
| `packs.otaku` | 真偽。オタクパック(`otaku.kmdic`。手で書いた、アニメ・ゲーム・ネットの言葉。[packs.md](packs.md))を使う。候補のほか、予測にも出る。設定ファイルに書いていなければオン | `true` |
| `packs.law` | 真偽。法律のパック(`law.kmdic`。法令用語の辞書と JMdict から選んだ、法律や裁判の言葉。[packs.md](packs.md))を使う。仕事や勉強で使う人向け | `false` |
| `packs.it` | 真偽。IT のパック(`it.kmdic`。JMdict から選んだ、IT の言葉)を使う。仕事や勉強で使う人向け | `false` |
| `packs.medical` | 真偽。医療のパック(`medical.kmdic`。薬・病気・体の部位・検査の名前)を使う。仕事や勉強で使う人向け。診療の判断には使わない | `false` |

- オフにしたパックは、変換器が引かない(パックのファイルがないときと同じ変換になる)。言語モデルと学習は、そのまま使う
- 基本の辞書(Mozc)は、いつも使う。英単語の辞書は、`conversion.english_detect` で決める。どちらも、ここには書けない
- 項目の名前は、パックの ID(META の `name`)。設定画面の「辞書パック」のページで変えられる。次のキーから効く
- 書いていないパックは、既定値で動く(`packs` がない古い設定ファイルも、そのまま読める)。知らないパックの値は、保存しても残す

#### パックを新しくする

「辞書パック」のページで、固有名詞・文学・オタクのパックだけを新しくできる(`crates/kinamoci-settings/src/pack_section.rs`。取り方と確かめ方は [update.md](update.md)、設計は [pkg.md](pkg.md))。設定ファイルには何も書かない。

- **つなぐのは、「確かめる」「新しくする」(または「入れる」)「GitHub から取る」を押したときだけ。** ページを開いただけでは、つながない。新しい版があることも、自分からは知らせない
- **2 つの版の見せ方:** 使うのは、いつも版の新しいほう。パックの行に、使っている版と、それが「KinaMoci に入っているもの」か「あとから入れたもの」かを出す。KinaMoci を新しくして、あとから入れたものが同じか古くなったら、「もう使いません」と出す
- **「消す」が消すのは、あとから入れたものだけ。** KinaMoci に入っている版に戻る。サーバーが使っていれば、止めてから消す
- **入れたあと:** サーバーは起動のときだけパックを読むので、止めて、次に打つキーで起動させる。設定画面が前に出ていないとき(ほかのアプリで打っているかもしれない)は止めず、「使う」のボタンを出す

### 更新

```json
{ "update": { "channel": "stable" } }
```

| キー | 型・値 | 既定値 |
|---|---|---|
| `update.channel` | `"stable"` / `"beta"` / `"alpha"`。どの版まで、更新を知らせるか。`"beta"` は、画面では「RC」([update.md](update.md)) | `"stable"` |

- 設定画面の「更新」のページで変えられる。使うのは設定画面だけで、サーバーは読まない。知らない値は `"stable"` とみなす
- ほかの設定の保存(`apply_to`)は、`update` を書き換えない
- 確かめるかどうかは、ここではなく、レジストリの `HKCU\Software\KinaMoci` の `UpdateCheck`(インストーラーと同じ値を使うため)

### キー

```json
{
  "keys": { "henkan": "ime_on", "muhenkan": "ime_off", "ctrl_space": "none" }
}
```

| キー | どのキーか | 既定値 |
|---|---|---|
| `keys.henkan` | 変換キー(入力中でないとき) | `"ime_on"` |
| `keys.muhenkan` | 無変換キー(入力中でないとき) | `"ime_off"` |
| `keys.ctrl_space` | Ctrl+Space | `"none"` |

値は、次の 4 つのどれか。

| 値 | 動き |
|---|---|
| `"ime_on"` | 日本語にする |
| `"ime_off"` | 英語にする |
| `"toggle"` | 日本語と英語を切り替える |
| `"none"` | アプリに渡す |

- 次のキーから効く。知らない値は、その項目だけ既定値にして、`warnings` に出す
- 入力中の変換(Space と同じ)と無変換(カタカナとひらがなの行き来)は決まっていて、この設定では変わらない([ime.md](ime.md))
- 半角/全角・ひらがな・英数キーは、いつも同じ動きで、設定にはない
- 設定画面に項目ができるまで、**保存の処理(`apply_to`)は、`keys` を書き換えない**(手で書いた内容を消さないため)。それまでは、ファイルを手で書き換える

### アプリごとの最初の入力モード

```json
{
  "app_modes": [
    { "match": ["exe:code"], "initial": "hiragana" },
    { "match": ["exe:notepad"], "initial": "direct" }
  ],
  "default_initial_mode": "hiragana"
}
```

| キー | 型・値 | 既定値 |
|---|---|---|
| `app_modes` | 配列。`match` はアプリの名前(「種類:値」。[ime.md](ime.md))の配列、`initial` は `"direct"` か `"hiragana"` | 空 |
| `default_initial_mode` | `"direct"` / `"hiragana"` | `"hiragana"` |

- 上から見て、最初に合った行を使う。利用者の行は、組み込みの一覧より先。大文字・小文字は区別しない
- 読めない行は、その行だけを捨てて、`warnings` に出す
- 新しく開いたアプリ(と、入力メソッドを選び直したアプリ)から効く
- `default_initial_mode` は、設定画面の「入力」のページで変えられる。`app_modes` は、まだファイルに手で書く。**ほかのページの保存(`apply_to`)は、この 2 つのキーを書き換えない**(手で書いた内容を消さないため)

### これから足す項目(予約)

次の機能の設定は、できたときに、トップのキーとして足す
(`input`・`dictionaries`・`learning`・`shortcuts`)。**キーを足すだけなら、`version` は上げない。** 設定画面には、使えるようになった項目だけを出す(仮の項目は出さない)。
入力モードを変えるキーは、上の `keys` にある。ほかの操作のショートカットは、`"shortcuts": { "<操作の名前>": ["Ctrl+F7", ...] }` の形を考えているが、作るときに決める。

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
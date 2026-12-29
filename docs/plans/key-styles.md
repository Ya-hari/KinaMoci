# キーの型(1.2.0 の設計の案)

**これから:** 1.2.0 の予定。コードはまだない。

ほかの IME に慣れた人が、入力中のキーを、慣れた割り当てに変えられるようにする。**まだ案で、コードはない。** 持ち主が見てから作り始める。

- 型は 5 つ: KinaMoci(既定)、MS-IME、ATOK、Google 日本語入力、Mac
- 型を選んだあと、操作ごとにキーを変えられる
- 既定の「KinaMoci」は、今の動きそのもの。今使っている人の動きは変わらない

調べた日: 2026-12-28。実機では何も試していない。

## 1. 調べた結果: 4 つの IME の入力中のキー

「未確認」は、その IME の公式の文書で見つからなかったもの。似た製品の表から推測できるものは、表の下に分けて書いた。

### 打っている途中(変換の前)

| 操作 | MS-IME [1][2] | ATOK [3] | Google [5] | Mac [6] |
| --- | --- | --- | --- | --- |
| 変換 | Space | Space、変換、Ctrl+↓ | Space、変換 | Space |
| 確定 | Enter | Enter、Ctrl+M | Enter、Ctrl+M、Ctrl+Enter | Return |
| 取り消し(全部消す) | 未確認 | Esc、Ctrl+[ | Esc、Ctrl+Z | Esc、Clear |
| 予測に入る | Tab、↓ | Tab(推測変換) | Tab、↓(予測が出ているとき) | 未確認 |
| 出ている予測をすぐ確定 | 未確認 | Shift+Enter、Ctrl+Enter | Shift+Enter | 未確認 |
| カーソルを左・右 | 未確認 | ←・→、Ctrl+K・L | ←・→、Ctrl+S・D、Ctrl+K・L | ←・→、Ctrl+S・D |
| カーソルを先頭・末尾 | 未確認 | Ctrl+←・→ | Home・End、Ctrl+←・→、Ctrl+A・F | 未確認 |

### 変換中

| 操作 | MS-IME [1][2] | ATOK [3] | Google [5] | Mac [6] |
| --- | --- | --- | --- | --- |
| 次の候補 | Space、↓ | Space、Shift+Space、Ctrl+↓ | Space、変換、↓、Ctrl+X | Space、↓、Ctrl+N |
| 前の候補 | Shift+Space、↑ | ↑、Ctrl+↑ | Shift+Space、↑、Shift+変換、Shift+Tab、Ctrl+E | Shift+Space、↑、Ctrl+P |
| 候補を 1 ページ送る・戻す | 未確認 | 変換・Shift+変換 | PageDown・PageUp、Shift+↓・↑ | Shift+↓・↑、Ctrl+V・R |
| 全部確定 | Enter | Enter、Ctrl+M | Enter、Ctrl+M、Ctrl+Enter | Return |
| 先頭の文節だけ確定 | 未確認 | **↓**、Ctrl+N | Ctrl+↓、Ctrl+N | 未確認 |
| 読みに戻す | 未確認 | Backspace、Ctrl+H | Esc、Backspace、Ctrl+H、Ctrl+Z | Esc |
| 全部消す | 未確認 | Esc、Ctrl+[ | なし | 未確認 |
| 前・次の文節へ | 未確認 | **Shift+←・→** | ←・→、Ctrl+S・D | 未確認 |
| 先頭・末尾の文節へ | 未確認 | Ctrl+←・→ | Home・End、Ctrl+←・→、Ctrl+A・F | 未確認 |
| 文節を短く | 未確認 | **←**、Ctrl+K | Shift+←、Ctrl+K | Shift+←、Ctrl+I |
| 文節を長く | 未確認 | **→**、Ctrl+L | Shift+→、Ctrl+L | Shift+→、Ctrl+W、Ctrl+O |

太字は、今の KinaMoci と意味が逆、または大きく違うもの。ATOK は、矢印だけで文節を伸び縮みさせる。

### 文字の種類の変換(どちらの状態でも)

| 操作 | MS-IME [1] | ATOK [3] | Google [5] | Mac [6] |
| --- | --- | --- | --- | --- |
| ひらがな | F6 | F6、Ctrl+U | F6、Ctrl+U | F6、Ctrl+J |
| 全角カタカナ | F7 | F7、Ctrl+I | F7、Ctrl+I | F7、Ctrl+K |
| 半角カタカナ(英数字なら半角) | F8 | F8、Ctrl+O | F8、Ctrl+O | F8、Ctrl+;(※) |
| 全角英数 | F9 | F9、Ctrl+P | F9、Ctrl+P | F9、Ctrl+L |
| 半角英数 | F10 | F10、Ctrl+@ | F10、Ctrl+T | F10、Ctrl+: |
| 変換キー | 再変換 | 変換、次の候補群 | 変換、次の候補 | キーがない |
| 無変換キー | ひらがな → 全角カナ → 半角カナ | 半角無変換固定入力のオン・オフ | ひらがな → 全角カナ → 半角カナ | キーがない |

※ Mac の F8・Ctrl+; は、「半角カタカナ」の入力ソースを使っているときだけ半角カタカナ。それ以外はローマ字になる。

### 「未確認」についての補足

- **MS-IME**: Microsoft の文書には、文節の移動、伸び縮み、部分確定、取り消し、Ctrl+U などが載っていない。ただし、ATOK の「MS-IME スタイル」[4] と Mozc の MS-IME 風 [5] は、次の点で一致する。MS-IME の型の初めの案はこれにし、**本物の MS-IME で持ち主に確かめてもらう**
  - ←・→ で文節の移動、Shift+←・→(Ctrl+K・L)で伸び縮み、Home・End で先頭と末尾
  - Ctrl+U・I・O・P・T で文字の種類、Ctrl+↓・Ctrl+N で部分確定、PageDown・PageUp で候補のページ
  - Esc・Backspace・Ctrl+Z で読みに戻す
- **Google 日本語入力**: 公式ヘルプ [7] にあるのは「ATOK・MS-IME・ことえりから選べ、1 つずつ変えられる」ことだけで、キーの表はない。上の列は、元になったオープンソース版 Mozc の MS-IME 風の表(Windows 版の既定)。製品版と同じかは未確認
- **Mac の文節の移動**: Apple の文書は、日本語版も英語版も「次の文節 = ↑・Ctrl+B、前の文節 = ↓・Ctrl+F」と書いている。横書きの説明としては不自然で、そのままは信じられない。ATOK の「macOS 標準風」[8] は「前 = ←、次 = →」なので、型はこちらにして、実機で確かめる
- **版による違い**: ATOK の古い FAQ(ATOK 2008)[9] では、読みに戻す・全部消すなどの一部のキーが違う。上の表は、Windows 11/10 向けの今のマニュアルに合わせた

### 出典

1. Microsoft サポート「Microsoft 日本語 IME」 <https://support.microsoft.com/ja-jp/windows/hardware/input-devices/microsoft-japanese-ime>
2. Microsoft Learn "Japanese IME" <https://learn.microsoft.com/en-us/globalization/input/japanese-ime>
3. ジャストシステム『ATOK for Windows』マニュアル 66 ページ「ショートカットキー一覧(ATOK スタイル)」 <https://atok.com/other/support/howtouse/windows/atok34w.pdf>
4. 同 67 ページ「MS-IME スタイル」
5. Mozc の `ms-ime.tsv`(BSD-3-Clause、コミット `83e3c2b`) <https://github.com/google/mozc/tree/master/src/data/keymap>
6. Apple「日本語入力ソースのキーボードショートカット」 <https://support.apple.com/ja-jp/guide/japanese-input-method/jpim10263/mac>
7. Google 日本語入力ヘルプ <https://support.google.com/ime/japanese/answer/166764?hl=ja>
8. ATOK for Mac「macOS 標準風」 <https://atok.com/other/support/howtouse/mac/ap/pgs/ap_key_kotoeri.htm>
9. ジャストシステム FAQ 040816 <https://support.justsystems.com/faq/1032/app/servlet/qadoc?QID=040816>

## 2. ほかの IME は、型をどう作っているか

- **Mozc**: 「状態・キー・操作」の 3 列の表を、型ごとに 1 つ持つ。状態は、直接入力、入力前、入力中、変換中、予測中など。変換・無変換をオンとオフにする指定は、小さな表を上に重ねて作る。「カスタム」は、型を丸ごと写してから直す
- **MS-IME**: 「Microsoft IME」と「ATOK」の 2 つの型があり、選んだあとに一部のキーを変えられる [1]
- **ATOK**: 操作の一覧はどの型でも同じで、型ごとにキーだけが違う。MS-IME 風と macOS 風もこの形

KinaMoci は、**操作の一覧は 1 つ、型はキーの表、利用者の変更は違いだけを上に重ねる**形にする。丸ごと写す形だと、あとで型の間違いを直しても、変更した人には届かないため。

表は、上の出典から自分たちで書く。Mozc のファイルは写さない。Google の型は、Mozc の表をもとにするので、`THIRD-PARTY-NOTICES.md` の Mozc の項目(BSD-3-Clause)に書き足す。

## 3. 取れないキー、気をつけるキー

| キー | Windows(TSF) | Linux(fcitx5) |
| --- | --- | --- |
| F6〜F9 | 普通に届くはず。今は「その他」として扱っていて、区別していない | 同じ |
| F10 | メニューを開くシステムのキー [10]。Mozc は TSF に予約して受け取っている [11]。**同じ形にする** | 普通に届くはず |
| Ctrl+英字 | 今も入力中は届いている(確定して捨てている)。仮想キー番号から、どの英字かを決め直す必要がある | 英字と Ctrl で届く |
| Ctrl+;・:・@・[ | キーボードの配列で場所が変わる。英語配列の「:」は Shift が要る | **Ctrl+; は、fcitx5 のクリップボードの呼び出しと、既定で重なる** [12] |
| Ctrl+Space | 届く | fcitx5 の入力メソッドの切り替えと、既定で重なる [13] |
| Alt つき(Mac の Option) | 普通の受け口には届かない。1 つずつ予約が要るので、**1.2.0 では使えなくする** | 使えるが、Windows に合わせて使えなくする |
| 変換・無変換 | 届く。英語配列にはキーがない | 今の部品が受け取っていないので、足す |
| Mac の英数・かなキー | 規格どおりなら「IME オフ・オン」のキーとして届く [14]。それなら今の作りで動く。Mac のキーボードが実際にそう送るかは**未確認** | 受け取り方は**未確認** |
| Win つき | 使わない | 使わない |

Mac の Ctrl+J・K・L は、どちらでも取れる見込み。受け取るのは**入力中だけ**なので、打っていないときのアプリのショートカットは今までどおり効く。入力中のキーを先に取ってしまうアプリがあるかは未確認。

10. <https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-syskeydown>
11. Mozc `src/win32/tip/tip_text_service.cc`
12. fcitx5 `src/modules/clipboard/clipboard.h`
13. fcitx5 `src/lib/fcitx/globalconfig.cpp`
14. <https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/keyboard-japan-ime>

## 4. 今の動きを、どう広げるか

今は、`session.rs` の `action` という 1 つの関数が、「状態とキー」から操作を決めている。ここを表に置き換える。操作のあとの処理と、変換の仕組みには触らない。

- **状態**は 3 つ: 打っている途中、変換中、予測を選んでいる途中
- **打っていないとき**の動き(変換・無変換・Ctrl+Space でのオンとオフ)は、今の `keys.*` のまま
- 型で変えないもの: 文字のキー、数字での候補選び、半角/全角、Ctrl+F7(単語の登録)、Ctrl+Delete(候補を忘れる)
- 表にないキーは、今と同じ(確定して、キーは捨てる)

新しく作る操作は 6 種類。

1. ひらがな・全角カタカナ・半角カタカナ・全角英数・半角英数への変換(5 つ)
2. ひらがな → 全角カナ → 半角カナの順送り
3. 先頭の文節だけ確定
4. 候補のページ送り
5. 出ている予測をすぐ確定
6. 変換中に全部消す

**1.2.0 では作らないもの**: 再変換、確定の取り消し、ATOK の推測変換・連想変換・1 音確定・固定入力、辞書を切り替える変換。ATOK の Tab は、KinaMoci の予測に入る動きにする。

## 5. settings.json の形

```json
"keys": {
  "henkan": "ime_on",
  "muhenkan": "ime_off",
  "ctrl_space": "none",
  "style": "atok",
  "custom": {
    "commit_first_clause": ["Ctrl+N"],
    "to_half_alnum": ["F10", "Ctrl+T"]
  }
}
```

- `style`: `kinamoci`(既定)、`ms_ime`、`atok`、`google`、`mac`。書いていなければ `kinamoci`
- `custom`: 型から変えた操作だけを書く。書いた操作は、キーの一覧が丸ごと置き換わる。`[]` は「キーなし」
- 型を変えても、`custom` は残る。画面には「変更をすべて戻す」を置く
- `henkan`・`muhenkan`・`ctrl_space` は今のまま、打っていないときだけに効く。型を選んでも書き換えない
- 項目を足すだけなので、`version` は上げない

操作の名前は状態とつながっている。`convert` は打っている途中、`next_candidate` は変換中だけ。だから Space が両方にあっても、ぶつからない。

ぶつかったときと、間違いがあるとき:

| 場合 | 動き |
| --- | --- |
| `custom` のキーを、型の別の操作が使っている | `custom` が勝つ |
| `custom` どうしで、同じ状態の同じキー | 操作の一覧で先のものが勝ち、警告を出す |
| 音声入力の始めるキー(`voice.key`)と同じ | 音声入力が勝ち、警告を出す |
| 知らない型・操作・キー、使えないキー(修飾なしの文字、Alt・Win つき) | そこだけ無視して、警告を出す |
| `commit` が空 | 無視して、型のキーに戻す(確定できなくなるのを防ぐ) |

サーバーにつながらないときの DLL だけの動きは、今と同じ「KinaMoci」の型になる。

## 6. 設定画面

左の一覧に「キー」のページを足す。

```text
キー
  キーの型      [ KinaMoci ▾ ]   KinaMoci / MS-IME / ATOK / Google 日本語入力 / Mac
                ATOK に近い割り当てです。←→ で文節を伸び縮みさせます。

  打っていないとき
    変換キー      [ 日本語入力をオン ▾ ]
    無変換キー    [ 日本語入力をオフ ▾ ]
    Ctrl+Space    [ 何もしない ▾ ]

  打っている途中
    変換する            Space  変換            [変える]
    カタカナにする      F7  Ctrl+I             [変える]
  変換中
    文節を短くする      ←  Ctrl+K              [変える]
    先頭の文節を確定    Ctrl+N    変更あり     [変える] [戻す]
  予測を選んでいる途中
    …
                                    [変更をすべて戻す]
```

- 「変える」は、音声入力のキーを決める画面と同じく、キーを押して決める。使用中のキーなら「今は『次の候補』に使っています」と出して、選び直すか置き換える
- 型の名前の下に、いちばん違う点を 1 行で書く
- 「使い方」のページのキーの説明は、今は決まった文。選んだ型から作るように変える

## 7. 変換と打つ速さが変わらないことの確かめ方

1. **今の動きと同じか**: 作り替える前に、「状態 × キー × 修飾キー」のすべての組み合わせで、今の答えを記録する。「KinaMoci」の型の答えが、全部同じことをテストする
2. **変換の精度**: `kinamoci-eval` で、`my.tsv` の 1 位の正解率が 76.0% のままで、結果の違いが 0 件なこと
3. **速さ**: 前と後を交互に測り、最速値で比べる。変換は `--timing`、1 打鍵は `--keystroke`。表は設定を読むときに 1 度だけ作り、打鍵では引くだけにする
4. **型ごとのテスト**: この文書の表の 1 行ずつを、キーを送るテストにする
5. **実機**: Windows では F10 と Ctrl+英字をメモ帳、ブラウザ、Word、VS Code で試す。Linux では Ctrl+; と変換・無変換を試す

2 と 3 は、測定用の VM で測る。

## 8. PR の分け方

どれも 1.1.0 の正式版のあとにマージする。

| 順 | 題 | 中身 |
| --- | --- | --- |
| 1 | `refactor:` | 今の動きを表にする。動きは変わらない。全組み合わせのテスト |
| 2 | `feat:` | 新しい操作と、F6〜F10・Ctrl+英字の受け取り(DLL、fcitx5、IPC)。まだどの型からも使わない |
| 3 | `feat:` | 4 つの型と、`style`・`custom` |
| 4 | `feat:` | 設定画面の「キー」のページと、「使い方」の表示 |

各 PR で `docs/dev/ime.md`・`docs/dev/settings.md` も直す。2 だけでは使う人に見える変化がないので、リリースの一文は 3 と 4 に書く。

DLL とサーバーの版がずれても、知らないキーは「その他」になるだけなので、IPC の版は上げずに済む見込み。

## 9. 決めてほしいこと

1. **「KinaMoci」の型に F6〜F10 を足すか。** 今は F7 などを押すと、ひらがなで確定する。すすめ: 1.2.0 では足さず、今の動きを守る。使いたい人は 1 つずつ足せる
2. **型を選んだとき、打っていないときの変換・無変換も変えるか。** 本物の ATOK は、変換キーでオンとオフを切り替える。すすめ: 変えない。同じページで選べるようにする
3. **Mac の Ctrl+; を Linux でどうするか。** すすめ: 型には入れたまま、F8 でも同じことができると文書に書く
4. **MS-IME の「未確認」の行。** すすめ: 上の補足の案で作り、持ち主が本物の MS-IME で確かめてから 3 の PR をマージする

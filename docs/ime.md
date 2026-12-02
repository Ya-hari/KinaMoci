# IME 用パイプ(DLL ↔ サーバー)と、Session

**状態: 決定(PR 3 で実装する)。** アプリの中の DLL(`kinamoci_tsf.dll`)と、サーバー(`kinamoci-server`)の間の約束です。
管理用パイプ([ipc.md](ipc.md))と、同じ作り(長さつき JSON、`Hello`、`id`)にしてあります。

## 方針

- **入力中の状態(Session)は、サーバーが持つ。** DLL は、キーを送って、返ってきた結果を、アプリの画面に反映するだけ。変換のきまりを直しても、サーバーを再起動するだけで済み、アプリを開き直さなくてよい(DLL は、アプリに読み込まれたままになるため)
- **サーバーが落ちても、アプリを巻き込まない。** DLL は、入力中の文字を写しで持っておき、サーバーが答えない・落ちたときは、ひらがなで確定して、ローカルの動き(PR 1 の殻)に切り替える
- **DLL は薄いまま。** 辞書・変換・候補の選択は、サーバー。DLL に残るのは、Windows のキー → [`Key`](#キーの形) の変換、画面への反映、サーバーとの通信、逃げ道だけ

## PR の分け方

| PR | 中身 | 確かめ方 |
|---|---|---|
| **3a** | `kinamoci-core::session`(Session の動き)、`kinamoci-ipc::ime`(この文書の型)、サーバーへのエンジンの組み込み(辞書の読み込み・`engine` が `loading` → `running`)と、IME 用パイプ | Windows なしで、単体テスト。`ctl` に似た小さなクライアントで、キーを送って、結果を見る |
| **3b** | DLL からサーバーへつなぐ。サーバーの自動起動。`install.ps1` が、サーバーと辞書をコピーする | メモ帳で、Space で変換できる |

候補ウィンドウは PR 4(サーバーが、自分の窓として描く)、文節変換は PR 5、学習は PR 6。

## パイプ

- 名前: `\\.\pipe\kinamoci-<ユーザーの SID>-ime`(`kinamoci-ipc::pipe::ime_pipe_path_for`)
- 通信の形・上限・エラーは、管理用パイプと同じ(4 バイトの長さ + UTF-8 の JSON、上限 1 MiB、`{ "id", "method", "params" }` と `{ "id", "result" }` / `{ "id", "error" }`)
- **アクセス権:** そのユーザーと、**ストアアプリ(AppContainer)**だけがつなげる。リモートからは、つなげない。SDDL は次のとおり。
  ```text
  D:P(A;;GA;;;<ユーザーの SID>)(A;;GRGW;;;S-1-15-2-1)(A;;GRGW;;;S-1-15-2-2)S:(ML;;NW;;;LW)
  ```
  - `S-1-15-2-1` は ALL APPLICATION PACKAGES、`S-1-15-2-2` は ALL RESTRICTED APPLICATION PACKAGES。**AppContainer のプロセスは、ユーザーの SID への許可だけでは、アクセスを通してもらえない**(この 2 つへの許可が要る)
  - `S:(ML;;NW;;;LW)` は、整合性レベルを Low にする。管理者権限(昇格)で動くアプリから、サーバーが起動されても、ふつうのアプリや AppContainer(Low)が、つなげなくならないため
  - この PC で調べた結果: **メモ帳は、ストア版でも AppContainer ではない**(マニフェストが `runFullTrust`、トークンも通常)。AppContainer で動いているのは、`SearchHost`(スタートメニューの検索窓)・`copilotapp` など。つながるかの確認は、3b で、検索窓で打って行う
- 接続は、DLL の 1 回の起動(`Activate`、アプリのスレッドごと)につき 1 本。切れたら、Session も消える

## 要求の一覧(protocol 1)

### `Hello`

```text
params: { "protocol": 1, "client": "kinamoci-tsf", "client_version": "0.1.0", "app": "Notepad.exe" }   // app は、ログ用。省略できる
result: { "protocol": 1, "server_version": "0.1.0", "engine": "running" }
```

`engine` は、`"loading"`(辞書を読み込み中)・`"running"`・`"error"`(辞書を読めなかった)。
`Hello` の前に、ほかの要求が来たら `hello_required`。対応していない `protocol` は `unsupported_protocol`([ipc.md](ipc.md) と同じ)。

### `CreateSession` / `DeleteSession`

```text
CreateSession   params: {}                  result: { "session": 1 }
DeleteSession   params: { "session": 1 }    result: {}
```

- Session は、1 つの接続の中で、いくつでも作れる(上限 16)。DLL は、アプリのスレッドごとに 1 つ作り、文書(TSF のコンテキスト)が変わるときは、`Reset` する
- 知らない `session` は `unknown_session`

### `TestKey`

このキーを、IME が受け取るか(アプリに渡さないか)を答える。**状態は変えない。** DLL の `OnTestKeyDown` が使う。

```text
params: { "session": 1, "key": { "kind": "char", "char": "k" }, "modifiers": { "ctrl": false, "alt": false, "shift": false } }
result: { "eaten": true }
```

### `SendKey`

キーを処理して、画面に反映する内容を返す。DLL の `OnKeyDown` が使う。`params` は `TestKey` と同じ。

```text
result: {
  "consumed": true,                 // false なら、アプリに渡す(DLL は、何もしない)
  "committed": "きょうは",          // 確定した文字列。なければ null
  "preedit": {                      // 入力中(下線つき)の文字列。入力中でなければ null
    "text": "きょうは",
    "cursor": 4,                    // text の中の位置(文字の数。Unicode のコードポイント単位)
    "state": "input"                // "input"(読みの入力中。点線)| "converting"(変換後を選んでいる。実線)
  },
  "notice": null                    // "engine_not_ready" など、知らせたいこと。なければ null
}
```

- DLL は、`committed` があれば、先にアプリに挿入して、そのあと `preedit` を、入力中の文字として出す(確定したあとに、新しい入力が始まることがある)
- **`preedit` が `null` で、`committed` もないとき**は、入力中の文字を消す(取り消し)
- 「`cursor`」は、PR 3 では、いつも `text` の末尾。文節の移動を作るときに、意味を持つ
- 文節変換(PR 5)で、`preedit` に `segments`(区切りと、選択中の文節)を**足す**。足すだけなので、protocol は上げない

### `Reset`

Session の状態を、**確定せずに**捨てる(アプリの側が、入力中の文字列を終わらせたとき。クリックで別の場所に移ったときなど。文字は、すでにアプリに残っている)。

```text
params: { "session": 1 }    result: {}
```

### `Commit`

いま画面に出ている内容(入力中なら読み、変換中なら選んでいる候補)で、確定させる。DLL が、フォーカスの移動などで、入力中の文字を確定させたいとき。

```text
params: { "session": 1 }    result: <SendKey と同じ形>
```

### これから足すもの(予約。protocol は上げない)

- `SetCaret { session, rect }`: 候補ウィンドウを出す位置(PR 4)
- IME のオン・オフ、入力モード(ひらがな・全角英数など)の切り替え

## キーの形

Windows の仮想キーコードには、依存しない形で送る(DLL が、`keys.rs` で変換する)。

```text
{ "kind": "char", "char": "k" }       // 文字が出るキー。キーボード配列と、Shift・CapsLock が反映された結果の 1 文字
{ "kind": "space" }  { "kind": "enter" }  { "kind": "backspace" }  { "kind": "delete" }  { "kind": "escape" }  { "kind": "tab" }
{ "kind": "left" }  { "kind": "right" }  { "kind": "up" }  { "kind": "down" }
{ "kind": "home" }  { "kind": "end" }  { "kind": "page_up" }  { "kind": "page_down" }
{ "kind": "other" }                   // 上のどれでもない、文字の出ないキー(F1 など)。入力中なら、読みのまま確定して、そのキーは捨てる
```

- `modifiers` は、`ctrl`・`alt`・`shift`(どれも、省略すると `false`)。`char` に Shift は反映済みなので、`shift` が意味を持つのは、Shift+Space(前の候補)などだけ
- **送らないキー**: Shift・Ctrl・Alt・CapsLock などの単独のキー(DLL が、そのままアプリに渡す)。IME 用のキー(半角/全角・変換・無変換)は、IME のオン・オフを作るときに足す

## Session の動き

状態は 3 つ: **直接**(入力中でない)、**入力**(読みを打っている)、**変換**(候補を選んでいる)。いまの PR 1 の動き(`input.rs`)を、そのまま引き継ぐ。変換の部分が、新しい。

| 状態 | キー | 動き |
|---|---|---|
| 直接 | 英字・`,` `.` `-` `[` `]` `/` `?` `!` `~` | 入力を始める(入力へ) |
| 直接 | ほかのすべて(数字・Space・Enter など)、Ctrl/Alt つき | 受け取らない(`consumed: false`) |
| 入力 | 文字 | 読みに足す(ローマ字 → ひらがな) |
| 入力 | Backspace | 読みの最後の 1 文字を消す。空になったら、直接へ |
| 入力 | **Space** | **変換**する(変換へ)。エンジンがまだなら、読みのまま確定して、`notice: "engine_not_ready"` |
| 入力 | Enter | 読み(ひらがな)のまま確定(直接へ) |
| 入力 | Esc | 取り消し(直接へ) |
| 入力 | 矢印・Tab・Home・End など、Ctrl/Alt つき | 読みのまま確定して、そのキーは捨てる(アプリの操作に、巻き込まない。PR 1 と同じ) |
| 変換 | Space・↓・Tab | 次の候補(最後の次は、最初) |
| 変換 | Shift+Space・↑・Shift+Tab | 前の候補(最初の前は、最後) |
| 変換 | Enter | 選んでいる候補で確定(直接へ) |
| 変換 | Esc・Backspace | 読みに戻る(入力へ。読みは、そのまま) |
| 変換 | 文字 | 選んでいる候補で確定して、その文字から、新しい入力を始める(`committed` と `preedit` が、両方入る) |
| 変換 | 矢印(←→)・Home・End など、Ctrl/Alt つき | 選んでいる候補で確定して、そのキーは捨てる(文節の移動は、PR 5) |

**変換のしかた**

- 読みは、入力中のひらがな(最後の `n` は「ん」にする)。エンジン(`Converter`)で、N-best を 10 件求める。言語モデルは、まだ使わない(重み 1 でも、自分のテストセットの 1位は変わらず、読み込みに 0.7 秒と 737MB かかるため)
- **候補の並び**: N-best(表記が同じものは、1 つにする)→ 読みのひらがな → カタカナ(まだ入っていないもの)。Space で、この順に切り替える
- 変換中の `preedit.text` は、選んでいる候補(実線の下線)

## サーバーが、エンジンを読み込むこと(3a)

- 辞書は、`kinamoci-server.exe` の隣の `..\data\` の `base-mozc.kmdic`・`sudachi.kmdic`・`mozc.kmcon`(`--data-dir` で変えられる)。mmap で開くので、読み込みは速い(辞書だけで、起動 0.06 秒・メモリ 74MB という測定がある)
- 起動したら、別のスレッドで読み込む。読み込み中は `engine: "loading"`、できたら `"running"`、読めなかったら `"error"`(`GetStatus` と IME 用の `Hello` に出る)。読み込み中でも、入力(読みを打つこと)はできる。変換だけが、`engine_not_ready` になる
- 管理用の `GetStatus` の `dictionaries` に、読み込んだ辞書(`mozc`・`sudachi`)が入る

## DLL が、サーバーとつなぐこと(3b)

- **時間切れ:** 1 回の要求は、200 ミリ秒で諦める(キーを打つたびに、同期で待つので、短くする)。諦めたら、その接続は使えない
- **逃げ道:** 時間切れ・切断のとき、DLL は、写しの入力中の文字を、ひらがなで確定して、5 秒の間は、ローカルの動き(PR 1 の殻。変換なし)に切り替える。そのあと、つなぎ直しを試す
- **サーバーの自動起動:** パイプが開けないとき、DLL は、自分の隣の `kinamoci-server.exe` を、コンソールの窓なしで起動して(`CreateProcessW`)、最大 1.5 秒、つなぎ直す。サーバーは、ユーザーごとに 1 つだけ(パイプの最初のインスタンスが取れなければ、すぐ終了する)。すでに動いていれば、起動しない
- **ストアアプリ(AppContainer)で動かすための条件:** 次の 4 つが、すべて要る。
  1. **TSF の登録に、`GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT`(`{13A016DF-560B-46CD-947A-4C3AF1E0E35D}`)を足す。** いまの登録(PR 1)には、入っていない。入っていないと、TSF は、AppContainer のアプリに、DLL を読み込まない
  2. パイプに、AppContainer がつなげるアクセス権(上)
  3. DLL とサーバーを置くフォルダを、AppContainer が読めて、実行できるようにする。`%ProgramFiles%` の既定のアクセス権には、`ALL APPLICATION PACKAGES` の読み取りと実行が入っている(この PC で確認済み)ので、`%ProgramFiles%\KinaMoci\` に置けば、追加の設定は要らない
  4. **AppContainer のアプリは、プロセスを起動できない。** DLL が、サーバーを自動起動する方法は、使えない。そこで、**ログオンのときにも、サーバーを起動する**(`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。`install.ps1` が登録し、`uninstall.ps1` が消す)。AppContainer のアプリは、そのサーバーに、つなぐだけにする
  - AppContainer のアプリでは、DLL が `%LOCALAPPDATA%\KinaMoci\` に書けない(アプリごとの別の場所を指す)。ログは、書けなくても、エラーにしない(いまの作りのまま)
  - **候補ウィンドウ(PR 4)が、ストアアプリで出るかは、PR 4 で確かめる。** サーバーが、自分の窓として描くので、デスクトップ表示のアプリでは出るはずだが、全画面のアプリでは、アプリ側に描かせる方式(`ITfUIElementMgr`)が要るかもしれない
- **`install.ps1`:** サーバーと辞書もコピーする。置き場所は次のとおり。古いサーバーが動いたままだと、新しい DLL が、古いサーバーとつながるので、登録のときに、管理用パイプの `Shutdown` で止める

```text
%ProgramFiles%\KinaMoci\
  <ハッシュ>\kinamoci_tsf.dll        ← 作り直すたびに、別のフォルダ(PR 1 と同じ)
  <ハッシュ>\kinamoci-server.exe      ← DLL の隣(DLL が、ここから起動する)
  data\base-mozc.kmdic  sudachi.kmdic  mozc.kmcon   ← 辞書は、ハッシュごとに複製しない(約 120MB)
```

## 版の食い違い

DLL は、アプリに読み込まれたままなので、サーバーより古い(または、新しい)ことがある。

- 要求・応答に、省略できる項目や、新しい `method` を足すだけなら、`protocol` は上げない。**サーバーも DLL も、知らない項目は、無視する**
- 上げるのは、それ以外の変更のとき。`Hello` で食い違いが分かったら、DLL は、ローカルの動きに切り替える(変換はできないが、打てなくはならない)

## 確かめること

- **3a(単体テスト):** Session の動き(上の表の全部の行、`n` の扱い、候補の並び、エンジンなしのとき)、`Hello` の強制・`unknown_session`・上限、メモリの接続での通しの会話、本物のパイプでの通し(ミニ辞書で)
- **3b(手で):** メモ帳で、`kyouha` + Space → 候補、Space で次、Enter で確定、Esc、Backspace。サーバーを止めて(`ctl shutdown`)打つと、ひらがなで確定する(自動起動で、また変換できるようになる)。ほかのアプリでも

## 手で試す(3a。DLL をつなぐ前の確認)

```powershell
cargo run -p kinamoci-server -- --data-dir build                      # サーバー(辞書は、リポジトリの build/)。別のウィンドウで
cargo run -p kinamoci-ipc --example ctl -- status                     # engine が loading → running になる。辞書の一覧が出る
cargo run -p kinamoci-ipc --example ime -- kyouhaiitenkidesune        # 打って、Space で変換する
cargo run -p kinamoci-ipc --example ime -- kyouha --next 2 --commit   # 候補を 2 つ進めて、Enter で確定する
cargo run -p kinamoci-ipc --example ctl -- shutdown                   # 止める(管理用パイプ・IME 用パイプの両方が止まる)
```

- `ime` の出力は、`SendKey` の結果の JSON そのもの(`committed`・`preedit`・`notice`)
- 辞書(`base-mozc.kmdic`・`sudachi.kmdic`)と連接表(`mozc.kmcon`)は、`--data-dir` で指定する。指定しなければ、実行ファイルの隣の `..\data\`、なければ `data\`(インストールの置き場所。3b)
- サーバーのログ(`%LOCALAPPDATA%\KinaMoci\log\server.log`)には、挨拶・Session の数・エンジンの読み込みの時間だけが書かれる。**打った文字・確定した文字は、書かない**

## 実装

- `crates/kinamoci-core/src/session.rs`: Session(上の表の動き。画面にもパイプにも依存しない)
- `crates/kinamoci-ipc/src/ime.rs`: この文書の型と、`ImeClient`(`Rpc` の上。時間切れ付き)
- `crates/kinamoci-server/src/ime_serve.rs`: 接続の処理(Session の表・上限 16・`unknown_session`)。`engine.rs`: エンジンの読み込み。`pipe.rs`: 2 本のパイプ(IME 用は AppContainer を許し、整合性レベルが Low。実際のアクセス権を、テストで読み返して確かめる)
## 決まったこと

- パイプの整合性レベルは Low にする。あわせて、**ストアアプリ(AppContainer)からもつなげる**ようにする(上の SDDL。3a で実装する)
- 辞書の置き場所は、`%ProgramFiles%\KinaMoci\data\`(DLL のハッシュごとに複製しない)
- 候補の並びは、N-best → ひらがな → カタカナ
- Session はサーバーに置く。PR は 3a と 3b に分ける。IME 用パイプは JSON
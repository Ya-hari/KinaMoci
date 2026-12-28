# 管理用パイプ(設定画面 ↔ サーバー)

**状態: 案(PR 2 で決める)。** 設定画面(`kinamoci-settings`)から、サーバー(`kinamoci-server`)の状態を見たり、設定の読み直しを頼んだりするための通信です。
型と、読み書きの部品は、`kinamoci-ipc` クレート(設定画面からそのまま依存して使える)にあります(PR 2 で作る)。
設定ファイルの形は [settings.md](settings.md)。

## 2 本のパイプ

サーバーは、用途ごとに別のパイプを持つ。管理用が遅れても、キー入力が止まらないようにするため。

| パイプ | つなぐもの | 中身 |
|---|---|---|
| `\\.\pipe\kinamoci-<ユーザーの SID>-ime` | アプリの中の DLL(`kinamoci_tsf.dll`) | キー入力と変換(PR 3 で決める。この文書の対象外) |
| `\\.\pipe\kinamoci-<ユーザーの SID>-control` | **設定画面** | この文書 |

- `<ユーザーの SID>` は、`S-1-5-21-…` の形の、ログインしているユーザーの SID(別のユーザーのサーバーと、混ざらないため)
- **アクセス権:** そのユーザーだけ(SYSTEM も入れない)。リモートからの接続は、拒否する
- サーバーは、ユーザーごとに 1 つだけ(同じパイプの名前を、2 つ目は作れない)

## 通信の形

- 1 回の接続で、「要求 → 応答」を、何度でも繰り返せる(要求は、1 つずつ。応答を待ってから、次を送る)
- 1 つのメッセージ = **4 バイトの長さ(リトルエンディアン、本文のバイト数)+ UTF-8 の JSON**。長さの上限は 1 MiB(超えたら、切断する)
- パイプは、バイトモードで開く。Windows では、`std::fs::OpenOptions` で `\\.\pipe\…` を開くだけで、クライアントになれる

```text
要求: { "id": 1, "method": "GetStatus", "params": { … } }
応答: { "id": 1, "result": { … } }                                   ← 成功
応答: { "id": 1, "error": { "code": "invalid_request", "message": "…" } }  ← 失敗
```

- `id` は、クライアントが付ける番号(応答に、そのまま返る)
- `params` は、要らない要求では、省略できる

## 最初の挨拶(Hello)

接続したら、最初に必ず `Hello` を送る。

```text
要求: { "id": 1, "method": "Hello", "params": { "protocol": 1, "client": "kinamoci-settings", "client_version": "0.1.0" } }
応答: { "id": 1, "result": { "protocol": 1, "server_version": "0.1.0" } }
```

- `protocol` は、この文書の版(整数)。**要求・応答に、項目(省略できるもの)や、新しい `method` を足すだけなら、上げない。** それ以外の変更で上げる
- サーバーが対応していない `protocol` なら、`error.code = "unsupported_protocol"` と、`data: { "supported": [1] }` を返して、切断する
- `Hello` の前に、ほかの要求が来たら、`error.code = "hello_required"`

## 要求の一覧(protocol 1)

### `GetStatus`

設定画面の、下のステータスバーに出す情報。1〜2 秒ごとに呼んでよい(軽い)。

```text
result: {
  "server_version": "0.1.0",
  "uptime_secs": 1234,
  "engine": "not_connected",                 // "not_connected" | "loading" | "running" | "error"(下の注)
  "dictionaries": [ { "id": "mozc", "name": "Mozc", "enabled": true, "license": "BSD-3-Clause AND …", "pack_version": 1, "sources": [ { "name": "…", "homepage": "https://…" } ] }, … ],   // 下の注
  "learned_words": 120,                      // 学習した語の数(読み→表記の組)
  "settings": {
    "path": "C:\\Users\\…\\settings.json",
    "loaded_at": "2026-11-30T09:12:34Z",
    "warnings": [ { "key": "appearance.accent", "message": "…" } ]   // 捨てた項目。なければ空の配列
  },
  "zenz": "off",                             // 少し遅れて出る補正の状態(下の注)。省略されたら(古いサーバー)、使えない
  "imported": [                              // 取り込んだ辞書(取り込んだ順)。省略されたら(古いサーバー)、取り込めない
    { "id": "d1798300000000", "name": "用語集", "enabled": true, "words": 12000, "state": "ready", "message": "" }
  ]
}
```

`zenz` の値: `"off"`(設定がオフ)、`"not_installed"`(`kinamoci-zenz` かモデルがない)、`"unsupported_cpu"`(AVX2 がない)、`"starting"`、`"ready"`、`"failed"`(続けて 3 回落ちたので、やめた。設定を入れ直すと、また試す)。

`dictionaries`: 読み込んだ辞書。`enabled` は、変換に使っているか(設定 `packs` と `conversion.english_detect`)。`license` と `sources` は、辞書のファイルの META から読む(`kinamoci-dictool licenses` と同じ値)。`pack_version` は、使っている辞書のパックの版(META に書かれていなければ 1)。省かれたら(古いサーバー)、`enabled` は `true`、`pack_version` は 1、ほかは空とみなす。

`engine` の値: `"not_connected"`(エンジンが、まだつながっていない)、`"loading"`(辞書などを読み込み中)、`"running"`(動いている)、`"error"`(失敗した)。**PR 3 でエンジンをつなぐまでは、いつも `"not_connected"`**(サーバーは動いているが、まだ変換できない)。設定画面の下のステータスバーは、`"running"` のときだけ「エンジン動作中」と出し、`"not_connected"` は「エンジン未接続」のように出す。知らない値は、`kinamoci-ipc` では `EngineState::Unknown` として読む(新しい値が足されても、古い設定画面が読めなくならない)。

### `GetEffectiveSettings`

サーバーが、いま実際に使っている設定(読み込みの決まりを通したあと)。設定画面が、ファイルと食い違っていないか確かめたり、警告を出したりするのに使う。

```text
result: { "settings": { …settings.md の形(version 1)… } }
```

### `ReloadSettings`

設定ファイルを読み直して、反映する。**設定画面は、settings.json を書き換えるたびに、書き終わったあとで、これを送る**(流れは [settings.md](settings.md) の「書き込みと反映」)。サーバーが、ファイルの更新時刻を見張って読み直すのは、送り忘れへの保険で、本筋ではない。

```text
result: { "warnings": [ { "key": "…", "message": "…" } ] }
```

- 読み直しは、同期。反映できたら、応答が返る(候補ウィンドウは、次に開くとき、開いているものは、その場で)

### `ClearLearning`

学習(覚えた語とつながり)を、全部忘れる。保存先のファイルも、空に書き直す。`params`・`result` は空。

### ユーザー辞書(`ListUserWords`・`AddUserWords`・`UpdateUserWord`・`RemoveUserWords`)

ユーザー辞書(`%APPDATA%\KinaMoci\user-dictionary.tsv`)を読み書きする。**書くのはサーバーだけ**で、変わるたびに、すぐ保存する。語は、次のキーから変換に効く(ラティスに入り、読みが同じ文節では 1 位)。形は [learning.md](learning.md)。

```text
UserWord: { "reading": "きなもち", "surface": "KinaMoci", "pos": "名詞", "memo": "", "day": 20430 }
  pos: "名詞" | "人名" | "地名" | "組織" | "短縮よみ" | "顔文字" | "そのほか" | "id:左:右"(省くと名詞)
  day: 登録した日(1970-01-01 からの日数)。足すときは、省くか 0 なら今日

ListUserWords    params: {}                                   result: { "words": [UserWord, …] }   // 登録の古い順
AddUserWords     params: { "words": [UserWord, …] }           result: { "added": 2, "updated": 0, "rejected": 1 }
UpdateUserWord   params: { "reading": …, "surface": …, "word": UserWord }   result: {}   // 元の語がなければ invalid_request
RemoveUserWords  params: { "words": [ { "reading": …, "surface": … }, … ] }  result: { "removed": 1 }
```

- 読みは、ひらがなと長音符だけ。表記は、制御文字を含まない。合わない語は `rejected`(取り込みの前に、設定画面が `kinamoci_core::userdict` の取り込みの関数で、件数を見せられる)
- 同じ読みと表記を足すと、品詞とメモを直して、いちばん新しい扱いにする(`updated`)。同じ読みに何語かあれば、新しいものが上
- 上限は 100,000 語

### 取り込んだ辞書(`ImportDictionary`・`SetImportedDictionary`・`RemoveImportedDictionary`)

利用者が選んだファイルを、ユーザー辞書とは別の、ひとまとまりの辞書として持つ([imported-dictionaries.md](imported-dictionaries.md))。一覧は `GetStatus` の `imported`。

```text
ImportDictionary          params: { "path": "C:\\…\\用語集.txt", "name": "用語集" }   result: { "id": "d1798300000000" }
SetImportedDictionary     params: { "id": "d1798300000000", "enabled": false }        result: {}
RemoveImportedDictionary  params: { "id": "d1798300000000" }                          result: {}
  state: "building"(取り込んでいる途中) | "ready" | "failed"(理由は message)
```

- `path` は絶対パス。サーバーが読む(1 通の上限より大きいファイルも、扱えるように)。読むのは、同じ利用者の権限
- `ImportDictionary` は、応答を返してから、続きを裏でする。終わると `state` が `ready` になり、次のキーから変換に効く
- できないときは `invalid_request`。`message` は、画面にそのまま出せる文

### `Shutdown`

サーバーを終了する(設定画面の「エンジンを再起動」用)。応答を返してから、終了する。DLL が、次のキー入力で、サーバーを起動し直す。

```text
result: {}
```

### これから足すもの(予約。protocol は上げない)

- `ClearLearning`・`GetLearningStats`(学習の PR で)
- `Convert { reading, n }`(設定画面の「変換」ページで、辞書パックの効果を試すため。必要になったら)
- サーバーからの通知(`StatusChanged` など)。いまは、設定画面が、`GetStatus` を、一定の間隔で呼ぶ

## エラーの種類(`error.code`)

| code | 意味 |
|---|---|
| `invalid_request` | 要求が、読めない(JSON でない、`method` がない、`params` の型が違う、など) |
| `unknown_method` | 知らない `method`(新しい設定画面が、古いサーバーに送ったとき。設定画面は、その機能を、諦める) |
| `unsupported_protocol` | `Hello` の `protocol` に、対応していない |
| `hello_required` | `Hello` の前に、ほかの要求が来た |
| `too_large` | メッセージが、1 MiB を超えた(この後、切断する) |
| `internal` | サーバーの内部の失敗(`message` に、ログに書いたのと同じ説明) |

## サーバーが動いていないとき

- パイプが開けない(ファイルがない)= サーバーが、動いていない。設定画面は、ステータスバーに「停止中」と出す。設定ファイルの編集は、それでもできる(次に、サーバーが起動したときに、読まれる)
- **時間切れ:** `ControlClient::connect()` でつないだクライアントは、つなぐのに最大 500 ミリ秒(ほかの接続で、パイプが埋まっているとき)、読み書きは 1 回ごとに既定で 3 秒の時間切れがある(`set_timeout` で変えられる)。サーバーが返事をしなくても、`ClientError::Timeout` で戻るので、うっかり画面のスレッドで呼んでも、固まらない
- **時間切れになった接続は、使えなくなる**(途中まで読んだかもしれないため)。そのあとの呼び出しは `ClientError::Disconnected` を返すので、つなぎ直す。通信の失敗(切断・読めない応答)のあとも、同じ。サーバーが返したエラー(`error`)は、接続を壊さない
- サーバーの起動は、設定画面ではなく、DLL(入力しようとしたとき)が行う。設定画面からの起動ボタンは、サーバーの場所を、インストール先から求める仕組みができてから(PR 5)

## `kinamoci-ipc` クレート(PR 2 で作る)

設定画面(Rust で書く)が、そのまま依存できる、小さなクレート。

- `Settings`(`serde`、既定値、`validate()` が、範囲外を直して、警告の一覧を返す)と、設定ファイルの読み書き(一時ファイルからの置き換え、知らないキーを残す)
- `Request` / `Response` / `ErrorCode` の型と、メッセージの読み書き(`Read` / `Write` に対する関数。パイプに依存しない)
- `ControlClient`(`Read` + `Write` を渡せば、どこでも動く。Windows では、`connect()` で、管理用パイプに、時間切れ付きでつながる。`hello()`、`get_status()`、`reload_settings()` など)
- サーバーの実装は、このクレートに含めない(`kinamoci-server` に置く)。依存を、`serde` / `serde_json` だけに、小さく保つ

## 手で試す(設定画面を作る前の確認)

```powershell
cargo run -p kinamoci-server                                       # サーバーを動かす(デバッグビルドは、コンソールの窓が出る)
cargo run -p kinamoci-ipc --example ctl -- status                  # サーバーの状態(GetStatus)
cargo run -p kinamoci-ipc --example ctl -- settings                # サーバーがいま使っている設定(GetEffectiveSettings)
cargo run -p kinamoci-ipc --example ctl -- reload                  # settings.json の読み直し(ReloadSettings)
cargo run -p kinamoci-ipc --example ctl -- shutdown                # サーバーを終了(Shutdown)
```

- サーバーは、`--settings <settings.json のパス>` と `--pipe <パイプの全体の名前>` で、設定ファイルとパイプ名を変えられる(試すときに、本物と、ぶつからないように)。`ctl` にも、`--pipe` を付ける
- サーバーを、もう 1 つ起動しても、すぐ終了する(ユーザーごとに 1 つだけ)
- サーバーのログ: `%LOCALAPPDATA%\KinaMoci\log\server.log`(起動・Hello・設定の読み直し・終了)

## 実装

- `crates/kinamoci-ipc`: 上の型・読み書き・クライアント
- `crates/kinamoci-server`: サーバー。`state`(設定の読み込み・読み直し・更新時刻の見張り)、`serve`(1 つの接続の処理。メモリの上でもテストできる)、`pipe`(Windows の名前付きパイプ。そのユーザーだけ・リモート拒否・サーバーは 1 つだけ)

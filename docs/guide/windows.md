# KinaMoci の入れ方(配布版)

登録や解除の失敗で、日本語が入力できなくなるおそれがあります。先に、戻し方(`docs\recovery.md`)を読んでください。

## 必要なもの

- x64 の Windows(ARM64 は対象外)
- 日本語の言語リストに Microsoft IME があること(なければ、何も変更せずに止まります)
- 管理者の権限(登録のときに、確認が出ます)
- 空き容量: 入れたあとで約 380 MB(辞書とモデルが約 290 MB)。音声入力を使うときは、モデルのダウンロードに、さらに約 690 MB。入れる間は、展開したファイルの分も要ります(ウィザードは、一時フォルダに展開します)

## 1. 取得して、確かめる

[リリースのページ](https://github.com/Ya-hari/KinaMoci-ime/releases)から、ウィザード(`KinaMoci-<版>-setup.exe`)か zip(`KinaMoci-<版>-windows-x64.zip`)のどちらかと、`SHA256SUMS.txt` を取得します。入るものは同じです。

```powershell
Get-FileHash .\KinaMoci-<版>-windows-x64.zip -Algorithm SHA256   # SHA256SUMS.txt の値と同じことを確かめる
```

GitHub CLI があれば、このリポジトリのワークフローで作られたものかも確かめられます。

```powershell
gh attestation verify .\KinaMoci-<版>-windows-x64.zip --repo Ya-hari/KinaMoci-ime
```

## 2. 展開する(zip のとき)

展開の前に、zip を右クリックして「プロパティ」を開き、「許可する」(ブロックの解除)にチェックがあれば入れます。それから「すべて展開」します。

## 3. 登録する

ウィザードは、`setup.exe` をそのままダブルクリックします(「管理者として実行」にはしません)。zip は、展開したフォルダの `install.cmd` をダブルクリックします。管理者の確認が出ます。

- ウィザード: 最初に言語(日本語か英語)を選びます。PowerShell の画面は出ず、今の段階、進み具合、記録(コピーしたファイル、登録した項目、確認の結果)と、結果はウィザードに表示されます。失敗したときの記録は `%TEMP%\KinaMoci-setup.log` です
- zip: PowerShell の画面に結果が表示されます

ウィザードの「追加タスク」では、次の 3 つを選べます(どれも既定でオン。入れ直すときは、前の選択のままです)。zip では `install.cmd -LogonStart off -StartMenu off -UpdateCheck off` のように指定します。

- **ログオン時にサーバーを起動する**: オフでも、入力を始めると起動します。ただし、検索窓などのアプリは起動できないので、それまで変換できないことがあります
- **スタートメニューに「KinaMoci の設定」を登録する**: 「KinaMoci の復旧」は、常に登録します
- **更新を確かめる**: 新しい版が出たら知らせます。サインインしたとき(1 日 1 回まで)と、設定画面を開いたときに、GitHub のリリース一覧を読むだけです。打った内容や使い方は送りません。知らせるだけで、勝手には入れません。あとから設定画面でも変えられます

登録しても、既定の入力方式は変わりません。**Win+Space** で「日本語 - KinaMoci」に切り替えます。

## 署名について

実行ファイルと DLL には、署名がありません。

- SmartScreen が「Windows によって PC が保護されました」と出すことがあります。1 の確認をしたうえで、「詳細情報」から実行できます
- Smart App Control が有効な PC では、署名のないファイルは止められます。**そのために Smart App Control を無効にすることは、おすすめしません。** この版は、そういう PC では使えません
- ウイルス対策ソフトが警告することがあります

## 設定

スタートメニューの「KinaMoci の設定」を開きます。

## 状態の確認・更新・解除

| すること | 実行するもの |
|---|---|
| 状態を調べる | zip の `status.cmd` |
| 新しい版にする | 新しい版の `setup.exe` か `install.cmd` を実行する(サインアウトは要りません。下を見てください) |
| 解除する | 「設定 > アプリ > インストールされているアプリ」で、KinaMoci の「アンインストール」。出るのは管理者の確認と、段階・進み具合・記録・結果を表示する小さい画面だけです(失敗したときの詳しい記録は `%TEMP%\KinaMoci-uninstall.log`)。zip の `uninstall.cmd` でも解除できます |

新しい版を入れたとき、開いているアプリは、前の版を読み込んだままです。入力と変換はそのまま使え、アプリを開き直すと新しい版になります。設定画面は、開いたままのアプリのメニューから開いても、新しい版が開きます。タスクバーや検索などの Windows の画面は、次にサインインしたときに新しくなります。急ぐときは、サインアウトして入り直してください。どのアプリがどの版を読み込んでいるかは、`status.cmd` で確かめられます。

前の版のフォルダ(`%ProgramFiles%\KinaMoci` の下)は、更新のときに消えます。1 つ前の版と、アプリが使用中の版は残り、次の更新で消えます。

解除すると、登録、サーバーの自動起動、`%ProgramFiles%\KinaMoci` にコピーしたもの、スタートメニューの項目、更新の確かめの登録が消えます。使用中で消せなかったフォルダは、サインアウトか再起動のあとで、手で消せます。

解除しても、`%APPDATA%\KinaMoci`(設定・ユーザー辞書)と `%LOCALAPPDATA%\KinaMoci`(学習・打ち間違いの記録・取り込んだ辞書・あとから入れた辞書パック・ログ・ダウンロードした更新とモデル)は残ります。解除の画面で「データも消す」を選ぶか、zip の `uninstall.cmd -RemoveUserData` を使うと、学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・あとから入れた辞書パック・ダウンロードした更新とモデルも消します(解除する本人の分だけ。設定とログは残ります。元に戻せません)。

## 入力できなくなったら

スタートメニューの「KinaMoci の復旧」を開くと、状態を表示します(表示だけでは、何も変更しません)。手順は `%ProgramFiles%\KinaMoci\docs\recovery.md`(zip では `docs\recovery.md`)にあります。

## ライセンス

KinaMoci は MIT OR Apache-2.0 です。辞書は元データごとのライセンスです。英語の見分けの表(`data\typed-lang.tsv`。Tatoeba の文から数えた統計)は CC BY 2.0 FR です。ふつうの言葉の辞書(`data\jmdict.kmdic`。JMdict)、法律の辞書(`data\law.kmdic`。法務省の法令用語日英標準対訳辞書と JMdict)、IT の辞書(`data\it.kmdic`。JMdict)、医療の辞書(`data\medical.kmdic`。JMdict・Wikidata・一般名処方マスタ・万病辞書)、英語版の Wikipedia と Wiktionary の語の辞書(`data\english-wiki.kmdic`・`data\english-wiktionary.kmdic`)と英語のつづりの表(`data\wikipedia-spellings.tsv`)、言語モデル(`data\lm.kmlm`。Wikipedia から作った統計)と zenz の補正のモデル(`data\zenz.gguf`。作者は Keita Miwa)は CC BY-SA 4.0 です。音声入力で使う ONNX Runtime は MIT で、中の Eigen だけが MPL-2.0 です(ソースは、リリースのページの `eigen-*.tar.gz`)。全文は `%ProgramFiles%\KinaMoci\licenses`(zip では `licenses` フォルダ)、ソースコードの場所は `SOURCE.txt` にあります。

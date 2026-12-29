# リリースの作り方

## 流れ

1. `main` にマージすると、[release-please](https://github.com/googleapis/release-please) がリリースの PR を作る(または更新する)。版と `CHANGELOG.md` は、Conventional Commits の題から決まる
   - **マイナー版(1.2.0、1.3.0…)を出す前に、JMdict を最新の版に新しくする**(JMdict を取り込んだあとの版から。ライセンスの条件。[packs.md](packs.md#これから使う元データのライセンス)。取得は `JMDICT_UPDATE=1 bash scripts/fetch/jmdict.sh`、作り方は [lexicon.md](lexicon.md))
2. その PR をマージすると、タグとリリースができる(0.x でも、Pre-release にしない正式なリリース。`release-please-config.json` の `prerelease`)
3. 同じワークフロー([release.yml](../../.github/workflows/release.yml))が、Windows でビルドして、zip・`setup.exe`・`SHA256SUMS.txt`・ビルドの証明を付ける。証明の束(sigstore の bundle)も `KinaMoci-<版>.sigstore.json` として添付する(1 つの束が zip と setup.exe の両方を含む)。設定画面の更新の確かめ(0.6.0 から)は、GitHub に聞かずに、この束で本物かを確かめる
4. 同じワークフローの `package-linux` が、Ubuntu でビルドして、Linux 版(`kinamoci-<版>-linux-x86_64.tar.zst` と `.tar.zst.sha256`)とビルドの証明を付ける。作り方は [build-linux-package](../../.github/actions/build-linux-package/action.yml)

版は、release-please が `Cargo.toml`・`Cargo.lock`(`crates/kinamoci-zenz` のものも)・fcitx5 アドオンの `frontends/fcitx5/CMakeLists.txt`(末尾に `x-release-please-version` の印がある行)・Arch Linux の `packaging/arch/PKGBUILD`(`x-release-please-start-version` と `x-release-please-end` の印の間)を一緒に上げる(`release-please-config.json` の `extra-files`)。先行版では、PKGBUILD は書き換えない(Arch の pkgver は `-` を含められず、先行版のビルドでも使わないため)。

Windows 版のビルドは、main で作った Rust のキャッシュを読み、依存している crate のライセンスの一覧は、同じワークフローの Linux の仕事(`licenses`)で作る(下の「ビルドのキャッシュ」)。

ワークフローは、リリースのページの本文の末尾に、[コード署名の方針](../../README.md#コード署名の方針-code-signing-policy)へのリンクも足す。

3 が失敗したら、GitHub の画面で「Re-run failed jobs」を押す。

### RC と正式版を出す前に見ること

- **`main` の最新の Rust の解析(CodeQL)が終わっていて、新しい警告がないことを見る。** PR では Rust を解析しないので、ここで見る
  1. Actions の「CodeQL」で、`main` の `codeql (rust)` が動いた、いちばん新しい実行が成功していること。動いている途中なら、終わるのを待つ。失敗したか止まったなら、「Run workflow」で `main` を解析する
  2. その実行のコミットのあとに、`.rs`・`Cargo.toml`・`Cargo.lock` の変更がないこと(版の番号だけの変更はよい)。あれば、同じように手で解析する
  3. 「Security」の「Code scanning」に、`main` の新しい警告がないこと

### 正式な版を出したあとにすること

- **1.1.0 を出したら、すぐに、Actions の「Packs」を `main` から、`action: publish`・`track: stable` で 1 回動かす。** 正式な版の設定画面が読む、辞書パックの一覧を初めて置くため。動かすまで、「辞書パック」のページで新しいパックを確かめると「受け取れませんでした(応答 404)」と出る
- 1.1.0 よりあとの版では、パックの中身を変えたときだけ動かす([packs.md](packs.md) の「pkg.kinamoci.app に出す」)
- リリース `packs-<番号>` を作る公開なので、1 回ごとに持ち主が決める(CLAUDE.md)

## 説明文の下書き(リリース PR の本文)

リリースの説明文は、リリース PR の本文に、下書きとして書き込まれる。マージすると、その下書きが、リリースの説明文になる。元になるものと書き方は、[release-notes/README.md](../release-notes/README.md)。

流れ:

1. `main` に push があるたびに、release-please のあとで、`release.yml` の `notes` ジョブ(`release-notes.yml`)が、リリース PR の本文の末尾の、印(`kinamoci-notes:begin` と `end`)の間に、下書きを書く。release-please が本文を作り直しても、すぐ書き直す。何度回しても、印は 1 組
2. **持ち主が、リリース PR の本文(特に下書き)を読む。** それが、リリースの説明文の確認になる(CLAUDE.md)。直したいときは、**元を直す**(下の「下書きを直すとき」)。本文の印の間を手で直しても、次の `main` への push で、書き直されて消える
3. マージすると、リリースができる。`package` ジョブが、リリース PR の下書きを取り出して、リリースの説明文にする。下書きがなければ、警告を出して、release-please の説明文のまま、関わった人を足す
4. 最後に、公開したファイルを取り直して、ハッシュ(`SHA256SUMS.txt`)と来歴(`gh attestation verify`。添付した束だけでも、このワークフローと `main` からの証明として通ること)、説明文の節(「入れ方」、署名の方針)を確かめる。合わなければ、ワークフローが赤になる

- 手で動かすとき: Actions の「Release notes draft」を実行する(リリース PR の番号は、省いてよい)
- 作るのは `scripts/release/build-notes.sh <版>`、PR の欄を読むのは `pr-section.sh`、本文に入れるのは `put-notes.sh`、取り出すのは `take-notes.sh`。どれも、GitHub には何も書き込まない(書き込むのはワークフローだけ。書き込み先は、リリース PR の本文と、リリースの説明文だけ)
- 「新しいもの」「直したもの」は、前のタグからマージされた PR の、「リリースに載せる一文」の欄から集める
- **欄の検査**: `feat:`・`fix:`・`perf:` の PR で、欄がないか空だと、`attribution` の検査が赤になり、マージできない(`scripts/release/check-sentence.sh`)。載せないときは「なし」とだけ書く(「なし(…)」は、その文が載るので赤)。「気をつけてほしいこと」の欄を書けるのも、`feat:`・`fix:`・`perf:` の PR だけで、ほかの題の PR に何か書いてあると赤(`build-notes.sh` も、ほかの題の PR からは拾わない)。空でもよい(「なし(…)」と、「マージすると」「次の版は」「この PR」のような開発の話は赤。開発の話は、載らない「マージする人への注意」の欄に書く)。本文を直すと、すぐ検査し直す。ボットの PR は見ない。依存の更新(Renovate)の題は `chore(deps):` にしてある(`renovate.json`)
- 検査の仕組みは、PR の側ではなく、`main` にあるものを使う(PR で検査を書き換えても、その PR には効かない)

### 下書きを直すとき

| 直したいもの | 直し方 |
|---|---|
| 「新しいもの」「直したもの」の文 | **元の PR(マージ済みでもよい)の「リリースに載せる一文」の欄を直し**、Actions の「Release notes draft」を手で動かす |
| 気をつけてください(毎回) | `docs/release-notes/cautions.md` を直す PR(`docs:`)。マージすると作り直される |
| 気をつけてください(その版だけ) | 元の PR の「気をつけてほしいこと」の欄を直し、「Release notes draft」を手で動かす |
| 紹介文(「0.5 では…」の 1〜2 文) | リリース PR に、`<!-- kinamoci-notes:intro -->` で始まるコメントを書く(下)。書くと、すぐ作り直される |

- **紹介文のコメント**: 1 行目に `<!-- kinamoci-notes:intro -->`、その下に紹介文。`release-notes.yml` が、持ち主(OWNER)のコメントのうち、この印で始まる最後のものを、下書きの見出しのすぐ下に入れる。コメントを直したときも作り直す。release-please はコメントを書き換えないので、`main` への push でも消えない。紹介文は、基本は持ち主が書く(セッションが書くのは、持ち主が「はい」を付けて頼んだときだけ)
- リリース PR の本文の印の間を、手で直さない(消えるため)

## 先行版(Alpha・RC)

正式な版の前に試すための版。どの段階で何を出すかの基準は、[update.md](update.md) の「版の段階」。Actions の「**Prerelease**」([prerelease.yml](../../.github/workflows/prerelease.yml))を、手で動かしたときだけできる。正式な版(release-please)とは別で、CHANGELOG や `Cargo.toml` は変えない。

| 入力 | 意味 |
|---|---|
| 通道 | `alpha` か `rc` |
| 次の正式な版 | `0.6.0` など。空なら、開いているリリース PR の版 |
| 公開する | 印を付けると、タグ `v0.6.0-alpha.1` と GitHub の「先行リリース」を作る。付けなければ、作るだけ(実行の画面に 7 日残る) |

- **「公開する」は、リリースの公開とタグの作成なので、1 回ごとに持ち主が決める**(CLAUDE.md)。セッションが動かしてよいのは、印を付けない「作るだけ」
- 公開できるのは `main` からだけ。来歴の証明が、`main` から作ったものだけを認めるため
- **版の名前**: 末尾の数は、同じ種類のいちばん大きい数 + 1(`scripts/release/next-prerelease.sh`)。もう出した正式な版以下の先行版と、同じ版の rc を出したあとの alpha は作らない(更新の確かめで、古い版として扱われるため)
- **ビルドの中の版**: ビルドの直前に、その場の `Cargo.toml`・`Cargo.lock`・`frontends/fcitx5/CMakeLists.txt` の版を書き換える(`scripts/release/set-version.sh`。コミットしない)。実行ファイルのプロパティの文字の版・設定画面・「アプリと機能」に `0.6.0-alpha.1` と出る。数字の版は `0.6.0`。fcitx5 アドオンがサーバーに伝える版も `0.6.0-alpha.1` になる(アドオンの設定ファイルの `Version` は、数字の版の `0.6.0`)
- **作り方**は正式な版と同じ手順(Windows 版は [build-package](../../.github/actions/build-package/action.yml)、Linux 版は [build-linux-package](../../.github/actions/build-linux-package/action.yml))。ハッシュ・来歴の証明・証明の束も同じように付ける(1 つの束が、zip・setup.exe・.tar.zst を含む)。公開したあとで取り直して確かめる
- **添付するもの**: Windows 版の zip・`setup.exe`・`SHA256SUMS.txt`・証明の束と、Linux 版の `.tar.zst`・`.tar.zst.sha256`
- **apt と dnf の置き場所**: rc を公開すると、最後に `pkg.yml` が動き、`.deb` と `.rpm` をリリースに足して、pkg.kinamoci.app の `rc` に上げる。正式な版(`release.yml`)では `stable` に上げる。やり直すときは、「Pkg」を同じタグで手で動かす([pkg.md](pkg.md) の 4 章)
- **説明文**(`scripts/release/prerelease-notes.sh`): rc は、前の正式な版からの「リリースに載せる一文」で、先頭に「正式版の候補(RC)です」の注意が入る。alpha は、前のタグからのコミットの題で、先頭に「先行版(Alpha)です」の注意が入る
  - rc の説明文は、書き込みの権限が要る API(`releases/generate-notes`)を使うので、説明文の下書きと同じ GitHub App「KinaMoci」のトークンで作る(権限は contents の書き込みと pull-requests の読み取りだけに絞る)。App の鍵がないと、rc は作れない(alpha は作れる)
- GitHub の「最新のリリース」は正式な版のまま。release-please は、`.release-please-manifest.json` の版と同じタグだけを見るので、先行版のタグがあっても次の版は変わらない
- 正式な版に戻すときは、正式な版の `setup.exe` を上書きで入れる

## モデルのリリース(voice-v1・zenz-v1)

設定画面でオンにしたときにダウンロードするモデルは、アプリの版とは別のリリースに置く。Actions の「**Model**」([model.yml](../../.github/workflows/model.yml))を、手で動かしたときだけできる。

- **元になるもの**: `crates/kinamoci-update/models/` の `<タグ>.json`(ファイルの一覧。取得元・大きさ・SHA-256)と `<タグ>.md`(1 行目がリリースの題、3 行目からが説明文)
- **「公開する」は、リリースの公開とタグの作成なので、1 回ごとに持ち主が決める**(CLAUDE.md)。先に `<タグ>.md` を読んでもらう。印を付けなければ、ファイルを集めて確かめるだけ
- 公開できるのは `main` からだけ。設定画面が、`main` の `model.yml` の証明だけを認めるため
- **載るもの**: 一覧のファイル、`SHA256SUMS.txt`、証明の束(`<タグ>.sigstore.json`)。「最新のリリース」にならないように、先行リリースの印を付ける
- **公開したモデルは差し替えない。** 変えるときは、次のタグ(`voice-v2` など)にする

## 説明文の「この版に関わった人」

リリースができると、Release ワークフローの「この版に関わった人を足す」の手順が、説明文に「この版に関わった人」の節を足す。前のタグからその版までにマージされた PR の作者を並べる(ボットは外し、初めての人は「はじめての方」に分ける)。節は、コード署名の方針のリンク(区切り線)の前に入る。

- 作るのは `scripts/release/contributors.sh <タグ>`、説明文に差し込むのは `scripts/release/insert-contributors.sh`。どちらも、GitHub には何も書き込まない(書き込むのはワークフローの手順だけ)
- 節がすでにあれば、何もしない。何度回しても同じ
- 調べられなくても、リリースは止まらない(警告が出る)。そのときは、手で足す
- **説明文を書き直して差し替えるときも、この節は消さない。** 今の説明文を読み込んで、必要なところだけ直す。書き直した文に節がなくなったときは、次で足し直す

```bash
scripts/release/contributors.sh v0.3.1 > contributors.md
gh release view v0.3.1 --json body --jq .body > notes.md     # 書き直した文でもよい
scripts/release/insert-contributors.sh notes.md contributors.md > notes-new.md
```

地名パック(`zipcode.kmdic`)は、リリースのビルドで、リポジトリの `data/packs/zipcode.tsv` から作る(`kinamoci-dictool build-pack`。ネットワークは使わない。郵便番号データは毎月更新され、古い版は配られないので、リリースのたびには取り直さない)。TSV を作り直すのは、`scripts/fetch/zipcode.sh` と `import-zipcode` で、[packs.md](packs.md) を見る。基本の辞書にある語を除くので、`--base` には、`base-mozc.kmdic` と `sudachi.kmdic` の両方を渡す。

ふつうの言葉のパック(`jmdict.kmdic`)は、リポジトリの `data/packs/jmdict.tsv` から作る(ネットワークは使わない)。`build-pack` には `--extra-cost 1000` を渡す。JMdict を新しくしたら、[packs.md](packs.md) の手順で作り直す。

文学パック(`literature.kmdic`)も、リポジトリの `data/packs/literature.tsv` から作る(ネットワークは使わない)。`build-pack` には `--extra-cost 4000` を渡す。作り直し方は [packs.md](packs.md)。

オタクパック(`otaku.kmdic`)は、手で書いた `data/packs/otaku.tsv` から作る。読みと表記だけの表なので、`build-pack` に `--words` と `--extra-cost -5000` を渡す(理由は [packs.md](packs.md))。語の足し方は [data/packs/otaku/README.md](../../data/packs/otaku/README.md)。

法律のパック(`law.kmdic`)も、リポジトリの `data/packs/law.tsv` から作る(ネットワークは使わない)。元データを 2 つ混ぜるので、`build-pack` には `--source` を 2 つと `--license CC-BY-SA-4.0`・`--extra-cost -2000` を渡す。作り直し方は [packs.md](packs.md)。

IT のパック(`it.kmdic`)も、`data/packs/it.tsv` から同じように作る(`--source jmdict` だけ。`--extra-cost -2000`)。

医療のパック(`medical.kmdic`)も、`data/packs/medical.tsv` から作る(`--source` を `jmdict`・`wikidata`・`mhlw-ippan`・`manbyo` の 4 つと、`--license CC-BY-SA-4.0`・`--extra-cost -2000`)。

英単語の辞書パック(`english.kmdic`)は、リリースのビルドで、EJDict-hand を取得して作る(`scripts/fetch/ejdict.sh` → `kinamoci-dictool import-ejdict` → `build-pack`)。活用形と、自作の技術用語(`data/english/terms.txt`)も入るので、`build-pack` には `--source ejdict --source kinamoci-terms` の 2 つを渡す。版は `sources.toml` のコミットの SHA で固定し、sha256 を確かめるので、毎回同じものになる。作り方は [english-pack.md](english-pack.md)。

英語版 Wikipedia の語(`english-wiki.kmdic`)と英語版 Wiktionary の語(`english-wiktionary.kmdic`)は、リポジトリの `data/english/wikipedia-words.tsv` と `wiktionary-words.tsv` から作る(ネットワークなし。[english-pack.md](english-pack.md))。

英語の見分けの表(`typed-lang.tsv`)は、リポジトリの `data/english/typed-lang.tsv` を、そのまま `build/` に写して入れる([english-context.md](english-context.md))。英語のつづりの表(`wikipedia-spellings.tsv`)も同じ([english-pack.md](english-pack.md))。

固有名詞パック(`names.kmdic`)も、ここでは作らない(Wikipedia のコーパスが要る)。専用のリリース `names-v2` から取得して、SHA-256 を照合してから入れる([packs.md](packs.md) の「固有名詞」)。

言語モデル(`lm.kmlm`)は、ここでは作らない。モデル専用のリリース `lm-v1` から取得して、SHA-256 を照合してから入れる([corpus.md](corpus.md) の「配るモデル」。値は、ビルドの手順 [build-package](../../.github/actions/build-package/action.yml) にもある)。

音声入力の `onnxruntime.dll` も、ここでは作らない。専用のリリース `onnxruntime-1.32.0` から取得して、SHA-256 を照合する([voice-input.md](voice-input.md) の「ビルドの方法」)。中の Eigen(MPL-2.0)のために、修正を当てたソース(`eigen-*.tar.gz`)を、KinaMoci のリリースにも毎回添付する。

zenz の補正の `kinamoci-zenz.exe` は、workspace の外の crate なので、`crates/kinamoci-zenz` に移って別にビルドする(キャッシュなしで 4〜5 分)。依存のライセンスの一覧も、別のファイル(`THIRD-PARTY-LICENSES-zenz.html`)になる。zenz のモデル(`zenz.gguf` と `zenz.gguf.meta.json`)は、リリース `zenz-v1` から取得して、SHA-256 を照合してから `data\` に入れる。音声入力のモデルは大きいので入れない(上の「モデルのリリース」)。

版は、`Cargo.toml` の `workspace.package.version` と、`crates/kinamoci-zenz/Cargo.toml`、それぞれの `Cargo.lock` の KinaMoci の crate を、release-please が書き換える。

実行ファイル・DLL・`setup.exe` のプロパティ(製品名・版・説明・著作権)も、この版から自動で入る([version_info.rs](../../build-support/version_info.rs) と `kinamoci.iss`)。そろっていないと、[check-version-info.ps1](../../packaging/check-version-info.ps1) が CI とパッケージの作成を止める。コード署名の条件なので、実行ファイルを足すときは、ここにも足す。

## 最初に必要な、リポジトリの設定

- 「Settings > Actions > General」の「Allow GitHub Actions to create and approve pull requests」を有効にする

## リリースの PR の CI

既定のトークン(`GITHUB_TOKEN`)で作った PR の CI は、承認待ちになる。PR の画面の「Approve workflows to run」を押すと動く(release-please が PR を更新するたび)。マージには `ci-ok` と `attribution` の成功が要るので、押さないとマージできない。

押さずに済むように、**GitHub App「KinaMoci」の鍵**で、トークンを作る(`actions/create-github-app-token`)。ワークフローは、次の順に使う。

1. GitHub App のトークン(シークレット `KINAMOCI_APP_ID` と `KINAMOCI_APP_PRIVATE_KEY`)
2. 個人アクセストークン(シークレット `RELEASE_PLEASE_TOKEN`。あれば)
3. `GITHUB_TOKEN`(上の 2 つがないとき。CI は承認待ちになる)

- App の権限: Contents・Pull requests・Issues を Read and write。入れる先は、このリポジトリだけ
- 鍵を作れなかったときは、ワークフローが警告を出して、次のトークンに戻る(リリースは止まらない)
- 鍵を作り直したときは、`KINAMOCI_APP_PRIVATE_KEY` を入れ直す
- `RELEASE_PLEASE_TOKEN`(fine-grained の個人アクセストークン)は、App が使えないときの予備。有効期限が切れると使えない

## ビルドのキャッシュ

Windows 版のビルド(Rust)の時間を縮めるため、依存の crate のビルドの結果をキャッシュする。部品は [windows-rust-build](../../.github/actions/windows-rust-build/action.yml)。

- **保存するのは、main の [build-cache.yml](../../.github/workflows/build-cache.yml) だけ。** main への push で、Rust のファイル・`Cargo.lock`・`Cargo.toml`・`.cargo/config.toml` が変わったときだけ動く。正式な版(release.yml)と先行版(prerelease.yml)は、**読むだけ**(`actions/cache/restore`)
- GitHub のキャッシュは、ブランチや PR で保存したものを、main からは読めない。公開は main からだけなので、公開する版が読むのは、main で作ったものだけ。外のフォークの PR のキャッシュも、main には届かない
- **KinaMoci 自身の crate は、毎回ソースからビルドする。** 保存する前に、KinaMoci の crate のビルドの結果を消す。キャッシュに入るのは、依存の crate のビルドの結果と、crates.io から取ったファイルだけ
- 名前は `kinamoci-release-windows-v1-<rustc の版>-<Cargo.lock・Cargo.toml・.cargo/config.toml のハッシュ>`。同じ名前がなければ、同じ rustc の版の、いちばん新しいものを読む。rustc が替わったとき(stable の更新)は、読まない(全部ビルドし直す)
- 同じ名前のキャッシュがもうあれば、build-cache.yml はビルドせずに終わる
- キャッシュは、7 日使われないと GitHub が消す。消えていても、ビルドは遅くなるだけで、止まらない。早く作り直したいときは、Actions の「Build cache」を main で手で動かす
- できた exe と DLL の sha256 は、実行の画面のまとめ(Summary)に出る。キャッシュのある・なしで同じものができることは、導入の PR で確かめた
- `RUSTFLAGS` は設定しない(`.cargo/config.toml` の C ランタイムの設定が効かなくなるため)

ライセンスの一覧(`THIRD-PARTY-LICENSES.html`)は、Windows のビルドと同時に、Linux の `licenses` の仕事で作る([third-party-licenses](../../.github/actions/third-party-licenses/action.yml))。一覧の対象は `about.toml` の `targets`(Windows)なので、Linux で作っても同じになる(0.6.0 で、Windows と Linux で作ったものがバイトまで同じことを確かめた)。Windows の仕事は、zip を作る前に、それができるのを待って受け取る(10 分まで。`licenses` が失敗したら、すぐ止まる)。

## 試す

「Actions > Release > Run workflow」で実行すると、zip と `setup.exe` を作って、実行の画面に残すだけ(リリースには何もしない)。

手元では、次のとおり(何も登録しない)。手元で作った実行ファイルには、手元のフォルダの名前が入るので、配らない。

```powershell
cargo build --release -p kinamoci-tsf -p kinamoci-server -p kinamoci-settings -p kinamoci-dictool
# 辞書を build\ に作る(README の「辞書を作る」)
gh release download lm-v1 --repo Ya-hari/KinaMoci-ime --pattern lm.kmlm --dir build   # 言語モデル
gh release download names-v2 --repo Ya-hari/KinaMoci-ime --pattern names.kmdic --dir build   # 固有名詞パック
cp data/english/typed-lang.tsv data/english/wikipedia-spellings.tsv build/   # 英語の見分けの表と、つづりの表
cargo about generate --workspace --locked --fail -o THIRD-PARTY-LICENSES.html packaging/about.hbs   # cargo install cargo-about --version 0.9.3 --locked --features cli
packaging\package.ps1 -Version 0.1.0 -ThirdPartyLicenses THIRD-PARTY-LICENSES.html          # dist\ にできる
```

## ウィザード(Inno Setup 6.7.4)

[packaging/kinamoci.iss](../../packaging/kinamoci.iss) は、zip と同じ中身を一時フォルダに展開して `install.ps1` を呼ぶだけの殻。ライセンスの同意の画面の文は [packaging/wizard-license.txt](../../packaging/wizard-license.txt)(`LICENSE-MIT`・`LICENSE-APACHE` を変えたら、ここも直す)。同意と「情報」の画面の文は、日本語と英語の 2 つがある。ウィザードは `install.ps1 -Report` を窓を出さずに動かし、出力の `##STEP`・`##WARN`・`##ERROR` の行を画面の文にする(行を足すときは、`kinamoci.iss` の両方の言語にも足す)。`install.ps1` の呼び方と終了コードの扱いは、[packaging/test-wizard.ps1](../../packaging/test-wizard.ps1) が、偽の中身で確かめる(CI でも動く)。

「アプリと機能」の項目は、ウィザードではなく `install.ps1` が作る。登録から解除までの流れは、[scripts/windows/test-install.ps1](../../scripts/windows/test-install.ps1) が、偽の登録で確かめる(CI でも動く)。

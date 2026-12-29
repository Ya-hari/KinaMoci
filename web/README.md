# KinaMoci の公式サイト

<https://kinamoci.app> のソースです。React と Vite で作り、Cloudflare Workers(静的アセット)で配ります。

## 手元で動かす

パッケージの管理は [Bun](https://bun.sh/) だけで行います(lock は `bun.lock` だけ。npm などは使いません)。

```sh
cd web
git fetch --tags     # 「使い方」を、最新の版のタグから作るため
bun install
bun dev              # 書き換えながら見る
bun run typecheck
bun test
bun run build        # bun build は Bun 自身の別の命令なので、run を付ける
bun preview          # 公開するものと同じ形で見る(先に build する)
```

## どこに何があるか

| 変えたいもの | 場所 |
|---|---|
| 動きの速さ、ばねの強さ、慣性の強さ | `src/motion.config.ts`(ここだけで調整できる) |
| 色 | `src/styles/global.css` の CSS 変数 |
| ページ | `src/pages/` |
| トップで打っている様子(見出し、デスクトップ、できること、音声入力)の台本 | `src/demo/` |
| 見本に出す変換の記録(`src/demo/recorded.ts`)を、本物の KinaMoci に打って作る道具。打つキーは `keys.json` | `demo/record.py` |
| 紹介の動画と表紙 | `public/media/`(1 ファイル 25 MiB まで) |
| 急ぎ打ちのお手本の文と、1 文の秒数 | `src/typing/sentences.ts` |
| 「使い方」に載せる文書 | `build/documents.ts` の `GUIDE_DOCUMENTS` |
| ドメイン、Cron、ログの設定 | `cloudflare.config.ts` |

## 中身の作り方

- **累計ダウンロード数と更新情報:** `worker/index.ts` が、1 時間ごとに GitHub のリリースを読んで KV に保存し、トップを開いたときに HTML に入れる。数えるのは、`v` で始まるタグのリリース(先行版も含む)の setup.exe、zip、Linux 版(.tar.zst)だけ。カードに出すのは、正式な版の新しい 3 つ。GitHub を読めなかったときは、前に保存したものを出す
- **ダウンロード:** ボタンはサイトの短い URL につなぎ、`worker/index.ts` が GitHub のリリースのファイルそのものへ 302 で飛ばす。行き先は、上の情報と一緒に KV に保存する。回数は GitHub が数える
  - `/download/windows`、`/download/windows-zip`、`/download/linux`: 最新の正式な版(先行版は含まない)の setup.exe、zip、Linux 版。Linux 版は 0.6.1 から(0.6.0 のものには、入れるスクリプトが入っていない)
  - `/download/0.5.2/windows`、`/download/0.5.2/windows-zip`: その版のもの
- **紹介の動画:** `src/components/Player.tsx`。Cloudflare の静的なファイルは、途中からの読み込み(Range)に応えない(2026-12-28 に確認)。そのままでは飛ばす操作ができないので、再生を押したときに全部を読み込んでから流す。応えるようになれば、そのまま流す
- **候補の窓の色:** `src/styles/global.css` の `--window…`。IME 本体の `crates/kinamoci-tsf/src/candidate_look.rs` と同じ値にする
- **使い方:** ビルドのときに、最新の正式な版のタグから `docs/` の文書を読む。`main` から読まないのは、まだ出ていない機能を載せないため。新しい版を出しただけでは自動の公開は動かないので、出したあとに Cloudflare の画面でもう一度ビルドすると、文書が新しくなる
- **プライバシーポリシー:** ビルドのときに、リポジトリの直下の `PRIVACY.md` から作る。ないときは `bun run deploy` が止まる
- **検索と AI のための案内:** `sitemap.xml` は、ビルドのときに各ページの HTML の canonical から作る(`build/sitemap.ts`)。検索に出さないページには noindex を付ける。`robots.txt` と `llms.txt` は `public/` にある。機能や必要なものが変わったら、`llms.txt` も直す
- **急ぎ打ち:** 打った記録と結果は、ブラウザのタブの中(`sessionStorage`)に置く。結果のページを開くと Turnstile を読み込む。本人が同意し、Turnstile を通ってから「送る」を押したときにだけ、`worker/typing.ts` が受け取って D1 に保存する
  - 送るものは `src/typing/record.ts` の `Submission` だけ。変えるときは、同意の画面、`PRIVACY.md`、`CONSENT_VERSION` も一緒に変える
  - 記録は 3 年、送りすぎを防ぐための IP アドレスのハッシュは 1 日で、Cron が消す
  - 表を変えるときは `migrations/` に足し、公開の前に `bunx cf d1 migrations apply <データベースの ID>` を実行する
  - 手元で試すときは、`.dev.vars` に Turnstile のテスト用の秘密の鍵と、適当な `IP_HASH_SECRET` を書き、`VITE_TURNSTILE_SITE_KEY` にテスト用の公開の鍵を入れてビルドする

日本語のフォントは、ビルドのときにサイトで使う字だけに絞り(`build/fonts.ts`)、よく使うものを `<head>` で先に読み込む。字はコードと文書から自動で集める。ビルドのあとに出たリリースの説明などで足りない字は、分割したフォントから補う。

Worker が動いたときのアクセスの記録(IP アドレスと、そこから推定した市や緯度・経度などを含む)は、Cloudflare の Workers Logs に最長 7 日残る。静的なページ(使い方、プライバシーなど)そのものは Worker を通らないが、そこから読む `/analytics.js` は残る。急ぎ打ちのページは、記録を送るときと取り消すときだけ残る。`console.log` に、打ったキーの記録や IP アドレスを出さない。

Google アナリティクス 4 は、急ぎ打ち(`/typing` 以下)のほかのページだけに入れる。ページは `/analytics.js` を読み、`worker/analytics.ts` が国(Cloudflare の `cf.country`)を見て、EEA・イギリス・スイスの人と、国が分からない人と、`kinamoci.app` のほかのドメインには、空のファイルを返す。測定 ID は `cloudflare.config.ts` にある。Google シグナルと広告のパーソナライズは使わない。新しいページを作ったら、入れるかどうかを決める。変えるときは `PRIVACY.md` も直す。

ほかの会社のサーバーから読み込むのは、Google アナリティクスと、急ぎ打ちの結果のページの Turnstile だけ。フォントは自分で配る。`public/_headers` の Content-Security-Policy で、ほかはブラウザにも止めさせる。Cloudflare がページにスクリプトを差し込まないように、`Cache-Control` に `no-transform` も付ける。

## 公開する

`web/` か `PRIVACY.md` の変更が `main` に入ると、Cloudflare の Workers Builds が自動で公開する(ルートは `web`、ビルドは `bun install --frozen-lockfile && bun run build`、デプロイは `bun run deploy`)。

手で公開するのは、自動の公開が使えないときだけ。**持ち主が行うか、持ち主に確かめてから行う。** `bunx cf auth login` でログインし、最新の `main` で次を実行する。終わったら `bunx cf auth logout` でログインの情報を消す。

```sh
bun run deploy
```

KV は、最初の公開のときに作られる。

GitHub の API は、トークンなしだと、同じ IP アドレスからの回数の制限(1 時間に 60 回)にかかりやすい。Workers は IP アドレスをほかの人と分け合うので、公開の情報を読むだけのトークンを、`GITHUB_TOKEN` という名前のシークレットに入れておくと確実になる。

## pkg.kinamoci.app の回数を数える Worker

`pkg/` は、サイトとは別の Worker(`kinamoci-pkg`)。`pkg.kinamoci.app` の `.deb`・`.rpm`・辞書パックの前に置き、ファイルの名前と回数だけを D1 に残す。サイトの Worker と違い、アクセスの記録は残さない。設計と動かし方は [docs/dev/pkg.md](../docs/dev/pkg.md) の 6 章。

自動では公開されない。`bun run build:pkg` で確かめ、公開は `bun run deploy:pkg` で、**持ち主が行うか、持ち主に確かめてから行う。**

## 版

サイトの変更で、IME の版は上げない。

- `release-please-config.json` の `exclude-paths` で、`web/` だけを変えたコミットを、版の計算から外している
- `web/` の外のファイルも一緒に変えた PR には、これが効かない。そのため、サイトの PR の題は `chore(web):` にする(`feat:` と `fix:` は、IME のリリースの説明文にも使われる)

依存の更新は、IME のほかの依存と同じく Renovate が週に 1 回 PR を作る(`renovate.json`)。

## ライセンス

コードは、リポジトリのほかの部分と同じ MIT OR Apache-2.0 です。フォント(IBM Plex Sans JP、IBM Plex Sans、IBM Plex Mono、Rethink Sans)は SIL Open Font License 1.1 です。使っているもののライセンスの全文は、ビルドすると `licenses/` にできます。

作るときだけ使う依存には、次のものもあります。どれも Vite と Cloudflare の道具が使うもので、公開するファイルには入りません。

- lightningcss: MPL-2.0
- sharp(libvips を含む): Apache-2.0 と LGPL-3.0-or-later
- @speed-highlight/core: CC0-1.0

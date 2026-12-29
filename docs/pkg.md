# pkg.kinamoci.app の設計

**状態: 設計(2026-12-28)。`.deb`・`.rpm` と辞書パックを作って、置き場所に上げる仕組み([7 章](#7-pr-の分け方と順番)の 1〜6)は作ったが、まだ何も公開していない。** 1.1.0 に入れる予定で、1.1.0 のリリース([#355](https://github.com/Ya-hari/KinaMoci-ime/pull/355))は、これがそろうまで出さない。

`pkg.kinamoci.app` は、Cloudflare R2 のバケット `kinamoci-pkg` に置いた静的なファイルを、そのまま出すだけの場所。動かすプログラムは、[落とされた回数を数える小さな Worker](#6-落とされた回数を数える)だけ。配るのは次の 2 つ。

- **辞書パック**(Windows の設定画面から入れる)
- **Linux のパッケージ**(apt と dnf)

## おすすめのまとめ

| こと | おすすめ |
|---|---|
| 今のパック | 本体に入れたまま、置き場所にも置く(新しい版だけを、あとから入れられる) |
| パックの一覧の守り方 | 今の更新と同じ、GitHub Actions の来歴の証明(sigstore)。新しい秘密鍵は作らない |
| pkg が止まったとき | 打つことには影響しない。利用者がボタンを押したら、GitHub のリリースから取る |
| .deb と .rpm | 今の `.tar.zst` の中身を詰め直す。ビルドは 1 回だけ |
| 署名の鍵 | apt と dnf のためだけの GPG の鍵を新しく作る。Actions に置くのは副鍵だけ |
| R2 に上げる所 | 専用のワークフロー 2 つ。コードのビルドはせず、出来上がったものを置く |
| 落とされた回数 | 本体のファイルの前だけに小さな Worker を置き、名前と回数だけを D1 に残す |

決めてほしいことは、[最後の一覧](#8-持ち主が決めること)にある。

## 1. 置き場所の作り

### ディレクトリの形

```text
packs/
  v1/index.json                     パックの一覧(v1 は一覧の形の版)
  v1/index.sigstore.json            一覧の来歴の証明
  rc/v1/…                           先行版(Alpha・RC)の KinaMoci が読む一覧。形は v1 と同じ
  files/names/1/names.kmdic         パック(<ID>/<パックの版>/)
  files/otaku/1/otaku.kmdic
apt/
  dists/stable/InRelease            署名つきの目次(正式な版)
  dists/stable/main/binary-amd64/Packages, Packages.gz, by-hash/SHA256/…
  dists/rc/…                        RC 用。形は stable と同じ
  pool/main/k/kinamoci-ime/kinamoci-ime_1.1.0-1_amd64.deb
rpm/
  stable/x86_64/repodata/repomd.xml, repomd.xml.asc, …
  stable/x86_64/Packages/kinamoci-ime-1.1.0-1.x86_64.rpm
  rc/x86_64/…
  kinamoci.repo                     dnf の設定ファイル
keys/
  kinamoci-archive-keyring.gpg      公開鍵(apt 用)
  kinamoci-archive-keyring.asc      公開鍵(dnf 用。中身は同じ)
```

- `rc` を分けるのは、1.1.0 の RC で、置き場所そのものも試すため。Alpha は置かない(GitHub のリリースから手で入れる)
- **パックは、一覧だけを 2 つに分ける。** 正式な版の KinaMoci は `packs/v1/`、先行版は `packs/rc/v1/` を読む。パックのファイル(`packs/files/`)は共通で、RC で試したものと同じファイルを、そのまま正式な版の一覧に載せる。RC で直すところが見つかったら、版を上げる
- 2 つの一覧は、通し番号を別々に付ける(GitHub のタグは `packs-<serial>` と `packs-rc-<serial>`)。一覧の `release` も違うので、RC の一覧を正式な版の場所に置かれても、設定画面は使わない
- R2 は、フォルダの中身の一覧を出さない。`https://pkg.kinamoci.app/` をブラウザで開いたときの案内は作らず、入れ方はサイトと README に書く

### 残す数

| もの | 残す数 | 消したものが要るとき |
|---|---|---|
| パック | ID ごとに新しい 3 版。今の一覧(正式な版と RC)にあるものは、それより古くても残す | GitHub のリリース |
| apt・rpm の `stable` | 新しい 3 版 | GitHub のリリース |
| apt・rpm の `rc` | 新しい 2 版 | GitHub のリリース |
| apt の `by-hash`、rpm の `repodata` の古い目次 | 新しい 3 回分 | 要らない |

- **公開したファイルは、同じ名前で差し替えない。** 中身を変えるときは、版を上げる
- 消すのは、新しい目次を置いて 1 日以上たったもの。次に公開するときに消す(古い目次を読んだ直後の人が、404 にならないように)
- **大きさの見込み:** 1.0.0 の `.tar.zst` は 84.8 MB。1.1.0 では固有名詞パック(12.1 MB)などが増える。1 版 100 MB、2 形式、5 版で約 1 GB。R2 の無料枠(月 10 GB、読み取り 1,000 万回、転送は無料)に収まる見込み。同じアカウントのほかのバケットの使用量は未確認

### キャッシュ

R2 に置くときに、ファイルごとに `Cache-Control` を付ける。

| もの | 値 | 理由 |
|---|---|---|
| `.kmdic`・`.deb`・`.rpm`・`by-hash/`・名前にハッシュが入った `repodata` | `public, max-age=31536000, immutable` | 中身が変わらない |
| `index.json`・その証明・`InRelease`・`Packages*`・`repomd.xml`・その署名 | `no-cache`(使う前に毎回確かめる) | 古い目次と新しいファイルが混ざるのを防ぐ |
| `keys/`・`kinamoci.repo` | `public, max-age=3600` | めったに変わらない |

- Cloudflare が何もしなくてもキャッシュするのは、決まった拡張子だけ(`.gz`・`.zst` は入る。JSON は入らない)。`.deb`・`.rpm`・`.kmdic` もキャッシュさせるには、Cache Rule を 1 つ足す。**なくても動く**ので、読み取りの回数が増えてからでよい

### Cloudflare の設定(持ち主が 1 回だけ行う)

1. バケットを作り、`pkg.kinamoci.app` をカスタムドメインとしてつなぐ。2026-12-28 の時点で、この名前の DNS はまだない
2. `r2.dev` の公開 URL はオフのままにする(回数の制限があり、試す用のもの)
3. **`kinamoci.app` の Bot Fight Mode がオフか確かめる。** オンだと、apt・dnf・設定画面が「人かどうかの確認」で止められるおそれがある。この機能はドメイン全体に効き、`pkg` だけを外すことはできない。今の設定は未確認

## 2. 辞書パック

### 今のパックを本体から外すか

| | A. 本体から外す | B. 本体に入れたまま、置き場所にも置く |
|---|---|---|
| 良い点 | 本体が小さくなる。要らない人は落とさなくてよい | 入れた直後から、ネットにつながなくても使える。pkg が止まっても困らない。「はじめからオン」をそのまま守れる |
| 悪い点 | 更新しただけの人の固有名詞とオタクが消える(自動では落とさない決まりのため、押すまで使えない)。Linux には設定画面がないので、別の入れ方が要る | 本体が小さくならない。同じパックの版が 2 つある状態を扱う必要がある |
| 減る大きさ(圧縮前) | 固有名詞 12.1 MB、文学 0.5 MB、オタク 1.8 KB | なし |

**おすすめは B。** 固有名詞とオタクは「はじめからオン」と決まっていて、A とは両立しない。外しても、減るのは 105.7 MB(1.0.0 の `setup.exe`)のうち、多くて 12 MB ほど。

B での役割は、次の 2 つになる。

- 本体のリリースを待たずに、パックだけ新しくする(オタクの語を足したときなど)
- これから作る、大きいパックや、使う人の少ないパックは、**本体に入れず、置き場所だけに置く**

今の作りでは、パックの ID を、設定・変換器・サーバー・設定画面のコードに書いてある。**本体が知らない ID のパックは、一覧にあっても出さない。** まったく新しいパックを足すときは、本体の版も上げる。

Mozc・Sudachi・言語モデル・英語の見分けの辞書は、変換の土台なので対象にしない。1.1.0 で対象にするのは、固有名詞・文学・オタクの 3 つ。

**知っておいてほしいこと:** 1.1.0 を出した日には、本体のパックと置き場所のパックは同じ中身になる。利用者から見える良さは、次にパックを新しくしたときに初めて出る。

### 一覧のファイル(`packs/v1/index.json`)

```json
{
  "format": "kinamoci-pack-index",
  "version": 1,
  "serial": 1,
  "generated": "2027-01-10T00:00:00Z",
  "release": "packs-1",
  "packs": [
    {
      "id": "names",
      "name": "固有名詞",
      "description": "人名・地名・作品名など",
      "pack_version": 1,
      "size": 12075921,
      "sha256": "9d39a8d6203e051a798fcd7b65d853d5719fbd87e2ee7a49c45ec04fa8841e68",
      "license": "CC-BY-SA-4.0",
      "sources": [
        { "name": "Wikipedia 日本語版", "homepage": "https://ja.wikipedia.org/" }
      ],
      "ime_min": "1.1.0",
      "ime_max": null,
      "pos_system_id": "<連接表の ID>"
    }
  ]
}
```

値は形を見せるための例。ライセンスと出典は、手で書かず、パックの META から写す。

| 項目 | 使い方 |
|---|---|
| `serial` | 一覧を出すたびに 1 増える。古い一覧に戻されていないかを見る |
| `release` | 同じファイルがある GitHub のリリースのタグ(逃げ道で使う) |
| `pack_version` | パックごとの整数。中身を変えたら 1 増やす。今の META にはないので、足す |
| `ime_min`・`ime_max` | 使える IME の版。`ime_max` が `null` なら上限なし |
| `pos_system_id` | 品詞の番号の体系。本体の連接表と違うパックは、変換器が受け付けないので、選ばない |

- **URL は一覧に書かない。** 設定画面が、ID と版から決まった形で組み立てる。ID は英小文字・数字・`-` だけを認める
- 同じ ID を 2 つ以上書いてよい(古い IME 向けの版を残すとき)。設定画面は、使えるもののうち、いちばん新しい版を選ぶ
- 知らない項目は読み飛ばす。読めなくなる変更をするときは、`packs/v2/` を新しく作り、`v1` も残す

### 「入れる」を押したときの流れ

つなぐのは、今の更新と同じく、設定画面のプログラムだけ。IME 本体(DLL とサーバー)は、ネットにつながない。

1. 利用者が「辞書パック」のページで「新しいパックを確かめる」を押す。**ページを開いただけでは、つながない**
2. 一覧とその証明を取り、確かめる(次の節)
3. 名前・版・大きさ・ライセンス・出典を見せて、「入れる」か「新しくする」を出す
4. 押したら、一時的な場所にダウンロードする。途中でやめられる
5. 大きさと SHA-256 を確かめ、辞書として読めるかも全部調べる
6. `%LOCALAPPDATA%\KinaMoci\packs\<ID>\<版>\` に、フォルダごと名前を変えて置く。途中のものは、サーバーから見えない
7. サーバーに読み直してもらう

**自動では落とさない。** 新しい版があることも、自分からは知らせない。

**サーバーの側に要ること**

- 今の辞書は、起動のときに 1 回だけ読む。設定の読み直し(`ReloadSettings`)では、辞書のファイルは開き直さない。1.1.0 では、**入れたあとにサーバーを起動し直す**形が簡単。打っている途中に止めない方法は、作るときに決める(未確認)
- 本体のパックと、入れたパックの両方があれば、`pack_version` の大きいほうを使う。同じなら本体のほうを使う
- 入れたパックが壊れている、または体系が合わないときは、**そのパックだけを飛ばし、本体のほうを使う。** 1 つのパックのせいで変換全体が止まらないようにする
- 「消す」を押したら、入れたパックだけを消し、本体のほうに戻る。解除で「データも消す」を選んだときは、一緒に消す

Linux には設定画面がない。1.1.0 では、パックは `.deb`・`.rpm` の更新で新しくなるだけにする。

### ファイルの確かめ方

一覧とファイルが同じ場所にあるので、SHA-256 だけでは足りない。置き場所に入り込んだ人は、両方を差し替えられる。そこで、一覧そのものも確かめる。

| 案 | 良い点 | 悪い点 |
|---|---|---|
| **1. 来歴の証明(sigstore)。おすすめ** | 今の更新とモデルで使っている部品(`verify.rs`)をそのまま使える。秘密鍵がないので、盗まれない | 部品に入れてある鍵の一覧が古くなると、確かめられなくなる(今の更新と同じ弱点) |
| 2. 本体に公開鍵を入れ、秘密鍵で署名 | 仕組みが単純 | 秘密鍵を守り続ける必要がある。漏れたら、本体を更新するまで直せない |
| 3. 一覧を本体に埋め込む(モデルと同じ) | 差し替えができない | パックを新しくするたびに、本体のリリースが要る。置き場所を作る意味がなくなる |

案 1 では、次の順に確かめる。1 つでも合わなければ、使わずに消す。

1. 一覧の証明が、このリポジトリの `packs.yml` を `main` で動かして作ったものか。認めるワークフローの一覧は、`setup.exe` 用やモデル用とは別にする
2. `format` と `version` が、知っているものか
3. `serial` が、前に見た値と、本体に埋め込んだ値より小さくないか
4. ダウンロードしたパックの大きさと SHA-256 が、一覧と同じか

| 起きること | どう防ぐか |
|---|---|
| R2 の中身を差し替えられる | 証明を作れないので、1 で止まる |
| 本物の古い一覧に戻される | `serial` で止まる |
| 本物の古い一覧を出し続けられる(新しい版が見えない) | **防げない。** 一覧の日付を画面に出すだけにする。パックは直しても危険が減るものではないので、これでよいと考える |
| GitHub のアカウントや `main` を乗っ取られる | **防げない。** 本体の更新と同じ |

### 落とせないとき

- **打つことには影響しない。** サーバーは pkg を見ないので、今あるパックがそのまま動く
- 設定画面は「pkg.kinamoci.app につながりません」と出し、**「GitHub から取る」のボタン**を見せる。勝手には切り替えない(つなぐ相手が変わるため)
- GitHub には、同じファイルを `packs-<serial>` のタグの先行リリースとして置く。設定画面は、リリースの一覧からいちばん大きい番号を探す。証明も同じなので、確かめ方は変わらない
- 今の更新の確かめは、リリースの一覧の先頭 30 件だけを読む。`packs-*` が増えると、IME の版が 30 件から押し出されるおそれがある。**パックを出すのは月 1 回ほどまでにし、読む件数も 100 件に増やす**(すでに出した版は 30 件のまま)

## 3. Linux のパッケージ

### 作り方

- **`.tar.zst` の中身を詰め直す。** ビルドは今の `build-linux-package` の 1 回だけで、バイナリと辞書は 3 つとも同じになる
- 詰める道具は [nfpm](https://github.com/goreleaser/nfpm)(MIT)。1 つの設定から、両方の形式を作れる。版とハッシュを固定して使う。配布物には入らない
- パッケージの名前は `kinamoci-ime`(Arch の PKGBUILD の `provides` と同じ)。amd64 だけ
- RC の版は `1.1.0~rc.1-1` と書く。`~` があると、正式な `1.1.0-1` より古いと扱われる

| | .deb | .rpm |
|---|---|---|
| fcitx5 のアドオンの場所 | `/usr/lib/x86_64-linux-gnu/fcitx5/` | `/usr/lib64/fcitx5/` |
| 要るもの | `fcitx5`、`libc6 (>= 2.38)`、`libstdc++6 (>= 13.2)` | `fcitx5`、`glibc >= 2.38`、同じ世代の `libstdc++` |
| 辞書・サーバー・サービス | `/usr/share/kinamoci/data/`・`/usr/bin/`・`/usr/lib/systemd/user/` | 同じ |

- 使える見込みは、[今のアドオンが読めると確かめたもの](../packaging/linux/README.md#作り済みのアドオンが使えるディストリ)のうち、Debian 13、Ubuntu 24.04・26.04、Fedora 45。`.deb`・`.rpm` としては**未確認**。openSUSE は 1.1.0 では対象にしない
- Debian 12 と Ubuntu 22.04 は、要るものがそろわないので入らない
- 作るのは `scripts/linux/package-native.sh`、中身の一覧は `packaging/linux/package/nfpm.yaml`。CI の `linux-packages` が、公開した 1.0.0 の `.tar.zst` を詰め直し、Debian 13・Ubuntu 24.04・Fedora 45 のコンテナで、入れる・サーバーを動かす・更新する・消す・入れ直すを確かめる(`scripts/linux/test-package.sh`)。デスクトップで打つところは未確認
- 手で作るとき(Linux で): `scripts/linux/get-nfpm.sh /tmp/nfpm` のあと、`PATH=/tmp/nfpm:$PATH scripts/linux/package-native.sh <.tar.zst> <出力先>`
- **大きさ:** 1.0.0 の中身で、`.deb` は 114 MB、`.rpm` は 118 MB(`.tar.zst` は 85 MB)。nfpm の zstd は、強い設定(19)でも 104 MB までしか減らず、時間が大きく延びるので、既定のままにした。1 章の見込み(1 版 100 MB)より少し大きい
- GitHub のリリースに添付するときは、ファイル名の `~` を `.` に変える(GitHub が `~` を受け付けないため。置き場所では `~` のまま)
- **サーバーの起動:** パッケージは root で入るので、使う人のサービスをその場で起動できない。`systemctl --global enable` で全員に登録し、次のログインから動くようにする。Fedora の決まり(preset)に合うかは未確認。更新では登録し直さないので、管理者が外したら、外れたままになる。root やログイン画面のユーザーでは起動しない(`ConditionUser=!@system`。新しい GDM が使う一時的なユーザーでの動きは未確認)。1 人だけ止めるときは `systemctl --user mask kinamoci-server.service`

### 今の `.tar.zst` と `install.sh` との関係

- `.tar.zst` と `install.sh` は残す。sudo を使えない人、openSUSE、Arch などで要る
- **両方を入れると、ぶつかる。** `~/.config/systemd/user/` のサービスは、パッケージのサービスより優先される。`FCITX_ADDON_DIRS` が残っていると、古いアドオンが使われることもある
- そのため、先に `uninstall.sh` を動かし、足した環境変数も消してもらう。パッケージを入れたときに `~/.local` を勝手に触らず、案内を出すだけにする。設定・ユーザー辞書・学習は残る

### 置き場所の形と署名

- **apt:** `apt-ftparchive` で `Packages` と `Release` を作り、`InRelease` に署名する。`Acquire-By-Hash: yes` を付け、公開の途中に読んだ人でも、目次とファイルが食い違わないようにする
- **dnf:** `createrepo_c` で `repodata` を作り、`repomd.xml` に署名する。`.rpm` 自身にも署名する
- `.deb` 自身には署名しない。apt は、署名された目次のハッシュで中身を確かめる

### 鍵(GPG)

- **KinaMoci のパッケージ専用に新しく作る。** コミットの署名の鍵とは別にする
- **主鍵**は、持ち主が手元で作り、オフラインで 2 か所に控える。Actions には置かない
- **署名用の副鍵**だけを、GitHub のシークレットに置く。期限は 2 年
- 種類は RSA 4096。Ed25519 のほうが小さいが、古い rpm との相性を確かめていないので、広く使えるほうにする
- 名前は `KinaMoci Packages`。**公開鍵はだれでも見られる**ので、実名と個人のメールアドレスを入れない
- 公開鍵の指紋は、README とサイトにも載せる(pkg だけが差し替えられたときに気づけるように)
- 公開鍵はパッケージにも入れ、`/usr/share/keyrings/kinamoci-archive-keyring.gpg` に置く。副鍵を替えるときは、**古い鍵が使える間に、新しい公開鍵入りの版を出す。** dnf での入れ替わり方は未確認
- **副鍵が漏れたら:** 主鍵で取り消し、新しい副鍵を作り、全部に署名し直す。利用者には、公開鍵を入れ直してもらう必要がある

### 使う人の入れ方(案)

Debian・Ubuntu:

```bash
sudo curl -fsSL -o /usr/share/keyrings/kinamoci-archive-keyring.gpg \
  https://pkg.kinamoci.app/keys/kinamoci-archive-keyring.gpg

sudo tee /etc/apt/sources.list.d/kinamoci.sources >/dev/null <<'EOF'
Types: deb
URIs: https://pkg.kinamoci.app/apt
Suites: stable
Components: main
Architectures: amd64
Signed-By: /usr/share/keyrings/kinamoci-archive-keyring.gpg
EOF

sudo apt update
sudo apt install kinamoci-ime
```

Fedora:

```bash
sudo curl -fsSL -o /etc/yum.repos.d/kinamoci.repo https://pkg.kinamoci.app/rpm/kinamoci.repo
sudo dnf install kinamoci-ime
```

`kinamoci.repo` の中身:

```ini
[kinamoci]
name=KinaMoci
baseurl=https://pkg.kinamoci.app/rpm/stable/x86_64
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://pkg.kinamoci.app/keys/kinamoci-archive-keyring.asc
```

- **RC も試す人**は、apt では `Suites: stable rc`、dnf では `sudo dnf config-manager setopt kinamoci-rc.enabled=1` とする(`kinamoci.repo` に、はじめはオフの `kinamoci-rc` も入れておく)。`rc` には正式な版を置かないので、`stable` も一緒に使わないと、正式な版が届かない
- **やめるとき**は、パッケージと一緒に、置き場所の設定(`kinamoci.sources` か `kinamoci.repo`)も消す。`.deb` を消すと公開鍵も消えるので、設定だけが残ると `apt update` がエラーになる

どちらも、入れたあとにログインし直し、`fcitx5-configtool` で KinaMoci を足す。最初の公開鍵は HTTPS だけで守られるので、気になる人は、指紋を README と見比べる。次からの更新は、`apt upgrade` と `dnf upgrade` で届く。

## 4. GitHub Actions

ワークフローを 2 つ足す。どちらも `main` からだけ公開でき、手で動かして「作るだけ」もできる。

| | `pkg.yml`(Linux) | `packs.yml`(辞書パック) |
|---|---|---|
| いつ | 正式な版と RC ができたあと | パックを新しくしたとき。手で動かす |
| もと | GitHub のリリースの `.tar.zst` | `data/packs/` の表と、`names-v1` のリリース |
| 作るもの | `.deb`・`.rpm`・apt と dnf の目次 | パックと一覧 |
| 署名 | GPG と来歴の証明 | 来歴の証明 |
| GitHub に置く | 同じ版のリリースに添付 | `packs-<serial>`(RC は `packs-rc-<serial>`)の先行リリース |

### リリースから落とさない

GitHub は、Actions がリリースから落とした分も、ダウンロード数に入れる。`.tar.zst` の数はサイトの「累計ダウンロード」に出るので、CI の分が混ざってしまう。そこで、リリースと同じファイルを、Actions の成果物 `release-<タグ>-linux` などに 90 日残し、`ci.yml`・`pkg.yml`・`packs.yml` は、[get_assets.py](../scripts/release/get_assets.py) でそれを取る。

- 使う前に、GitHub が出しているリリースのファイルの SHA-256 と照合する(読むだけなら、数は増えない)
- リリースから落とすのは、成果物がないか、期限が切れたときの 1 回だけ。落としたら、成果物に残し直す
- **ワークフローに `gh release download` を足すときは、代わりにこれを使う。** 公開したものが取れるかを確かめるところ(`release.yml` と `prerelease.yml` の最後、`packs.yml` の `verify`)は、わざとリリースから落としている

### `pkg.yml` の流れ

作ったもの: [pkg.yml](../.github/workflows/pkg.yml)、目次と署名は `scripts/linux/pkg-repo.py`(検査は `test-pkg-repo.sh`。CI の `linux-repo` が動かす)。シークレットか公開鍵が足りないときは、公開の手順だけを飛ばし、警告を出して成功で終わる。そろえてから、同じタグでもう一度動かせばよい。

公開せずに試すときは、`trial` を付けて `main` で動かす。本物の鍵で署名し、R2 の `test/<実行の番号>/` の下だけに置き、`pkg.kinamoci.app` から 3 つのコンテナに入れて確かめ、最後に消す。リリースと、`apt/`・`rpm/`・`keys/` には書き込まない。

1. `release.yml`(RC は `prerelease.yml`)が、最後に `pkg.yml` を別の実行として動かす。R2 が止まっていても、Windows 版のリリースは失敗にならない。`pkg.yml` だけをやり直せる
2. リリースと同じ `.tar.zst` を成果物から取り、SHA-256 と来歴の証明を確かめる
3. `.deb` と `.rpm` に詰め、`.rpm` に署名する
4. **公開の前に、コンテナで入れてみる**(Debian 13・Ubuntu 24.04・Fedora)。入る、サーバーが動く、消せる、まで
5. SHA-256 と来歴の証明を作り、GitHub のリリースに添付する
6. R2 にある残す版と合わせて目次を作り、署名する
7. R2 に上げる
8. 公開した `https://pkg.kinamoci.app` から、apt と dnf で実際に入れて確かめる。合わなければ赤にする

### `packs.yml` の流れ

動かし方は [packs.md](packs.md#pkgkinamociapp-に出す)。

1. パックを作る(固有名詞は、`names-v1` のリリースと同じものを取って SHA-256 を照合する)。書き込みの権限は渡さない
2. 前の一覧と比べる。**同じ版なのに中身が違えば止める**(版の増やし忘れ)。PR でもここまで動く
3. 一覧を作り、設定画面と同じ決まりで読んでみる
4. 証明を付けて、GitHub のリリースを作る
5. リリースと同じものを成果物から取って証明を確かめ、R2 に上げる。シークレットがなければ、上げずに終わる(失敗にしない)
6. Windows で、設定画面と同じ部品を使い、pkg.kinamoci.app と GitHub の両方から実際に入れてみる

**はじめて動かすときの試し**(`action: trial`): 本番の場所には触らず、`test/packs-<実行の番号>/` の下に上げる。公開した URL で読めるか、差し替えを断るか、3 版だけ残るか、証明を付けたものを設定画面の部品で入れられるかを確かめて、最後に全部消す。GitHub のリリースは作らず、回数にも入らない(証明の記録は、GitHub と sigstore に残る)。

**承認**(8 章の 8): RC の一覧は、承認なしで出してよい。正式な版の一覧は、**パックの `ime_min` の KinaMoci が、もう正式に出ているときだけ**出せる。つまり、リリース PR のマージが承認になる。それより前に動かすと、止まる。

### 決まり

- **署名と SHA-256 は Actions の中で作り、R2 には出来上がったものを置くだけ。** 手元の PC からは上げない
- **上げる順番は、ファイル → 目次 → 署名つきの目次。** 途中で失敗しても、前の版がそのまま使える。上げたあとの R2 は、すぐ新しい中身を返す(強い一貫性)
- `repomd.xml` とその署名は 2 つのファイルなので、差し替えの一瞬だけ食い違うことがある。dnf をもう一度動かせば直る
- **署名する仕事では、コードをビルドしない。** 依存の crate のビルドスクリプトから、鍵が見えないようにする
- 同時に 2 つ動かさない(`concurrency`。途中では止めない)

### シークレット

GitHub の環境(environment)`pkg` を作り、`main` からだけ使えるようにする。

| 名前 | 中身 |
|---|---|
| `PKG_GPG_SUBKEY` | 署名用の副鍵(主鍵の秘密鍵は入れない。入っていると、`pkg.yml` が止まる) |
| `PKG_GPG_PASSPHRASE` | 副鍵のパスフレーズ |
| `R2_ACCOUNT_ID` | Cloudflare のアカウントの ID |
| `R2_ACCESS_KEY_ID`・`R2_SECRET_ACCESS_KEY` | R2 の鍵。権限は「Object Read & Write」、対象は `kinamoci-pkg` だけ |

- サイトの公開に使う Cloudflare の鍵とは分ける
- 上げる道具は、ランナーに入っている AWS CLI を使う(R2 は S3 と同じ使い方ができる)。追加の Action は要らない
- R2 の鍵だけが漏れても、偽物は署名と証明で止まる。ファイルを消されることは防げないので、そのときは GitHub のリリースから上げ直す

## 5. プライバシー

### 相手に伝わること

`pkg.kinamoci.app` を動かしているのは Cloudflare(米国)。ファイルをもらうとき、次のものが届く。

| | 設定画面(Windows) | apt・dnf(Linux) |
|---|---|---|
| いつ | 「確かめる」や「入れる」を押したときだけ | `apt update` や `dnf` を動かしたとき。**ディストリの自動更新でも、定期的に届く** |
| IP アドレスと時刻 | 届く | 届く |
| どのファイルか | 届く(どのパックを入れたかが分かる) | 届く(どの版を入れたかが分かる) |
| プログラムの名前と版 | `KinaMoci-update/<版>` | apt や dnf が付けるもの。OS の名前や版が入ることがある |

- **IME から送るのは「このファイルをください」という頼みだけ。** 入力の内容、学習、ユーザー辞書、設定、利用状況、利用者を見分ける番号は送らない。URL にも、それらを付けない
- 今のパックの一覧や版も送らない。新しいかどうかは、一覧を受け取ったあとに、パソコンの中で比べる
- 運営者は、`pkg` のアクセスを 1 件ずつ残す設定(Workers Logs、Logpush など)をしない。落とされた回数を数えるために残すのは、ファイルの名前と回数だけ([6 章](#6-落とされた回数を数える))。Cloudflare の管理画面には、回数や国などの集計が出る。**公式の文書では、無料プランでも、Security Analytics で、アクセスの一部を 1 件ずつ(IP アドレスで絞り込める)、最長 31 日分見られる**([文書](https://developers.cloudflare.com/waf/analytics/security-analytics/)、2026-12-28 に確認)。止める設定は見つけていない。実際の画面でどこまで見えるかは**未確認**
- 利用者の数を数える仕組み(dnf の `countme` など)は使わない

### ポリシーの直し方の案

**版 2.5 で直した。正しい文は [PRIVACY.md](../PRIVACY.md) を見る。** 下は初めの案。「アクセスを 1 件ずつの記録としても残しません」は、上の Security Analytics があるので使わず、管理画面で見られるものとして書いた。

**「2. 更新の確認とモデルのダウンロード」** — 題を「2. 更新の確認とダウンロード」に変え、最後に次を足す。

> 辞書パックは、設定画面で「確かめる」や「入れる」を押したときだけ、設定画面のプログラムが pkg.kinamoci.app から一覧とファイルを受け取ります。自動ではダウンロードしません。pkg.kinamoci.app は Cloudflare(米国)のサービスで動いていて、IP アドレス、時刻、受け取ったファイルの名前、設定画面のプログラムの版が Cloudflare に届きます。つながらないときに「GitHub から取る」を押すと、同じことが GitHub に届きます。打った文字、学習の記録、ユーザー辞書、設定、利用状況は送りません。
>
> Linux で apt や dnf に KinaMoci の置き場所を足すと、apt や dnf が pkg.kinamoci.app から一覧とパッケージを受け取ります。OS の自動更新で、定期的に行われることがあります。このときも、IP アドレス、時刻、受け取ったファイルの名前、apt や dnf が付ける情報(OS の名前や版など)が Cloudflare に届きます。置き場所の設定を消すと、止まります。

**「3. 公式サイト」の「アクセスの記録」** — 最後に次を足す。

> pkg.kinamoci.app では、落とされた回数を知るために、辞書パックと Linux のパッケージのファイルの名前と、その回数の合計だけを、Cloudflare のデータベースに残します。この回数は、公式サイトの累計ダウンロード数に入れます。IP アドレスや時刻、利用者を見分けられるものは残さず、アクセスを 1 件ずつの記録としても残しません。回数の合計は、消さずに残します。このほかに、Cloudflare の管理画面で、回数などの集計を見ることがあります。

**「改定の履歴」**

> - 版 2.5(日付): 辞書パックと Linux のパッケージを pkg.kinamoci.app から配ることと、その回数を数えることを足した

「1. IME 本体」は直さない。IME 本体がネットにつながらないことは、変わらない。

## 6. 落とされた回数を数える

pkg から落とされた回数も、サイトの「累計ダウンロード」に入れる。

### 形

`pkg.kinamoci.app` の前に、小さな Worker(`kinamoci-pkg`)を置く。**全部の前ではなく、本体のファイルがある 4 か所だけ**に置く。

| Worker を通すルート | 中身 |
|---|---|
| `pkg.kinamoci.app/apt/pool/*` | `.deb` |
| `pkg.kinamoci.app/rpm/stable/x86_64/Packages/*` | `.rpm`(正式な版) |
| `pkg.kinamoci.app/rpm/rc/x86_64/Packages/*` | `.rpm`(RC) |
| `pkg.kinamoci.app/packs/files/*` | 辞書パック |

- `InRelease`・`Packages`・`repomd.xml`・`index.json`・公開鍵は、Worker を通らず、R2 から直接出る。**数えようがなく、無料枠も使わず、Worker が壊れても影響を受けない**
- ルートには `*.deb` のような途中の `*` を書けない。そのため、`.rpm` は目次と別の `Packages/` に置く

流れ:

1. Worker は、届いた頼みをそのまま後ろの R2 に渡し、返ってきたものをそのまま利用者に返す。続きからの読み込みやキャッシュは、R2 と Cloudflare に任せる
2. 下の「数えるとき」に合えば、返したあとに(`waitUntil`)、D1 の数を 1 増やす
3. 数えるのに失敗しても、ファイルはそのまま届く

**止まったときの備え:** ルートの設定を「Fail open」にする。Workers の 1 日の上限を超えると、Worker を飛ばして R2 から直接出る(その間は数えない)。Worker の中のエラーでも同じになるように、`passThroughOnException` を使う。

R2 のカスタムドメインの前にルートを置く形は、2026-12-28 に調べた範囲では動く見込み。ただし、**本番では未確認。動かす前に、下の「前に置けるかの試し」をする。** 分かったこと:

- 公式の文書では、ルートは Cloudflare のプロキシを通る名前の前に置け、Worker の中の `fetch()` は DNS の指す先に渡る([ルート](https://developers.cloudflare.com/workers/configuration/routing/routes/))。R2 のカスタムドメインとの組み合わせは書いていない
- 広いルートが R2 のカスタムドメインより先に動いてしまった、という[報告](https://dev.to/lucian_tudor_303e1e12b9e5/cloudflare-r2-custom-domain-returns-404-a-worker-wildcard-route-was-eating-it-1g35)が 1 つある。前には置けるが、そこから R2 に渡せるかは書いていない

動かないときは、Worker がドメインを受け持ち、R2 を直接読む形にする。その場合は目次も Worker を通り、「Fail open」の備えもなくなる。

### 数えるとき

すべてに合うときだけ、1 回と数える。

| 見るもの | 数える | 数えない |
|---|---|---|
| 頼み方 | `GET` | `HEAD` など |
| 結果 | 200 か 206 | 304(変わっていない)、404、エラー |
| 読む範囲(`Range`) | 指定なし、または 0 バイト目から | 途中から(続きの読み込み、分けた読み込みの 2 つ目以降) |
| ファイルの名前 | 決まった形の `.deb`・`.rpm`・`.kmdic` | それ以外 |

- 数えるのは「落とし始めた回数」。途中でやめた分も入り、最初からやり直すと 2 回になる
- `apt upgrade` や `dnf upgrade` での更新も 1 回と数える。人数ではない
- 公開のあとの確かめ(4 章)の分も、少し混ざる
- だれでも何度でも落とせるので、わざと増やすことは防げない

### 残すもの

pkg 用に新しく作る D1(`kinamoci-pkg`)に、表を 1 つ作る(`web/pkg/migrations/`)。

```sql
CREATE TABLE pkg_downloads (
  file TEXT PRIMARY KEY,      -- 例: kinamoci-ime_1.1.0-1_amd64.deb、packs/names/1
  count INTEGER NOT NULL
) WITHOUT ROWID;
```

```sql
INSERT INTO pkg_downloads (file, count) VALUES (?1, 1)
  ON CONFLICT (file) DO UPDATE SET count = count + 1;
```

- **残すのは、ファイルの名前と回数だけ。** 時刻、IP アドレス、国、プログラムの名前(User-Agent)、利用者を見分けられるものは、書かない
- 名前は、決まった形から作り直したものを書く。URL をそのまま書かないので、変な行は増えない
- R2 から古い版を消しても、行は残す(累計が減らないように)
- **Worker のアクセスの記録(Workers Logs)を、設定で必ずオフにする。** 新しい Worker は最初からオンで、IP アドレスが残ってしまう。サイトの Worker は、記録を残す設定(最長 7 日)なので、**pkg の処理をサイトの Worker に足さず、別の Worker にする**

### 動かすとき

コードと設定は [`web/pkg/`](../web/pkg/) にある。`main` に入れても、自動では公開されない。**先に「数えない」形で置いて試し、プライバシーポリシーの版 2.5 を公開したあとに数え始める。**

コマンドは、最新の `main` で、`bunx cf auth login` のあとに実行し、終わったら `bunx cf auth logout` でログインの情報を消す。

**1. 先に置く**(数えない。いつでもできる。最初の RC より前に終える)

1. 管理画面の D1 で、データベース `kinamoci-pkg` を作る
2. 出てきた ID を、`web/pkg/cloudflare.config.ts` の `bindings.d1({ id: '…', name: 'kinamoci-pkg' })` に書く(ID は秘密ではない)。PR でよい
3. `web/pkg` で `bunx cf d1 migrations apply <ID>` を実行し、表を作る
4. `web` で `bun run deploy:pkg --routes` を実行する。Worker と 4 つのルートができる。D1 の ID がないときと、数える設定なのに `PRIVACY.md` に `pkg.kinamoci.app` のことがないときは、止まる
5. 管理画面の Worker `kinamoci-pkg` → Settings → Domains & Routes で、**4 つのルートを、どれも「Fail open」にする。** 設定のファイルには書けない
6. 同じ Settings の Observability で、Workers Logs がオフになっているか見る

**2. ルートから R2 に渡せるかの試し**

1. R2 のバケット `kinamoci-pkg` に、小さなファイルを `packs/files/route-test/a.txt` という名前で置く(数える形の名前ではないので、数に入らない)
2. 次の 2 つで確かめる。1 つ目は 200、2 つ目は 206 で、置いた中身が出ればよい

   ```sh
   curl -i https://pkg.kinamoci.app/packs/files/route-test/a.txt
   curl -i -H 'Range: bytes=0-3' https://pkg.kinamoci.app/packs/files/route-test/a.txt
   ```

3. 管理画面の Worker `kinamoci-pkg` の Metrics で、回数が増えているか見る。**作ったばかりの Worker は、通っていても 0 のことがある**(集計に名前が付かず、`__unknown__` に入る)。0 のときは、応答のヘッダーを見る。2026-12-28 には、ルートを通ると `CF-Ray`、通らないと `CF-RAY` と、書き方が違った
4. 終わったら、ファイルを消す

うまく渡せないときは、4 つのルートを消せば、R2 から直接出る形に戻る。

2026-12-28 に 1 と 2 を行い、ふつうの読み込みで 200、`Range` で 206 が返ることを確かめた。管理画面の Metrics は 0 のままだったが、集計のデータを版の ID で調べ、Worker を通っていることも確かめた。

**3. 数え始める**(ポリシーがサイトに出たあと、RC を出す前)

1. `web/pkg/cloudflare.config.ts` の `COUNTING` を `'on'` にする PR をマージし、`bun run deploy:pkg` を実行する
2. 4 つのルートが失敗オープン(Fail open)か確かめる(下の「公開し直すとき」)
3. RC が出たら、D1 の `pkg_downloads` に行ができているか見る

止めるときは、`'off'` に戻して、もう一度公開する。

**公開し直すとき**

`cf deploy` は、公開のたびにルートを設定の内容で置き換え、**失敗クローズに戻す**(2026-12-28 に起きた。[Cloudflare への報告](https://github.com/cloudflare/workers-sdk/issues/17151))。失敗クローズのままだと、アカウントの無料枠(1 日 10 万回)を使い切ったときに、ファイルの代わりにエラー 1027 が返る。設定のファイルには、失敗オープンを書けない。

| したいこと | コマンド(`web` で) | ルート |
|---|---|---|
| Worker のコードや `COUNTING` を変える | `bun run deploy:pkg` | 触らない |
| ルートやログの設定を変える | `bun run deploy:pkg --routes` | 失敗クローズに戻るので、管理画面で 4 つとも失敗オープンに直す |

どちらも、`--dry-run` を付けると公開せずに確かめられる。

公開のあと、4 つとも失敗オープンかを `bun run check:pkg-routes` で確かめる。1 つでも違えば、エラーで止まる。`deploy:pkg` も最後に同じ確認をし、トークンがなければ「未確認」と出してエラーで終わる(公開は済んでいる)。トークンは、画面にも履歴にも残らないように、PowerShell 7 で次のように渡す。

```powershell
$env:KINAMOCI_ROUTES_TOKEN = Read-Host "トークン" -MaskInput
bun run check:pkg-routes
Remove-Item Env:KINAMOCI_ROUTES_TOKEN
```

トークンは、管理画面の API tokens で作る。対象はゾーン `kinamoci.app` だけ、権限は **Workers Routes の Read** だけにする。ファイルには書かない。

### 置き場所の比べ方

**決定: 1'(pkg 用の D1 を別に作る)。**


| 案 | 良い点 | 悪い点 |
|---|---|---|
| **1. 今の D1 に表を足す(第 1 案)** | 増えるものが少ない。サイトの Worker は、もうこの D1 につながっている。数が正確で、ずっと残る | pkg の Worker から、急ぎ打ちの記録も読み書きできてしまう(D1 の権限は、表ごとに分けられない) |
| 1'. pkg 用の D1 を別に作る | 1 と同じで、急ぎ打ちの記録に触れない。無料枠は 10 個まで | サイトの設定に、つなぐ D1 が 1 つ増える |
| 2. Workers Analytics Engine | 書き込みが軽い(無料枠は 1 日 10 万件) | **3 か月で消える**ので、累計は別に残す必要がある。多いときは標本からの推定になる。読むのに API の鍵が要る |
| 3. Workers KV | サイトがもう使っている | 書き込みが 1 日 1,000 回、同じ名前には 1 秒 1 回まで。同時に来ると数え落とす |
| 4. Worker を置かず、R2 の集計を読む | 配る経路に何も足さない。止まる心配がない | 正確ではない(下) |

**案 4 について:** Cloudflare の集計(GraphQL の `r2OperationsAdaptiveGroups`)には、**ファイルの名前ごとの操作の回数がある。** サイトの Worker が毎日読んで足していけば、pkg の Worker は要らない。ただし、読めるのは 31 日分までで、標本からの推定になることがある。分けた読み込みを 1 回にまとめられず、キャッシュから返した分は入らない見込み(未確認)。集計を読む API の鍵も要る。「最初の部分を読んだときだけ数える」を守れないので、第 1 案にはしない。だいたいの数でよければ、いちばん簡単。

**案 1 と 1' は、手間も料金もほとんど同じ。** 急ぎ打ちの記録を守る点では、1' のほうがよい。下の数字と SQL は、どちらでも同じ。

### サイトの側

- サイトの Worker は、今も 1 時間ごとに GitHub のリリースを読み、累計を KV に保存している。そのときに D1 の合計も読み、**GitHub の回数 + pkg の回数**を保存する。トップの表示は変えない
- D1 を読めなかったときは、前に読めた pkg の回数を使う。急に減って見えないように、また、リリースの情報の更新を止めないようにする
- 今の累計は、GitHub の `setup.exe`・`.zip`・`.tar.zst` だけを数える。`.deb` と `.rpm` もリリースに添付するので、**GitHub の側でもこの 2 つを数えるように直す**
- **数の意味が少し変わる:** 今は、辞書だけのリリースを累計に入れていない。辞書パックを足すと、1 人が 3 つ入れれば 3 回増える。回数はファイルごとに残すので、足すかどうかは、あとからでも変えられる
- 「GitHub から取る」で落とした辞書パック(`packs-*` のリリース)は、今の数え方では入らない。少ない見込みなので、そのままにする

### 無料枠に収まるか

数字は、Cloudflare の公式の文書で 2026-12-28 に確かめた。どれもアカウント全体で分け合い、毎日 0 時(UTC)に戻る。

| 無料枠 | 上限 | 1 回のダウンロードで使う量 |
|---|---:|---:|
| Workers の回数 | 1 日 100,000 回 | 1(分けて読むと、その数だけ) |
| Workers の CPU 時間 | 1 回 10 ミリ秒 | 未確認。ファイルを渡すだけの時間は入らない |
| D1 に書く行 | 1 日 100,000 行 | 1 |
| D1 で読む行 | 1 日 5,000,000 行 | 書くときに 1 ほど。ほかに、サイトが 1 時間ごとに表の全部(数十行) |
| D1 の大きさ | 1 つ 500 MB | 増えない(ファイル 1 つに 1 行) |

- 今の累計は、2026-12-07 からの 3 週間で **168 回**(先行版も含む)。1 日 1,000 回になっても上限の 1% なので、**ふつうに使う分には収まる**
- サイトの Worker が 1 日に使っている回数は未確認(管理画面で見る)。その残りを使うことになる
- **心配なのは、わざと何度も落とされたとき。** 上限を超えると、pkg は「Fail open」で配り続けられるが、**同じ枠を使うサイトのトップが、翌日までエラーになるおそれがある。** D1 も同じで、急ぎ打ちの記録を受け取れなくなる。これは、今のサイトにもある弱点
- 備えとして、Cloudflare の回数の制限(Rate limiting。無料では 1 つだけ、10 秒ごとに IP アドレスで数える)を使える。もう使っているかは未確認
- 上限の心配をなくすなら、有料の Workers(回数は月 1,000 万回まで込み)がある。今の規模では要らない

## 7. PR の分け方と順番

| 番号 | PR | 前に要るもの | 並行 |
|---|---|---|---|
| 0 | この設計 | | |
| 1 | `.deb` と `.rpm` を作る(nfpm の設定、コンテナで入れる検査)。公開はしない | 0 | 2・3 と同時にできる |
| 2 | パックの版(`pack_version`)を META に足し、サーバーが、入れたパックも読む | 0 | 1・3 と同時にできる |
| 3 | 一覧を読んで確かめ、ダウンロードする部品(`kinamoci-update`) | 0 | 1・2 と同時にできる |
| 4 | `pkg.yml`(目次・署名・R2) | 1、持ち主の準備 | 5 と同時にできる |
| 5 | `packs.yml`(一覧・証明・R2) | 2、3(一覧の形)、持ち主の準備 | 4 と同時にできる |
| 6 | 設定画面の「辞書パック」に「確かめる」「入れる」「消す」を足す | 2・3 | 4・5 と同時にできる |
| 7 | 文書(README、install、linux、release、update)とサイトの入れ方 | 4・6 | 8 と同時にできる |
| 8 | プライバシーポリシー 2.5 | 5 章の未確認を確かめる | 7 と同時にできる |
| 9 | 回数を数える Worker と、D1 の表 | 0。動かすのは、バケットとドメインのあと | 1〜6 と同時にできる |
| 10 | サイトの累計に pkg の回数を足す | 9 | 4〜7 と同時にできる |

**持ち主の準備**(4 と 5 の前まで。1〜3 と並行してできる): バケットとドメイン、Bot Fight Mode の確認、GPG の鍵、R2 の鍵、GitHub の環境とシークレット。9 を動かすときに、D1 の表を作り、ルートを「Fail open」にする。

**そのあと:** 1.1.0 の RC を出す → `rc` の置き場所から、Windows でパックを、Linux でパッケージを入れて試す → 直す → 3 日使う → #355 をマージする。

- 利用者に見える `feat:` の PR は、2・4・6 になる見込み。版は、もう 1.1.0 に決まっている
- 2 は、[#370](https://github.com/Ya-hari/KinaMoci-ime/pull/370) と同じファイル(`engine.rs`、設定画面の `model.rs`、配布の一覧)を変える。#370 を先にマージするほうがよい
- 2 では、`my.tsv` の 1 位の正解率と打つ速さが変わらないことを測る
- **間に合わないとき:** Linux(1・4)と辞書パック(2・3・5・6)は、互いに待たない。片方だけを 1.1.0 に入れ、もう片方を次の版に回すこともできる
- 回数(9・10)は、なくても配れる。ただし、**あとから入れると、それまでの回数は正確には分からない**ので、公開の前に入れたい。数え始めるのは、プライバシーポリシー(8)を公開したあとにする
- 9 と 10 は `chore:` の見込みで、版は上がらない

## 8. 持ち主が決めること

| 番号 | 決めること | おすすめ |
|---|---|---|
| 1 | 今のパックを本体から外すか | 外さず、置き場所にも置く |
| 2 | 置き場所に置くパック | 固有名詞・文学・オタク |
| 3 | 一覧の守り方 | 来歴の証明(sigstore)。新しい秘密鍵は作らない |
| 4 | pkg が止まったときの逃げ道 | 作る。ボタンを押したときだけ GitHub から取る |
| 5 | 残す数 | パックと正式な版は 3、RC は 2 |
| 6 | apt・dnf に RC の置き場所も作るか | 作る(1.1.0 の RC で試すため) |
| 7 | GPG の鍵の名前、期限、控えの場所 | `KinaMoci Packages`、メールなし、副鍵は 2 年、主鍵はオフラインで 2 か所 |
| 8 | 公開の前に、GitHub で毎回承認するか | RC は承認なし、正式な版はリリース PR のマージを承認とみなす |
| 9 | サーバーを全員に自動で登録するか(Linux) | 登録する |
| 10 | `.deb`・`.rpm` を、プログラムと辞書の 2 つに分けるか | 1.1.0 は 1 つ。分けると更新のダウンロードは減るが、版の組み合わせが増える |
| 11 | どちらかが間に合わないとき、1.1.0 を待つか、片方を次に回すか | 片方だけでも出す |
| 12 | 回数の置き場所。今の D1 に表を足すか、pkg 用の D1 を分けるか | 分ける(6 章の 1')。手間は同じで、急ぎ打ちの記録に触れない。第 1 案(今の D1)でも動く |
| 13 | 辞書パックの回数も、累計に足すか | 足す。ただし、1 人で何回も増えることは、知っておいてほしい |

## 未確認のことの一覧

- Bot Fight Mode の今の設定と、同じアカウントの R2 の使用量
- Cloudflare の管理画面で実際に見えるアクセスの細かさ(公式の文書では、一部を 1 件ずつ、最長 31 日)
- `.deb`・`.rpm` を実際に入れたときの動き(デスクトップで打つところまで)
- `systemctl --global enable` が、Fedora の決まりに合うか
- dnf で公開鍵を入れ替えるときの動き
- 辞書を入れたあと、打っている途中に止めずに、サーバーを起動し直す方法
- R2 のカスタムドメインの前に置いた Worker から、R2 にそのまま渡せるか(動く見込み。[試し方](#動かすとき))
- もう一度公開したときに、ルートの「Fail open」が残るか
- 数える Worker の CPU 時間と、サイトの Worker が 1 日に使っている回数
- 1.1.0 の `.deb`・`.rpm` の大きさ(上の 100 MB は見込み)

## 参考

- Cloudflare: [R2 の公開バケット](https://developers.cloudflare.com/r2/buckets/public-buckets/)、[R2 の料金](https://developers.cloudflare.com/r2/pricing/)、[R2 の鍵の権限](https://developers.cloudflare.com/r2/api/tokens/)、[既定のキャッシュ](https://developers.cloudflare.com/cache/concepts/default-cache-behavior/)、[Bot Fight Mode](https://developers.cloudflare.com/bots/get-started/bot-fight-mode/)
- Cloudflare(回数): [Workers の上限](https://developers.cloudflare.com/workers/platform/limits/)、[ルート](https://developers.cloudflare.com/workers/configuration/routing/routes/)、[Workers Logs](https://developers.cloudflare.com/workers/observability/logs/workers-logs/)、[D1 の料金](https://developers.cloudflare.com/d1/platform/pricing/)、[D1 の上限](https://developers.cloudflare.com/d1/platform/limits/)、[Analytics Engine の料金](https://developers.cloudflare.com/analytics/analytics-engine/pricing/)と[上限](https://developers.cloudflare.com/analytics/analytics-engine/limits/)、[KV の上限](https://developers.cloudflare.com/kv/platform/limits/)、[R2 の集計](https://developers.cloudflare.com/r2/platform/metrics-analytics/)、[Rate limiting](https://developers.cloudflare.com/waf/rate-limiting-rules/)
- Debian: [置き場所の形](https://wiki.debian.org/DebianRepository/Format)、[sources.list](https://manpages.debian.org/trixie/apt/sources.list.5.en.html)
- dnf: [dnf5.conf](https://dnf5.readthedocs.io/en/latest/dnf5.conf.5.html)
- このリポジトリ: [packs.md](packs.md)、[update.md](update.md)、[release.md](release.md)、[linux.md](linux.md)、[PRIVACY.md](../PRIVACY.md)

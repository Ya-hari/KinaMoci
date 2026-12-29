# KinaMoci への貢献

## 貢献のライセンス

**貢献は、MIT OR Apache-2.0 で受け取ります。** CLA(貢献者ライセンス同意書)への署名は、要りません。

あなたが、このプロジェクトに含めるつもりで提出した貢献は、はっきり別の指定をしないかぎり、追加の条件なしで、[MIT](LICENSE-MIT) と [Apache-2.0](LICENSE-APACHE) のデュアルライセンスになります(Apache-2.0 の定義する「貢献」です)。

- 提出するのは、自分で書いたもの(または、この条件で出す権利があるもの)だけにしてください。ほかから持ってきたコードやデータがあるときは、出どころとライセンスを書いて、[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) に表示を足してください。GPL などのコピーレフトのコードは、入れられません

不具合の報告や提案は、Issue で歓迎します。参加するときは、[行動規範](CODE_OF_CONDUCT.md)を守ってください。

## Issue を書くとき

「New issue」で、次の 5 つのフォームから選べます(白紙の Issue は、出せません)。使い方の質問や、まだ形になっていない案は、[Discussions](https://github.com/Ya-hari/KinaMoci-ime/discussions) へ。

| フォーム | いつ |
|---|---|
| バグ報告 | 動きがおかしい・落ちる・日本語が打てない |
| 変換がおかしい報告 | 誤変換、出てほしい語が出ない |
| 打ち間違いの報告 | 打ち間違いが直らない・直しすぎた |
| 機能の提案 | こんなことができたら、という提案 |
| 語の追加の依頼 | 「オタク」パックに入れてほしい語を送る(語は CC0 で受け取る) |

- KinaMoci の版、Windows の版、使ったアプリ、打ったキー、期待した結果と実際の結果を書いてください
- **個人的な文、仕事の文、他人の名前、パスワードは、書かないでください。** Issue はだれでも読めます。変換や打ち間違いの報告は、同じ症状が出る短い作り話の文に置き換えてください
- ログや `status.ps1` の結果を貼る前に、ユーザー名・パス・SID などの個人の情報を消してください
- **脆弱性は、公開の Issue に書かないでください。** [SECURITY.md](SECURITY.md) の、非公開の報告を使ってください
- 日本語が入力できなくなったときは、先に [docs/guide/recovery.md](docs/guide/recovery.md) の手順で戻してください

## 開発の手順

Rust 1.95 以降が必要です。辞書の作り方は [docs/dev/build.md](docs/dev/build.md#辞書を作る) にあります。

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
cargo deny check          # 依存のライセンス・入手先・脆弱性。cargo install cargo-deny --locked
```

- 作業はブランチで行い、`main` には Pull Request でまとめます
- コミットと Pull Request の題は [Conventional Commits](https://www.conventionalcommits.org/ja/) の形にします(`feat(core): ...`、`fix(windows): ...`、`docs: ...` など)。説明は日本語で構いません
- CI は、変わったファイルを見て、要るジョブだけを動かします([classify-changes.sh](.github/scripts/classify-changes.sh))。マージに必要なのは、`ci-ok` と `attribution` です
- `scripts/windows/` の PowerShell は、BOM 付きの UTF-8 で保存します(Windows PowerShell 5.1 のため。CI が確かめます)
- IME の登録・解除は、普段使いの PC で試さないでください。手順は [docs/dev/windows-safety-checklist.md](docs/dev/windows-safety-checklist.md) です

## Pull Request の説明

Pull Request を作ると、テンプレート([pull_request_template.md](.github/pull_request_template.md))が出ます。

- 題は Conventional Commits にします。`feat:` は 0.x の x が上がり、`fix:` は 0.x.y の y が上がります。`docs:`・`ci:`・`chore:`・`test:`・`refactor:` では、版は上がりません
- **「リリースに載せる一文」の欄**に、使う人に向けた説明を書きます。`feat:` と `fix:` の PR は、リリースの説明文の「新しいもの」「直したもの」に、この欄がそのまま入ります(`docs:`・`ci:` などは「なし」でよい)。書き方は [docs/release-notes/README.md](docs/release-notes/README.md) です
- 「気をつけてほしいこと」の欄は、`feat:`・`fix:`・`perf:` の PR で、この版を使う人に知らせたい注意があるときだけ書きます。ほかの題の PR では「なし」とだけ書きます(何か書くと、検査が赤になります)。リリースの説明文の「気をつけてください」に入ります。直した問題が [cautions.md](docs/release-notes/cautions.md) の項目に当たるなら、その項目も同じ PR で外します
- マージの順番や版の上がり方など、マージする人への注意は、「マージする人への注意」の欄に書きます。リリースの説明文には載りません。「気をつけてほしいこと」に書くと、検査が赤になります
- 確かめたことと、確かめていないこと(特に「実機では未確認」)を、書いてください
- マージは、保守者が行います

## 変換の質を変えるとき

`kinamoci-eval` で、変える前と後を測って、Pull Request に数字を書いてください([data/eval/README.md](data/eval/README.md))。採用するかは、保守者の非公開のテストセットで 1 位の正解率が下がらないことも見て決めます。

## リポジトリに入れないもの・出さないもの

- 辞書の元データ、生成した辞書や言語モデル、ニューラルモデルの重み
- Wikipedia などから作ったコーパスと評価セット
- 個人の文章、録音、ログ
- 手元の環境の情報(ユーザー名を含むパス、接続先など)
- **自分用のテストセット(`work/eval-private/` の `my.tsv` など)の中身は、Issue・Pull Request・コミット・ログに出さない。** 出してよいのは、集計の数字だけです
- 入力の内容や、使い方の記録を、外に送る仕組みは作りません(打ち間違いの記録なども、この PC の中だけです)

## 依存を足すとき

`cargo deny check` が通ることを確かめてください。許可するライセンスは [deny.toml](deny.toml) にあります。一覧にないライセンスを足すときは、MIT OR Apache-2.0 のコードと一緒に配れることを、Pull Request で説明してください。GPL・LGPL などのコピーレフトの依存は、足せません。辞書の元データを足すときは、[docs/dev/packs.md](docs/dev/packs.md) の手順で、ライセンスを `sources.toml` に書きます。

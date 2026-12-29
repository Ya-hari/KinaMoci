# マージキュー(Mergify)

PR のマージを、Mergify のマージキューに任せる設定です。設定の本体は、リポジトリの直下の [.mergify.yml](../../.mergify.yml) です。

## 使い方

1. PR を作り、必須のチェック(`ci-ok` と `attribution`)が通るのを待つ
2. 持ち主が、PR に **`ready`** のラベルを付ける(ラベルは、リポジトリに先に作っておく)
3. Mergify が、自動で PR をキューに入れる(`merge_protections_settings.auto_merge_conditions`)。そして、main に載せ直した状態(下書きの PR)で CI を回す。通ったら、squash でマージする

マージするのは、これまでどおり持ち主です(ラベルを付けるのが、マージの「はい」です)。

## 決まり

- **ぶつかったら、キューから外れる。** 理由は、Mergify が PR に書く。PR のブランチは、勝手に直さない。自分で載せ直して push する
- **release-please の PR(`chore(main): release ...`)は、ラベルがあっても入れない。** リリースは、持ち主が手で押す
- キューは、1 つずつ確かめる
- **CI を待つのは 30 分まで**(`checks_timeout`)。超えると、キューから外れる。書かないと、最近の CI の時間から自動で決まるので、依存が増えてビルドに時間がかかる PR(#239)が、検査の途中で外れた。止まった CI があると、次の PR も最大 30 分待つ
- 自動で入れるのは `merge_protections_settings.auto_merge_conditions`、入れてよい PR の条件は `queue_rules` の `queue_conditions`。古い `pull_request_rules` の `queue` は、使わない(Mergify が廃止の予定)
- 競合を知らせるコメントは、キューに入っているときだけ、Mergify が出す。入る前の競合は、条件に合わないので、入らないだけ

## 設定に必要なもの(リポジトリの設定)

- ラベル `ready`
- ルールセットの「バイパスのリスト」に、Mergify を「Exempt」で足す(Mergify が作るキュー用のブランチ `mergify/merge-queue/*` に、ルールが効かないようにするため)
- 必須のチェックは、今のまま(`ci-ok` と `attribution`)

## 気をつけること

- CI は、キュー用の下書きの PR でも回る(`pull_request` で動く)。Mergify が作った PR のワークフローが「承認待ち」になるときは、持ち主が承認する
- squash でマージされたコミットの題が、PR の題(Conventional Commits)になっているか、最初のいくつかで確かめる。版の上がり方(release-please)に関わる

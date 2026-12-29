# KinaMoci の文書

## 使う人

[使い方](guide/README.md) から始めてください。打てなくなったときは [復旧の手順](guide/recovery.md) です。

## 作る人

はじめての人は [CONTRIBUTING.md](../CONTRIBUTING.md) と [ビルドと開発](dev/build.md) を読んでください。

| 文書 | 中身 |
|---|---|
| **全体** | |
| [concept.md](dev/concept.md) | 目指すこと、やらないこと |
| [build.md](dev/build.md) | クレートの構成、ビルド、辞書作り、評価 |
| [build-linux.md](dev/build-linux.md) | Linux 版をソースからビルドして入れる |
| [licenses.md](dev/licenses.md) | コードと辞書のライセンス |
| **入力と変換** | |
| [ime.md](dev/ime.md) | DLL とサーバーのやり取り、キーの動き |
| [ime-app-modes.md](dev/ime-app-modes.md) | アプリごとのはじめの入力モード |
| [live-conversion.md](dev/live-conversion.md)、[prediction.md](dev/prediction.md) | ライブ変換、予測変換 |
| [english-context.md](dev/english-context.md)、[english-pack.md](dev/english-pack.md) | 英語の文の見分け、英単語の辞書 |
| [zenz-correction-pr3.md](dev/zenz-correction-pr3.md) | zenz の補正 |
| [voice-input.md](dev/voice-input.md) | 音声入力 |
| **設定とデータ** | |
| [settings.md](dev/settings.md)、[ipc.md](dev/ipc.md) | 設定ファイル、設定画面とサーバーのやり取り |
| [learning.md](dev/learning.md) | 学習とユーザー辞書 |
| [imported-dictionaries.md](dev/imported-dictionaries.md) | 取り込んだ辞書 |
| [typo-record.md](dev/typo-record.md) | 打ち間違いの記録 |
| **辞書と言語モデル** | |
| [format.md](dev/format.md) | 辞書と連接表のファイル形式 |
| [packs.md](dev/packs.md) | 辞書パック |
| [lexicon.md](dev/lexicon.md) | JMdict と Wiktionary の取り込み |
| [corpus.md](dev/corpus.md)、[wiki-names.md](dev/wiki-names.md) | コーパスと言語モデル、固有名詞の材料 |
| **精度** | |
| [accuracy-baseline.md](dev/accuracy-baseline.md) | 基準の数字 |
| [typo-eval.md](dev/typo-eval.md) | 打ち間違いのテストセット |
| **Windows** | |
| [windows.md](dev/windows.md) | 入力メソッドの作りと登録 |
| [windows-safety.md](dev/windows-safety.md) | 入力できなくならないための調査と提案 |
| [windows-safety-checklist.md](dev/windows-safety-checklist.md)、[windows-test-plan.md](dev/windows-test-plan.md) | 実機の確認の手順 |
| **リリース** | |
| [release.md](dev/release.md)、[merge-queue.md](dev/merge-queue.md) | リリースの作り方、マージキュー |
| [release-notes/](release-notes/README.md) | リリースの説明文の元 |
| [update.md](dev/update.md) | 更新の確かめ |
| [pkg.md](dev/pkg.md) | `pkg.kinamoci.app`(apt・dnf・辞書パックの置き場所) |

## 計画

作る前の計画と、実験の記録です。書いた時点の内容なので、いまの動きとは違うことがあります。

| 文書 | 状態 |
|---|---|
| [1.1.0 に入れる辞書](plans/dictionary-plan-110.md) | これから(1.1.0) |
| [キーの型](plans/key-styles.md) | これから(1.2.0) |
| [Windows の入れ方から PowerShell をなくす](plans/windows-install-tool.md) | これから(1.2.0) |
| [変換モデルを一から学習する](plans/zenz-scratch-plan.md) | これから |
| [DLL をサーバーにつなぐ](plans/ime-3b-plan.md) | 作った(0.1.0) |
| [打ち間違いの吸収](plans/typo-absorption-plan.md) | 作った(0.4) |
| [日本語と英語の見分け](plans/english-detect-plan.md) | 作った(0.5) |
| [送る前の誤変換の知らせ](plans/misconversion-notice-plan.md) | 作った(0.6) |
| [zenz の実験](plans/zenz.md)、[zenz の補正](plans/zenz-correction-plan.md) | 作った(0.7.0) |
| [zenz の追加学習](plans/zenz-finetune-plan.md) | やめた |

# Changelog

## [1.1.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v1.0.0...v1.1.0) (2026-12-29)


### 追加

* 「オタク」パックを既定でオンにし、順位の印を最初の並びだけに効くようにする ([#369](https://github.com/Ya-hari/KinaMoci-ime/issues/369)) ([87c057e](https://github.com/Ya-hari/KinaMoci-ime/commit/87c057ef413cbb7cc6f1b5860423897070d02a0e))
* IT の辞書パックを足す(既定はオフ) ([e0e999f](https://github.com/Ya-hari/KinaMoci-ime/commit/e0e999fa68147c8514848548f5a091eb5f195a32))
* Wikipedia の固有名詞の辞書パックを、既定でオンにして入れる ([#363](https://github.com/Ya-hari/KinaMoci-ime/issues/363)) ([ed45110](https://github.com/Ya-hari/KinaMoci-ime/commit/ed4511054c62aec21d86273c7fb1fade1b4fe569))
* カタカナ語の英語のつづりを増やし、小文字の英単語にはふつうの書き方も候補に出す ([#371](https://github.com/Ya-hari/KinaMoci-ime/issues/371)) ([305b4de](https://github.com/Ya-hari/KinaMoci-ime/commit/305b4de2022f79b097d7f8bfdad0aa2994714185))
* カタカナ語を変換したとき、候補に英語のつづりも出す ([#322](https://github.com/Ya-hari/KinaMoci-ime/issues/322)) ([d227f62](https://github.com/Ya-hari/KinaMoci-ime/commit/d227f62bf20a4bb76380946f43bda891fbf802c0))
* ふつうの言葉のパック(JMdict から選んだ 4,606 語)を足す ([#413](https://github.com/Ya-hari/KinaMoci-ime/issues/413)) ([c7ac714](https://github.com/Ya-hari/KinaMoci-ime/commit/c7ac7147cf1d029d8501243f7a209e08eb3fc87a))
* ほかの IME の辞書を、ひとまとまりで取り込めるようにする ([#352](https://github.com/Ya-hari/KinaMoci-ime/issues/352)) ([3c55015](https://github.com/Ya-hari/KinaMoci-ime/commit/3c55015be19ade45f98f2e1ef2e543cbb7e3fde1))
* 先行版を Alpha と RC(正式版の候補)の 2 つにする ([#343](https://github.com/Ya-hari/KinaMoci-ime/issues/343)) ([11022a8](https://github.com/Ya-hari/KinaMoci-ime/commit/11022a8d568c14f2eead474d9f78da4c5efbecc0))
* 小説の古い表記を候補に足す「文学」パックを、既定オフで選べるようにする ([#344](https://github.com/Ya-hari/KinaMoci-ime/issues/344)) ([8aedead](https://github.com/Ya-hari/KinaMoci-ime/commit/8aedead5d3c6a52d47ea930ad68c8e9429cb2030))
* 手で書いた語の「オタク」パックを足し、語ごとに予測と変換の順位を決められるようにする ([#360](https://github.com/Ya-hari/KinaMoci-ime/issues/360)) ([73c7b21](https://github.com/Ya-hari/KinaMoci-ime/commit/73c7b218b45f56587dff68dabd6225d7ac63765d))
* 法律の辞書パックを足す(既定はオフ) ([#415](https://github.com/Ya-hari/KinaMoci-ime/issues/415)) ([a718786](https://github.com/Ya-hari/KinaMoci-ime/commit/a718786e43edfd0b027fc5e7e9a3a46e2b2a32e0))
* 英単語を約 1 万語増やし、英語まじりの文で崩れにくくする ([#411](https://github.com/Ya-hari/KinaMoci-ime/issues/411)) ([6cdfa32](https://github.com/Ya-hari/KinaMoci-ime/commit/6cdfa327c0bbd8bf125ef99aead90e16a9c0e3ea))
* 英語版 Wikipedia の語の辞書パックを足す ([#370](https://github.com/Ya-hari/KinaMoci-ime/issues/370)) ([8971903](https://github.com/Ya-hari/KinaMoci-ime/commit/89719033e1c20bbde234578e4cac151f0a479dd3))
* 設定画面で、辞書パックを確かめる・入れる・消すことができるようにする ([#379](https://github.com/Ya-hari/KinaMoci-ime/issues/379)) ([9746e43](https://github.com/Ya-hari/KinaMoci-ime/commit/9746e43de6228951ffe072427a9cbc14338db468))
* 辞書パックごとにオン・オフできるようにする ([#346](https://github.com/Ya-hari/KinaMoci-ime/issues/346)) ([403a5b2](https://github.com/Ya-hari/KinaMoci-ime/commit/403a5b2e624967cad6b9e2f8689ecf24713fedee))


### 修正

* 「login」「vite」などの IT の語が、かなと英字に分かれるのを直す ([#389](https://github.com/Ya-hari/KinaMoci-ime/issues/389)) ([1df1d7a](https://github.com/Ya-hari/KinaMoci-ime/commit/1df1d7acc1a2fcf6f496564488c38b22ba7657f3))
* 「私」「何」などが、かなのまま上に来るのを直す ([#353](https://github.com/Ya-hari/KinaMoci-ime/issues/353)) ([f7394b2](https://github.com/Ya-hari/KinaMoci-ime/commit/f7394b2e5ef98b917f3fcedaf2a5cbd5e489dcf2))
* タスクバーが暗いテーマのとき、「あ」「A」のアイコンを白くする ([#395](https://github.com/Ya-hari/KinaMoci-ime/issues/395)) ([a657ec2](https://github.com/Ya-hari/KinaMoci-ime/commit/a657ec2915b65a48611f6ec9af33f9a25935eab6))
* 予測に、途中まで打った人の名前を出さない ([5d62fa8](https://github.com/Ya-hari/KinaMoci-ime/commit/5d62fa876003204b26ffacec203b42569585ebad))
* 固有名詞パックを names-v2 にする ([f839233](https://github.com/Ya-hari/KinaMoci-ime/commit/f83923352b0e867c0b06e720d3cf7b8111a820a1))
* 大文字の語のすぐあとに日本語を打つと、ローマ字のままになるのを直す ([#366](https://github.com/Ya-hari/KinaMoci-ime/issues/366)) ([8582718](https://github.com/Ya-hari/KinaMoci-ime/commit/8582718536a2965f91669eee54feefdcdbf685ab))
* 日本語の途中が、短い英単語に化けるのを直す ([#354](https://github.com/Ya-hari/KinaMoci-ime/issues/354)) ([05dd1ac](https://github.com/Ya-hari/KinaMoci-ime/commit/05dd1ac3d2390a8d99f4e4ae1fd23d5529ab7299))
* 短い英語やかなの打ち順の入れ替わりを直す ([#414](https://github.com/Ya-hari/KinaMoci-ime/issues/414)) ([0198adb](https://github.com/Ya-hari/KinaMoci-ime/commit/0198adb36739d980876a936f8a925b185ab0faa1))
* 英単語のあとのかなが続くと、前の英単語が崩れるのを直す ([0e6c205](https://github.com/Ya-hari/KinaMoci-ime/commit/0e6c205e4fafb3860c36e3a7f0378c9e20231d84))
* 英語だけの文を打つと、日本語に変わるのを直す ([#359](https://github.com/Ya-hari/KinaMoci-ime/issues/359)) ([f49975e](https://github.com/Ya-hari/KinaMoci-ime/commit/f49975e2f4519a3b7de085db7b13ee23f99e34bc))
* 英語のつづりの表に出典の行を足し、配布物を作れるようにする ([#392](https://github.com/Ya-hari/KinaMoci-ime/issues/392)) ([c80ec11](https://github.com/Ya-hari/KinaMoci-ime/commit/c80ec111382f01c11e4d2fe93e7b96678aea9d32))
* 薬と病名を、打ち間違いの直しで別の名前に変えない ([1e70bd8](https://github.com/Ya-hari/KinaMoci-ime/commit/1e70bd8a3fc48bda30d0b29a133bc9a5a3d33428))
* 話し言葉の「なっげぇ」や、1 字打ち忘れた「していいんだ」が、英単語などに化けるのを直す ([#367](https://github.com/Ya-hari/KinaMoci-ime/issues/367)) ([fac0b66](https://github.com/Ya-hari/KinaMoci-ime/commit/fac0b66dfe619f3f3fea1967b21bcca861a58e92))
* 辞書にない英単語を、日本語の打ち間違いとして直さない ([#387](https://github.com/Ya-hari/KinaMoci-ime/issues/387)) ([2fc4c98](https://github.com/Ya-hari/KinaMoci-ime/commit/2fc4c9859965ecb6db3448f607fb8ff1a918312c))

## [1.0.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.7.0...v1.0.0) (2026-12-26)


### 追加

* 候補の窓の半透明となめらかな動き、句読点の形の設定を付ける ([#331](https://github.com/Ya-hari/KinaMoci-ime/issues/331)) ([856ffa9](https://github.com/Ya-hari/KinaMoci-ime/commit/856ffa9a8d1a5f44ceb09ec33cbf861de6baea63))


### 修正

* インストーラーの説明を 1.0.0 に合わせ、プライバシーポリシーのリンクを足す ([#334](https://github.com/Ya-hari/KinaMoci-ime/issues/334)) ([4bd4d7c](https://github.com/Ya-hari/KinaMoci-ime/commit/4bd4d7c1a625ad8d863366942fe568d1f6b82880))
* 文と関係のない予測を出さない ([#340](https://github.com/Ya-hari/KinaMoci-ime/issues/340)) ([c870cc8](https://github.com/Ya-hari/KinaMoci-ime/commit/c870cc8ed5beebe27df89ac96c9812f18e715298))
* 更新したとき、使っていない前の版のフォルダを消す ([#335](https://github.com/Ya-hari/KinaMoci-ime/issues/335)) ([d5432f6](https://github.com/Ya-hari/KinaMoci-ime/commit/d5432f60c41d50cfb450e4b135d2c544c7e3a2a1))
* 更新のあと、開いたままのアプリのメニューからも、今の版の設定画面を開く ([#339](https://github.com/Ya-hari/KinaMoci-ime/issues/339)) ([61ca307](https://github.com/Ya-hari/KinaMoci-ime/commit/61ca30729ec8e5120bc154214a9d4726ce9e9da8))
* 設定画面から、効かない項目を消し、起動時の入力モードとスペースを選べるようにする ([#330](https://github.com/Ya-hari/KinaMoci-ime/issues/330)) ([484b3bc](https://github.com/Ya-hari/KinaMoci-ime/commit/484b3bca42c53239b39eff3aaa3f4b31ad439381))
* 音声入力の読み込みを軽くし、文字にしている間に押したら続けて聞く ([#333](https://github.com/Ya-hari/KinaMoci-ime/issues/333)) ([3d2cdb6](https://github.com/Ya-hari/KinaMoci-ime/commit/3d2cdb667afcbf9666cd424c484522320cda2157))


### 文書

* 1.0.0 に合わせて、README・ROADMAP・注意書きを直す ([#341](https://github.com/Ya-hari/KinaMoci-ime/issues/341)) ([a4a05e0](https://github.com/Ya-hari/KinaMoci-ime/commit/a4a05e088bada90b7e25d95fdd17a1d4effb0884))

## [0.7.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.6.1...v0.7.0) (2026-12-26)


### 追加

* zenz の補正を、既定でオンにする ([#321](https://github.com/Ya-hari/KinaMoci-ime/issues/321)) ([d46c029](https://github.com/Ya-hari/KinaMoci-ime/commit/d46c02981ebafc25c6964c9dd2479b7fef2acfd8))
* ライブ変換の途中でも、手が止まったら zenz の補正を出す ([#312](https://github.com/Ya-hari/KinaMoci-ime/issues/312)) ([ee40d6d](https://github.com/Ya-hari/KinaMoci-ime/commit/ee40d6d82f6f9632ca4c34b7859e5de45ae7c3cd))
* 変換のあと、少し遅れて zenz の補正を出す ([796eda0](https://github.com/Ya-hari/KinaMoci-ime/commit/796eda018818261ba3155eab4f9bd92b8951f601))
* 音声入力(実験的。既定はオフ)を、配布物に入れる ([#319](https://github.com/Ya-hari/KinaMoci-ime/issues/319)) ([d124fd2](https://github.com/Ya-hari/KinaMoci-ime/commit/d124fd20193464edeb1902cf7c8dbea7b62e4d2f))

## [0.6.1](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.6.0...v0.6.1) (2026-12-24)


### 修正

* Linux 版の配布物に、入れるスクリプトと解除のスクリプト、配布物向けの説明を入れる ([#308](https://github.com/Ya-hari/KinaMoci-ime/issues/308)) ([dc72122](https://github.com/Ya-hari/KinaMoci-ime/commit/dc7212274426a9c2bedebb41b8b0f4aac0c60c76))
* 開発に使うターミナル・エディター・IDE も、最初を英数で始める ([#298](https://github.com/Ya-hari/KinaMoci-ime/issues/298)) ([2e60ce3](https://github.com/Ya-hari/KinaMoci-ime/commit/2e60ce39fb2dac27be13b4c698cbbe06d093171b))

## [0.6.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.5.2...v0.6.0) (2026-12-23)


### 追加

* 「もしかして」の候補を窓の一番上に出し、Tab で選べるようにする(IPC・サーバー・DLL) ([#290](https://github.com/Ya-hari/KinaMoci-ime/issues/290)) ([00056e3](https://github.com/Ya-hari/KinaMoci-ime/commit/00056e355b716fe4ae03fa761ce362f2111724f9))
* **ipc,server:** Linux向けIPCとXDGパス対応 ([#282](https://github.com/Ya-hari/KinaMoci-ime/issues/282)) ([5fd1421](https://github.com/Ya-hari/KinaMoci-ime/commit/5fd14210f03153b0aafcc5964b80ed6f58330437))
* **linux:** fcitx5アドオンを追加 ([#283](https://github.com/Ya-hari/KinaMoci-ime/issues/283)) ([be3d113](https://github.com/Ya-hari/KinaMoci-ime/commit/be3d113b18242ffc42ec4f29ccf08206124e124f))
* Space で変換したときの候補に、記号・絵文字・顔文字・単漢字・異体字と、打ったローマ字の英数字を足す ([#254](https://github.com/Ya-hari/KinaMoci-ime/issues/254)) ([32ba845](https://github.com/Ya-hari/KinaMoci-ime/commit/32ba845e114d7835ac44e64f1db97b5a5b604024))
* Space で変換したときの候補の一覧に、辞書の同じ読みの語と半角カタカナを足す ([#242](https://github.com/Ya-hari/KinaMoci-ime/issues/242)) ([18b7a2c](https://github.com/Ya-hari/KinaMoci-ime/commit/18b7a2cd845125f9f1209ad90bbcb769117d3ce3))
* インストーラーに「更新を確かめる」を足し、確かめの登録と解除を行う ([#256](https://github.com/Ya-hari/KinaMoci-ime/issues/256)) ([cd51821](https://github.com/Ya-hari/KinaMoci-ime/commit/cd5182165ec0a3ac12e8529abf4fe831c329b2e5))
* 変換・無変換キーで日本語と英語を切り替え、入力中は変換とカタカナに使えるようにする ([#253](https://github.com/Ya-hari/KinaMoci-ime/issues/253)) ([79cc57b](https://github.com/Ya-hari/KinaMoci-ime/commit/79cc57b085ade0bafc4229d1e836ca1abb286bd2))
* 手が止まったら、間違っていそうな文節の下に青緑の波線を出す(DLL) ([#289](https://github.com/Ya-hari/KinaMoci-ime/issues/289)) ([5c3ac78](https://github.com/Ya-hari/KinaMoci-ime/commit/5c3ac7864d9c14f091e3b74d70febb6d5e590267))
* 更新の確かめの部品(kinamoci-update)を足す。リリースの一覧を読み、版を選び、ダウンロードしてハッシュと来歴で確かめる ([#239](https://github.com/Ya-hari/KinaMoci-ime/issues/239)) ([06adad0](https://github.com/Ya-hari/KinaMoci-ime/commit/06adad0aec623867bd00469319a1384a475a3fb3))
* 設定画面に、画面を出さない更新の確かめ・Windows の通知・通知のボタンのリンクを足す ([#266](https://github.com/Ya-hari/KinaMoci-ime/issues/266)) ([b9c4677](https://github.com/Ya-hari/KinaMoci-ime/commit/b9c46770cc759d00899e728c49f6165e57655574))
* 設定画面に、送る前の誤変換の知らせのオン・オフと、知らせるまでの時間を足す ([#286](https://github.com/Ya-hari/KinaMoci-ime/issues/286)) ([b389b45](https://github.com/Ya-hari/KinaMoci-ime/commit/b389b453210a38d44406eb61dd56ef048a7a8e27))
* 設定画面に「更新」のページを足す ([#267](https://github.com/Ya-hari/KinaMoci-ime/issues/267)) ([3da00e2](https://github.com/Ya-hari/KinaMoci-ime/commit/3da00e23c4f019eccad1e1fcd2ac191bae38b165))
* 送る前の誤変換の知らせに、迷った相手の候補(もしかして)を出し、選べるようにする ([#287](https://github.com/Ya-hari/KinaMoci-ime/issues/287)) ([e699f1c](https://github.com/Ya-hari/KinaMoci-ime/commit/e699f1c7a5fd62f9b4a10b5d9cc75d08aa33b658))


### 修正

* 「ごちゃごちゃ」「めちゃくちゃ」などの拗音を、英単語と取り違えて英字にしない ([#271](https://github.com/Ya-hari/KinaMoci-ime/issues/271)) ([5aab7ac](https://github.com/Ya-hari/KinaMoci-ime/commit/5aab7ac39dbb573ec48b53b836100f7de37b4940))
* 「更新」のページに、Alpha の変更の一覧も出す ([#268](https://github.com/Ya-hari/KinaMoci-ime/issues/268)) ([c95a47c](https://github.com/Ya-hari/KinaMoci-ime/commit/c95a47c312b3db4b758e4a664bb0988fe517fbfa))
* 使っている途中の IME の DLL が外されないようにし、候補の窓の描き方の誤りを直す ([#276](https://github.com/Ya-hari/KinaMoci-ime/issues/276)) ([6a14f92](https://github.com/Ya-hari/KinaMoci-ime/commit/6a14f920da8bf2cc95c62c1e681398abbc778946))
* 壊れた辞書のファイルを、メモリを使いすぎる前に断る ([#275](https://github.com/Ya-hari/KinaMoci-ime/issues/275)) ([44cb58e](https://github.com/Ya-hari/KinaMoci-ime/commit/44cb58e1646481fe521e8a5de6324c560d631d07))
* 待つことに失敗したとき、パイプの読み書きを止めてから戻る ([#273](https://github.com/Ya-hari/KinaMoci-ime/issues/273)) ([7c78d78](https://github.com/Ya-hari/KinaMoci-ime/commit/7c78d7879fd46e4af578aa0ee88b0733dc8fad36))
* 応答を読まない相手がいても、サーバーを終われるようにする ([#274](https://github.com/Ya-hari/KinaMoci-ime/issues/274)) ([365383c](https://github.com/Ya-hari/KinaMoci-ime/commit/365383c7c1e2c561c91597183d291ed15daf3d15))

## [0.5.2](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.5.1...v0.5.2) (2026-12-18)


### 修正

* サーバーがエラーを返しても、接続を捨てず、「準備中です」にしない ([#234](https://github.com/Ya-hari/KinaMoci-ime/issues/234)) ([aa6b247](https://github.com/Ya-hari/KinaMoci-ime/commit/aa6b2476130939a573c8bf2a23c77423af9c8262))
* 日本語キーボードのカタカナひらがなキーで日本語に、英数キーで英語にする ([#240](https://github.com/Ya-hari/KinaMoci-ime/issues/240)) ([645461f](https://github.com/Ya-hari/KinaMoci-ime/commit/645461ff69e9be8606a46fae96070f8aee7161c9))

## [0.5.1](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.5.0...v0.5.1) (2026-12-18)


### 修正

* サーバーで要求の処理が panic しても、その要求だけを失敗にして、接続は続ける ([#223](https://github.com/Ya-hari/KinaMoci-ime/issues/223)) ([b758e91](https://github.com/Ya-hari/KinaMoci-ime/commit/b758e912d949ad3883c6762eb637cf9898a80952))
* 変換から読みに戻したあとに英字を打つと、サーバーが落ちて「準備中です」になるのを直す ([#219](https://github.com/Ya-hari/KinaMoci-ime/issues/219)) ([be25d6f](https://github.com/Ya-hari/KinaMoci-ime/commit/be25d6fc9eb3773aed0417643978bf9c95765455))
* 打っている途中の英単語を、打ったキーのまま見せ、打ち間違いとして直さない(testing、asking) ([#214](https://github.com/Ya-hari/KinaMoci-ime/issues/214)) ([3167ba7](https://github.com/Ya-hari/KinaMoci-ime/commit/3167ba7c194499956ff44a7df3f927b514918be8))
* 英単語の ing の形も、サ変接続にする(askingした が asking下 にならないように) ([#220](https://github.com/Ya-hari/KinaMoci-ime/issues/220)) ([bd278a8](https://github.com/Ya-hari/KinaMoci-ime/commit/bd278a888b504cc95486e1b78629dac56cca3c3d))

## [0.5.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.4.0...v0.5.0) (2026-12-15)


### 追加

* 地名パック(zipcode.kmdic)を、あれば読むようにする(0.5.0 に入れる) ([#178](https://github.com/Ya-hari/KinaMoci-ime/issues/178)) ([3091213](https://github.com/Ya-hari/KinaMoci-ime/commit/3091213e9886a6a4d2765933c9bbe931e6b9392c))
* 打ち間違いの記録から、テストセットの材料を書き出す(kinamoci-eval --export-typo-log) ([#162](https://github.com/Ya-hari/KinaMoci-ime/issues/162)) ([31a9440](https://github.com/Ya-hari/KinaMoci-ime/commit/31a944090bc1fff36c9623df8355f3ceacd099c6))
* 打ち間違いの記録の書き出しで、backspaced も見直す行にする ([#168](https://github.com/Ya-hari/KinaMoci-ime/issues/168)) ([5d4fb8d](https://github.com/Ya-hari/KinaMoci-ime/commit/5d4fb8dce9805c17ba41a30b7f104f955d243867))
* 打ち間違いの記録を足す(設定 typo_record.enabled、既定オフ。この PC の中にだけ残す) ([#159](https://github.com/Ya-hari/KinaMoci-ime/issues/159)) ([5c01a1b](https://github.com/Ya-hari/KinaMoci-ime/commit/5c01a1b0b952afda8ab0ca7e1997569d6ddc9c59))
* 打ち間違いを直して確定した直後の Backspace を、記録に足す(backspaced) ([#166](https://github.com/Ya-hari/KinaMoci-ime/issues/166)) ([7521281](https://github.com/Ya-hari/KinaMoci-ime/commit/75212818138a202e641623d545111db87ade1df2))
* 日本語と英語の自動の見分け(ローマ字のまま打った英単語を、英語のまま残す。設定 conversion.english_detect、既定オン) ([#198](https://github.com/Ya-hari/KinaMoci-ime/issues/198)) ([168ba67](https://github.com/Ya-hari/KinaMoci-ime/commit/168ba674acc3aea65f12a678b845c52dcf4ece8d))
* 直して確定した答えに watch_backspace を付ける(設定オンのときだけ、DLL に Backspace の見張りを頼む) ([#176](https://github.com/Ya-hari/KinaMoci-ime/issues/176)) ([4cf2dd9](https://github.com/Ya-hari/KinaMoci-ime/commit/4cf2dd94f05bd25a30e39aa76a29a1eb7c6ca4a8))
* 英単語の辞書(english.kmdic)を読み込み、打ち間違いの吸収で怪しい語にしない ([#192](https://github.com/Ya-hari/KinaMoci-ime/issues/192)) ([d8e3028](https://github.com/Ya-hari/KinaMoci-ime/commit/d8e302803a01f11b60e4094e038e901e4858dada))
* 英単語の辞書パックに、活用形(allowed など)と自作の技術用語の一覧(github・rust・git など)を足す ([#203](https://github.com/Ya-hari/KinaMoci-ime/issues/203)) ([2d00d24](https://github.com/Ya-hari/KinaMoci-ime/commit/2d00d2480ab6fbd99336ad2f4eb4ea6069acc430))
* 英単語の辞書パックを作る(import-ejdict、EJDict-hand。辞書の符号に全角の英字を足す) ([#186](https://github.com/Ya-hari/KinaMoci-ime/issues/186)) ([577cbda](https://github.com/Ya-hari/KinaMoci-ime/commit/577cbda8b610381ba1cb6b7ae60a7e0cb3aa8a36))
* 設定画面に、打ち間違いの記録のスイッチ・記録中の表示・全部消すボタンを足す ([#163](https://github.com/Ya-hari/KinaMoci-ime/issues/163)) ([bc9c4c0](https://github.com/Ya-hari/KinaMoci-ime/commit/bc9c4c0682b05d24afee3b5b46d9f711c03763e4))
* 設定画面に、日本語と英語を自動で見分けるスイッチを足す(conversion.english_detect) ([#199](https://github.com/Ya-hari/KinaMoci-ime/issues/199)) ([3935569](https://github.com/Ya-hari/KinaMoci-ime/commit/393556910378dc50fa35e0e0765780a13f0b7832))
* 辞書にない英単語を、1 語の途中でかなと英字に分けない。よく使うサービス名を英単語の辞書に足す ([#210](https://github.com/Ya-hari/KinaMoci-ime/issues/210)) ([b482059](https://github.com/Ya-hari/KinaMoci-ime/commit/b48205919c136d41a2bd5ad5648e716c3358d46b))


### 修正

* 位置が分からないアプリでは、レイアウトが決まったあとに、候補の窓の位置を読み直す ([#194](https://github.com/Ya-hari/KinaMoci-ime/issues/194)) ([15e354a](https://github.com/Ya-hari/KinaMoci-ime/commit/15e354a9a593d536adfb890fb757f261aee4c6d7))
* 英単語のすぐあとの日本語で、ローマ字がつながらないようにする。かなで読めるサービス名を英語にする ([#212](https://github.com/Ya-hari/KinaMoci-ime/issues/212)) ([c110b8e](https://github.com/Ya-hari/KinaMoci-ime/commit/c110b8ead4d30139761f940685917ecd0c064209))
* 解除・インストールの進み具合のファイルが消えた直後に読んでも、失敗しないようにする ([#204](https://github.com/Ya-hari/KinaMoci-ime/issues/204)) ([f2b9d78](https://github.com/Ya-hari/KinaMoci-ime/commit/f2b9d781c9f5a3c4b0b450c1b3284a28771fa67d))
* 解除で「データも消す」を選んだとき、打ち間違いの記録(typo-log)も消す ([#165](https://github.com/Ya-hari/KinaMoci-ime/issues/165)) ([385dca6](https://github.com/Ya-hari/KinaMoci-ime/commit/385dca6ae5f50a162292e7d947de2881191fe92d))

## [0.4.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.3.1...v0.4.0) (2026-12-12)


### 追加

* 予測変換を、1 文字目から出す ([#131](https://github.com/Ya-hari/KinaMoci-ime/issues/131)) ([8fd0d01](https://github.com/Ya-hari/KinaMoci-ime/commit/8fd0d01863a5437ef1d68e3128eefd9a4c74b853))
* 打ち間違いを直して変換する(設定 conversion.typo_absorption、既定オン) ([#145](https://github.com/Ya-hari/KinaMoci-ime/issues/145)) ([7a1aadc](https://github.com/Ya-hari/KinaMoci-ime/commit/7a1aadcc5a44884412b4f586fc0267dab8b4b9a4))
* 打ち間違いを直して変換する部品(TypoCorrector)を足す(まだ変換にはつながない) ([#139](https://github.com/Ya-hari/KinaMoci-ime/issues/139)) ([a9f4d85](https://github.com/Ya-hari/KinaMoci-ime/commit/a9f4d8597a0b211df4f38dc463f68f2a1bc04943))
* 設定画面に、打ち間違いを直して変換するスイッチを足す(conversion.typo_absorption) ([#147](https://github.com/Ya-hari/KinaMoci-ime/issues/147)) ([2db0d2d](https://github.com/Ya-hari/KinaMoci-ime/commit/2db0d2d9f4023a260d9bc5f6c708b56ac4fd54fb))


### 修正

* GetTextExt が全体の位置を答えないアプリでは、先頭・末尾の位置で代わりにする ([#140](https://github.com/Ya-hari/KinaMoci-ime/issues/140)) ([83ab211](https://github.com/Ya-hari/KinaMoci-ime/commit/83ab2119b86fd1ae501b6009ddec9f92484c8817))

## [0.3.1](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.3.0...v0.3.1) (2026-12-12)


### 修正

* インストールの完了画面と手順で、開き直すと新しい版になることを案内する ([#128](https://github.com/Ya-hari/KinaMoci-ime/issues/128)) ([c54fe6b](https://github.com/Ya-hari/KinaMoci-ime/commit/c54fe6b708244378d3dd4d56e669ef7d69a1ba04))
* カーソルの位置が取れないアプリ(Discord など)でも、候補ウィンドウを出す ([#138](https://github.com/Ya-hari/KinaMoci-ime/issues/138)) ([cd53cfe](https://github.com/Ya-hari/KinaMoci-ime/commit/cd53cfedbaff0775257d99570ca74f12ca604b74))
* 英字の候補の右に、読みを出さない ([#130](https://github.com/Ya-hari/KinaMoci-ime/issues/130)) ([5946c8e](https://github.com/Ya-hari/KinaMoci-ime/commit/5946c8e2bfb3b533ecaa46c037f081a54bd66d31))
* 英字の読みを登録しようとしたとき、できない理由を出す ([#129](https://github.com/Ya-hari/KinaMoci-ime/issues/129)) ([cf1bf45](https://github.com/Ya-hari/KinaMoci-ime/commit/cf1bf454a956baaed2b2cc5b29d2e9afdb242cf8))
* 解除のときに、学習の記録とユーザー辞書も消せるようにする(-RemoveUserData) ([#133](https://github.com/Ya-hari/KinaMoci-ime/issues/133)) ([226e237](https://github.com/Ya-hari/KinaMoci-ime/commit/226e237dc962ce97f6527d315c2969f55ee9095c))
* 解除の画面で、学習の記録とユーザー辞書も消すかを選べるようにする ([#135](https://github.com/Ya-hari/KinaMoci-ime/issues/135)) ([ee93955](https://github.com/Ya-hari/KinaMoci-ime/commit/ee93955cb4d36da4023b0794afa2700e50029e96))

## [0.3.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.2.0...v0.3.0) (2026-12-11)


### 追加

* Ctrl+F7 の登録を DLL で受けて「登録しました」を出し、学習を消すキーを窓に出す ([#115](https://github.com/Ya-hari/KinaMoci-ime/issues/115)) ([dd13d79](https://github.com/Ya-hari/KinaMoci-ime/commit/dd13d79c6659661b2ad15573ee9ad92678de7a24))
* GPUI 版の学習ページで、学習のオン・オフ、覚えた語の数、全部消す操作を使えるようにする ([#116](https://github.com/Ya-hari/KinaMoci-ime/issues/116)) ([8af7f10](https://github.com/Ya-hari/KinaMoci-ime/commit/8af7f10dd09b10ac403528b208ac4892ee9cf675))
* パスワード欄などでは、学習しないことをサーバーに伝える ([#105](https://github.com/Ya-hari/KinaMoci-ime/issues/105)) ([c3ca7c3](https://github.com/Ya-hari/KinaMoci-ime/commit/c3ca7c32025b85a994d1e9359355896a5dbabe20))
* ユーザー辞書を足す(登録・取り込み・Ctrl+F7・管理用の要求) ([#104](https://github.com/Ya-hari/KinaMoci-ime/issues/104)) ([2372996](https://github.com/Ya-hari/KinaMoci-ime/commit/237299603ead1704148fc1ed7d7c8dfe313a1a8a))
* 入力モードを切り替えたとき、カーソルのそばに「あ」「A」を短く出す ([#122](https://github.com/Ya-hari/KinaMoci-ime/issues/122)) ([99b7244](https://github.com/Ya-hari/KinaMoci-ime/commit/99b72447e47d56230ccbadae361da71f00da3dd4))
* 学習で順位が上がった候補を選んでいるときに、candidates.learned を立てる ([#124](https://github.com/Ya-hari/KinaMoci-ime/issues/124)) ([3109bc5](https://github.com/Ya-hari/KinaMoci-ime/commit/3109bc52fa3000164f31f1cdf808d3b4de5d84d0))
* 設定画面に、ユーザー辞書の一覧・削除・表記の直し・取り込みを足す ([#127](https://github.com/Ya-hari/KinaMoci-ime/issues/127)) ([3dc73e4](https://github.com/Ya-hari/KinaMoci-ime/commit/3dc73e4c42dde5b02ceb770ef9f1595bcbbae47c))
* 設定画面の GPUI 版を試作する ([#85](https://github.com/Ya-hari/KinaMoci-ime/issues/85)) ([f2e5b14](https://github.com/Ya-hari/KinaMoci-ime/commit/f2e5b14e926954ee2db8337e4d96db250ab8b279))
* 設定画面を GPUI 版に切り替えて、Slint 版と GPL の表示を外す ([#126](https://github.com/Ya-hari/KinaMoci-ime/issues/126)) ([2d4881c](https://github.com/Ya-hari/KinaMoci-ime/commit/2d4881ccabbb3ec16a6b43d4b8917698eae37ab0))
* 選んだ候補を覚えて、次から上に出す学習を、入力につなぐ ([#100](https://github.com/Ya-hari/KinaMoci-ime/issues/100)) ([741a0c0](https://github.com/Ya-hari/KinaMoci-ime/commit/741a0c0464f2d99518d37f9a4ce5f308eda48233))


### 修正

* 打っている途中の時間切れで、打ちかけのローマ字が確定しないようにする ([#125](https://github.com/Ya-hari/KinaMoci-ime/issues/125)) ([71106c3](https://github.com/Ya-hari/KinaMoci-ime/commit/71106c356b4d679b7639470d0bd14c52e06da630))
* 起動してから変換できるまでを速くする ([#123](https://github.com/Ya-hari/KinaMoci-ime/issues/123)) ([0accdc0](https://github.com/Ya-hari/KinaMoci-ime/commit/0accdc0accd2ab44d62963df8d28c735d1766fe3))

## [0.2.0](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.1.2...v0.2.0) (2026-12-11)


### 追加

* ライブ変換の土台として、長い入力の前の文節を固定する ([#74](https://github.com/Ya-hari/KinaMoci-ime/issues/74)) ([110be1a](https://github.com/Ya-hari/KinaMoci-ime/commit/110be1aeb68a0e7a086ae40922efe0724ed8c4d1))
* ライブ変換を足す(設定でオンにする。既定はオフ) ([#92](https://github.com/Ya-hari/KinaMoci-ime/issues/92)) ([574b478](https://github.com/Ya-hari/KinaMoci-ime/commit/574b4782786e1b2e2427296b3fca3a7cf34981a5))
* 予測変換の部品と、その測り方を足す ([#82](https://github.com/Ya-hari/KinaMoci-ime/issues/82)) ([995be0c](https://github.com/Ya-hari/KinaMoci-ime/commit/995be0c8afa300f54d317bc0e1c51889f480ffcb))
* 予測変換を足す(設定で切り替える。既定はオン) ([#96](https://github.com/Ya-hari/KinaMoci-ime/issues/96)) ([00fb794](https://github.com/Ya-hari/KinaMoci-ime/commit/00fb79450507e23c6507d9fa814d666d36069601))
* 候補ウィンドウを、設定画面のプレビューと同じ見た目にする ([#109](https://github.com/Ya-hari/KinaMoci-ime/issues/109)) ([138fb69](https://github.com/Ya-hari/KinaMoci-ime/commit/138fb692149ae2301173fb66c2391c7c947b6f2c))
* 入力していないときの Space を、ひらがなでは全角にする(設定で常に半角) ([#98](https://github.com/Ya-hari/KinaMoci-ime/issues/98)) ([075be31](https://github.com/Ya-hari/KinaMoci-ime/commit/075be31030d57aec7ab79f3e57be994b3f53d3fa))
* 入力中の候補の窓(変換候補と予測)を出す ([#95](https://github.com/Ya-hari/KinaMoci-ime/issues/95)) ([1054e7a](https://github.com/Ya-hari/KinaMoci-ime/commit/1054e7a941958320e5a295b49448e30d089c811d))
* 設定画面にライブ変換と予測変換の項目を足す ([#97](https://github.com/Ya-hari/KinaMoci-ime/issues/97)) ([5185d9f](https://github.com/Ya-hari/KinaMoci-ime/commit/5185d9f25f3c6eb5a625d63cc675a4839001edc5))


### 修正

* **tsf:** 入力していないときの全角スペースで、アプリが落ちるのを直す ([#118](https://github.com/Ya-hari/KinaMoci-ime/issues/118)) ([66186b6](https://github.com/Ya-hari/KinaMoci-ime/commit/66186b69e26c2b73f34e073f42d7218009c2a035))
* **tsf:** 文字を入れられない入力欄では、キーを受け取らない ([#119](https://github.com/Ya-hari/KinaMoci-ime/issues/119)) ([dfddc24](https://github.com/Ya-hari/KinaMoci-ime/commit/dfddc249d6b574639e03b6386ac2efa627723aa7))
* サーバーの時間切れで長く止めず、準備中のときは「準備中です」と出す ([#110](https://github.com/Ya-hari/KinaMoci-ime/issues/110)) ([c0009b6](https://github.com/Ya-hari/KinaMoci-ime/commit/c0009b6d6c9b6c43a324e58e27e369da7dc16617))
* 候補の読みを、漢字などを含む候補にだけ出す ([#114](https://github.com/Ya-hari/KinaMoci-ime/issues/114)) ([8c5a872](https://github.com/Ya-hari/KinaMoci-ime/commit/8c5a87211a7aff63d5a309d988172b6f73a1b792))
* 同じ版の入れ直しを速くし、進み具合に秒数を出す ([#106](https://github.com/Ya-hari/KinaMoci-ime/issues/106)) ([3a342de](https://github.com/Ya-hari/KinaMoci-ime/commit/3a342de37a146f0b6c4b6861ec0a044d2c6885f8))
* 英語のインストーラーの案内文を、解除の画面が英語に対応したことに合わせる ([#108](https://github.com/Ya-hari/KinaMoci-ime/issues/108)) ([b94615d](https://github.com/Ya-hari/KinaMoci-ime/commit/b94615d5660a51a4ccabaad9af6b947b59da642c))
* 起動の直後の変換が遅くならないよう、使えるようにする前に温めておく ([#107](https://github.com/Ya-hari/KinaMoci-ime/issues/107)) ([13a7353](https://github.com/Ya-hari/KinaMoci-ime/commit/13a7353b04c9ffdb542f7fdc2e125206d94e2a50))
* 辞書と言語モデルをメモリに固定して、しばらく使わないあとの打鍵が遅くならないようにする ([#120](https://github.com/Ya-hari/KinaMoci-ime/issues/120)) ([c7df5e5](https://github.com/Ya-hari/KinaMoci-ime/commit/c7df5e54cb64364bbde8303ed9bef1953f575eee))

## [0.1.2](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.1.1...v0.1.2) (2026-12-09)


### 修正

* Win+Space の一覧とタスクバーに、KinaMoci のアイコンを出す ([#71](https://github.com/Ya-hari/KinaMoci-ime/issues/71)) ([738d82f](https://github.com/Ya-hari/KinaMoci-ime/commit/738d82f5208b94cea3e1c96fbf25deb94f724d5c))
* アンインストールで PowerShell の窓を出さず、段階と記録を画面に出す ([#81](https://github.com/Ya-hari/KinaMoci-ime/issues/81)) ([477a745](https://github.com/Ya-hari/KinaMoci-ime/commit/477a745543c36a0ff40c629a72332c095c047eb3))
* インストーラーを日本語と英語にし、追加タスクを足して、PowerShell の窓を出さない ([#75](https://github.com/Ya-hari/KinaMoci-ime/issues/75)) ([f38d732](https://github.com/Ya-hari/KinaMoci-ime/commit/f38d732f7b219d37ec1fd72f60681b29f2eb0b74))
* インストール中の画面に段階と記録の欄を足し、「使い方を開く」の英語版を用意する ([#80](https://github.com/Ya-hari/KinaMoci-ime/issues/80)) ([702530a](https://github.com/Ya-hari/KinaMoci-ime/commit/702530addfd4f7d35d60e9c994d9b9bb3f320c3c))
* タスクバーに入力モードを「あ」「A」で出し、クリックで切り替える ([#78](https://github.com/Ya-hari/KinaMoci-ime/issues/78)) ([c71a914](https://github.com/Ya-hari/KinaMoci-ime/commit/c71a9140a706df5a30a10106f4f92150f31b1d54))
* タスクバーの「あ」「A」を、標準の太さで、拡大率に合わせて描く ([#84](https://github.com/Ya-hari/KinaMoci-ime/issues/84)) ([3882bfc](https://github.com/Ya-hari/KinaMoci-ime/commit/3882bfcc245f2a084821339379179f10407dd45e))
* 入力モードを Windows に伝え、アイコンに 40 px を足す ([#86](https://github.com/Ya-hari/KinaMoci-ime/issues/86)) ([3dfab05](https://github.com/Ya-hari/KinaMoci-ime/commit/3dfab05ebcbfbbb9277157746d4ca2a42741ab5e))
* 設定画面に「使い方」を足し、インストールの完了画面から開けるようにする ([#76](https://github.com/Ya-hari/KinaMoci-ime/issues/76)) ([e2574e5](https://github.com/Ya-hari/KinaMoci-ime/commit/e2574e583b3830c28dca07eaea02b660bbfcf371))

## [0.1.1](https://github.com/Ya-hari/KinaMoci-ime/compare/v0.1.0...v0.1.1) (2026-12-08)


### 修正

* **tsf:** 候補ウィンドウの右下を「候補 3/11」の形にする ([#65](https://github.com/Ya-hari/KinaMoci-ime/issues/65)) ([48a2446](https://github.com/Ya-hari/KinaMoci-ime/commit/48a2446310bae85ba02b020efe47539073be4714))
* セットアップにライセンスの同意の画面を足し、リリースを Pre-release にしない ([#70](https://github.com/Ya-hari/KinaMoci-ime/issues/70)) ([c956549](https://github.com/Ya-hari/KinaMoci-ime/commit/c95654999bf90b3567c13e7d8191c22b6acc928d))
* 実行ファイルとインストーラーに、製品名・版・説明・著作権を入れる ([#64](https://github.com/Ya-hari/KinaMoci-ime/issues/64)) ([2540132](https://github.com/Ya-hari/KinaMoci-ime/commit/2540132578f163f373c6d5823ef7fe9f12162558))
* 続いた英字を1つの文節にし、数字と記号も Space で変換できるようにする ([#67](https://github.com/Ya-hari/KinaMoci-ime/issues/67)) ([bc86341](https://github.com/Ya-hari/KinaMoci-ime/commit/bc863417873ca324f538c625ddde3336871b1cde))

## 0.1.0 (2026-12-07)


### 追加

* 『アプリと機能』から解除できるようにし、setup.exe もリリースに付ける ([#59](https://github.com/Ya-hari/KinaMoci-ime/issues/59)) ([c8c2564](https://github.com/Ya-hari/KinaMoci-ime/commit/c8c25647abeb70069fef599182ee60aed8d3f94e))
* **core,ipc,server:** IME 用パイプ・Session・変換エンジンの組み込み(PR 3a) ([#18](https://github.com/Ya-hari/KinaMoci-ime/issues/18)) ([ebd5472](https://github.com/Ya-hari/KinaMoci-ime/commit/ebd5472ddc9b48dec6eafff2bff9bc74f3c577d6))
* **core:** Backspace で、かなになった文字は、かな 1 文字ずつ消す ([#42](https://github.com/Ya-hari/KinaMoci-ime/issues/42)) ([d9d17cd](https://github.com/Ya-hari/KinaMoci-ime/commit/d9d17cdc1d5eb6f1c5f0e552c937f3ba8bcb5077))
* **core:** N-best と対話型 CLI を追加 ([#7](https://github.com/Ya-hari/KinaMoci-ime/issues/7)) ([d7b6398](https://github.com/Ya-hari/KinaMoci-ime/commit/d7b6398f95a4ee0a7bd80df18042cfa9c3f4d73d))
* **core:** ラティスとビタビ探索で1位の変換を追加 ([3616100](https://github.com/Ya-hari/KinaMoci-ime/commit/361610040db88aebe2afa2696256f90797bceda7))
* **core:** 不自然な候補を出にくくするペナルティを追加 ([#9](https://github.com/Ya-hari/KinaMoci-ime/issues/9)) ([caf8cef](https://github.com/Ya-hari/KinaMoci-ime/commit/caf8cef5e2cbcc77d288234ab7b40a1f8d09c41a))
* **core:** 入力中に ← →・Home・End・Delete で、読みの中を動かす ([#47](https://github.com/Ya-hari/KinaMoci-ime/issues/47)) ([70901ef](https://github.com/Ya-hari/KinaMoci-ime/commit/70901ef93898f6c300fcc5e225ebf5921a59d2a9))
* **core:** 単語の 3-gram の言語モデルで N-best を並べ替える ([#12](https://github.com/Ya-hari/KinaMoci-ime/issues/12)) ([75b9fd7](https://github.com/Ya-hari/KinaMoci-ime/commit/75b9fd76bd71830f17c46bf6d8f7dd43414e47c7))
* **core:** 変換を文節ごとにする(← → で移動、Shift+← → で長さを変える) ([#48](https://github.com/Ya-hari/KinaMoci-ime/issues/48)) ([22922d2](https://github.com/Ya-hari/KinaMoci-ime/commit/22922d26e3abf078af9a722d946d3ab478b4165b))
* **corpus:** Wikipedia から語の単位に区切り直したコーパスと評価セットを作る ([#11](https://github.com/Ya-hari/KinaMoci-ime/issues/11)) ([468f053](https://github.com/Ya-hari/KinaMoci-ime/commit/468f053f32cefcfb788443a44b846d8dc2acc8ab))
* **corpus:** 辞書に偏らない評価セット(make-eval-open) ([#22](https://github.com/Ya-hari/KinaMoci-ime/issues/22)) ([f7f086c](https://github.com/Ya-hari/KinaMoci-ime/commit/f7f086c9e3d507fd34c5ccbcb67fe50ab5f4b2bb))
* **dictool,eval:** 辞書パックの共通の基盤と、語彙の穴の測定(フェーズ4 の最初) ([#20](https://github.com/Ya-hari/KinaMoci-ime/issues/20)) ([88d2421](https://github.com/Ya-hari/KinaMoci-ime/commit/88d242137c5dc87461ab3883a662806a744d1a6a))
* **dictool:** Mozc の辞書の取り込みと連接表を追加 ([37d6a79](https://github.com/Ya-hari/KinaMoci-ime/commit/37d6a798faa5b5656a4a2c4f4244f83c5f36ff99))
* **dictool:** Mozc の辞書の取り込みを追加 ([bf6ba0a](https://github.com/Ya-hari/KinaMoci-ime/commit/bf6ba0a5cb34110a7d891febc069a62bc4ddfd61))
* **dictool:** SudachiDict の名詞を辞書パックとして取り込む ([#10](https://github.com/Ya-hari/KinaMoci-ime/issues/10)) ([d720c2e](https://github.com/Ya-hari/KinaMoci-ime/commit/d720c2eee06e585a170b701ca78316ac1e2983cb))
* **dictool:** TSV から辞書を作る build・lookup・info コマンドを追加 ([0014ffb](https://github.com/Ya-hari/KinaMoci-ime/commit/0014ffbbcb558b2efd55ec7823a214a9f46de56d))
* **dict:** 辞書形式 v0(ダブル配列トライ・mmap)を追加 ([ed5e57c](https://github.com/Ya-hari/KinaMoci-ime/commit/ed5e57cc5f644e329ad13d051997b215d59920f6))
* **dict:** 辞書形式 v0(ダブル配列トライ・mmap)を追加 ([625b067](https://github.com/Ya-hari/KinaMoci-ime/commit/625b067eb6459f0a8a8e3355813717c4df94cbec))
* **dict:** 連接表(.kmcon)を追加 ([cfd144c](https://github.com/Ya-hari/KinaMoci-ime/commit/cfd144c1ad6f5409368c6b4e64049a2fecbdea47))
* **eval:** 入力ごとの変換時間の測定(--timing)を追加する ([#28](https://github.com/Ya-hari/KinaMoci-ime/issues/28)) ([b4aa226](https://github.com/Ya-hari/KinaMoci-ime/commit/b4aa226c41fee4787e6fc437f4e9dbaaaf6b9178))
* **eval:** 言語モデルのメモリの内訳を測る。3-gram の枝刈りの測定結果を記録 ([#45](https://github.com/Ya-hari/KinaMoci-ime/issues/45)) ([f80f2f4](https://github.com/Ya-hari/KinaMoci-ime/commit/f80f2f456c2fb7f502c61b9ea5fef797a97e3c71))
* **eval:** 評価ツールと基準値を追加 ([#8](https://github.com/Ya-hari/KinaMoci-ime/issues/8)) ([dc61802](https://github.com/Ya-hari/KinaMoci-ime/commit/dc61802454de6efe509498fc36b8d3550e025568))
* **experiments:** Zenz で変換候補を扱う実験と、その結果 ([#32](https://github.com/Ya-hari/KinaMoci-ime/issues/32)) ([8305a72](https://github.com/Ya-hari/KinaMoci-ime/commit/8305a725541aa2d4b8027eec0f377b81597b888b))
* **ipc,server:** 設定画面とサーバーの約束(設定ファイル・管理用パイプ)と、kinamoci-ipc・kinamoci-server を追加する ([#15](https://github.com/Ya-hari/KinaMoci-ime/issues/15)) ([eb63ff9](https://github.com/Ya-hari/KinaMoci-ime/commit/eb63ff987020f19d2e2ad0bd7dad0e0a039e5d23))
* **scripts:** インストールで、サーバーと辞書もコピーして、起動する (3b-3) ([#38](https://github.com/Ya-hari/KinaMoci-ime/issues/38)) ([9cc01ef](https://github.com/Ya-hari/KinaMoci-ime/commit/9cc01ef752c786be26769ab03956fb46a9ef181f))
* **server:** 変換の候補を 3-gram の言語モデルで並べ替える (3b-5) ([#60](https://github.com/Ya-hari/KinaMoci-ime/issues/60)) ([0f98d82](https://github.com/Ya-hari/KinaMoci-ime/commit/0f98d82c7915efbe5ea2663ba2f121cda4ca41e9))
* **server:** 起動したらミューテックスで 1 つに絞り、状態の表示と停止の kinamoci-ctl を足す ([#36](https://github.com/Ya-hari/KinaMoci-ime/issues/36)) ([0cc3e39](https://github.com/Ya-hari/KinaMoci-ime/commit/0cc3e39e7ecae41d58f6c0bf08a09040f9e5837f))
* **settings:** Slint の設定画面を追加する(全ページ・ダークテーマ・管理用パイプ) ([#21](https://github.com/Ya-hari/KinaMoci-ime/issues/21)) ([890655b](https://github.com/Ya-hari/KinaMoci-ime/commit/890655be55d2f1221639eec9e50b5d8275bb6a29))
* **tsf:** DLL をサーバーにつなぐ。つながらないときは、ひらがなで打てる (3b-2) ([#37](https://github.com/Ya-hari/KinaMoci-ime/issues/37)) ([755b78f](https://github.com/Ya-hari/KinaMoci-ime/commit/755b78f3577c507483bf8b3f6ff284f092069083))
* **tsf:** サーバーが動いていなければ、条件つきで DLL から起動する (3b-4) ([#39](https://github.com/Ya-hari/KinaMoci-ime/issues/39)) ([5e299f6](https://github.com/Ya-hari/KinaMoci-ime/commit/5e299f6800ecc2e15c0e84d39b4d903738ca3cbe))
* **tsf:** スタートメニューの検索窓(AppContainer)でも使えるようにする ([#41](https://github.com/Ya-hari/KinaMoci-ime/issues/41)) ([60f4c16](https://github.com/Ya-hari/KinaMoci-ime/commit/60f4c16affcb948c643db89f80665d6f6b7103ef))
* **windows:** 入力できなくなったときの復旧スクリプトと手順を足す ([#33](https://github.com/Ya-hari/KinaMoci-ime/issues/33)) ([a035ad7](https://github.com/Ya-hari/KinaMoci-ime/commit/a035ad7199f6ccededa2f5c0b5ffe5a971e289fa))
* アプリごとの最初の入力モード (M-2) ([#46](https://github.com/Ya-hari/KinaMoci-ime/issues/46)) ([149897c](https://github.com/Ya-hari/KinaMoci-ime/commit/149897cb4be32f8030927ceb71fc3f8afe094a83))
* ローマ字からひらがなへの変換を追加 ([4e24106](https://github.com/Ya-hari/KinaMoci-ime/commit/4e24106062e629024c03b32513f2b59648b0c090))
* ローマ字からひらがなへの変換を追加 ([4190f2d](https://github.com/Ya-hari/KinaMoci-ime/commit/4190f2d5664d9ec8af7a63865668860ce79e7b94))
* 候補ウィンドウと、選んでいる文節の表示 ([#53](https://github.com/Ya-hari/KinaMoci-ime/issues/53)) ([756489b](https://github.com/Ya-hari/KinaMoci-ime/commit/756489b4b95e9427cdbf4e63040583f159b36bd1))
* 入力モード(ひらがな / 直接入力)と、半角/全角キーでの切り替え (M-1) ([#44](https://github.com/Ya-hari/KinaMoci-ime/issues/44)) ([9a5fff8](https://github.com/Ya-hari/KinaMoci-ime/commit/9a5fff83bc1a90c0ac8803164ba708390258a2d5))
* 数字キー(1〜9)で候補を選ぶ ([#57](https://github.com/Ya-hari/KinaMoci-ime/issues/57)) ([67e318e](https://github.com/Ya-hari/KinaMoci-ime/commit/67e318ea9e2a11e77703e7878aa36f93f8887bf6))
* 配布物に言語モデル(lm-v1 の lm.kmlm)を入れる ([#61](https://github.com/Ya-hari/KinaMoci-ime/issues/61)) ([4bd1850](https://github.com/Ya-hari/KinaMoci-ime/commit/4bd1850dab10a8a0fe32873517cbf035ea5bcaf4))


### 修正

* **core:** 入力中の Shift+矢印・Shift+Home・Shift+End は、確定せず、何もしない ([#51](https://github.com/Ya-hari/KinaMoci-ime/issues/51)) ([2617d10](https://github.com/Ya-hari/KinaMoci-ime/commit/2617d10cc8b3f460fbb306a0396efc389fb3913f))
* **core:** 言語モデルの既定の重みを 5 から 1 にし、自分のテストセットの数字を 146 問にする ([#13](https://github.com/Ya-hari/KinaMoci-ime/issues/13)) ([fb8532e](https://github.com/Ya-hari/KinaMoci-ime/commit/fb8532ee96bd42d0e8039fc2501e18cfa3f56f14))
* **core:** 辞書で 1 語の「形容詞 + 名詞」(いい天気)も、2 つの文節にする ([#56](https://github.com/Ya-hari/KinaMoci-ime/issues/56)) ([277447f](https://github.com/Ya-hari/KinaMoci-ime/commit/277447fc9bceab0513e8632367609ac72e04d212))
* **tsf:** 日本語キーボードの半角/全角キーで、入力モードを切り替えられるようにする ([#49](https://github.com/Ya-hari/KinaMoci-ime/issues/49)) ([b5c72a1](https://github.com/Ya-hari/KinaMoci-ime/commit/b5c72a15a893b7fdad92bf973f65d5ccab820219))
* **windows:** 更新・解除が失敗しても、入力できなくならないようにする ([#34](https://github.com/Ya-hari/KinaMoci-ime/issues/34)) ([d581101](https://github.com/Ya-hari/KinaMoci-ime/commit/d581101cdda6aea7e36839120fb30fb6a0916056))
* セットアップの完了画面の文が切れないようにして、画像を KinaMoci のロゴにする ([#63](https://github.com/Ya-hari/KinaMoci-ime/issues/63)) ([3117028](https://github.com/Ya-hari/KinaMoci-ime/commit/3117028beffc2d75a66470e14befdd15e47cd2a8))
* ログオンの直後から変換できるようにする ([#52](https://github.com/Ya-hari/KinaMoci-ime/issues/52)) ([2b653fa](https://github.com/Ya-hari/KinaMoci-ime/commit/2b653fa12c23be68a7bf9b9c1f04a884f8cd9bdc))
* 同じ版を入れ直すとき、使用中のファイルがあっても失敗しないようにする ([#62](https://github.com/Ya-hari/KinaMoci-ime/issues/62)) ([4c1a697](https://github.com/Ya-hari/KinaMoci-ime/commit/4c1a69715160cd364f87fde4d0b117adda65eaee))

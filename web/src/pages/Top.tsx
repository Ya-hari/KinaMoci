import type { ReactNode } from 'react'
import { REPOSITORY_URL, type SiteData } from '../../shared/releases'
import { Catch } from '../components/Catch'
import { Desktop } from '../components/Desktop'
import { DownloadButton } from '../components/DownloadButton'
import { FeatureCard } from '../components/FeatureCard'
import { Footer } from '../components/Footer'
import { Header } from '../components/Header'
import { Notice } from '../components/Notice'
import { Player } from '../components/Player'
import { ReleaseCard } from '../components/ReleaseCard'
import { Reveal } from '../components/Reveal'
import { VoiceDemo } from '../components/VoiceDemo'
import { FEATURES } from '../demo/features'
import styles from './Top.module.css'

/** worker/index.ts が HTML に入れた、リリースの情報。まだないとき(公開してすぐなど)は null */
const data: SiteData | null = JSON.parse(document.getElementById('site-data')?.textContent || 'null')
const latest = data?.releases[0]

export function Top() {
  return (
    <>
      <Header top />
      <main>
        <Notice wrapper={styles.notice} />
        <Hero />
        <Screens />
        <Features />
        <Voice />
        <Privacy />
        <Install />
        <CodeSigning />
        <News />
        <Questions />
        <Typing />
      </main>
      <Footer />
    </>
  )
}

function Hero() {
  return (
    <section id="top" className={styles.hero}>
      <Catch />
      <Reveal className={styles.intro}>
        <p className={styles.lead}>
          打ち間違いを吸収し、日本語と英語を自動で見分ける日本語入力です。Windows と Linux(fcitx5・実験的)で使えます。
        </p>
        <div className={styles.actions}>
          <DownloadButton look="ink" note="Windows・Linux / 無料" release={latest}>
            ダウンロード
          </DownloadButton>
          <a href={REPOSITORY_URL} className={styles.source}>
            ソースを見る
          </a>
        </div>
      </Reveal>
      <p className={styles.facts}>
        {data && latest && (
          <>
            最新の版 {latest.version} ・ 累計 <strong>{data.downloads.toLocaleString('ja-JP')}</strong> ダウンロード ・{' '}
          </>
        )}
        オープンソース ・ 打った文字は送りません
      </p>
    </section>
  )
}

function Screens() {
  return (
    <section aria-label="打っている様子" className={styles.screens}>
      <Reveal>
        <Desktop />
      </Reveal>
      <Reveal>
        <Player src="/media/kinamoci-1.0.0.mp4" poster="/media/kinamoci-1.0.0-poster.jpg" label="紹介の動画" />
      </Reveal>
    </section>
  )
}

function Title({ children }: { children: ReactNode }) {
  return (
    <Reveal>
      <h2 className={styles.title}>{children}</h2>
    </Reveal>
  )
}

function Features() {
  return (
    <section id="features" className={styles.section}>
      <Title>できること</Title>
      <p className={styles.featuresLead}>手を止めて変換を直す回数を、できるだけ減らします。どれも設定でオフにできます。</p>
      <div className={styles.features}>
        {FEATURES.map((feature, i) => (
          <Reveal key={feature.title} order={i % 2}>
            <FeatureCard feature={feature} order={i} />
          </Reveal>
        ))}
      </div>
    </section>
  )
}

function Voice() {
  return (
    <section id="voice" className={styles.voice}>
      <div className={styles.voiceInner}>
        <Reveal className={styles.voiceText}>
          <h2>
            声も、文字も、
            <br />
            外に出ない。
          </h2>
          <p>
            話した言葉を、その場で文字に。話している間は下書きが出つづけ、話し終わると文の全体を直して確定します。認識も変換も
            PC の中で動きます。
          </p>
          <p className={styles.voiceNote}>
            実験的な機能で、はじめはオフです。設定画面の「音声入力」でオンにすると、認識のモデル(約 690
            MB)を一度だけダウンロードします。始めるのは Ctrl+Alt+H(変えられます)。
          </p>
        </Reveal>
        <Reveal order={1} className={styles.voiceDemo}>
          <VoiceDemo />
        </Reveal>
      </div>
    </section>
  )
}

const PROMISES = [
  { title: '変換は手元だけで', text: '変換はネットにつながりません。学習と辞書も、手元にだけ残ります。' },
  {
    title: '記録は、最初はオフ',
    text: '打ち間違いの記録は、オンにしても手元だけ。パスワードの欄では記録しません。',
  },
  {
    title: '中身はすべて公開',
    text: 'ソースは GitHub で誰でも読めます。配るファイルには、作られた場所の証明も付けています。',
  },
]

function Privacy() {
  return (
    <section id="privacy" className={styles.section}>
      <Title>
        <span>打った文字は、</span>
        <span>外に出ない。</span>
      </Title>
      <div className={styles.promises}>
        {PROMISES.map(({ title, text }, i) => (
          <Reveal key={title} order={i} className={styles.promise}>
            <h3>{title}</h3>
            <p>{text}</p>
          </Reveal>
        ))}
      </div>
      <a href="/privacy" className={styles.more}>
        プライバシーポリシーを読む
      </a>
    </section>
  )
}

const STEPS = [
  { title: 'setup.exe を開く', text: '管理者の確認で「はい」。' },
  { title: 'Win+Space で選ぶ', text: '「日本語 - KinaMoci」を選ぶだけ。サインアウトは不要です。' },
  { title: 'いつもどおり打つ', text: '合わない機能は、設定画面でオフにできます。' },
]

function Install() {
  return (
    <section id="install" className={styles.install}>
      <div className={styles.installInner}>
        <div className={styles.steps}>
          <Title>入れ方</Title>
          <ol>
            {STEPS.map(({ title, text }, i) => (
              <li key={title}>
                <Reveal order={i} className={styles.step}>
                  <span className={styles.stepNumber}>{i + 1}</span>
                  <div className={styles.stepText}>
                    <span className={styles.stepTitle}>{title}</span>
                    <span className={styles.stepNote}>{text}</span>
                  </div>
                </Reveal>
              </li>
            ))}
          </ol>
          <Reveal className={styles.linux}>
            <h3>Linux(fcitx5・実験的)</h3>
            <p>
              配布物(.tar.zst)を展開して、<code>./install.sh</code> を動かします。Debian 13・Ubuntu 24.04・Fedora・Arch
              などで使えます。くわしくは、<a href="/guide#linux">使い方の「Linux 版」</a>を見てください。
            </p>
            <a href="/download/linux" className={styles.linuxDownload}>
              Linux 版をダウンロード
            </a>
          </Reveal>
        </div>
        <Reveal order={1} className={styles.latest}>
          {latest && (
            <>
              <span className={styles.latestLabel}>最新の版</span>
              <span className={styles.latestVersion}>{latest.version}</span>
            </>
          )}
          <span>Windows 10・11(64 ビット)・Linux(fcitx5・実験的)</span>
          {data && (
            <span>
              累計ダウンロード <strong>{data.downloads.toLocaleString('ja-JP')}</strong> 回
            </span>
          )}
          <DownloadButton look="accent" release={latest}>
            setup.exe をダウンロード
          </DownloadButton>
          <p className={styles.caution}>
            まだ署名がなく(申請の準備中)、Windows が警告を出すことがあります。打てなくなったら、スタートメニューの「KinaMoci
            の復旧」から戻せます。
          </p>
        </Reveal>
      </div>
    </section>
  )
}

const OWNER_URL = 'https://github.com/Ya-hari'

/** SignPath Foundation の条件で、ダウンロードの近くに置く。中身は README.md の「コード署名の方針」と同じにする */
function CodeSigning() {
  return (
    <section id="code-signing" className={styles.signing}>
      <div className={styles.signingInner}>
        <h2 className={styles.signingTitle}>
          コード署名の方針 <span lang="en">(Code signing policy)</span>
        </h2>
        <p>
          <strong>今の状態: 申請の準備をしています。</strong>
          <a href="https://signpath.org">SignPath Foundation</a>
          に、オープンソース向けの無償のコード署名を申請する準備をしています。今、配っているファイルには、まだ署名がありません。承認されたら、次の方針で署名します。
        </p>
        <p lang="en" className={styles.signingCredit}>
          Free code signing provided by <a href="https://about.signpath.io">SignPath.io</a>, certificate by{' '}
          <a href="https://signpath.org">SignPath Foundation</a>
        </p>
        <ul className={styles.signingList}>
          <li>署名するもの: Windows 版のインストーラー(setup.exe)と、KinaMoci の実行ファイル・DLL</li>
          <li>
            署名するのは、このリポジトリのソースから、GitHub Actions
            でビルドしたものだけです。手元でビルドしたものや、ほかの人が作ったものには署名しません
          </li>
          <li>ほかのプロジェクトが作ったファイル(同梱するライブラリの DLL など)には、KinaMoci の署名を付けません</li>
          <li>
            秘密鍵: 署名に使う証明書は SignPath Foundation のもので、秘密鍵は SignPath が
            HSM(鍵を外に取り出せないようにする専用の装置)で保管します。KinaMoci のプロジェクトは、秘密鍵を持ちません
          </li>
          <li>署名の前に、毎回、承認する人が確かめます</li>
          <li>
            書く人とレビューする人(Committers and reviewers): <a href={OWNER_URL}>Ya-hari</a>
          </li>
          <li>
            署名を承認する人(Approvers): <a href={OWNER_URL}>Ya-hari</a>
          </li>
          <li>ほかの人からの変更(Pull Request)は、レビューしてから入れます</li>
          <li>メンバーは全員、GitHub と SignPath で二段階認証を使います</li>
          <li>
            プライバシー: <a href="/privacy">プライバシーポリシー</a>
            。変換は PC の中だけで動き、入力した内容も利用状況も送りません。0.6.0 からは、新しい版を確かめるために
            GitHub のリリース一覧を読みます(インストールのときと設定画面で止められます)
          </li>
        </ul>
        <p lang="en" className={styles.signingEnglish}>
          We are preparing to apply to SignPath Foundation for free code signing, and the files are not signed yet. Once accepted,
          only installers (setup.exe), executables and DLLs built by GitHub Actions from the source in{' '}
          <a href={REPOSITORY_URL}>this repository</a> will be signed, and every signing request is approved manually.
          Binaries from other projects are not signed with this certificate. The certificate is issued to SignPath
          Foundation, and its private key is kept on SignPath&apos;s hardware security module (HSM); this project never
          holds the key. All team members use multi-factor authentication for GitHub and SignPath. Committers, reviewers
          and approvers: <a href={OWNER_URL}>Ya-hari</a>; pull requests from others are reviewed before merging. Privacy
          policy: <a href="/privacy">/privacy</a>. KinaMoci never sends what you type or how you use it; starting with
          0.6.0, the settings app reads the GitHub release list to check for updates, which can be turned off in the
          installer and in the settings app.
        </p>
      </div>
    </section>
  )
}

function News() {
  return (
    <section id="news" className={styles.section}>
      <Title>更新情報</Title>
      <div className={styles.releases}>
        {data?.releases.map((release, i) => (
          <Reveal key={release.version}>
            <ReleaseCard release={release} latest={i === 0} />
          </Reveal>
        ))}
      </div>
      <a href={`${REPOSITORY_URL}/releases`} className={styles.more}>
        すべての更新を見る
      </a>
    </section>
  )
}

const QUESTIONS = [
  { question: 'お金はかかりますか?', answer: 'かかりません。無料で、ソースも公開しています。' },
  {
    question: '日本語が打てなくなったら?',
    answer: 'Windows では、Win+Space で Microsoft IME に戻すか、スタートメニューの「KinaMoci の復旧」を使ってください。',
  },
  {
    question: 'Linux でも使えますか?',
    answer: (
      <>
        fcitx5 で、実験的に使えます。入れ方は<a href="/guide#linux">使い方</a>にあります。
      </>
    ),
  },
  {
    question: '不具合はどこに伝えればいい?',
    answer: (
      <>
        <a href={`${REPOSITORY_URL}/issues`}>GitHub の Issue</a> にお願いします。
      </>
    ),
  },
]

function Questions() {
  return (
    <section id="faq" className={styles.section}>
      <Title>よくある質問</Title>
      <div className={styles.questions}>
        {QUESTIONS.map(({ question, answer }, i) => (
          <Reveal key={question} order={i % 2} className={styles.question}>
            <h3>{question}</h3>
            <p>{answer}</p>
          </Reveal>
        ))}
      </div>
    </section>
  )
}

/** 急ぎ打ちへの入口 */
function Typing() {
  return (
    <section aria-label="タイピング" className={styles.section}>
      <Reveal>
        <a href="/typing" className={styles.typing}>
          <span className={styles.typingText}>
            <strong>急ぎ打ち</strong>
            <span>正確さより、速さ。間違えても止まらずに打ち切ろう。</span>
          </span>
          <span className={styles.typingStart}>タイピングを始める</span>
        </a>
      </Reveal>
    </section>
  )
}

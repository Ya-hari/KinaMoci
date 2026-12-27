import { useEffect, useRef, useState } from 'react'
import { CONSENT_VERSION } from '../typing/record'
import { saveResult, type TypingResult } from '../typing/result'
import { send, SendError, type Failure } from '../typing/send'
import { showRobotCheck, type RobotCheck } from '../typing/turnstile'
import styles from './Consent.module.css'

const MESSAGES: Record<Failure, string> = {
  robot: 'ロボットでないことを確かめられませんでした。確認が済んでから、もう一度「送る」を押してください。',
  'too-many': '短い間に何度も送られています。しばらくしてから、もう一度送ってください。',
  nothing: 'お手本と大きく違うので、送れる記録がありません。',
  failed: '送れませんでした。確認が済んでから、もう一度「送る」を押してください。',
}

const LOAD_FAILED = 'ロボットでないかの確認を読み込めませんでした。ページを読み込み直してください。'

/** 送る前の確認。Turnstile はページを開いたときに出す。2 つのチェックが入り、Turnstile を通ったあとに「送る」を押したときにだけ送る */
export function Consent({ result }: { result: TypingResult }) {
  const [agreed, setAgreed] = useState(false)
  const [allowed, setAllowed] = useState(false)
  const [state, setState] = useState<'ready' | 'sending' | 'sent' | Failure>(result.sent ? 'sent' : 'ready')
  const [token, setToken] = useState<string | null>(null)
  const [loadFailed, setLoadFailed] = useState(false)
  const robot = useRef<HTMLDivElement>(null)
  const check = useRef<RobotCheck | null>(null)
  const sent = state === 'sent'
  const ready = agreed && allowed && token !== null && state !== 'sending'

  useEffect(() => {
    if (sent) return
    let removed = false
    showRobotCheck(robot.current!, setToken).then(
      (shown) => {
        if (removed) shown.remove()
        else check.current = shown
      },
      () => setLoadFailed(true),
    )
    return () => {
      removed = true
      check.current?.remove()
      check.current = null
    }
  }, [sent])

  const submit = async () => {
    if (token === null) return
    setState('sending')
    try {
      await send(result.sentences, token)
      // 読み込み直しても、同じ記録を 2 回送らないように
      saveResult({ ...result, sent: true })
      setState('sent')
    } catch (error) {
      setState(error instanceof SendError ? error.reason : 'failed')
      // 札は 1 回しか使えないので、次に送るときのために、確認をやり直す
      check.current?.reset()
    }
  }

  return (
    <section aria-labelledby="give" className={styles.consent}>
      <div className={styles.consentHeading}>
        <h2 id="give">送る前の確認</h2>
        <span>同意の文 版 {CONSENT_VERSION}</span>
      </div>
      <p>
        結果を送ると、KinaMoci の打ち間違いの直し方を良くするために使います。送るかどうかは、あなたが決めてください。送らなくても、結果はこのまま見られます。
      </p>
      <p className={styles.warning}>研究に使えるように、公開することがあります。公開したあとは、取り消せません。</p>
      <details className={styles.details}>
        <summary>送るものと、知っておいてほしいこと</summary>
        <div className={styles.detailsBody}>
          <div>
            <h3>送るもの</h3>
            <ul>
              <li>文ごとのキーの記録(どのキーを、いつ押して、いつ離したか)</li>
              <li>OS の種類</li>
              <li>参加ごとのランダムな番号</li>
            </ul>
            <p>
              キーの記録から、打った文字はわかります。打つのは、お手本の文だけです。名前、メールアドレス、アカウントは、受け取りません。
            </p>
          </div>
          <div>
            <h3>知っておいてほしいこと</h3>
            <ul>
              <li>研究に使えるように、公開することがあります。公開したあとは、取り消せません。</li>
              <li>公開するときのライセンスは、CC BY 4.0 です。</li>
              <li>公開する前なら、送ったときと同じブラウザからだけ、取り消せます。</li>
              <li>受け取ってから、最長 3 年で消します(公開した分は残ります)。</li>
              <li>
                送るときの IP アドレスは、ハッシュにして、送りすぎを防ぐために使い、1 日で消します。これとは別に、サイトのアクセスの記録に、IP
                アドレス、時刻、推定した場所などが最長 7 日残ります。
              </li>
            </ul>
          </div>
        </div>
      </details>
      <div className={styles.checks}>
        <label>
          <input type="checkbox" checked={agreed} onChange={(event) => setAgreed(event.target.checked)} />
          内容を読んで、送ることにした
        </label>
        <label>
          <input type="checkbox" checked={allowed} onChange={(event) => setAllowed(event.target.checked)} />
          18 歳以上です。または、保護者の了解をもらっています
        </label>
      </div>
      {sent ? (
        <p role="status" className={styles.message}>
          送りました。ありがとうございます。
        </p>
      ) : (
        <>
          <div className={styles.send}>
            <div ref={robot} className={styles.robot} />
            <button type="button" disabled={!ready} onClick={() => void submit()}>
              送る
            </button>
          </div>
          {loadFailed ? (
            <p role="alert" className={styles.message}>
              {LOAD_FAILED}
            </p>
          ) : (
            state !== 'sending' &&
            state !== 'ready' && (
              <p role="alert" className={styles.message}>
                {MESSAGES[state]}
              </p>
            )
          )}
        </>
      )}
      <p className={styles.small}>
        詳しくは、<a href="/privacy">プライバシーポリシー</a>を見てください。
      </p>
    </section>
  )
}

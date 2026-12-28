import { useEffect, useReducer } from 'react'
import { ActionButton } from '../components/Button'
import { Footer } from '../components/Footer'
import { Header } from '../components/Header'
import { Notice } from '../components/Notice'
import type { Step } from '../typing/align'
import { saveResult } from '../typing/result'
import { remainingKeys } from '../typing/romaji'
import { millisecondsLeft, mistakeCount, reduceRun, startRun } from '../typing/run'
import { SECONDS_PER_SENTENCE, SENTENCES } from '../typing/sentences'
import styles from './Typing.module.css'

const CODE_KEYS: Record<string, string> = { Comma: ',', Period: '.', Minus: '-' }

/** 打つのに使うキーなら、その文字。ほかのキーは null */
function typedKey(event: KeyboardEvent): string | null {
  // 日本語入力がオンのままだと、どのキーも「Process」になることがあるので、キーの場所から読む
  const key = event.key === 'Process' ? (CODE_KEYS[event.code] ?? event.code.replace(/^Key/, '')) : event.key
  return /^[a-z,.-]$/i.test(key) ? key.toLowerCase() : null
}

export function Typing() {
  const [run, dispatch] = useReducer(reduceRun, undefined, startRun)
  const running = run.startedAt !== null && !run.finished

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.repeat) return
      const key = typedKey(event)
      if (key === null) return
      event.preventDefault()
      dispatch({ type: 'key', key, now: performance.now() })
    }
    const onKeyUp = (event: KeyboardEvent) => {
      const key = typedKey(event)
      if (key !== null) dispatch({ type: 'release', key, now: performance.now() })
    }
    // 結果から「戻る」で来たときに、打ち終わった画面のままにしない
    const onPageShow = (event: PageTransitionEvent) => {
      if (event.persisted) dispatch({ type: 'restart' })
    }
    window.addEventListener('keydown', onKeyDown)
    window.addEventListener('keyup', onKeyUp)
    window.addEventListener('pageshow', onPageShow)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('keyup', onKeyUp)
      window.removeEventListener('pageshow', onPageShow)
    }
  }, [])

  useEffect(() => {
    if (!running) return
    const timer = setInterval(() => dispatch({ type: 'tick', now: performance.now() }), 50)
    return () => clearInterval(timer)
  }, [running])

  useEffect(() => {
    if (!run.finished) return
    saveResult(run.total)
    location.assign('/typing/result')
  }, [run.finished, run.total])

  const sentence = SENTENCES[run.index]!
  const left = millisecondsLeft(run)
  const seconds = Math.ceil(left / 1000)

  return (
    <>
      <Header current="typing" />
      <main className={styles.main}>
        <Notice />
        <div className={styles.heading}>
          <div className={styles.title}>
            <h1>急ぎ打ち</h1>
            <p>正確さより、速さ。間違えても止まらずに打ち切ろう。</p>
          </div>
          <div className={styles.stats}>
            <span className={styles.stat}>
              <span>文</span>
              <strong>
                {run.index + 1}
                <span className={styles.of}> / {SENTENCES.length}</span>
              </strong>
            </span>
            <span className={styles.stat}>
              <span>間違えたキー</span>
              <strong className={styles.mistakes}>{mistakeCount(run)}</strong>
            </span>
          </div>
        </div>

        <div className={styles.panel}>
          <div className={styles.timer}>
            <div
              role="progressbar"
              aria-label="この文の残り時間"
              aria-valuemin={0}
              aria-valuemax={SECONDS_PER_SENTENCE}
              aria-valuenow={seconds}
              className={styles.track}
            >
              <div className={styles.bar} style={{ transform: `scaleX(${left / SECONDS_PER_SENTENCE / 1000})` }} />
            </div>
            <span className={styles.seconds}>あと {seconds} 秒</span>
          </div>
          <p className={styles.sentence}>{sentence.text}</p>
          <p className={styles.reading}>{sentence.reading}</p>
        </div>

        <div className={styles.typed}>
          <span className={styles.label}>打ったキー</span>
          <div className={styles.keys}>
            {run.alignment.steps.map((step, i) => (
              <TypedKeys key={i} step={step} />
            ))}
            {remainingKeys(run.graph, run.alignment.node).map((key, i) => (
              <span key={`rest-${i}`} className={`${styles.key} ${i === 0 ? styles.next : styles.later}`}>
                {key}
              </span>
            ))}
          </div>
          <div className={styles.legend}>
            <span>
              <span className={`${styles.swatch} ${styles.swatchWrong}`} />
              間違えたキー(そのまま進んで大丈夫)
            </span>
            <span>
              <span className={`${styles.swatch} ${styles.swatchNext}`} />
              次のキー
            </span>
          </div>
        </div>

        <div className={styles.bottom}>
          <ActionButton look="outline" className={styles.quit} onClick={() => location.assign('/')}>
            やめる
          </ActionButton>
          <span className={styles.promise}>打った記録は、送ると決めるまでこのブラウザの外に出ません。</span>
        </div>
      </main>
      <Footer />
    </>
  )
}

function TypedKeys({ step }: { step: Step }) {
  const wrong = `${styles.key} ${styles.wrong}`
  switch (step.type) {
    case 'hit':
      return <span className={styles.key}>{step.typed}</span>
    case 'missed':
      return <span className={wrong}>{step.expected}</span>
    case 'swap':
      return (
        <>
          <span className={wrong}>{step.typed}</span>
          <span className={wrong}>{step.expected}</span>
        </>
      )
    default:
      return <span className={wrong}>{step.typed}</span>
  }
}

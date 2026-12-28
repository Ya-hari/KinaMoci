import { useState } from 'react'
import { ActionButton, LinkButton } from '../components/Button'
import { Footer } from '../components/Footer'
import { Header } from '../components/Header'
import { Consent } from '../components/Consent'
import { Reveal } from '../components/Reveal'
import { saveMapImage, type KeyLook } from '../typing/image'
import {
  countByKey,
  describeHabit,
  describeMap,
  formatDuration,
  KEYBOARD_ROWS,
  levelOf,
  loadResult,
  type TypingResult as Result,
} from '../typing/result'
import styles from './TypingResult.module.css'

/** 地図の色。少ない(0)から多い(4)へ */
const LEVELS: KeyLook[] = [
  { background: 'var(--surface)', color: 'var(--ink)' },
  { background: '#F2D4CF', color: '#2B2420' },
  { background: '#D98A80', color: '#2B2420' },
  { background: 'var(--accent-soft)', color: '#FFF8E8' },
  { background: 'var(--accent-deep)', color: '#FFF8E8' },
]

export function TypingResult() {
  const [result] = useState(loadResult)
  if (!result) {
    // 打たずに直接開いたときは、見せる結果がない
    location.replace('/typing')
    return null
  }
  const counts = countByKey(result.mistakes)
  const max = Math.max(0, ...counts.values())
  const lookOf = (key: string) => LEVELS[levelOf(counts.get(key) ?? 0, max)]!

  return (
    <>
      <Header current="typing" />
      <main className={styles.main}>
        <Reveal className={styles.title}>
          <p className={styles.done}>10 文、打ち切りました</p>
          <h1>あなたの打ち間違いの地図</h1>
          <p className={styles.note}>色が濃いキーほど、よく間違えています。</p>
        </Reveal>

        <div className={styles.summary}>
          <Reveal order={1} className={styles.mapColumn}>
            <KeyMap description={describeMap(counts)} lookOf={lookOf} />
          </Reveal>
          <Reveal order={2} className={styles.numbers}>
            <Numbers result={result} />
          </Reveal>
        </div>

        <Reveal>
          <Consent result={result} />
        </Reveal>

        <div className={styles.actions}>
          <LinkButton look="primary" href="/typing" className={styles.again}>
            もう一度
          </LinkButton>
          <ActionButton look="outline" onClick={() => void saveMapImage(lookOf)}>
            地図を画像で保存
          </ActionButton>
          <a href="/" className={styles.top}>
            トップへ
          </a>
        </div>
        <p className={styles.small}>
          送った記録の取り消しは、<a href="/typing/withdraw">こちら</a>から。
        </p>
      </main>
      <Footer />
    </>
  )
}

function KeyMap({ description, lookOf }: { description: string; lookOf: (key: string) => KeyLook }) {
  return (
    <div className={styles.map}>
      <div role="img" aria-label={description} className={styles.keyboard}>
        {KEYBOARD_ROWS.map((keys, row) => (
          <div key={keys} className={styles.row} style={{ paddingLeft: `calc(${row} * var(--indent))` }}>
            {Array.from(keys).map((key) => (
              <span key={key} className={styles.key} style={lookOf(key)}>
                {key}
              </span>
            ))}
          </div>
        ))}
      </div>
      <div className={styles.scale}>
        少ない
        {LEVELS.map(({ background }) => (
          <span key={background} style={{ background }} />
        ))}
        多い
      </div>
    </div>
  )
}

function Numbers({ result }: { result: Result }) {
  const habit = describeHabit(result.mistakes)
  const perMinute = result.milliseconds > 0 ? Math.round((result.kana / result.milliseconds) * 60_000) : 0
  return (
    <>
      <div className={styles.habit}>
        <span className={styles.label}>いちばんのくせ</span>
        <span className={styles.habitText}>
          {habit ? (
            <>
              {habit[0]}
              <br />
              {habit[1]}
            </>
          ) : (
            '打ち間違いなし'
          )}
        </span>
      </div>
      <div className={styles.totals}>
        <span className={styles.label}>この 10 文で</span>
        <span>
          打ち間違い <strong>{result.mistakes.length}</strong> 回
          <br />
          かかった時間 <strong>{formatDuration(result.milliseconds)}</strong>
          <br />1 分あたり <strong>{perMinute}</strong> かな
        </span>
      </div>
    </>
  )
}

import { useRef } from 'react'
import { HERO_CANDIDATES, HERO_FRAMES, HERO_STILL } from '../demo/hero'
import { useFrames, useReduced, useVisible } from '../lib/playing'
import { CandidateWindow } from './CandidateWindow'
import { Caret } from './Caret'
import styles from './Catch.module.css'

/** トップの見出し。2 行目を、打つところから見せる。読み上げには、できあがった 1 文だけを渡す */
export function Catch() {
  const ref = useRef<HTMLHeadingElement>(null)
  const reduced = useReduced()
  const playing = useFrames(HERO_FRAMES, useVisible(ref) && !reduced)
  const { fixed, picked, composing } = reduced ? HERO_STILL : playing

  return (
    <h1 ref={ref} aria-label="急いで打っても、ちゃんとした文になる。" className={styles.catch}>
      <span aria-hidden="true">急いで打っても、</span>
      <span aria-hidden="true" className={styles.typed}>
        {fixed}
        {picked !== null && (
          <span className={styles.picked}>
            <span>{HERO_CANDIDATES[picked]}</span>
            <CandidateWindow items={HERO_CANDIDATES} selected={picked} className={styles.window} />
          </span>
        )}
        <span className={styles.composing}>{composing}</span>
        <Caret className={styles.caret} />
      </span>
    </h1>
  )
}

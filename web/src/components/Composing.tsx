import type { Composing as Text } from '../demo/step'
import { CandidateWindow } from './CandidateWindow'
import styles from './Composing.module.css'

/** まだ確定していない文字。候補の窓は、選んでいる文節の下に出す */
export function Composing({ composing: { text, window } }: { composing: Text }) {
  if (!window) return <span className={`${styles.composing} ${styles.typing}`}>{text}</span>
  const characters = [...text]
  const end = window.start + window.length
  const converting = window.total !== null
  return (
    <span className={`${styles.composing} ${converting ? styles.converting : styles.typing}`}>
      {characters.slice(0, window.start).join('')}
      <span className={styles.clause}>
        {characters.slice(window.start, end).join('')}
        {/* 出ている間は、打つたびに出直さない */}
        <CandidateWindow key={converting ? window.start : 'predictions'} candidates={window} className={styles.window} />
      </span>
      {characters.slice(end).join('')}
    </span>
  )
}

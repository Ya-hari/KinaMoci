import { motion } from 'motion/react'
import { useRef } from 'react'
import type { Candidates } from '../demo/step'
import { useKeepInside } from '../lib/keepInside'
import { useReduced } from '../lib/playing'
import { popup } from '../motion.config'
import styles from './CandidateWindow.module.css'

/** IME の候補の窓。見せるだけで、押しても何も起きない */
export function CandidateWindow({ candidates, className = '' }: { candidates: Candidates; className?: string | undefined }) {
  const { items, selected, total } = candidates
  const ref = useRef<HTMLSpanElement>(null)
  const reduced = useReduced()
  useKeepInside(ref)
  return (
    <motion.span
      ref={ref}
      className={`${styles.window} ${className}`}
      initial={reduced ? false : popup.from}
      animate={popup.to}
      transition={popup.transition}
    >
      {items.map((text, i) => (
        <span key={text} className={`${styles.row} ${i === selected ? styles.selected : ''}`}>
          {/* 予測には番号を付けず、選ぶキーを出す */}
          {total !== null && <span className={styles.number}>{i + 1}</span>}
          <span>{text}</span>
          {total === null && i === 0 && <span className={styles.hint}>Tab</span>}
        </span>
      ))}
      {total !== null && total > items.length && (
        <span className={styles.total}>
          候補 {(selected ?? 0) + 1}/{total}
        </span>
      )}
    </motion.span>
  )
}

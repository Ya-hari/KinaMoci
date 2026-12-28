import { motion } from 'motion/react'
import { useRef } from 'react'
import { useKeepInside } from '../lib/keepInside'
import { useReduced } from '../lib/playing'
import { popup } from '../motion.config'
import styles from './CandidateWindow.module.css'

interface CandidateWindowProps {
  items: readonly string[]
  /** 選んでいる行(0 から)。まだ選んでいなければ null */
  selected: number | null
  /** 1 行目の右に出す、キーの名前 */
  hint?: string | undefined
  className?: string | undefined
}

/** IME の候補の窓。見せるだけで、押しても何も起きない */
export function CandidateWindow({ items, selected, hint, className = '' }: CandidateWindowProps) {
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
          <span className={styles.number}>{i + 1}</span>
          <span>{text}</span>
          {hint && i === 0 && <span className={styles.hint}>{hint}</span>}
        </span>
      ))}
    </motion.span>
  )
}

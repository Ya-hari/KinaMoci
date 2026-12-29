import { useMemo, useRef } from 'react'
import { featureFrames, type Feature } from '../demo/features'
import { useFrames, useReduced, useVisible } from '../lib/playing'
import { Composing } from './Composing'
import styles from './FeatureCard.module.css'

/** 「できること」の 1 枚。order の分だけ、打ち始めをずらす */
export function FeatureCard({ feature, order }: { feature: Feature; order: number }) {
  const { title, text, example } = feature
  const ref = useRef<HTMLDivElement>(null)
  const reduced = useReduced()
  const frames = useMemo(() => featureFrames(example), [example])
  const playing = useFrames(frames, useVisible(ref) && !reduced, order * 4)
  const { typed, composing } = reduced ? frames.at(-1)! : playing
  // 窓が出る前も枠の大きさが変わらないように、いちばん大きい窓の行の数で、場所を取っておく
  const rows = Math.max(...frames.map(({ composing }) => {
    const window = composing?.window
    return window ? window.items.length + (window.total === null ? 0 : 1) : 0
  }))

  return (
    <div ref={ref} data-frame className={styles.card}>
      <div className={styles.text}>
        <h3>{title}</h3>
        <p>{text}</p>
      </div>
      <div aria-hidden="true" className={styles.example} style={{ paddingBottom: rows > 0 ? rows * 29 + 14 : 0 }}>
        <span className={styles.typed}>{typed}</span>
        <span className={styles.result}>{composing && <Composing composing={composing} />}</span>
      </div>
    </div>
  )
}

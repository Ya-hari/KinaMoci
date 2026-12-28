import { useMemo, useRef } from 'react'
import { featureFrames, type Feature } from '../demo/features'
import { useFrames, useReduced, useVisible } from '../lib/playing'
import { CandidateWindow } from './CandidateWindow'
import styles from './FeatureCard.module.css'

/** 「できること」の 1 枚。order の分だけ、打ち始めをずらす */
export function FeatureCard({ feature, order }: { feature: Feature; order: number }) {
  const { title, text, romaji, candidates } = feature
  const ref = useRef<HTMLDivElement>(null)
  const reduced = useReduced()
  const frames = useMemo(() => featureFrames(romaji), [romaji])
  const playing = useFrames(frames, useVisible(ref) && !reduced, order * 4)
  const { typed, picked } = reduced ? { typed: romaji, picked: 0 } : playing

  return (
    <div ref={ref} className={styles.card}>
      <div className={styles.text}>
        <h3>{title}</h3>
        <p>{text}</p>
      </div>
      <div aria-hidden="true" className={styles.example}>
        <span className={styles.typed}>{typed}</span>
        <div className={styles.space}>
          {/* 窓が出る前も枠の大きさが変わらないように、見えない窓で場所を取っておく */}
          <CandidateWindow items={candidates} selected={null} className={styles.placeholder} />
          {picked !== null && <CandidateWindow items={candidates} selected={picked} className={styles.window} />}
        </div>
      </div>
    </div>
  )
}

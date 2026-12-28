import { useRef } from 'react'
import { VOICE_FRAMES, VOICE_STILL } from '../demo/voice'
import { useFrames, useReduced, useVisible } from '../lib/playing'
import { Caret } from './Caret'
import styles from './VoiceDemo.module.css'

const MIN_HEIGHT = 4
const MAX_HEIGHT = 60

/** 話している間だけ波が立ち、下書きが伸びて、最後に文が確定する。マイクは使わない */
export function VoiceDemo() {
  const ref = useRef<HTMLDivElement>(null)
  const reduced = useReduced()
  const playing = useFrames(VOICE_FRAMES, useVisible(ref) && !reduced)
  const { levels, draft, fixed } = reduced ? VOICE_STILL : playing

  return (
    <div ref={ref} aria-hidden="true" className={styles.voice}>
      <div className={styles.wave}>
        {levels.map((level, i) => (
          <span
            key={i}
            style={{ height: MIN_HEIGHT + (MAX_HEIGHT - MIN_HEIGHT) * level, opacity: level > 0 ? 1 : 0.55 }}
          />
        ))}
      </div>
      <div className={styles.text}>
        {fixed}
        <span className={styles.draft}>{draft}</span>
        <Caret />
      </div>
    </div>
  )
}

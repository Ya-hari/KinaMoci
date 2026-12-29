import { RECORDED } from './recorded'
import { isLetter, type Composing, type Step } from './step'

/** 見出しの 2 行目の 1 コマ */
export interface HeroFrame {
  milliseconds: number
  /** 確定した文字 */
  fixed: string
  composing: Composing | null
}

const STEPS: readonly Step[] = RECORDED.hero

function milliseconds(step: Step, i: number): number {
  const next = STEPS[i + 1]
  if (!next) return 3600
  if (!isLetter(step)) return 1000
  return isLetter(next) ? 70 + (i % 3) * 30 : 700
}

/** 打つ → Space で候補を選ぶ → 続きを打つ → 確定 */
export const HERO_FRAMES: readonly HeroFrame[] = [
  { milliseconds: 700, fixed: '', composing: null },
  ...STEPS.map((step, i) => ({ milliseconds: milliseconds(step, i), fixed: step.committed, composing: step.composing })),
]

/** 「動きを減らす」設定のときに、止めて見せるコマ(候補を選んだところ) */
export const HERO_STILL = HERO_FRAMES.findLast(({ composing }) => composing?.window)!

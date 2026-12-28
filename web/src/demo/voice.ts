/** 音声入力の 1 コマ */
export interface VoiceFrame {
  milliseconds: number
  /** 棒の高さ(0〜1)。右が新しい音 */
  levels: number[]
  draft: string
  fixed: string
}

const TEXT = '明日の打ち合わせは、十時からにしましょう'
const BARS = 48
/** 4 回に区切って話す。数はコマの番号 */
const PHRASES = [
  { from: 12, to: 26, draft: 'あした' },
  { from: 30, to: 58, draft: '明日の打ち合わせ' },
  { from: 64, to: 88, draft: '明日の打ち合わせは十時から' },
  { from: 92, to: 116, draft: '明日の打ち合わせは十時からにしましょう' },
]
/** 話し始めてから、下書きが出るまで */
const DRAFT_DELAY = 6
const FIXED_AT = 126
const LENGTH = 175

/** その時の声の大きさ。話していない間は 0 */
function level(time: number): number {
  const i = PHRASES.findIndex(({ from, to }) => time >= from && time <= to)
  if (i === -1) return 0
  const { from, to } = PHRASES[i]!
  const envelope = Math.sin((Math.PI * (time - from)) / (to - from)) ** 0.35 || 0
  const syllable = 0.55 + 0.45 * Math.abs(Math.sin(time * 1.7 + i) * Math.sin(time * 0.63 + 2 * i))
  const grain = 0.85 + 0.15 * Math.sin(time * 5.3 + i * 3)
  return Math.min(1, envelope * syllable * grain)
}

export const VOICE_FRAMES: readonly VoiceFrame[] = Array.from({ length: LENGTH }, (_, time) => ({
  milliseconds: 60,
  levels: Array.from({ length: BARS }, (_, bar) => level(time - (BARS - 1 - bar))),
  draft: time >= FIXED_AT ? '' : (PHRASES.findLast(({ from }) => time >= from + DRAFT_DELAY)?.draft ?? ''),
  fixed: time >= FIXED_AT ? TEXT : '',
}))

/** 「動きを減らす」設定のときに、止めて見せるコマ(話している途中) */
export const VOICE_STILL = VOICE_FRAMES[104]!

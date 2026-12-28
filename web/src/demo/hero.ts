import { toKana } from './romaji'

/** 見出しの 2 行目の 1 コマ */
export interface HeroFrame {
  milliseconds: number
  /** 確定した文字 */
  fixed: string
  /** 選んでいる候補の番号。候補の窓を出していなければ null */
  picked: number | null
  /** まだ確定していない文字(候補を選んでいる間は、その続き) */
  composing: string
}

export const HERO_CANDIDATES = ['ちゃんとした文', 'ちゃんとしたぶん', 'チャンとした文'] as const
const ROMAJI = 'chantoshitabunnninaru'

const typing = (composing: string, milliseconds: number): HeroFrame => ({ milliseconds, fixed: '', picked: null, composing })
const picking = (picked: number, milliseconds: number): HeroFrame => ({ milliseconds, fixed: '', picked, composing: 'になる' })
const fixed = (text: string, milliseconds: number): HeroFrame => ({ milliseconds, fixed: text, picked: null, composing: '' })

/** 打つ → ライブ変換 → Space で候補を選ぶ → 確定 */
export const HERO_FRAMES: readonly HeroFrame[] = [
  typing('', 700),
  ...Array.from(ROMAJI, (_, i) => typing(toKana(ROMAJI.slice(0, i + 1)), 70 + ((i + 1) % 3) * 30)),
  typing('ちゃんとしたぶんになる', 500),
  typing('ちゃんとした文になる', 700),
  picking(0, 650),
  picking(1, 650),
  picking(2, 650),
  picking(0, 900),
  fixed('ちゃんとした文になる', 160),
  fixed('ちゃんとした文になる。', 3600),
]

/** 「動きを減らす」設定のときに、止めて見せるコマ */
export const HERO_STILL = HERO_FRAMES.find(({ picked }) => picked === 0)!

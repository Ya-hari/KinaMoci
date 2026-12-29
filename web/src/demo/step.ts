/** 候補の窓 */
export interface Candidates {
  /** 選んでいる文節(予測なら、置き換えるところ)の始まりと長さ */
  readonly start: number
  readonly length: number
  readonly items: readonly string[]
  /** 選んでいる行(0 から)。まだ選んでいなければ null */
  readonly selected: number | null
  /** 候補の全部の数。予測なら null */
  readonly total: number | null
}

/** まだ確定していない文字 */
export interface Composing {
  readonly text: string
  readonly window?: Candidates
}

/** 1 キーを打ったあとの、本物の KinaMoci の答え(demo/record.py が recorded.ts に書く) */
export interface Step {
  /** 文字か、<space> のようなキーの名前。<correct> は、少し遅れて出る補正 */
  readonly key: string
  /** ここまでに確定した文字 */
  readonly committed: string
  readonly composing: Composing | null
}

export const isLetter = (step: Step): boolean => step.key.length === 1

import { RECORDED } from './recorded'
import { isLetter, type Composing, type Step } from './step'

/** 「できること」の例の 1 コマ */
export interface FeatureFrame {
  milliseconds: number
  /** 打ったローマ字 */
  typed: string
  composing: Composing | null
}

export interface Feature {
  title: string
  text: string
  /** 例の記録の名前 */
  example: keyof typeof RECORDED
}

export const FEATURES: readonly Feature[] = [
  {
    title: 'ライブ変換',
    text: 'Space を押さなくても、打ちながら変換。止まらずに書き続けられます。',
    example: 'live',
  },
  {
    title: '英単語は、英字のまま',
    text: '切り替えのキーを押さずに、日本語と英語をまぜて、そのまま続けて打てます。',
    example: 'english',
  },
  {
    title: '打ち間違えても、そのまま変換',
    text: '押し間違いや抜けを、前後の言葉から直します。違ったら Esc で、打ったとおりに戻せます。',
    example: 'typo',
  },
  {
    title: 'zenz の補正',
    text: '変換のすぐあとに、小さな言語モデルが前後の文から直しを出します。元の変換は候補に残ります。',
    example: 'zenz',
  },
  {
    title: '予測変換',
    text: '打ちはじめから、続きの言葉を出します。Tab で選んで、そのまま確定できます。',
    example: 'prediction',
  },
  {
    title: '選ぶたびに、覚えていく',
    text: '選んだ言葉を覚えます。Ctrl+F7 で、名前や専門の言葉も登録できます。',
    example: 'dictionary',
  },
]

/** 1 文字ずつ打つ → 候補の窓で選ぶ */
export function featureFrames(example: Feature['example']): FeatureFrame[] {
  const steps: readonly Step[] = RECORDED[example]
  let typed = ''
  return [
    { milliseconds: 270, typed, composing: null },
    ...steps.map((step, i) => {
      const next = steps[i + 1]
      if (isLetter(step)) typed += step.key
      const milliseconds = !next ? 2400 : isLetter(step) && isLetter(next) ? 90 : 1000
      return { milliseconds, typed, composing: step.composing }
    }),
  ]
}

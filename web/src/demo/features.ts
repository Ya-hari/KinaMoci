/** 「できること」の例の 1 コマ */
export interface FeatureFrame {
  milliseconds: number
  /** 打ったローマ字 */
  typed: string
  /** 選んでいる候補の番号。候補の窓を出していなければ null */
  picked: number | null
}

export interface Feature {
  title: string
  text: string
  romaji: string
  candidates: readonly [string, string, string]
}

export const FEATURES: readonly Feature[] = [
  {
    title: 'ライブ変換',
    text: 'Space を押さなくても、打ちながら変換。止まらずに書き続けられます。',
    romaji: 'kyouhaiitenki',
    candidates: ['今日はいい天気', '今日は良い天気', 'きょうはいいてんき'],
  },
  {
    title: '英単語は、英字のまま',
    text: '切り替えのキーを押さずに、日本語と英語をまぜて、そのまま続けて打てます。',
    romaji: 'kinou pushshita commit',
    candidates: ['昨日pushしたcommit', '昨日プッシュしたcommit', 'きのうpushしたcommit'],
  },
  {
    title: '打ち間違えても、そのまま変換',
    text: '押し間違いや抜けを、前後の言葉から直します。違ったら Esc で、打ったとおりに戻せます。',
    romaji: 'kyouha amgea furusou',
    candidates: ['今日は雨が降りそう', '今日はamgeaふるそう', '今日は飴が降りそう'],
  },
  {
    title: 'zenz の補正',
    text: '変換のすぐあとに、小さな言語モデルが前後の文から直しを出します。元の変換は候補に残ります。',
    romaji: 'kishagakishashita',
    candidates: ['記者が帰社した', '汽車が帰社した', '貴社が帰社した'],
  },
  {
    title: '予測変換',
    text: '打ちはじめから、続きの言葉を出します。Tab で選んで、そのまま確定できます。',
    romaji: 'daijo',
    candidates: ['大丈夫です。', '大丈夫', '大丈夫でしょうか'],
  },
  {
    title: '選ぶたびに、覚えていく',
    text: '選んだ言葉を覚えます。Ctrl+F7 で、名前や専門の言葉も登録できます。',
    romaji: 'kinamoti',
    candidates: ['KinaMoci', 'きなもち', 'キナモチ'],
  },
]

/** 1 文字ずつ打つ → 候補の窓 → 2 位に移って戻る */
export function featureFrames(romaji: string): FeatureFrame[] {
  const typing = Array.from({ length: romaji.length + 1 }, (_, length) => ({
    milliseconds: 90,
    typed: romaji.slice(0, length),
    picked: null,
  }))
  const pick = (picked: number | null, milliseconds: number) => ({ milliseconds, typed: romaji, picked })
  return [...typing, pick(null, 270), pick(0, 1620), pick(1, 720), pick(0, 1260)]
}

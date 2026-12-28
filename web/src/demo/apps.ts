import { toKana } from './romaji'

/** デスクトップの窓の 1 コマ */
export interface AppFrame {
  milliseconds: number
  /** 確定した行 */
  lines: string[]
  /** 打っている行 */
  line: number
  /** まだ確定していない文字 */
  composing: string
  /** 予測の候補と、選んでいる番号(選んでいなければ null) */
  predictions: readonly string[]
  predicted: number | null
  /** 変換の候補と、選んでいる番号 */
  candidates: readonly string[]
  candidate: number
  /** 全部を選んだところ */
  selected: boolean
}

export interface AppScript {
  name: string
  title: string
  frames: readonly AppFrame[]
  /** 「動きを減らす」設定のときに、止めて見せるコマ */
  still: AppFrame
}

/** 台本を書くための道具。ローマ字 → かな → 予測の候補・変換 → 確定 */
class Writer {
  readonly frames: AppFrame[] = []
  private lines: string[]
  private line = 0
  private still = 0
  private readonly initial: readonly string[]

  constructor(initial: readonly string[]) {
    this.initial = initial
    this.lines = [...initial]
  }

  show(composing: string, milliseconds: number, extra: Partial<AppFrame> = {}): void {
    this.frames.push({
      milliseconds,
      lines: [...this.lines],
      line: this.line,
      composing,
      predictions: [],
      predicted: null,
      candidates: [],
      candidate: 0,
      selected: false,
      ...extra,
    })
  }

  wait(milliseconds: number, extra?: Partial<AppFrame>): void {
    this.show('', milliseconds, extra)
  }

  moveTo(line: number, milliseconds: number): void {
    this.line = line
    this.wait(milliseconds)
  }

  /** ローマ字を打つ。prefix は、その前から打ってある、確定していない文字 */
  type(romaji: string, predictions: readonly string[] = [], prefix = ''): void {
    for (let length = 1; length <= romaji.length; length++) {
      const kana = toKana(romaji.slice(0, length))
      const ready = kana.length >= 2 && !/[a-z]/.test(kana)
      this.show(prefix + kana, 70 + (length % 3) * 30, { predictions: ready ? predictions : [] })
    }
  }

  /** 英字のまま打つ(まだ確定しない) */
  typeLatin(text: string, milliseconds: number): void {
    for (let length = 1; length <= text.length; length++) this.show(text.slice(0, length), milliseconds)
  }

  /** 日本語入力を通さずに打つ(コードなど) */
  typeRaw(text: string, milliseconds: number): void {
    for (const character of text) {
      this.lines[this.line] += character
      this.wait(milliseconds)
    }
  }

  commit(text: string): void {
    this.lines[this.line] += text
    this.wait(160)
  }

  convert(romaji: string, text: string, predictions: readonly string[] = []): void {
    this.type(romaji, predictions)
    const kana = toKana(romaji)
    this.show(kana, predictions.length > 0 ? 480 : 240, { predictions })
    if (text !== kana) this.show(text, 420)
    this.commit(text)
  }

  /** 予測の 1 位を選ぶ */
  predict(romaji: string, predictions: readonly string[], prefix = ''): void {
    this.type(romaji, predictions, prefix)
    const kana = prefix + toKana(romaji)
    this.show(kana, 480, { predictions })
    this.show(kana, 650, { predictions, predicted: 0 })
    this.commit(predictions[0]!)
  }

  /** Space で 1 位、2 位と移って、2 位を選ぶ */
  chooseSecond(candidates: readonly string[]): void {
    this.show(candidates[0]!, 650, { candidates, candidate: 0 })
    this.show(candidates[1]!, 800, { candidates, candidate: 1 })
    this.commit(candidates[1]!)
  }

  /** 次のコマを、止めて見せるコマにする */
  markStill(): void {
    this.still = this.frames.length
  }

  /** はじめの画面に戻す */
  reset(line: number, milliseconds: number): void {
    this.lines = [...this.initial]
    this.moveTo(line, milliseconds)
  }

  finish(name: string, title: string): AppScript {
    return { name, title, frames: this.frames, still: this.frames[this.still]! }
  }
}

function memo(): AppScript {
  const w = new Writer(['', '', ''])
  w.wait(600)
  w.convert('yamadasann', '山田さん', ['山田さん', '山田様', '山田'])
  w.moveTo(1, 350)
  w.convert('asitano', '明日の', ['明日の', '明日の朝', '明日の午後'])
  w.convert('utiawase,', '打ち合わせ、', ['打ち合わせ', '打ち合わせの'])
  w.convert('10zikarade', '10 時からで', ['10 時から', '10 時からで'])
  w.predict('daijo', ['大丈夫です。', '大丈夫', '大丈夫でしょうか'])
  w.moveTo(2, 350)
  w.convert('siryouha', '資料は', ['資料', '資料は', '資料を'])
  w.type('atodeokuri', ['あとで送ります', '後ほどお送りします'])
  w.show('あとでおくり', 260)
  w.markStill()
  w.chooseSecond(['あとで送り', '後で送り', 'あとで贈り'])
  w.convert('masu.', 'ます。')
  w.wait(1500)
  w.wait(1000, { selected: true })
  w.reset(0, 800)
  return w.finish('メモ帳', '無題 - メモ帳')
}

/** 英単語は英字のまま、続けて日本語 */
function browser(): AppScript {
  const w = new Writer([''])
  w.wait(700)
  w.typeLatin('kinamoci', 95)
  w.markStill()
  w.predict('notukaikata', ['KinaMociの使い方', 'KinaMociのダウンロード', 'KinaMociの辞書'], 'KinaMoci')
  w.wait(2200)
  w.wait(900, { selected: true })
  w.reset(0, 700)
  return w.finish('ブラウザ', '検索 - ブラウザ')
}

/** コードは英字のまま、コメントだけ日本語 */
function code(): AppScript {
  const w = new Writer(['fn main() {', '    let text = convert(&input);', '', '', '}'])
  w.moveTo(2, 700)
  w.typeRaw('    // ', 60)
  w.type('hennkannnokekkaworogunidasu')
  w.show('へんかんのけっかをろぐにだす', 450)
  w.markStill()
  w.show('変換の結果をログに出す', 700)
  w.commit('変換の結果をログに出す')
  w.moveTo(3, 300)
  w.typeRaw('    println!("{}", text);', 40)
  w.wait(2400)
  w.reset(2, 700)
  return w.finish('コードエディタ', 'main.rs - コードエディタ')
}

export const APPS = { memo: memo(), browser: browser(), code: code() }
export type AppName = keyof typeof APPS

/** メニューバーに出す、入力モードの印。かなを打っている間は「あ」、英字のときは「A」 */
export function inputMode(app: AppName | null, frame: AppFrame): 'あ' | 'A' {
  if (app === null) return 'あ'
  if (frame.composing) return /[^\x20-\x7e]/.test(frame.composing) ? 'あ' : 'A'
  return app === 'code' ? 'A' : 'あ'
}

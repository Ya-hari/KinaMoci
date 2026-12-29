import { RECORDED } from './recorded'
import { isLetter, type Composing, type Step } from './step'

/** デスクトップの窓の 1 コマ */
export interface AppFrame {
  milliseconds: number
  /** 確定した行 */
  lines: string[]
  /** 打っている行 */
  line: number
  /** まだ確定していない文字 */
  composing: Composing | null
  /** 全部を選んだところ */
  selected: boolean
  /** カーソルを出すか */
  caret: boolean
  /** 画面の仕掛け(ターミナルだけ)。fall は崩れ落ちるところ、dark は真っ暗な画面 */
  effect: 'fall' | 'dark' | null
}

export interface AppScript {
  name: string
  title: string
  frames: readonly AppFrame[]
  /** 「動きを減らす」設定のときに、止めて見せるコマ */
  still: AppFrame
  /** くり返さず、最後のコマで止まる */
  once: boolean
}

/** 台本を書くための道具 */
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

  show(composing: Composing | null, milliseconds: number, extra: Partial<AppFrame> = {}): void {
    this.frames.push({
      milliseconds,
      lines: [...this.lines],
      line: this.line,
      composing,
      selected: false,
      caret: true,
      effect: null,
      ...extra,
    })
  }

  wait(milliseconds: number, extra?: Partial<AppFrame>): void {
    this.show(null, milliseconds, extra)
  }

  moveTo(line: number, milliseconds: number): void {
    this.line = line
    this.wait(milliseconds)
  }

  /** 本物の KinaMoci に打った記録を、そのまま見せる */
  replay(name: keyof typeof RECORDED): void {
    const steps: readonly Step[] = RECORDED[name]
    const before = this.lines[this.line]!
    steps.forEach((step, i) => {
      const next = steps[i + 1]
      this.lines[this.line] = before + step.committed
      if (step.composing?.window?.selected != null) this.markStill()
      this.show(step.composing, !step.composing ? 160 : isLetter(step) && next && isLetter(next) ? 70 + (i % 3) * 30 : 750)
    })
  }

  /** 日本語入力を通さずに打つ(コードなど) */
  typeRaw(text: string, milliseconds: number): void {
    for (const character of text) {
      this.lines[this.line] += character
      this.wait(milliseconds)
    }
  }

  /** 打たずに、行をまるごと出す */
  print(line: number, text: string): void {
    this.lines[line] = text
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

  finish(name: string, title: string, once = false): AppScript {
    return { name, title, frames: this.frames, still: this.frames[this.still]!, once }
  }
}

function memo(): AppScript {
  const w = new Writer(['', '', ''])
  w.wait(600)
  w.replay('memo-1')
  w.replay('memo-2')
  w.moveTo(1, 350)
  w.replay('memo-3')
  w.moveTo(2, 350)
  w.replay('memo-4')
  w.wait(1500)
  w.wait(1000, { selected: true })
  w.reset(0, 800)
  return w.finish('メモ帳', '無題 - メモ帳')
}

/** ユーザー辞書に登録した語と、予測 */
function browser(): AppScript {
  const w = new Writer([''])
  w.wait(700)
  w.replay('browser-1')
  w.replay('browser-2')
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
  w.replay('code')
  w.markStill()
  w.moveTo(3, 300)
  w.typeRaw('    println!("{}", text);', 40)
  w.wait(2400)
  w.reset(2, 700)
  return w.finish('コードエディタ', 'main.rs - コードエディタ')
}

/** 隠し要素。文字と動きだけの作りもので、ほんとうには何も消さない */
function terminal(): AppScript {
  const prompt = 'kinamoci@desk ~ % '
  const w = new Writer([prompt, '', '', '', '', '', '', ''])
  w.wait(900)
  w.typeRaw('rm -rf /', 110)
  w.wait(700)
  w.print(1, "rm: it is dangerous to operate recursively on '/'")
  w.print(2, 'rm: use --no-preserve-root to override this failsafe')
  w.print(3, prompt)
  w.markStill()
  w.moveTo(3, 1600)
  w.typeRaw('sudo rm -rf --no-preserve-root /', 70)
  w.wait(600)
  w.print(4, 'Password:')
  w.moveTo(4, 700)
  w.typeRaw('●●●●●●●●', 120)
  w.wait(500)
  for (const [i, path] of ['/Applications', '/Users/kinamoci', '/System'].entries()) {
    w.print(5 + i, `removing ${path} ...`)
    w.wait(i === 2 ? 500 : 300, { caret: false })
  }
  w.wait(1600, { caret: false, effect: 'fall' })
  w.wait(4200, { caret: false, effect: 'dark' })
  w.reset(0, 1000)
  return w.finish('ターミナル', 'kinamoci — zsh — 80×24', true)
}

export const APPS = { memo: memo(), browser: browser(), code: code(), terminal: terminal() }
export type AppName = keyof typeof APPS

/** メニューバーに出す、入力モードの印。日本語を打つ間は「あ」。コードエディタとターミナルは、ふだんは「A」 */
export function inputMode(app: AppName | null, frame: AppFrame): 'あ' | 'A' {
  if (app === null) return 'あ'
  if (frame.composing) return 'あ'
  return app === 'code' || app === 'terminal' ? 'A' : 'あ'
}

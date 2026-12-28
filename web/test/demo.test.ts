import { expect, test } from 'bun:test'
import { APPS, inputMode, type AppFrame } from '../src/demo/apps'
import { HERO_CANDIDATES, HERO_FRAMES, HERO_STILL } from '../src/demo/hero'
import { nextPosition } from '../src/lib/secretKeys'
import { toKana } from '../src/demo/romaji'
import { VOICE_FRAMES } from '../src/demo/voice'

test('ローマ字をかなにし、かなにならない途中の文字は残す', () => {
  const cases: Record<string, string> = {
    chantos: 'ちゃんとs',
    chantoshitabunnninaru: 'ちゃんとしたぶんになる',
    hennkannnokekkaworogunidasu: 'へんかんのけっかをろぐにだす',
    kekk: 'けっk',
    '10zikarade': '10じからで',
    'utiawase,': 'うちあわせ、',
    n: 'n',
  }
  for (const [romaji, kana] of Object.entries(cases)) expect(toKana(romaji)).toBe(kana)
})

test('見出しは、打つ → 変換 → 1・2・3・1 と選ぶ → 確定、と進む', () => {
  expect(HERO_FRAMES.flatMap(({ picked }) => (picked === null ? [] : [picked]))).toEqual([0, 1, 2, 0])
  expect(HERO_FRAMES.at(-1)!.fixed).toBe('ちゃんとした文になる。')
  expect(HERO_CANDIDATES[HERO_STILL.picked!] + HERO_STILL.composing).toBe('ちゃんとした文になる')
})

const reaches = (frames: readonly AppFrame[], lines: string[]) =>
  frames.some((frame) => frame.lines.join('\n') === lines.join('\n') && frame.composing === '')

test('台本は、決めた文まで打ち、最後は最初の画面に戻る', () => {
  const { memo, browser, code } = APPS
  expect(reaches(memo.frames, ['山田さん', '明日の打ち合わせ、10 時からで大丈夫です。', '資料は後で送ります。'])).toBe(true)
  expect(reaches(browser.frames, ['KinaMociの使い方'])).toBe(true)
  expect(code.frames.some(({ lines }) => lines[2] === '    // 変換の結果をログに出す' && lines[3] === '    println!("{}", text);')).toBe(true)
  for (const { frames } of [memo, browser, code]) expect(frames.at(-1)!.lines).toEqual(frames[0]!.lines)
  expect(memo.still).toMatchObject({ composing: 'あとで送り', candidate: 0 })
})

test('入力モードの印は、かなの間は「あ」、英字の間は「A」', () => {
  const at = (app: 'browser' | 'code', composing: string) =>
    inputMode(app, APPS[app].frames.find((frame) => frame.composing === composing)!)
  expect(at('browser', 'kinamoci')).toBe('A')
  expect(at('browser', 'KinaMociのつかいかた')).toBe('あ')
  expect(at('code', '')).toBe('A')
  expect(at('code', 'へんかんのけっか')).toBe('あ')
})

test('ターミナルは 1 回だけ流れ、安全装置で止まったあと、崩れて元に戻る', () => {
  const { frames, still, once } = APPS.terminal
  expect(once).toBe(true)
  expect(still.lines[2]).toBe('rm: use --no-preserve-root to override this failsafe')
  expect(frames.map(({ effect }) => effect).filter(Boolean)).toEqual(['fall', 'dark'])
  expect(frames.at(-1)).toMatchObject({ lines: frames[0]!.lines, effect: null })
})

test('隠しコマンドは、順番どおりのときだけ最後まで進む', () => {
  const press = (keys: string) => keys.split(' ').reduce((position, key) => nextPosition(position, key), 0)
  const rest = 'ArrowDown ArrowDown ArrowLeft ArrowRight ArrowLeft ArrowRight KeyB KeyA'
  expect(press(`ArrowUp ArrowUp ${rest}`)).toBe(10)
  expect(press(`ArrowUp ArrowUp ArrowUp ${rest}`)).toBe(10)
  expect(press(`ArrowUp KeyA ArrowUp ${rest}`)).toBe(0)
})

test('音声の波は、黙っている間は平らになる', () => {
  expect(VOICE_FRAMES[0]!.levels.every((level) => level === 0)).toBe(true)
  expect(VOICE_FRAMES.at(-1)!.levels.every((level) => level === 0)).toBe(true)
  expect(VOICE_FRAMES[104]!.levels.some((level) => level > 0.5)).toBe(true)
  expect(VOICE_FRAMES.every(({ levels }) => levels.every((level) => level >= 0 && level <= 1))).toBe(true)
  expect(VOICE_FRAMES.at(-1)!.fixed).toBe('明日の打ち合わせは、十時からにしましょう')
})

import { expect, test } from 'bun:test'
import { APPS, inputMode, type AppFrame } from '../src/demo/apps'
import { FEATURES, featureFrames } from '../src/demo/features'
import { HERO_FRAMES, HERO_STILL } from '../src/demo/hero'
import { RECORDED } from '../src/demo/recorded'
import { nextPosition } from '../src/lib/secretKeys'
import { VOICE_FRAMES } from '../src/demo/voice'

test('記録は、demo/keys.json のキーと同じ', async () => {
  const scripts: Record<string, { keys: string }> = await Bun.file(`${import.meta.dir}/../demo/keys.json`).json()
  const recorded = Object.entries(RECORDED).map(([name, steps]) => [name, steps.map(({ key }) => key).join('')])
  expect(recorded).toEqual(Object.entries(scripts).map(([name, { keys }]) => [name, keys]))
})

test('見出しは、打つ → 2 番目の候補を選ぶ → 続きを打つ → 確定、と進む', () => {
  expect(HERO_FRAMES.flatMap(({ composing }) => composing?.window?.selected ?? [])).toEqual([0, 1])
  expect(HERO_FRAMES.at(-1)).toMatchObject({ fixed: 'ちゃんとした文になる。', composing: null })
  expect(HERO_STILL.composing!.text).toBe('ちゃんとした文')
})

test('「できること」の例は、見せたい結果で終わる', () => {
  expect(FEATURES.map(({ example }) => featureFrames(example).at(-1)!.composing!.text)).toEqual([
    '今日はいい天気', '会議が終わったらmergeします', 'お疲れ様です', '文章を推敲する', 'お疲れ様', 'KinaMoci',
  ])
})

const reaches = (frames: readonly AppFrame[], lines: string[]) =>
  frames.some((frame) => frame.lines.join('\n') === lines.join('\n') && !frame.composing)

test('台本は、決めた文まで打ち、最後は最初の画面に戻る', () => {
  const { memo, browser, code } = APPS
  expect(reaches(memo.frames, ['山田さん、お疲れ様。', '明日の打ち合わせは10時にお願いします。', '資料はあとで送ります。'])).toBe(true)
  expect(reaches(browser.frames, ['KinaMociの使い方'])).toBe(true)
  expect(code.frames.some(({ lines }) => lines[2] === '    // 変換の結果をログに出す' && lines[3] === '    println!("{}", text);')).toBe(true)
  for (const { frames } of [memo, browser, code]) expect(frames.at(-1)!.lines).toEqual(frames[0]!.lines)
  expect(memo.still).toMatchObject({ composing: { text: '資料はあとで送ります。', window: { selected: 1 } } })
})

test('入力モードの印は、日本語を打つ間は「あ」、コードを打つ間は「A」', () => {
  const [typing, code] = [true, false].map((composing) => APPS.code.frames.find((frame) => !!frame.composing === composing)!)
  expect(inputMode('code', typing!)).toBe('あ')
  expect(inputMode('code', code!)).toBe('A')
  expect(APPS.browser.frames.every((frame) => inputMode('browser', frame) === 'あ')).toBe(true)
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

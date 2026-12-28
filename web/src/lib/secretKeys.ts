import { useEffect, useEffectEvent } from 'react'

const KEYS = [
  ...['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowDown'],
  ...['ArrowLeft', 'ArrowRight', 'ArrowLeft', 'ArrowRight', 'KeyB', 'KeyA'],
]

/** 次に待つキーの番号。違うキーなら、はじめから(↑ を多く押したときは、2 つ押したところから) */
export function nextPosition(position: number, code: string): number {
  if (code === KEYS[position]) return position + 1
  if (code !== KEYS[0]) return 0
  return position === 2 ? 2 : 1
}

/** ↑↑↓↓←→←→BA を押したら呼ぶ。覚えるのは、何番目まで合ったかだけ */
export function useSecretKeys(onMatch: () => void): void {
  const matched = useEffectEvent(onMatch)
  useEffect(() => {
    let position = 0
    // 日本語入力がオンでも分かるように、文字(key)ではなく、キーの場所(code)を見る
    const onKeyDown = ({ code }: KeyboardEvent) => {
      position = nextPosition(position, code)
      if (position < KEYS.length) return
      position = 0
      matched()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])
}

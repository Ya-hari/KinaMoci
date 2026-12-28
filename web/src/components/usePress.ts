import { useReducedMotion } from 'motion/react'
import { press } from '../motion.config'

/** 乗せると少し浮き、押すと少し沈む動き。motion の要素に渡す */
export function usePress(kind: 'button' | 'card') {
  if (useReducedMotion()) return {}
  const { hover, tap } = press[kind]
  return {
    whileHover: { y: hover },
    whileTap: { y: tap },
    transition: press.spring,
    // カードの中のボタンを押したときに、カードまで沈まないようにする
    propagate: { tap: false },
  }
}

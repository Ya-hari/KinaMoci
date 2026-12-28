import { useInView, useReducedMotion } from 'motion/react'
import { useEffect, useState, useSyncExternalStore, type RefObject } from 'react'
import { demoSpeed } from '../motion.config'

const subscribe = (listener: () => void) => {
  document.addEventListener('visibilitychange', listener)
  return () => document.removeEventListener('visibilitychange', listener)
}

/** 見えているか。タブが隠れている間と、画面の外にある間は false */
export function useVisible(ref: RefObject<HTMLElement | null>): boolean {
  const inView = useInView(ref)
  return useSyncExternalStore(subscribe, () => document.visibilityState === 'visible') && inView
}

/** 「動きを減らす」設定か */
export const useReduced = () => useReducedMotion() ?? false

/** コマを順に進めて、くり返す。playing が false の間は、その場で止まる */
export function useFrames<T extends { milliseconds: number }>(frames: readonly T[], playing: boolean, start = 0): T {
  const [index, setIndex] = useState(start % frames.length)
  const frame = frames[index]!
  useEffect(() => {
    if (!playing) return
    const timer = setTimeout(() => setIndex((index + 1) % frames.length), frame.milliseconds / demoSpeed)
    return () => clearTimeout(timer)
  }, [playing, frames, index, frame])
  return frame
}

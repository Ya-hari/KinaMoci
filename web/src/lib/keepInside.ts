import { useLayoutEffect, type RefObject } from 'react'

const MARGIN = 8

/** 浮いている窓が、横にはみ出さないようにずらす。data-frame の付いた枠の中ならその枠、なければページの幅に収める */
export function useKeepInside(ref: RefObject<HTMLElement | null>): void {
  // 窓の中身も、付いている文字の場所も変わるので、描くたびに測る
  useLayoutEffect(() => {
    const element = ref.current
    if (!element?.offsetParent) return
    const frame = element.closest('[data-frame]')?.getBoundingClientRect()
    const min = (frame?.left ?? 0) + MARGIN
    const max = (frame?.right ?? document.documentElement.clientWidth) - MARGIN
    // 出てくる動き(transform)の途中でも正しく測れるように、offset を使う
    const left = element.offsetParent.getBoundingClientRect().left + element.offsetLeft
    const shift = Math.max(min - left, Math.min(0, max - left - element.offsetWidth))
    element.style.translate = `${Math.round(shift)}px 0`
  })
}

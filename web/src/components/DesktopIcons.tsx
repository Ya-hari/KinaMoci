import type { ReactNode } from 'react'
import type { AppName } from '../demo/apps'

/** 下の並びのアイコン。どれも自作 */
const ICONS: Record<AppName, ReactNode> = {
  memo: (
    <>
      <rect x="1" y="1" width="44" height="44" rx="11" fill="#FFFDF8" stroke="#D4C2A3" />
      <path d="M12 1h22a11 11 0 0 1 11 11v0H1v0A11 11 0 0 1 12 1z" fill="#E8B04B" />
      <path d="M10 21h26M10 28h26M10 35h17" stroke="#C9B9A0" strokeWidth="2" strokeLinecap="round" />
    </>
  ),
  browser: (
    <>
      <defs>
        <linearGradient id="browser-icon" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#5A8CC4" />
          <stop offset="1" stopColor="#2F5C93" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="44" height="44" rx="11" fill="url(#browser-icon)" />
      <g fill="none" stroke="#FFFDF8" strokeWidth="2">
        <circle cx="23" cy="23" r="13" />
        <ellipse cx="23" cy="23" rx="6" ry="13" />
        <path d="M10 23h26M12 16h22M12 30h22" />
      </g>
    </>
  ),
  code: (
    <>
      <rect x="1" y="1" width="44" height="44" rx="11" fill="#2B2F3A" />
      <path
        d="M18 15l-8 8 8 8M28 15l8 8-8 8"
        fill="none"
        stroke="#7FC4F5"
        strokeWidth="3"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </>
  ),
  terminal: (
    <>
      <rect x="1" y="1" width="44" height="44" rx="11" fill="#1F1C1A" stroke="#3A3430" />
      <path
        d="M12 17l7 6-7 6M23 30h11"
        fill="none"
        stroke="#E8E1D6"
        strokeWidth="2.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </>
  ),
}

export function AppIcon({ app }: { app: AppName }) {
  return (
    <svg width="46" height="46" viewBox="0 0 46 46" aria-hidden="true">
      {ICONS[app]}
    </svg>
  )
}

const MARKS = {
  back: 'M12 7H2M6 3L2 7l4 4',
  forward: 'M2 7h10M8 3l4 4-4 4',
  reload: 'M11.5 7A4.5 4.5 0 1 1 10 3.6M10.5 1v3h-3',
  open: 'M3 5l4 4 4-4',
}

/** 窓の中の小さな印。書体にない字(↻ など)で書くと、窓を開くたびに別の書体を探しに行って、動きが止まる */
export function Mark({ name }: { name: keyof typeof MARKS }) {
  return (
    <svg
      width="1em"
      height="1em"
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={MARKS[name]} />
    </svg>
  )
}

/** メニューバーの、1 色のロゴ */
export function MenuBarLogo() {
  return (
    <svg viewBox="22 18 116 128" width="13" height="14" fill="currentColor" stroke="currentColor" aria-hidden="true">
      <g strokeWidth="12" strokeLinejoin="round">
        <polygon points="32,56 80,84 80,136 32,108" />
        <polygon points="80,84 128,56 128,108 80,136" />
        <polygon points="80,28 128,56 80,84 32,56" />
      </g>
    </svg>
  )
}

export function WifiIcon() {
  return (
    <svg width="16" height="12" viewBox="0 0 16 12" aria-hidden="true">
      <path
        d="M1.5 4.2a9.5 9.5 0 0 1 13 0M4 7a5.8 5.8 0 0 1 8 0"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
      />
      <circle cx="8" cy="9.8" r="1.1" fill="currentColor" />
    </svg>
  )
}

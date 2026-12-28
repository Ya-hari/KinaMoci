import { motion } from 'motion/react'
import type { ReactNode } from 'react'
import { setTheme, useTheme, type Theme } from '../lib/theme'
import { themeMark } from '../motion.config'
import styles from './ThemeSwitch.module.css'

const OPTIONS: { theme: Theme; label: string; icon: ReactNode }[] = [
  {
    theme: 'auto',
    label: '自動(パソコンの設定に合わせる)',
    icon: (
      <>
        <circle cx="12" cy="12" r="8" />
        <path d="M12 4a8 8 0 0 1 0 16z" fill="currentColor" />
      </>
    ),
  },
  {
    theme: 'light',
    label: '明るい',
    icon: (
      <>
        <circle cx="12" cy="12" r="4" />
        <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
      </>
    ),
  },
  { theme: 'dark', label: '暗い', icon: <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" /> },
]

export function ThemeSwitch() {
  const current = useTheme()
  return (
    <div role="group" aria-label="色の設定" className={styles.group}>
      {OPTIONS.map(({ theme, label, icon }) => (
        <button
          key={theme}
          type="button"
          aria-pressed={theme === current}
          aria-label={label}
          title={label}
          className={styles.option}
          onClick={() => setTheme(theme)}
        >
          {theme === current && <motion.span layoutId="theme-mark" className={styles.mark} transition={themeMark} />}
          <svg
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
          >
            {icon}
          </svg>
        </button>
      ))}
    </div>
  )
}

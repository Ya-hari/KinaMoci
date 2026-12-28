import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { REPOSITORY_URL, type Release } from '../../shared/releases'
import { megabytes } from '../lib/format'
import { useKeepInside } from '../lib/keepInside'
import { useReduced } from '../lib/playing'
import { menu } from '../motion.config'
import styles from './DownloadButton.module.css'

/** worker/index.ts が、最新の版の GitHub のファイルへ飛ばす */
const FILES = [
  { href: '/download/windows', os: 'Windows', format: '.exe', label: 'インストーラー' },
  { href: '/download/windows-zip', os: 'Windows', format: '.zip', label: 'zip 版' },
  { href: '/download/linux', os: 'Linux', format: '.tar.zst', label: 'fcitx5・実験的' },
]

interface DownloadButtonProps {
  children: ReactNode
  note?: string
  look: 'ink' | 'accent'
  /** 最新の版。まだ分からなければ undefined */
  release: Release | undefined
}

/** Windows のインストーラーのボタンと、ほかのファイルを選ぶメニュー */
export function DownloadButton({ children, note, look, release }: DownloadButtonProps) {
  const [open, setOpen] = useState(false)
  const group = useRef<HTMLDivElement>(null)
  const toggle = useRef<HTMLButtonElement>(null)
  const menuId = useId()
  const reduced = useReduced()

  useEffect(() => {
    if (!open) return
    const closeOutside = ({ target }: Event) => {
      if (!group.current?.contains(target as Node)) setOpen(false)
    }
    document.addEventListener('pointerdown', closeOutside)
    document.addEventListener('focusin', closeOutside)
    return () => {
      document.removeEventListener('pointerdown', closeOutside)
      document.removeEventListener('focusin', closeOutside)
    }
  }, [open])

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open) {
      setOpen(false)
      toggle.current?.focus()
      return
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (step === undefined) return
    if (!open) {
      if (event.target !== toggle.current) return
      setOpen(true)
    }
    event.preventDefault()
    // 開いた直後は、まだ行がないので、描いてから移る
    requestAnimationFrame(() => {
      const links = [...(group.current?.querySelectorAll<HTMLElement>('[role=menuitem]') ?? [])]
      const now = links.indexOf(document.activeElement as HTMLElement)
      links.at(now === -1 && step === -1 ? -1 : (now + step) % links.length)?.focus({ preventScroll: true })
    })
  }

  return (
    <div ref={group} className={`${styles.group} ${styles[look]}`} onKeyDown={onKeyDown}>
      <a href={FILES[0]!.href} className={styles.main}>
        <span>{children}</span>
        {note && <span className={styles.note}>{note}</span>}
      </a>
      <button
        ref={toggle}
        type="button"
        className={styles.toggle}
        aria-label="ほかの OS とファイルを選ぶ"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => setOpen(!open)}
      >
        <motion.svg
          width="14"
          height="14"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.5"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          initial={false}
          animate={{ rotate: open ? 180 : 0 }}
          transition={reduced ? { duration: 0 } : menu.arrow}
        >
          <path d="M6 9l6 6 6-6" />
        </motion.svg>
      </button>
      <AnimatePresence>{open && <Menu id={menuId} release={release} onChoose={() => setOpen(false)} />}</AnimatePresence>
    </div>
  )
}

function Menu({ id, release, onChoose }: { id: string; release: Release | undefined; onChoose: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const reduced = useReduced()
  useKeepInside(ref)
  const row = (order: number) => ({
    initial: reduced ? (false as const) : { opacity: 0, y: -8 },
    animate: { opacity: 1, y: 0 },
    transition: { ...menu.row, delay: order * menu.stagger },
  })

  return (
    <motion.div
      ref={ref}
      id={id}
      role="menu"
      aria-label="ダウンロードするファイル"
      className={styles.menu}
      initial={reduced ? false : { opacity: 0, y: -6, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0 }}
      transition={reduced ? { duration: 0 } : menu.panel}
    >
      {FILES.map(({ href, os, format, label }, i) => {
        const size = release?.files.find((file) => file.format === format)?.size
        return (
          <motion.a key={href} href={href} role="menuitem" tabIndex={-1} className={styles.row} onClick={onChoose} {...row(i + 1)}>
            <span className={styles.number}>{i + 1}</span>
            <span className={styles.os}>{os}</span>
            <span className={styles.format}>{format}</span>
            <span>{label}</span>
            {size !== undefined && <span className={styles.size}>{megabytes(size)}</span>}
          </motion.a>
        )
      })}
      <motion.div role="none" className={styles.proof} {...row(FILES.length + 1)}>
        {release && `${release.version} ・ `}
        <a href={`${REPOSITORY_URL}/releases/latest`} role="menuitem" tabIndex={-1} onClick={onChoose}>
          ハッシュと来歴の証明
        </a>
      </motion.div>
    </motion.div>
  )
}

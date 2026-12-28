import { AnimatePresence, motion, useReducedMotion } from 'motion/react'
import { useId, useState } from 'react'
import type { Platform, Release, ReleaseFile } from '../../shared/releases'
import { megabytes } from '../lib/format'
import { disclosure } from '../motion.config'
import { ActionButton } from './Button'
import prose from './Prose.module.css'
import styles from './ReleaseCard.module.css'
import { usePress } from './usePress'

/** OS の枠。shown を true にすると、その OS のファイルがある版のカードに出る */
const PLATFORMS: { platform: Platform; label: string; shown: boolean }[] = [
  { platform: 'windows', label: 'Windows', shown: true },
  { platform: 'macos', label: 'macOS', shown: false },
  { platform: 'linux', label: 'Linux', shown: true },
]

const FILE_LABELS: Record<string, string> = { '.exe': 'インストーラー', '.zip': 'zip 版', '.tar.zst': '実験的' }

export function ReleaseCard({ release, latest }: { release: Release; latest: boolean }) {
  const [open, setOpen] = useState(false)
  const bodyId = useId()
  const reduced = useReducedMotion()

  return (
    <motion.article className={styles.card} {...usePress('card')}>
      <div className={styles.heading}>
        <h3 className={styles.version}>{release.version}</h3>
        {latest && <span className={styles.latest}>最新</span>}
        <span className={styles.date}>{release.date}</span>
      </div>
      {release.summary && <p className={styles.summary}>{release.summary}</p>}

      <div className={styles.files}>
        {PLATFORMS.map(({ platform, label, shown }) => {
          const files = release.files.filter((file) => file.platform === platform)
          if (!shown || files.length === 0) return null
          return (
            <div key={platform} className={styles.platform}>
              <span className={styles.os}>{label}</span>
              {files.map((file) => (
                <FileLink key={file.url} file={file} />
              ))}
            </div>
          )
        })}
      </div>
      {(release.hashUrl || release.provenanceUrl) && (
        <div className={styles.proofs}>
          {release.hashUrl && <a href={release.hashUrl}>ハッシュ(SHA256SUMS.txt)</a>}
          {release.provenanceUrl && <a href={release.provenanceUrl}>来歴の証明(sigstore)</a>}
        </div>
      )}

      <div>
        <div id={bodyId}>
          <AnimatePresence initial={false}>
            {open && (
              <motion.div
                className={styles.body}
                initial={{ height: 0 }}
                animate={{ height: 'auto' }}
                exit={{ height: 0 }}
                transition={reduced ? { duration: 0 } : disclosure}
              >
                <div className={styles.bodyInner}>
                  <div
                    className={`${prose.prose} ${prose.release}`}
                    // 元の文の中の HTML は、shared/markdown.ts で動かないようにしてある
                    dangerouslySetInnerHTML={{ __html: release.html }}
                  />
                  <a href={release.url} className={styles.github}>
                    GitHub で見る
                  </a>
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        </div>
        <ActionButton
          look="outline"
          className={styles.toggle}
          aria-expanded={open}
          aria-controls={bodyId}
          onClick={() => setOpen(!open)}
        >
          {open ? '閉じる' : '続きを読む'}
        </ActionButton>
      </div>
    </motion.article>
  )
}

function FileLink({ file }: { file: ReleaseFile }) {
  return (
    <motion.a href={file.url} className={styles.file} {...usePress('button')}>
      <span className={styles.format}>{file.format}</span>
      {FILE_LABELS[file.format]}
      <span className={styles.size}>{megabytes(file.size)}</span>
    </motion.a>
  )
}

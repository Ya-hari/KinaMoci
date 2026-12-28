import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { APPS, inputMode, type AppFrame, type AppName } from '../demo/apps'
import { useReduced, useVisible } from '../lib/playing'
import { useSecretKeys } from '../lib/secretKeys'
import { demoSpeed, desktop } from '../motion.config'
import { CandidateWindow } from './CandidateWindow'
import { Caret } from './Caret'
import styles from './Desktop.module.css'
import { AppIcon, Mark, MenuBarLogo, WifiIcon } from './DesktopIcons'

const DOCK: AppName[] = ['memo', 'browser', 'code']
/** 崩れ落ちたあと、元の場所に一度で戻す */
const STANDING = { y: 0, rotate: 0, transition: { duration: 0 } }
/** 下の並びの、隣のアイコンとの間隔(px)。窓は、自分のアイコンの方へ縮む */
const DOCK_STEP = 58

const WEEKDAYS = ['日', '月', '火', '水', '木', '金', '土']

/** 見ている人の、今の時刻 */
function useClock(running: boolean): string {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    if (!running) return
    setNow(new Date())
    const timer = setInterval(() => setNow(new Date()), 5000)
    return () => clearInterval(timer)
  }, [running])
  const minutes = String(now.getMinutes()).padStart(2, '0')
  return `${now.getMonth() + 1}月${now.getDate()}日(${WEEKDAYS[now.getDay()]}) ${now.getHours()}:${minutes}`
}

/** 開いているアプリと、その台本の何コマ目か */
interface Running {
  app: AppName
  index: number
}

/** 打っている様子を見せる、作りもののデスクトップ。キーの入力は受け取らない */
export function Desktop() {
  const ref = useRef<HTMLDivElement>(null)
  const icons = useRef(new Map<AppName, HTMLButtonElement>())
  const [running, setRunning] = useState<Running | null>({ app: 'memo', index: 0 })
  /** 開いたばかりで、アイコンが跳ねているアプリ */
  const [bouncing, setBouncing] = useState<AppName | null>(null)
  /** ターミナルが出ているか(隠し要素) */
  const [secret, setSecret] = useState(false)
  const reduced = useReduced()
  const visible = useVisible(ref)
  const clock = useClock(visible)

  useEffect(() => {
    if (!running || !visible || reduced) return
    const { frames, once } = APPS[running.app]
    if (once && running.index === frames.length - 1) return
    const timer = setTimeout(
      () => setRunning({ ...running, index: (running.index + 1) % frames.length }),
      frames[running.index]!.milliseconds / demoSpeed,
    )
    return () => clearTimeout(timer)
  }, [running, visible, reduced])

  const app = running?.app ?? null
  const frame = running && (reduced ? APPS[running.app].still : APPS[running.app].frames[running.index]!)

  const open = (name: AppName) => {
    if (name === app) return
    setRunning({ app: name, index: 0 })
    setBouncing(name)
  }
  useSecretKeys(() => {
    setSecret(true)
    open('terminal')
  })
  const close = () => {
    if (!app) return
    setRunning(null)
    // 閉じるボタンは消えるので、続けてキーで操作できるように、アイコンへ移る
    icons.current.get(app)?.focus({ preventScroll: true })
  }

  const dock: AppName[] = secret ? [...DOCK, 'terminal'] : DOCK
  const towardIcon = app ? (dock.indexOf(app) - (dock.length - 1) / 2) * DOCK_STEP : 0
  const falling = frame !== null && frame.effect !== null

  return (
    <div
      ref={ref}
      role="group"
      aria-label="パソコンの画面で打っている様子。メモ帳、ブラウザ、コードエディタを、下の並びから開けます"
      className={styles.desktop}
      data-frame
    >
      <motion.div
        aria-hidden="true"
        className={styles.menuBar}
        initial={false}
        animate={falling ? desktop.fall.menuBar : STANDING}
      >
        <MenuBarLogo />
        <b>{app ? APPS[app].name : 'デスクトップ'}</b>
        {['ファイル', '編集', '表示', 'ウインドウ', 'ヘルプ'].map((item) => (
          <span key={item} className={styles.menuItem}>
            {item}
          </span>
        ))}
        <span className={styles.status}>
          <span className={styles.mode}>{frame ? inputMode(app, frame) : 'あ'}</span>
          <WifiIcon />
          <span>{clock}</span>
        </span>
      </motion.div>

      <motion.div className={styles.stage} initial={false} animate={falling ? desktop.fall.window : STANDING}>
        <AnimatePresence mode="wait" initial={false}>
          {app && frame ? (
            <motion.div
              key={app}
              className={styles.window}
              style={{ '--toward': `${towardIcon}px` } as CSSProperties}
              initial={{ opacity: 0, y: 28, scale: 0.92 }}
              animate={{ opacity: 1, y: 0, scale: 1, transition: reduced ? { duration: 0 } : desktop.open }}
              exit={{ opacity: 0, y: 160, scale: 0.18, transition: reduced ? { duration: 0 } : desktop.close }}
            >
              <AppWindow app={app} frame={frame} onClose={close} />
            </motion.div>
          ) : (
            <motion.p
              key="hint"
              className={styles.hint}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: reduced ? 0 : 0.2 }}
            >
              下の並びからアプリを開く
            </motion.p>
          )}
        </AnimatePresence>
      </motion.div>

      <motion.div
        className={styles.dock}
        initial={false}
        animate={falling ? desktop.fall.dock : STANDING}
        style={{ pointerEvents: falling ? 'none' : 'auto' }}
      >
        {dock.map((name) => (
          <motion.button
            key={name}
            ref={(element) => {
              if (element) icons.current.set(name, element)
              else icons.current.delete(name)
            }}
            type="button"
            aria-label={`${APPS[name].name}を開く`}
            className={`${styles.app} ${name === 'terminal' ? styles.appearing : ''}`}
            onClick={() => open(name)}
            initial="rest"
            {...(reduced ? {} : { whileHover: 'hover' })}
          >
            <span aria-hidden="true" className={styles.tip}>
              {APPS[name].name}
            </span>
            <motion.span
              className={styles.icon}
              animate={{ y: name === bouncing && !reduced ? [...desktop.bounce.y] : 0 }}
              transition={{ duration: desktop.bounce.duration, times: [...desktop.bounce.times] }}
              onAnimationComplete={() => setBouncing((now) => (now === name ? null : now))}
            >
              <motion.span
                className={styles.icon}
                variants={{ rest: { y: 0, scale: 1 }, hover: { y: -6, scale: 1.08 } }}
                transition={desktop.hover}
              >
                <AppIcon app={name} />
              </motion.span>
            </motion.span>
            <span className={`${styles.dot} ${name === app ? styles.running : ''}`} />
          </motion.button>
        ))}
      </motion.div>

      <AnimatePresence>
        {frame?.effect === 'dark' && (
          <motion.div
            role="status"
            className={styles.dark}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.6 }}
          >
            <span lang="en" className={styles.panic}>
              Kernel panic - not syncing: <span lang="ja">冗談です</span>
            </span>
            <span>
              消えたのは、このデモの画面だけです。
              <br />
              KinaMoci は、打った文字をどこにも送りません。
            </span>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  )
}

function AppWindow({ app, frame, onClose }: { app: AppName; frame: AppFrame; onClose: () => void }) {
  const lines = frame.lines.map((_, line) => <Line key={line} frame={frame} line={line} />)
  const buttons = <WindowButtons onClose={onClose} />
  const { title } = APPS[app]

  switch (app) {
    case 'memo':
      return (
        <div className={styles.memo}>
          <TitleBar buttons={buttons}>{title}</TitleBar>
          <div aria-hidden="true" className={styles.memoText}>
            {lines}
          </div>
        </div>
      )
    case 'browser':
      return (
        <div className={styles.browser}>
          <div className={styles.tabs}>
            {buttons}
            <span aria-hidden="true" className={styles.tab}>
              検索<span>×</span>
            </span>
            <span aria-hidden="true" className={styles.newTab}>
              +
            </span>
          </div>
          <div aria-hidden="true" className={styles.address}>
            <Mark name="back" />
            <Mark name="forward" />
            <Mark name="reload" />
            <span className={styles.url}>search.example</span>
          </div>
          <div aria-hidden="true" className={styles.page}>
            <span className={styles.search}>Search</span>
            <div className={styles.searchBox}>{lines}</div>
          </div>
        </div>
      )
    case 'code':
      return (
        <div className={styles.code}>
          <TitleBar buttons={buttons}>{title}</TitleBar>
          <div aria-hidden="true" className={styles.editor}>
            <div className={styles.files}>
              <span className={styles.project}>kinamoci-demo</span>
              <span>
                <Mark name="open" /> src
              </span>
              <span className={styles.current}>main.rs</span>
              <span>Cargo.toml</span>
            </div>
            <div className={styles.source}>
              <div className={styles.sourceTabs}>
                <span>main.rs</span>
              </div>
              <div className={styles.sourceText}>
                {lines.map((line, i) => (
                  <div key={i} className={styles.sourceLine}>
                    <span className={styles.lineNumber}>{i + 1}</span>
                    <span className={codeColor(frame, i)}>{line}</span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
      )
    case 'terminal':
      return (
        <div className={styles.terminal}>
          <TitleBar buttons={buttons}>{title}</TitleBar>
          <div aria-hidden="true" className={styles.terminalText}>
            {lines.map((line, i) => (
              <div key={i} className={/^(rm:|removing|Password)/.test(frame.lines[i]!) ? styles.warning : undefined}>
                {line}
              </div>
            ))}
          </div>
        </div>
      )
  }
}

/** コードの色分け。コメントは薄く、fn と } は青く、println! は黄色く */
function codeColor(frame: AppFrame, line: number): string | undefined {
  const text = frame.lines[line]!
  if (text.includes('//')) return styles.comment
  if (text.startsWith('fn') || text === '}') return styles.keyword
  return text.trimStart().startsWith('p') ? styles.macro : undefined
}

function TitleBar({ buttons, children }: { buttons: ReactNode; children: ReactNode }) {
  return (
    <div className={styles.titleBar}>
      {buttons}
      <span aria-hidden="true">{children}</span>
    </div>
  )
}

/** 窓の左上の赤・黄・緑。赤と黄で閉じる */
function WindowButtons({ onClose }: { onClose: () => void }) {
  return (
    <span className={styles.buttons}>
      <button type="button" aria-label="閉じる" className={styles.red} onClick={onClose}>
        <svg width="6" height="6" viewBox="0 0 6 6" stroke="#7A1E19" strokeWidth="1.2" aria-hidden="true">
          <path d="M1 1l4 4M5 1L1 5" />
        </svg>
      </button>
      <button type="button" aria-label="しまう" className={styles.yellow} onClick={onClose}>
        <svg width="6" height="6" viewBox="0 0 6 6" stroke="#8A5A00" strokeWidth="1.2" aria-hidden="true">
          <path d="M0.5 3h5" />
        </svg>
      </button>
      <span className={styles.green} />
    </span>
  )
}

/** 1 行分の文字。打っている行なら、まだ確定していない文字と候補の窓も出す */
function Line({ frame, line }: { frame: AppFrame; line: number }) {
  const { predictions, candidates } = frame
  const choosing = candidates.length > 0
  return (
    <div className={styles.line}>
      <span className={frame.selected ? styles.selected : undefined}>{frame.lines[line]}</span>
      {line === frame.line && !frame.selected && (
        <>
          <span className={styles.composing}>
            <span className={choosing ? styles.choosing : styles.underline}>{frame.composing}</span>
            {choosing && <CandidateWindow items={candidates} selected={frame.candidate} className={styles.popup} />}
            {predictions.length > 0 && (
              <CandidateWindow
                // 出ている間は、打つたびに出直さない
                key="predictions"
                items={predictions}
                selected={frame.predicted}
                hint="Tab"
                className={styles.popup}
              />
            )}
          </span>
          {frame.caret && <Caret className={styles.caret} />}
        </>
      )}
    </div>
  )
}

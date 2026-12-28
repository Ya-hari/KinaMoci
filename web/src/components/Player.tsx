import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'
import { clockTime } from '../lib/format'
import { useReduced } from '../lib/playing'
import { player } from '../motion.config'
import styles from './Player.module.css'

const RATES = [1, 1.25, 1.5, 2, 0.75]
/** 矢印キーなどで動く秒数 */
const STEP = 5

/**
 * 動画の途中からの読み込み(Range)に応えないサーバーでは、飛ばす操作ができず、iPhone では再生もできない。
 * そのときは、全部を読み込んだものを返す。応えるサーバーなら null
 */
async function loadWhole(src: string, onProgress: (ratio: number) => void): Promise<Blob | null> {
  const response = await fetch(src, { headers: { range: 'bytes=0-' } })
  if (response.status !== 200 || !response.body) {
    await response.body?.cancel()
    return null
  }
  const size = Number(response.headers.get('content-length'))
  const chunks: Uint8Array<ArrayBuffer>[] = []
  let received = 0
  const reader = response.body.getReader()
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    chunks.push(value)
    received += value.length
    if (size > 0) onProgress(received / size)
  }
  return new Blob(chunks, { type: 'video/mp4' })
}

interface PlayerProps {
  src: string
  poster: string
  label: string
}

export function Player({ src, poster, label }: PlayerProps) {
  const box = useRef<HTMLDivElement>(null)
  const video = useRef<HTMLVideoElement>(null)
  const idleTimer = useRef(0)
  /** 読み込みの状態。最初に再生するときに 1 回だけ行う */
  const source = useRef<'none' | 'loading' | 'ready'>('none')
  /** 帯が隠れているときに、指でさわったか(帯を出すだけにする) */
  const revealing = useRef(false)

  const [started, setStarted] = useState(false)
  const [playing, setPlaying] = useState(false)
  const [waiting, setWaiting] = useState(false)
  const [idle, setIdle] = useState(false)
  const [dragging, setDragging] = useState(false)
  const [time, setTime] = useState(0)
  const [duration, setDuration] = useState(0)
  const [buffered, setBuffered] = useState(0)
  const [muted, setMuted] = useState(false)
  const [rate, setRate] = useState(1)
  const reduced = useReduced()

  const sync = () => {
    const element = video.current!
    setTime(element.currentTime)
    if (element.buffered.length > 0 && element.duration > 0) {
      setBuffered(element.buffered.end(element.buffered.length - 1) / element.duration)
    }
  }

  // 再生中は、バーをなめらかに動かす(タブが隠れている間は、ブラウザが止める)
  useEffect(() => {
    if (!playing) return
    let frame = requestAnimationFrame(function tick() {
      sync()
      frame = requestAnimationFrame(tick)
    })
    return () => cancelAnimationFrame(frame)
  }, [playing])

  useEffect(() => () => clearTimeout(idleTimer.current), [])

  /** さわったので、帯を出しておく時間を数え直す */
  const poke = () => {
    setIdle(false)
    clearTimeout(idleTimer.current)
    idleTimer.current = window.setTimeout(() => setIdle(true), player.idle)
  }

  const play = async () => {
    const element = video.current!
    if (source.current === 'loading') return
    if (source.current === 'none') {
      source.current = 'loading'
      setStarted(true)
      setWaiting(true)
      // 読めなかったときは、元の URL のまま流してみる
      const whole = await loadWhole(src, setBuffered).catch(() => null)
      if (whole) element.src = URL.createObjectURL(whole)
      source.current = 'ready'
      setWaiting(false)
    }
    // 読み込みに時間がかかると、ブラウザが再生を断ることがある。もう一度ボタンを押せば始まる
    await element.play().catch(() => {})
  }

  const toggle = () => {
    if (video.current!.paused) void play()
    else video.current!.pause()
    poke()
  }

  const seek = (to: number) => {
    const element = video.current!
    if (!element.duration) return
    element.currentTime = Math.min(element.duration, Math.max(0, to))
    setTime(element.currentTime)
  }

  const seekToPointer = ({ clientX, currentTarget }: PointerEvent) => {
    const { left, width } = currentTarget.getBoundingClientRect()
    seek(((clientX - left) / width) * duration)
  }

  const toggleMuted = () => {
    video.current!.muted = !video.current!.muted
  }

  const nextRate = () => {
    const next = RATES[(RATES.indexOf(rate) + 1) % RATES.length]!
    video.current!.defaultPlaybackRate = next
    video.current!.playbackRate = next
    setRate(next)
  }

  const toggleFullscreen = () => {
    const element = video.current as HTMLVideoElement & { webkitEnterFullscreen?: () => void }
    if (document.fullscreenElement) void document.exitFullscreen()
    else if (document.fullscreenEnabled) void box.current!.requestFullscreen().catch(() => {})
    // iPhone は、動画だけを全画面にできる
    else element.webkitEnterFullscreen?.()
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return
    poke()
    // ボタンの上の Space は、そのボタンを押す
    if (event.key === ' ' && event.target instanceof HTMLButtonElement) return
    const actions: Record<string, () => void> = {
      ' ': toggle,
      k: toggle,
      ArrowRight: () => seek(video.current!.currentTime + STEP),
      l: () => seek(video.current!.currentTime + STEP),
      ArrowLeft: () => seek(video.current!.currentTime - STEP),
      j: () => seek(video.current!.currentTime - STEP),
      m: toggleMuted,
      f: toggleFullscreen,
    }
    const action = actions[event.key.length === 1 ? event.key.toLowerCase() : event.key]
    if (!action) return
    event.preventDefault()
    event.stopPropagation()
    if (!event.repeat || event.key.startsWith('Arrow')) action()
  }

  const barShown = !playing || !idle || dragging
  const position = duration > 0 ? `${(time / duration) * 100}%` : '0%'

  return (
    <div
      ref={box}
      role="region"
      aria-label={label}
      tabIndex={0}
      className={`${styles.player} ${dragging ? styles.dragging : ''}`}
      style={barShown ? undefined : { cursor: 'none' }}
      onKeyDown={onKeyDown}
      onPointerMove={poke}
      onFocus={poke}
    >
      <video
        ref={video}
        src={src}
        poster={poster}
        preload="metadata"
        playsInline
        className={styles.video}
        onPointerDown={({ pointerType }) => {
          revealing.current = pointerType === 'touch' && !barShown
          poke()
        }}
        onClick={() => {
          if (!revealing.current) toggle()
        }}
        onPlay={() => setPlaying(true)}
        onPause={() => {
          setPlaying(false)
          sync()
        }}
        onLoadedMetadata={({ currentTarget }) => setDuration(currentTarget.duration)}
        onTimeUpdate={sync}
        onWaiting={() => setWaiting(true)}
        onPlaying={() => setWaiting(false)}
        onVolumeChange={({ currentTarget }) => setMuted(currentTarget.muted)}
      />

      <AnimatePresence initial={false}>
        {!playing && !waiting && (
          <motion.button
            type="button"
            aria-label="再生"
            className={styles.start}
            initial={{ opacity: 0, scale: 0.8 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.8 }}
            {...(reduced ? {} : { whileHover: { scale: 1.06 } })}
            transition={reduced ? { duration: 0 } : player.button}
            onClick={() => {
              toggle()
              // ボタンは消えるので、続けてキーで操作できるようにする
              box.current!.focus({ preventScroll: true })
            }}
          >
            <PlayIcon size={30} />
          </motion.button>
        )}
      </AnimatePresence>
      {waiting && <span role="status" aria-label="読み込んでいます" className={styles.waiting} />}

      {started && (
        <motion.div
          className={styles.bar}
          initial={{ opacity: 0, y: 8 }}
          animate={{ opacity: barShown ? 1 : 0, y: barShown ? 0 : 8 }}
          transition={reduced ? { duration: 0 } : player.bar}
          style={{ pointerEvents: barShown ? 'auto' : 'none' }}
        >
          <BarButton label={playing ? '一時停止' : '再生'} onClick={toggle}>
            {playing ? (
              <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <rect x="6" y="5" width="4.2" height="14" rx="1.2" />
                <rect x="13.8" y="5" width="4.2" height="14" rx="1.2" />
              </svg>
            ) : (
              <PlayIcon size={18} />
            )}
          </BarButton>
          <span className={styles.time}>
            {clockTime(time)} / {clockTime(duration)}
          </span>
          <div
            role="slider"
            tabIndex={0}
            aria-label="再生位置"
            aria-valuemin={0}
            aria-valuemax={Math.floor(duration)}
            aria-valuenow={Math.floor(time)}
            aria-valuetext={`${clockTime(time)} / ${clockTime(duration)}`}
            className={styles.track}
            onPointerDown={(event) => {
              event.currentTarget.setPointerCapture(event.pointerId)
              setDragging(true)
              seekToPointer(event)
            }}
            onPointerMove={(event) => {
              if (dragging) seekToPointer(event)
            }}
            onLostPointerCapture={() => {
              setDragging(false)
              poke()
            }}
          >
            <span className={styles.rail}>
              <span className={styles.buffered} style={{ width: `${buffered * 100}%` }} />
              <span className={styles.played} style={{ width: position }} />
            </span>
            <span className={styles.knob} style={{ left: position }} />
          </div>
          <span className={styles.rest}>-{clockTime(duration - time)}</span>
          <BarButton label={muted ? '音を出す' : '消音'} onClick={toggleMuted}>
            <svg {...STROKE} width="18" height="18">
              <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" fill="currentColor" />
              <path d={muted ? 'M16 9.5l5 5M21 9.5l-5 5' : 'M15.5 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11'} />
            </svg>
          </BarButton>
          <BarButton label={`再生の速さ ${rate} 倍`} onClick={nextRate} className={styles.rate}>
            {rate}×
          </BarButton>
          <BarButton label="全画面" onClick={toggleFullscreen}>
            <svg {...STROKE} width="17" height="17">
              <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
            </svg>
          </BarButton>
        </motion.div>
      )}
    </div>
  )
}

const STROKE = {
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 2,
  strokeLinecap: 'round',
  strokeLinejoin: 'round',
  'aria-hidden': true,
} as const

function PlayIcon({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M8 5.5v13a1 1 0 0 0 1.5.86l10.4-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5z" />
    </svg>
  )
}

interface BarButtonProps {
  children: ReactNode
  label: string
  onClick: () => void
  className?: string | undefined
}

function BarButton({ children, label, onClick, className = '' }: BarButtonProps) {
  return (
    <button type="button" aria-label={label} className={`${styles.button} ${className}`} onClick={onClick}>
      {children}
    </button>
  )
}

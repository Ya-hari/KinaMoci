/**
 * 動きの調整は、すべてここで行う。値を変えて保存すると、`bun run dev` の画面にすぐ出る。
 *
 * ばね(spring)の見方:
 * - stiffness … 強さ。大きいほど速く動く
 * - damping …… 止める力。小さいほど、はねる。目安の 2 * √(stiffness * mass) 以上なら、はねずに止まる
 * - mass ……… 重さ。大きいほど、ゆっくり動き出す
 */

/** 色の切り替えの印。伸びたりはねたりせず、スッと止まる(目安は 45.6) */
export const themeMark = { type: 'spring', stiffness: 520, damping: 46, mass: 1 } as const

/** スクロールで出てくるブロック */
export const reveal = {
  spring: { type: 'spring', stiffness: 130, damping: 22, mass: 1 },
  /** 何 px 下から出すか */
  distance: 28,
  /** 隣のブロックと、何秒ずらすか */
  stagger: 0.08,
  /** 画面の下から、どのくらい入ったら出すか */
  margin: '0px 0px -8% 0px',
} as const

/** 更新情報の「続きを読む」「閉じる」の高さ */
export const disclosure = { type: 'spring', stiffness: 210, damping: 30, mass: 1 } as const

/** ボタンとカード。乗せると浮き(マイナスが上)、押すと沈む。単位は px */
export const press = {
  spring: { type: 'spring', stiffness: 520, damping: 26, mass: 0.7 },
  button: { hover: -2, tap: 2 },
  card: { hover: -3, tap: 1 },
} as const

/** 慣性スクロール(マウスのホイールとトラックパッドだけ。指のスクロールにはかけない) */
export const inertia = {
  /** 1 コマで、残りの何割を進むか。大きいほど余韻が短い(1 で慣性なし) */
  lerp: 0.16,
  /** ホイール 1 回で進む量の倍率 */
  wheelMultiplier: 1,
} as const

/** 候補の窓の出方 */
export const popup = {
  from: { opacity: 0, y: -4, scale: 0.97 },
  to: { opacity: 1, y: 0, scale: 1 },
  transition: { duration: 0.14, ease: 'easeOut' },
} as const

/** ダウンロードのメニュー。行は上から少しずつ遅れて出る */
export const menu = {
  panel: { duration: 0.16, ease: 'easeOut' },
  row: { duration: 0.22, ease: [0.2, 0.8, 0.3, 1.2] },
  /** 隣の行と、何秒ずらすか */
  stagger: 0.045,
  /** ⌄ が回る速さ */
  arrow: { duration: 0.18 },
} as const

/** デスクトップの画面 */
export const desktop = {
  open: { duration: 0.34, ease: [0.16, 1, 0.3, 1] },
  close: { duration: 0.3, ease: [0.4, 0, 0.7, 0.2] },
  /** 開くとき、下の並びのアイコンが 2 回跳ねる */
  bounce: { y: [0, -16, 0, -6, 0], times: [0, 0.3, 0.55, 0.75, 1], duration: 0.62 },
  /** 下の並びのアイコンに乗せたとき */
  hover: { type: 'spring', stiffness: 520, damping: 22, mass: 0.7 },
  /** 隠し要素で、窓・下の並び・メニューバーの順に崩れ落ちるところ */
  fall: {
    window: { y: 560, rotate: 9, transition: { duration: 1.1, ease: [0.5, 0, 0.9, 0.4] } },
    dock: { y: 200, rotate: -6, transition: { duration: 1, ease: [0.5, 0, 0.9, 0.4], delay: 0.25 } },
    menuBar: { y: 620, rotate: 4, transition: { duration: 1, ease: [0.5, 0, 0.9, 0.4], delay: 0.45 } },
  },
} as const

/** 動画のプレーヤー */
export const player = {
  /** さわらないと、何 ms で操作の帯を隠すか */
  idle: 2200,
  bar: { duration: 0.3, ease: 'easeOut' },
  button: { duration: 0.25, ease: [0.2, 1.2, 0.4, 1] },
} as const

/** トップの打つ動きの速さ(2 で 2 倍の速さ) */
export const demoSpeed = 1

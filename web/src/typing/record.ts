import { align, mistakesOf } from './align'
import { buildKeyGraph } from './romaji'

/** 同意の文の版。送るものや使い方を変えたら上げる。古い版の同意で送られたものは受け取らない */
export const CONSENT_VERSION = '1.1'

/** 1 つのキー: [キー, 押した時刻, 離した時刻]。時刻は、その文が始まってからのミリ秒。離す前に終わったら null */
export type KeyRecord = [key: string, down: number, up: number | null]

/** 1 文の記録。お手本の文は変えることがあるので、番号ではなく読みで見分ける */
export interface SentenceRecord {
  reading: string
  keys: KeyRecord[]
}

export const OS_NAMES = ['windows', 'macos', 'linux', 'chromeos', 'android', 'ios', 'other'] as const
export type OsName = (typeof OS_NAMES)[number]

/** 送るもの。同意の画面の「送るもの」と、ロボットでないかの確認の結果(保存しない)だけ */
export interface Submission {
  id: string
  consentVersion: string
  os: OsName
  sentences: SentenceRecord[]
  robotToken: string
}

/** お手本とかけ離れた文か(ほかのところに打つつもりの文字かもしれない)。送らず、届いても受け取らない */
export function isFarFromModel({ reading, keys }: SentenceRecord): boolean {
  const { steps } = align(buildKeyGraph(reading), keys.map(([key]) => key))
  return mistakesOf(steps).length * 2 > keys.length
}

/** 送ってよい文だけを選ぶ */
export function sendable(sentences: readonly SentenceRecord[]): SentenceRecord[] {
  return sentences.filter((sentence) => sentence.keys.length > 0 && !isFarFromModel(sentence))
}

/** ブラウザの名乗り(User-Agent)から、OS の種類だけを取り出す */
export function osName(userAgent: string): OsName {
  if (/Android/.test(userAgent)) return 'android'
  if (/iPhone|iPad|iPod/.test(userAgent)) return 'ios'
  if (/CrOS/.test(userAgent)) return 'chromeos'
  if (/Windows/.test(userAgent)) return 'windows'
  if (/Mac OS X/.test(userAgent)) return 'macos'
  if (/Linux/.test(userAgent)) return 'linux'
  return 'other'
}

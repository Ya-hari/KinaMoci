import { CONSENT_VERSION, OS_NAMES, sendable, type KeyRecord, type SentenceRecord } from '../src/typing/record'
import { SECONDS_PER_SENTENCE, SENTENCES } from '../src/typing/sentences'

export interface TypingEnv {
  TYPING: D1Database
  TURNSTILE_SECRET: string
  IP_HASH_SECRET: string
}

const MINUTE = 60_000
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

/** 同じところから送れる回数。学校などで 1 つの IP アドレスを分け合うことがあるので、1 回だけにはしない */
const LIMITS = [
  { within: 10 * MINUTE, count: 3 },
  { within: 23 * HOUR, count: 20 },
]
/** Cron は 1 時間ごとなので、23 時間で消せば、どれも 1 日以内に消える */
const KEEP_SENDERS = 23 * HOUR
const KEEP_RECORDS_YEARS = 3

const MAX_BODY = 100_000
const MAX_KEYS = 150
const MAX_IDS = 100

const reply = (status: number) => new Response(null, { status, headers: { 'cache-control': 'no-store' } })

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null
const isId = (value: unknown): value is string =>
  typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value)
const isTime = (value: unknown, from: number, to: number): value is number =>
  Number.isInteger(value) && (value as number) >= from && (value as number) <= to

function parseKeys(value: unknown): KeyRecord[] | null {
  if (!Array.isArray(value) || value.length > MAX_KEYS) return null
  const limit = SECONDS_PER_SENTENCE * 1000
  const keys: KeyRecord[] = []
  let previous = 0
  for (const item of value as unknown[]) {
    if (!Array.isArray(item) || item.length !== 3) return null
    const [key, down, up] = item as unknown[]
    if (typeof key !== 'string' || !/^[a-z,.-]$/.test(key)) return null
    if (!isTime(down, previous, limit) || !(up === null || isTime(up, down, down + limit))) return null
    keys.push([key, down, up])
    previous = down
  }
  return keys
}

/** 決めた形のものだけを取り出す。知らない項目は、保存しないように捨てる */
export function parseSentences(value: unknown): SentenceRecord[] | null {
  if (!Array.isArray(value) || value.length > SENTENCES.length) return null
  const sentences: SentenceRecord[] = []
  for (const item of value as unknown[]) {
    if (!isObject(item)) return null
    const reading = SENTENCES.find((sentence) => sentence.reading === item['reading'])?.reading
    const keys = parseKeys(item['keys'])
    if (!reading || !keys || sentences.some((sentence) => sentence.reading === reading)) return null
    sentences.push({ reading, keys })
  }
  return sendable(sentences)
}

async function isHuman(token: string, secret: string): Promise<boolean> {
  const response = await fetch('https://challenges.cloudflare.com/turnstile/v0/siteverify', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ secret, response: token }),
  })
  const result: unknown = await response.json()
  return isObject(result) && result['success'] === true
}

async function hmac(key: ArrayBuffer | Uint8Array, text: string): Promise<ArrayBuffer> {
  const imported = await crypto.subtle.importKey('raw', key, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign'])
  return crypto.subtle.sign('HMAC', imported, new TextEncoder().encode(text))
}

/** IPv6 は 1 つの契約にたくさん割り当てられるので、前半(/64)だけを見る */
export function networkOf(ip: string): string {
  if (!ip.includes(':')) return ip
  const [head = '', tail] = ip.split('::')
  const front = head === '' ? [] : head.split(':')
  const back = tail ? tail.split(':') : []
  const groups = tail === undefined ? front : [...front, ...Array<string>(8 - front.length - back.length).fill('0'), ...back]
  return groups.slice(0, 4).map((group) => parseInt(group, 16).toString(16)).join(':')
}

/** 日ごとに変わる秘密を作り、それでハッシュにする。IP アドレスそのものは、D1 には残さない(アクセスの記録には、別に最長 7 日残る) */
export async function hashIp(ip: string, secret: string, now: number): Promise<string> {
  const daily = await hmac(new TextEncoder().encode(secret), new Date(now).toISOString().slice(0, 10))
  return Array.from(new Uint8Array(await hmac(daily, networkOf(ip))), (byte) => byte.toString(16).padStart(2, '0')).join('')
}

/** 回数の範囲なら、1 回と数えて true。数えるのと確かめるのを 1 つの文にして、同時に来ても超えないようにする */
async function countSender(db: D1Database, ipHash: string, now: number): Promise<boolean> {
  const conditions = LIMITS.map(() => '(SELECT COUNT(*) FROM typing_senders WHERE ip_hash = ? AND sent_at > ?) < ?')
  const result = await db
    .prepare(`INSERT INTO typing_senders (ip_hash, sent_at) SELECT ?, ? WHERE ${conditions.join(' AND ')}`)
    .bind(ipHash, now, ...LIMITS.flatMap(({ within, count }) => [ipHash, now - within, count]))
    .run()
  return result.meta.changes > 0
}

async function receive(body: Record<string, unknown>, ip: string, env: TypingEnv): Promise<Response> {
  const { id, consentVersion, robotToken } = body
  const os = OS_NAMES.find((name) => name === body['os'])
  const sentences = parseSentences(body['sentences'])
  if (!isId(id) || !os || !sentences?.length || consentVersion !== CONSENT_VERSION) return reply(400)
  if (typeof robotToken !== 'string' || robotToken.length > 2048) return reply(400)

  if (!(await isHuman(robotToken, env.TURNSTILE_SECRET))) return reply(403)
  const now = Date.now()
  if (!(await countSender(env.TYPING, await hashIp(ip, env.IP_HASH_SECRET, now), now))) return reply(429)
  await env.TYPING.prepare(
    'INSERT INTO typing_records (id, received_on, consent_version, os, sentences) VALUES (?, ?, ?, ?, ?)',
  )
    .bind(id, new Date(now).toISOString().slice(0, 10), consentVersion, os, JSON.stringify(sentences))
    .run()
  return reply(204)
}

/** 番号は推測できない長さなので、知っていることが、送った本人のブラウザであるしるしになる */
async function withdraw(body: Record<string, unknown>, env: TypingEnv): Promise<Response> {
  const { ids } = body
  if (!Array.isArray(ids) || ids.length === 0 || ids.length > MAX_IDS || !ids.every(isId)) return reply(400)
  await env.TYPING.prepare('DELETE FROM typing_records WHERE id IN (SELECT value FROM json_each(?))')
    .bind(JSON.stringify(ids))
    .run()
  return reply(204)
}

export async function typingApi(request: Request, env: TypingEnv): Promise<Response> {
  const { origin, pathname } = new URL(request.url)
  if (pathname !== '/api/typing/send' && pathname !== '/api/typing/withdraw') return reply(404)
  if (request.method !== 'POST') return reply(405)
  // ほかのサイトからは送れないようにする
  if (request.headers.get('origin') !== origin) return reply(403)
  if (Number(request.headers.get('content-length')) > MAX_BODY) return reply(413)

  let body: unknown
  try {
    const text = await request.text()
    if (text.length > MAX_BODY) return reply(413)
    body = JSON.parse(text)
  } catch {
    return reply(400)
  }
  if (!isObject(body)) return reply(400)
  if (pathname === '/api/typing/withdraw') return withdraw(body, env)
  return receive(body, request.headers.get('cf-connecting-ip') ?? 'unknown', env)
}

/** 期限の過ぎたものを消す。受け取った日は日付だけなので、1 日早めに消して、3 年を超えないようにする */
export async function purge(db: D1Database, now: number): Promise<void> {
  const oldest = new Date(now + DAY)
  oldest.setUTCFullYear(oldest.getUTCFullYear() - KEEP_RECORDS_YEARS)
  await db.batch([
    db.prepare('DELETE FROM typing_senders WHERE sent_at <= ?').bind(now - KEEP_SENDERS),
    db.prepare('DELETE FROM typing_records WHERE received_on <= ?').bind(oldest.toISOString().slice(0, 10)),
  ])
}

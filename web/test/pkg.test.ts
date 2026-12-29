import { Database } from 'bun:sqlite'
import { afterEach, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { ROUTES, routeProblems } from '../pkg/routes'

// Worker の型(@cloudflare/workers-types)は、テストで使う DOM の型とぶつかるので、型を読まずに読み込む
const WORKER: string = '../pkg/worker'
const worker = (await import(WORKER)).default as {
  fetch(request: Request, env: unknown, ctx: unknown): Promise<Response>
}
const MIGRATION = readFileSync(resolve(import.meta.dirname, '../pkg/migrations/0001_downloads.sql'), 'utf8')

const realFetch = globalThis.fetch
afterEach(() => void (globalThis.fetch = realFetch))

const DEB = '/apt/pool/main/k/kinamoci-ime/kinamoci-ime_1.1.0-1_amd64.deb'

/** 後ろの R2 の代わりに status を返し、数は本物の表(SQLite)に入れる */
function setup(status = 200, counting = 'on') {
  const database = new Database(':memory:')
  database.run(MIGRATION)
  const forwarded: Request[] = []
  let answer = new Response()
  globalThis.fetch = (async (request: Request) => {
    forwarded.push(request)
    return (answer = new Response(status === 304 ? null : 'file', { status }))
  }) as unknown as typeof fetch

  const waiting: Promise<unknown>[] = []
  let failsOpen = false
  const ctx = {
    waitUntil: (promise: Promise<unknown>) => void waiting.push(promise),
    passThroughOnException: () => void (failsOpen = true),
  }
  const env = {
    COUNTING: counting,
    DOWNLOADS: {
      prepare: (sql: string) => ({ bind: (file: string) => ({ run: async () => database.query(sql).run(file) }) }),
    },
  }
  return {
    database,
    open: async (path: string, init?: RequestInit) => {
      const request = new Request(`https://pkg.kinamoci.app${path}`, init)
      const response = await worker.fetch(request, env, ctx)
      await Promise.all(waiting)
      // 頼みも答えも、手を加えずに渡す
      expect(forwarded.at(-1)).toBe(request)
      expect(response).toBe(answer)
      expect(failsOpen).toBe(true)
      return response
    },
    counts: () => database.query('SELECT file, count FROM pkg_downloads ORDER BY file').values(),
  }
}

test('本体のファイルを、名前ごとに数える', async () => {
  const pkg = setup()
  await pkg.open(DEB)
  await pkg.open(DEB)
  await pkg.open('/apt/pool/main/k/kinamoci-ime/kinamoci-ime_1.1.0%7erc.1-1_amd64.deb')
  await pkg.open('/rpm/stable/x86_64/Packages/kinamoci-ime-1.1.0-1.x86_64.rpm')
  await pkg.open('/rpm/rc/x86_64/Packages/kinamoci-ime-1.1.0~rc.1-1.x86_64.rpm?a=b')
  await pkg.open('/packs/files/names/1/names.kmdic')
  expect(pkg.counts()).toEqual([
    ['kinamoci-ime-1.1.0-1.x86_64.rpm', 1],
    ['kinamoci-ime-1.1.0~rc.1-1.x86_64.rpm', 1],
    ['kinamoci-ime_1.1.0-1_amd64.deb', 2],
    ['kinamoci-ime_1.1.0~rc.1-1_amd64.deb', 1],
    ['packs/names/1', 1],
  ])
})

test('Range は、最初の部分のときだけ数える', async () => {
  const pkg = setup(206)
  for (const range of ['bytes=0-', 'bytes=0-999']) await pkg.open(DEB, { headers: { range } })
  expect(pkg.counts()).toEqual([['kinamoci-ime_1.1.0-1_amd64.deb', 2]])
  for (const range of ['bytes=1000-', 'bytes=10-19', 'bytes=-500', 'items=0-1']) await pkg.open(DEB, { headers: { range } })
  expect(pkg.counts()).toEqual([['kinamoci-ime_1.1.0-1_amd64.deb', 2]])
})

test('HEAD と、ファイルを渡さなかったときは数えない', async () => {
  const head = setup()
  await head.open(DEB, { method: 'HEAD' })
  expect(head.counts()).toEqual([])
  for (const status of [304, 404, 416, 500]) {
    const pkg = setup(status)
    await pkg.open(DEB)
    expect(pkg.counts()).toEqual([])
  }
})

test('オフのときは、ファイルを渡すだけで数えない', async () => {
  const pkg = setup(200, 'off')
  expect(await (await pkg.open(DEB)).text()).toBe('file')
  expect(pkg.counts()).toEqual([])
})

test('決まった形ではない名前は数えない', async () => {
  const pkg = setup()
  const paths = [
    '/apt/pool/main/k/kinamoci-ime/other_1.1.0-1_amd64.deb',
    '/apt/pool/main/k/kinamoci-ime/kinamoci-ime_1.1.0-1_amd64.deb.txt',
    '/packs/files/names/1/otaku.kmdic',
    '/packs/files/names/x/names.kmdic',
    '/apt/pool/%ff',
  ]
  for (const path of paths) await pkg.open(path)
  expect(pkg.counts()).toEqual([])
})

test('数えられなくても、ファイルは届く', async () => {
  const pkg = setup()
  pkg.database.run('DROP TABLE pkg_downloads')
  expect(await (await pkg.open(DEB)).text()).toBe('file')
})

test('4 つのルートが、どれも失敗オープンのときだけ通す', () => {
  const good = ROUTES.map((pattern) => ({ pattern, script: 'kinamoci-pkg', request_limit_fail_open: true }))
  const [first, ...rest] = good as [(typeof good)[0], ...typeof good]
  expect(routeProblems([{ pattern: 'kinamoci.app/*', script: 'kinamoci-web' }, ...good])).toEqual([])
  expect(routeProblems(rest)).toEqual([`${first.pattern}: ルートがありません`])
  expect(routeProblems([{ ...first, script: 'other' }, ...rest])).toHaveLength(1)
  expect(routeProblems([{ ...first, request_limit_fail_open: false }, ...rest])).toEqual([`${first.pattern}: 失敗クローズになっています`])
  // 値がないときに、よいことにしない
  expect(routeProblems([{ pattern: first.pattern, script: first.script }, ...rest])).toHaveLength(1)
})

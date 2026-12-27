import { expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'

// Worker の型は DOM の型とぶつかるので、型を読まずに読み込む(worker.test.ts と同じ)
const WORKER: string = '../worker/index'
const worker = (await import(WORKER)).default as { fetch(request: Request, env: unknown, ctx: unknown): Promise<Response> }

const open = async (country?: string, host = 'kinamoci.app') => {
  const request = new Request(`https://${host}/analytics.js`)
  Object.defineProperty(request, 'cf', { value: country === undefined ? undefined : { country } })
  return worker.fetch(request, { GA_MEASUREMENT_ID: 'G-TEST' }, {})
}
const body = async (country?: string, host?: string) => (await open(country, host)).text()

test('対象の国では、測定 ID を入れて、広告の機能を切って始める', async () => {
  for (const country of ['JP', 'US', 'TW']) {
    const script = await body(country)
    expect(script).toContain('https://www.googletagmanager.com/gtag/js?id=G-TEST')
    expect(script).toContain('allow_google_signals: false, allow_ad_personalization_signals: false')
  }
  expect((await open('JP')).headers.get('cache-control')).toBe('private, no-store')
})

test('EEA・イギリス・スイスと、国が分からないときと、ほかのドメインでは、空にする', async () => {
  const eea = 'AT BE BG CY CZ DE DK EE ES FI FR GR HR HU IE IT LT LU LV MT NL PL PT RO SE SI SK IS LI NO'.split(' ')
  expect(eea).toHaveLength(30)
  for (const country of [...eea, 'GB', 'CH', 'RE', 'T1', 'XX', '', undefined]) expect(await body(country)).toBe('')
  expect(await body('JP', 'localhost')).toBe('')
})

test('急ぎ打ちのページには入れず、ほかのページには入れる', () => {
  const html = (path: string) => readFileSync(`${import.meta.dir}/../${path}.html`, 'utf8')
  for (const path of ['index', 'guide', 'privacy', '404']) expect(html(path)).toContain('src="/analytics.js"')
  for (const path of ['typing', 'typing/result', 'typing/withdraw']) expect(html(path)).not.toContain('analytics')
})

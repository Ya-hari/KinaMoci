// 公開の前の確認。準備がそろう前に、うっかり数え始めないようにする
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const read = (path: string) => readFileSync(resolve(import.meta.dirname, path), 'utf8')

const config = read('cloudflare.config.ts')
const missing: string[] = []
if (!/bindings\.d1\(\{[^}]*\bid: '/.test(config)) missing.push('cloudflare.config.ts に、D1 の id がありません')
if (!config.includes("COUNTING: bindings.text('off')") && !read('../../PRIVACY.md').includes('pkg.kinamoci.app')) {
  missing.push('数える設定なのに、PRIVACY.md に pkg.kinamoci.app のことが書いてありません')
}

if (missing.length > 0) {
  console.error(`公開を止めました。\n${missing.map((line) => `- ${line}`).join('\n')}`)
  process.exit(1)
}

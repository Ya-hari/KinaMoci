// 4 つのルートが、どれも「失敗オープン」かを確かめる。違えば止めて知らせる。
// ルートを読むだけの API トークンを、環境変数 KINAMOCI_ROUTES_TOKEN で渡す(作り方は docs/pkg.md)。
// CLOUDFLARE_API_TOKEN にしないのは、cf がログインの代わりに使ってしまうため。トークンは、画面にもファイルにも出さない
import { type Route, routeProblems } from './routes.ts'

const ZONE_ID = '307bca22725a008a3ccde694f0acdebd' // kinamoci.app(秘密ではない)
const SETTINGS = '管理画面の Worker kinamoci-pkg → Settings → Domains & Routes で、4 つとも失敗オープン(続行)にしてください'

function stop(message: string): never {
  console.error(message)
  process.exit(1)
}

const token = process.env['KINAMOCI_ROUTES_TOKEN']
if (!token) stop(`失敗オープンかは未確認です(KINAMOCI_ROUTES_TOKEN がありません)。${SETTINGS}`)

const response = await fetch(`https://api.cloudflare.com/client/v4/zones/${ZONE_ID}/workers/routes`, {
  headers: { Authorization: `Bearer ${token}` },
  signal: AbortSignal.timeout(20_000),
}).catch(() => stop('失敗オープンかは未確認です(Cloudflare の API につながりません)'))
if (!response.ok) stop(`失敗オープンかは未確認です(Cloudflare の API の答え: ${response.status})。トークンの権限と期限を見てください`)

const { result } = (await response.json()) as { result: Route[] }
const problems = routeProblems(result)
if (problems.length > 0) stop(`${problems.map((line) => `- ${line}`).join('\n')}\n${SETTINGS}`)
console.log('4 つのルートは、どれも失敗オープンです')

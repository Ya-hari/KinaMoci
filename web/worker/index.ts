import { buildDownloads, buildSiteData, findDownload, REPOSITORY, REPOSITORY_URL, type GitHubRelease } from '../shared/releases'
import { analyticsScript } from './analytics'
import { purge, typingApi, type TypingEnv } from './typing'

interface Env extends TypingEnv {
  ASSETS: Fetcher
  SITE_DATA: KVNamespace
  GA_MEASUREMENT_ID: string
  /** あれば使う(公開の情報を読むだけのトークン)。なくても動くが、GitHub の回数の制限にかかりやすい */
  GITHUB_TOKEN?: string
}

const DATA_KEY = 'releases'
const DOWNLOADS_KEY = 'downloads'
const LOCK_KEY = 'refreshing'
const PAGE_SIZE = 100

async function fetchReleases(env: Env): Promise<GitHubRelease[]> {
  const headers: Record<string, string> = {
    accept: 'application/vnd.github+json',
    'user-agent': 'kinamoci-web',
    'x-github-api-version': '2022-11-28',
  }
  if (env.GITHUB_TOKEN) headers['authorization'] = `Bearer ${env.GITHUB_TOKEN}`

  const releases: GitHubRelease[] = []
  for (let page = 1; ; page++) {
    const response = await fetch(
      `https://api.github.com/repos/${REPOSITORY}/releases?per_page=${PAGE_SIZE}&page=${page}`,
      { headers },
    )
    if (!response.ok) throw new Error(`GitHub のリリースを読めませんでした: ${response.status}`)
    const items = await response.json<GitHubRelease[]>()
    releases.push(...items)
    if (items.length < PAGE_SIZE) return releases
  }
}

/** 読めなかったときは例外になり、前に保存したものが残る */
async function refresh(env: Env): Promise<void> {
  const releases = await fetchReleases(env)
  // 行き先を先に保存する(トップに出たカードの URL が、まだ引けないときがないように)
  await env.SITE_DATA.put(DOWNLOADS_KEY, JSON.stringify(buildDownloads(releases)))
  await env.SITE_DATA.put(DATA_KEY, JSON.stringify(buildSiteData(releases)))
}

/** 公開してすぐ、最初の Cron が動く前だけ使う。続けて見られても、読みに行くのは 1 分に 1 回 */
async function refreshOnce(env: Env): Promise<void> {
  if (await env.SITE_DATA.get(LOCK_KEY)) return
  await env.SITE_DATA.put(LOCK_KEY, '1', { expirationTtl: 60 })
  await refresh(env)
}

/** 短い URL から、GitHub のリリースのファイルそのものへ飛ばす。回数は GitHub が数える */
async function download(request: Request, env: Env): Promise<Response> {
  let saved = await env.SITE_DATA.get(DOWNLOADS_KEY)
  if (saved === null) {
    await refreshOnce(env).catch(() => {})
    saved = await env.SITE_DATA.get(DOWNLOADS_KEY)
  }
  // 行き先をまだ知らないときは、GitHub のページで選んでもらう
  const target = saved === null ? `${REPOSITORY_URL}/releases/latest` : findDownload(JSON.parse(saved), new URL(request.url).pathname)
  if (target === null) return env.ASSETS.fetch(request) // 404 のページ
  return new Response(null, { status: 302, headers: { location: target, 'cache-control': 'no-store' } })
}

export default {
  // トップと /download/ と /api/ と /analytics.js だけがここに来る(cloudflare.config.ts の runWorkerFirst)
  async fetch(request, env, ctx) {
    const { pathname } = new URL(request.url)
    if (pathname.startsWith('/download/')) return download(request, env)
    if (pathname.startsWith('/api/')) return typingApi(request, env)
    if (pathname === '/analytics.js') return analyticsScript(request, env.GA_MEASUREMENT_ID)

    // トップ。保存してある情報を HTML に入れて返す
    // HTML が同じでも中の情報は変わるので、「変わっていない(304)」を返さないようにする
    const headers = new Headers(request.headers)
    headers.delete('if-none-match')
    headers.delete('if-modified-since')
    const page = await env.ASSETS.fetch(new Request(request.url, { method: request.method, headers }))
    if (!page.headers.get('content-type')?.startsWith('text/html')) return page

    const data = await env.SITE_DATA.get(DATA_KEY)
    const response = new Response(page.body, page)
    response.headers.delete('etag')
    response.headers.delete('last-modified')
    if (data === null) {
      ctx.waitUntil(refreshOnce(env))
      return response
    }
    return new HTMLRewriter()
      .on('script#site-data', {
        element(element) {
          element.setInnerContent(data.replaceAll('<', '\\u003c'), { html: true })
        },
      })
      .transform(response)
  },

  async scheduled(_controller, env) {
    // 片方が失敗しても、もう片方は行う
    const results = await Promise.allSettled([refresh(env), purge(env.TYPING, Date.now())])
    for (const result of results) if (result.status === 'rejected') throw result.reason
  },
} satisfies ExportedHandler<Env>

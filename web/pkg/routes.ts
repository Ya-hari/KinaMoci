export const WORKER = 'kinamoci-pkg'

/** 本体のファイルがあるところだけ。一覧のファイル(InRelease、repomd.xml、index.json など)は R2 から直接出す */
export const ROUTES = ['apt/pool', 'rpm/stable/x86_64/Packages', 'rpm/rc/x86_64/Packages', 'packs/files'].map(
  (path) => `pkg.kinamoci.app/${path}/*`,
)

/** Cloudflare の API が返すルート。request_limit_fail_open が、管理画面の「失敗オープン」 */
export interface Route {
  pattern: string
  script?: string
  request_limit_fail_open?: boolean
}

/** 失敗オープンになっていないルートの説明。すべてよければ空 */
export function routeProblems(routes: Route[]): string[] {
  return ROUTES.flatMap((pattern) => {
    const route = routes.find((candidate) => candidate.pattern === pattern)
    if (!route) return [`${pattern}: ルートがありません`]
    if (route.script !== WORKER) return [`${pattern}: Worker ${WORKER} につながっていません`]
    if (route.request_limit_fail_open === true) return []
    if (route.request_limit_fail_open === false) return [`${pattern}: 失敗クローズになっています`]
    return [`${pattern}: 失敗オープンか、API の答えからは分かりません`]
  })
}

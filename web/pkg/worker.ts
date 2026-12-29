// pkg.kinamoci.app の本体のファイル(.deb・.rpm・辞書パック)の前に置き、落とされた回数を数える。設計は docs/dev/pkg.md の 6 章
interface Env {
  DOWNLOADS: D1Database
  /** 'on' のときだけ数える。ほかのときは、ファイルをそのまま渡すだけ */
  COUNTING: string
}

const VERSION = String.raw`\d+\.\d+\.\d+(?:~[a-z]+\.?\d+)?-\d+`
const PACKAGE = [
  new RegExp(String.raw`^/apt/pool/main/k/kinamoci-ime/(kinamoci-ime_${VERSION}_[a-z0-9]+\.deb)$`),
  new RegExp(String.raw`^/rpm/(?:stable|rc)/x86_64/Packages/(kinamoci-ime-${VERSION}\.x86_64\.rpm)$`),
]
const PACK = /^\/packs\/files\/([a-z0-9-]+)\/(\d+)\/\1\.kmdic$/

/** 表に残す名前。決まった形のファイルでなければ null */
function fileName(url: string): string | null {
  let path
  try {
    // apt は、版の「~」を %7e にして頼むことがある
    path = decodeURIComponent(new URL(url).pathname)
  } catch {
    return null
  }
  for (const pattern of PACKAGE) {
    const name = pattern.exec(path)?.[1]
    if (name) return name
  }
  const pack = PACK.exec(path)
  return pack && `packs/${pack[1]}/${pack[2]}`
}

/** ファイルを落とし始めた頼みか。続きの読み込みや、分けた読み込みの 2 つ目からは数えない */
function isStart(request: Request, response: Response): boolean {
  if (request.method !== 'GET' || (response.status !== 200 && response.status !== 206)) return false
  const range = request.headers.get('range')
  return range === null || /^bytes=\s*0+-/i.test(range)
}

export default {
  async fetch(request, env, ctx) {
    // この Worker が失敗しても、後ろの R2 からそのまま出す
    ctx.passThroughOnException()
    const response = await fetch(request)

    const file = env.COUNTING === 'on' && isStart(request, response) ? fileName(request.url) : null
    if (file !== null) {
      const add = env.DOWNLOADS.prepare(
        'INSERT INTO pkg_downloads (file, count) VALUES (?1, 1) ON CONFLICT (file) DO UPDATE SET count = count + 1',
      ).bind(file)
      // 数えられなくても、ファイルは届ける
      ctx.waitUntil(add.run().catch(() => {}))
    }
    return response
  },
} satisfies ExportedHandler<Env>

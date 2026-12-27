/** Google アナリティクスを使うドメイン。手元やほかのドメインでは使わない */
const HOST = 'kinamoci.app'

/** Google アナリティクスを読み込まない国と地域。変えるときは PRIVACY.md も直す */
const EXCLUDED: ReadonlySet<string> = new Set([
  // EU
  ...['AT', 'BE', 'BG', 'CY', 'CZ', 'DE', 'DK', 'EE', 'ES', 'FI', 'FR', 'GR', 'HR', 'HU'],
  ...['IE', 'IT', 'LT', 'LU', 'LV', 'MT', 'NL', 'PL', 'PT', 'RO', 'SE', 'SI', 'SK'],
  // EU のほかの EEA(アイスランド、リヒテンシュタイン、ノルウェー)、イギリス、スイス
  ...['IS', 'LI', 'NO', 'GB', 'CH'],
  // 上の国の一部だが、国コードが別の地域(フランスの海外県など、オーランド、スヴァールバル、ジブラルタル、王室属領)
  ...['GP', 'MQ', 'GF', 'RE', 'YT', 'MF', 'BL', 'PM', 'AX', 'SJ', 'GI', 'GG', 'JE', 'IM'],
])

/** 国が分からないとき(Tor の T1 も)は、読み込まないほうにする */
export function allowsAnalytics(country: unknown): boolean {
  return typeof country === 'string' && /^[A-Z]{2}$/.test(country) && country !== 'XX' && !EXCLUDED.has(country)
}

/** ページで動くコード。広告の機能は使わない */
const loader = (id: string) => `window.dataLayer = window.dataLayer || []
function gtag() { dataLayer.push(arguments) }
gtag('js', new Date())
gtag('config', ${JSON.stringify(id)}, { allow_google_signals: false, allow_ad_personalization_signals: false })
const tag = document.createElement('script')
tag.async = true
tag.src = ${JSON.stringify(`https://www.googletagmanager.com/gtag/js?id=${id}`)}
document.head.append(tag)
`

/** Google アナリティクスを始めるスクリプト。使わない国の人には、空のものを返す */
export function analyticsScript(request: Request, id: string): Response {
  const allowed = new URL(request.url).hostname === HOST && allowsAnalytics(request.cf?.country)
  return new Response(allowed ? loader(id) : '', {
    headers: {
      'content-type': 'text/javascript; charset=utf-8',
      // 国によって中身が違うので、どこにも残さない
      'cache-control': 'private, no-store',
      'x-content-type-options': 'nosniff',
    },
  })
}

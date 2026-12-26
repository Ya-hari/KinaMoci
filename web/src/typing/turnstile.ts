/** Turnstile(Cloudflare の、ロボットでないかの確認)。結果のページを開いたときに読み込む */
const SCRIPT = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit'

/** 公開してよい鍵(kinamoci.app と kinamoci.skyia.jp だけで使える)。手元では、いつも通るテスト用の鍵に替える */
const SITE_KEY: string = import.meta.env['VITE_TURNSTILE_SITE_KEY'] ?? '0x4AAAAAAG3C9q6PgIvpkoV3'

interface Turnstile {
  render(
    element: HTMLElement,
    options: {
      sitekey: string
      language: string
      theme: 'light' | 'dark' | 'auto'
      callback(token: string): void
      'error-callback'(): void
      'expired-callback'(): void
      'timeout-callback'(): void
    },
  ): string
  reset(id: string): void
  remove(id: string): void
}

let loading: Promise<Turnstile> | null = null

function load(): Promise<Turnstile> {
  loading ??= new Promise((done, fail) => {
    const script = document.createElement('script')
    script.src = SCRIPT
    script.onload = () => done((window as unknown as { turnstile: Turnstile }).turnstile)
    script.onerror = () => {
      loading = null
      script.remove()
      fail(new Error('Turnstile を読み込めませんでした'))
    }
    document.head.append(script)
  })
  return loading
}

export interface RobotCheck {
  /** 札を使ったあとに、次の札をもらうために、確認をやり直す */
  reset(): void
  remove(): void
}

/**
 * 確認を出す。通るたびに、サーバーで確かめるための札を onToken に渡す。
 * 札が切れたり、確認に失敗したりしたら、null を渡す
 */
export async function showRobotCheck(element: HTMLElement, onToken: (token: string | null) => void): Promise<RobotCheck> {
  const turnstile = await load()
  const theme = document.documentElement.dataset['theme']
  const clear = () => onToken(null)
  const id = turnstile.render(element, {
    sitekey: SITE_KEY,
    language: 'ja',
    theme: theme === 'light' || theme === 'dark' ? theme : 'auto',
    callback: onToken,
    'error-callback': clear,
    'expired-callback': clear,
    'timeout-callback': clear,
  })
  return {
    reset() {
      clear()
      turnstile.reset(id)
    },
    remove() {
      turnstile.remove(id)
    },
  }
}

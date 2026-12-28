// 描く前に色を決める(ちらつかせないため、HTML から直接読み込む)。選ぶところは src/lib/theme.ts
try {
  const theme = localStorage.getItem('kinamoci-theme')
  if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme
} catch {
  // 保存した値を読めないブラウザでは、自動のまま
}

// JS や CSS が読めないとき(デプロイの切り替わりなど)に、真っ白のままにしない。
// ブラウザは「ない(404)」という答えも覚えるので、キャッシュを使わずに取り直してから、1 回だけ読み直す。それでもだめなら案内を出す。
// 古い HTML もこのファイルは読むので、ここに置く
{
  const MARK = 'kinamoci-reloaded'
  /** HTML に書いてある JS と CSS。あとから JS が足すもの(分割した書体など)は、なくても読めるので見ない */
  let files = null
  let failed = false

  // defer の JS が動き出す前に集める
  const collected = new Promise((resolve) => {
    document.addEventListener('readystatechange', () => {
      if (files) return
      files = [...document.querySelectorAll('script[src*="/assets/"], link[href*="/assets/"]:is([rel="stylesheet"], [rel="modulepreload"])')]
      resolve()
    })
  })

  const reload = async () => {
    await collected
    const options = { cache: 'reload', signal: AbortSignal.timeout?.(10000) }
    await Promise.allSettled(files.map((file) => fetch(file.src || file.href, options).then((response) => response.blob())))
    location.reload()
  }

  /** まだ読み直していなければ、印を付けて true。印を残せないブラウザでは、くり返さないように false */
  const markOnce = () => {
    try {
      if (sessionStorage.getItem(MARK)) return false
      sessionStorage.setItem(MARK, '1')
      return sessionStorage.getItem(MARK) === '1'
    } catch {
      return false
    }
  }

  // CSS が読めていなくても見えるように、見た目はここで決める
  const showNotice = () => {
    const { theme } = document.documentElement.dataset
    const dark = theme === 'dark' || (theme !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)
    const [background, ink, accent, link] = dark
      ? ['#1C1714', '#F1E8DA', '#A24A4A', '#E58A7A']
      : ['#F2ECE2', '#231C18', '#8A3B3B', '#8A3B3B']

    const notice = document.createElement('div')
    notice.setAttribute('role', 'alert')
    notice.style.cssText = `padding: 48px 24px; background: ${background}; color: ${ink}; font: 16px/1.8 system-ui, sans-serif; text-align: center`
    const text = document.createElement('p')
    text.textContent = 'ページを読み込めませんでした。'
    text.style.cssText = 'margin: 0 0 16px; font-weight: 700'
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = 'ページを読み直す'
    button.style.cssText = `padding: 10px 20px; border: none; border-radius: 6px; background: ${accent}; color: #FFFFFF; font: inherit; font-weight: 700; cursor: pointer`
    button.addEventListener('click', () => {
      button.disabled = true
      button.textContent = '読み直しています'
      void reload()
    })
    const release = document.createElement('a')
    release.href = 'https://github.com/Ya-hari/KinaMoci-ime/releases/latest'
    release.textContent = 'GitHub のリリース'
    release.style.color = link
    const other = document.createElement('p')
    other.style.margin = '16px 0 0'
    other.append(release)
    notice.append(text, button, other)

    // 何も描けていないときは、画面いっぱいに出す
    if (!document.getElementById('root')?.hasChildNodes()) {
      document.body.style.margin = '0'
      notice.style.cssText += '; box-sizing: border-box; min-height: 100vh; display: flex; flex-direction: column; align-items: center; justify-content: center'
    }
    document.body.prepend(notice)
  }

  // 読み込みの失敗は上に伝わらないので、capture で受ける
  addEventListener(
    'error',
    async ({ target }) => {
      if (failed || !(target instanceof HTMLScriptElement || target instanceof HTMLLinkElement)) return
      await collected
      if (failed || !files.includes(target)) return
      failed = true
      if (markOnce()) void reload()
      else showNotice()
    },
    true,
  )

  // 無事に読めたら印を消す。次のデプロイのときに、また 1 回だけ読み直せるように
  addEventListener('load', () => {
    if (failed) return
    try {
      sessionStorage.removeItem(MARK)
    } catch {
      // 残せないブラウザでは、消すものもない
    }
  })
}

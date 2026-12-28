import '@fontsource/ibm-plex-mono/latin-400.css'
import '@fontsource/ibm-plex-mono/latin-500.css'
import '@fontsource/ibm-plex-sans/latin-400.css'
import '@fontsource/ibm-plex-sans/latin-500.css'
import '@fontsource/ibm-plex-sans/latin-700.css'
import '@fontsource/rethink-sans/latin-800.css'
import 'lenis/dist/lenis.css'
import '../../.fonts/fonts.css'
import '../styles/global.css'
import { MotionConfig } from 'motion/react'
import { StrictMode, useLayoutEffect, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import { startInertia } from './inertia'

function Page({ children }: { children: ReactNode }) {
  // 中身はあとから描くので、/#news のように開いたときの移動は、自分で行う
  useLayoutEffect(() => {
    const id = decodeURIComponent(location.hash.slice(1))
    if (id) document.getElementById(id)?.scrollIntoView()
  }, [])
  return <MotionConfig reducedMotion="user">{children}</MotionConfig>
}

export function mount(page: ReactNode): void {
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <Page>{page}</Page>
    </StrictMode>,
  )
  startInertia()
  // 絞ったフォントにない字(あとから出たリリースの説明など)のため。字の範囲の一覧だけでも大きいので、表示を待たせない
  void import('../styles/japanese-font')
}

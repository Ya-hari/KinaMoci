import { REPOSITORY_URL } from '../../shared/releases'
import styles from './Header.module.css'
import { Logo } from './Logo'
import { ThemeSwitch } from './ThemeSwitch'

export type Section = 'guide' | 'typing' | 'privacy'

interface Item {
  label: string
  href: string
  section?: Section
}

// どのページでも同じ項目。トップの見出しへは「/#…」で飛ぶ(トップの中では、そのページの中で動くだけ)
const ITEMS: Item[] = [
  { label: 'できること', href: '/#features' },
  { label: 'ダウンロード', href: '/#install' },
  { label: '使い方', href: '/guide', section: 'guide' },
  { label: 'タイピング', href: '/typing', section: 'typing' },
  { label: 'よくある質問', href: '/#faq' },
  { label: 'プライバシー', href: '/privacy', section: 'privacy' },
  { label: 'GitHub', href: REPOSITORY_URL },
]

interface HeaderProps {
  /** トップのページ。ロゴを押すと、ページの先頭に戻る */
  top?: boolean
  current?: Section
}

export function Header({ top = false, current }: HeaderProps) {
  return (
    <header>
      <div className={styles.inner}>
        <a href={top ? '#top' : '/'} aria-label="KinaMoci トップへ" className={styles.brand}>
          <Logo />
          <span className={styles.name}>KinaMoci</span>
        </a>
        <nav aria-label="メイン" className={styles.nav}>
          {ITEMS.map(({ label, href, section }) => (
            <a key={label} href={href} aria-current={section && section === current ? 'page' : undefined}>
              {label}
            </a>
          ))}
        </nav>
        <ThemeSwitch />
      </div>
    </header>
  )
}

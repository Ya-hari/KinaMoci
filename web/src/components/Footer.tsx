import { REPOSITORY_URL } from '../../shared/releases'
import styles from './Footer.module.css'
import { Logo } from './Logo'

const DISCORD_URL = 'https://discord.gg/uE2gZWPnQY'

export function Footer() {
  return (
    <footer className={styles.footer}>
      <div className={styles.inner}>
        <span className={styles.license}>
          <span className={styles.name}>
            <Logo />
            KinaMoci
          </span>
          ライセンス: MIT または Apache-2.0
        </span>
        <nav aria-label="フッター" className={styles.links}>
          <a href="/guide">使い方</a>
          <a href="/typing">タイピング</a>
          <a href={REPOSITORY_URL}>GitHub</a>
          <a href={DISCORD_URL}>Discord</a>
          <a href={`${REPOSITORY_URL}/issues`}>不具合の報告</a>
          <a href={`${REPOSITORY_URL}/releases`}>リリース</a>
          <a href="/privacy">プライバシーポリシー</a>
        </nav>
      </div>
    </footer>
  )
}

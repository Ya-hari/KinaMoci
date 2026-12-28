import styles from './Notice.module.css'

/** プライバシーポリシーを 2.0〜2.5 に改めたお知らせ。この日を過ぎたら出さない */
const UNTIL = new Date('2027-01-16T00:00:00+09:00')

/** wrapper を渡すと、その箱ごと出す(期限を過ぎたら、箱の余白も残さない) */
export function Notice({ wrapper }: { wrapper?: string }) {
  if (Date.now() >= UNTIL.getTime()) return null
  const notice = (
    <aside aria-label="お知らせ" className={styles.notice}>
      12 月 26 日に、プライバシーポリシーを版 2.0 に改めました。読みやすく書き直し、急ぎ打ちの結果のページでは、ロボットでないかの確認(Turnstile)を最初から出すようにしました。続く版 2.1 では、0.7.0 から入る音声入力と zenz の補正のことを足しました。12 月 27 日の版 2.2 からは、サイトのアクセスの記録(IP アドレスなど)を最長 7 日残します。同じ日の版 2.3 からは、急ぎ打ちのほかのページで Google アナリティクスを使います(EU などを除く)。版 2.4 では、アクセスの記録に残るもの(推定した場所など)を、くわしく書き直しました。12 月 28 日の版 2.5 では、1.1.0 から辞書パックと Linux のパッケージを pkg.kinamoci.app で配ることと、落とされた回数をファイルごとに数えること(だれが落としたかは残しません)などを足しました。くわしくは
      <a href="/privacy">プライバシーポリシー</a>を見てください。
    </aside>
  )
  return wrapper ? <div className={wrapper}>{notice}</div> : notice
}

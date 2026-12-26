import { useState } from 'react'
import { ActionButton } from '../components/Button'
import { Footer } from '../components/Footer'
import { Header } from '../components/Header'
import { sentIds, withdraw } from '../typing/send'
import styles from './Withdraw.module.css'

/** 番号はドメインごとに残るので、移転前に送った記録は、前のサイトでしか取り消せない */
const MOVED = location.hostname === 'kinamoci.app'

/** 送った記録の取り消し。送ったブラウザに残した番号を使う */
export function Withdraw() {
  const [count] = useState(() => sentIds().length)
  const [state, setState] = useState<'ready' | 'working' | 'done' | 'failed'>('ready')

  const submit = async () => {
    setState('working')
    await withdraw().then(
      () => setState('done'),
      () => setState('failed'),
    )
  }

  return (
    <>
      <Header current="typing" />
      <main className={styles.main}>
        <h1>送った記録の取り消し</h1>
        {count === 0 ? (
          <>
            <p>このブラウザから送った記録はありません。</p>
            {MOVED && (
              <p>
                kinamoci.skyia.jp から送った記録は、
                <a href="https://kinamoci.skyia.jp/typing/withdraw">前のサイトの取り消しのページ</a>から取り消せます。
              </p>
            )}
          </>
        ) : state === 'done' ? (
          <p role="status">取り消しました。受け取った記録を消しました。</p>
        ) : (
          <>
            <p>このブラウザから送った記録が {count} 回分あります。取り消すと、全部消えて、元に戻せません。</p>
            {state === 'failed' && <p role="alert">取り消せませんでした。もう一度押してください。</p>}
            <ActionButton look="primary" disabled={state === 'working'} onClick={() => void submit()}>
              取り消す
            </ActionButton>
          </>
        )}
        <a href="/typing">急ぎ打ちへ</a>
      </main>
      <Footer />
    </>
  )
}

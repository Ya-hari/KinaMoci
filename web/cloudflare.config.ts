import { bindings, defineConfig, triggers } from 'cf/config'
import * as entrypoint from './worker/index.ts' with { type: 'cf-worker' }

export default defineConfig({
  worker: {
    name: 'kinamoci-web',
    compatibilityDate: '2026-12-01',
    entrypoint,
    // kinamoci.app が正式。kinamoci.skyia.jp は、kinamoci.app へ転送するのと、古いほうから送った人の取り消しのために残す
    domains: ['kinamoci.app', 'kinamoci.skyia.jp'],
    workersDev: false,
    previewUrls: false,
    assets: {
      // トップ(リリースの情報を HTML に入れる)と、ダウンロードの短い URL と、急ぎ打ちの記録の受け取りと、Google アナリティクスを始めるスクリプト(国で分ける)だけ Worker を通す。ほかは静的なファイルのまま配る
      runWorkerFirst: ['/', '/download/*', '/api/*', '/analytics.js'],
      htmlHandling: 'auto-trailing-slash',
      notFoundHandling: '404-page',
    },
    // 1 時間ごとに、GitHub のリリースを読み、期限の過ぎた急ぎ打ちの記録を消す
    triggers: [triggers.scheduled({ schedule: '17 * * * *' })],
    // Worker が動いたときのアクセスの記録を残す(IP アドレスも入る)。変えるときは、プライバシーポリシーの「公式サイト」と「急ぎ打ち」も直す
    observability: { enabled: true, logs: { enabled: true, invocationLogs: true }, traces: { enabled: false } },
    logpush: false,
    env: {
      ASSETS: bindings.assets(),
      // リリースの情報とダウンロード数の置き場所。id を書かないと、画面で設定を変えたあとの公開が止まる
      SITE_DATA: bindings.kv({ id: 'a69a662e4bbe46eaa2a9fa1de07c7cdb' }),
      // 急ぎ打ちの記録。表は migrations/ で作る
      TYPING: bindings.d1({ id: 'e00b376b-94e0-45e3-98ba-09c121885b68', name: 'kinamoci-typing' }),
      // Google アナリティクス 4 の測定 ID(ページに出るので、秘密ではない)
      GA_MEASUREMENT_ID: bindings.text('G-2WJ2HTY8YF'),
      TURNSTILE_SECRET: bindings.secret(),
      IP_HASH_SECRET: bindings.secret(),
    },
  },
})

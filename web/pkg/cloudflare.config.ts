import { bindings, defineConfig, triggers } from 'cf/config'
import { ROUTES, WORKER } from './routes.ts'
import * as entrypoint from './worker.ts' with { type: 'cf-worker' }

export default defineConfig({
  worker: {
    name: WORKER,
    compatibilityDate: '2026-12-01',
    entrypoint,
    // ルートを変えたら、bun run deploy:pkg --routes で公開し、管理画面で「失敗オープン」に直す(ここには書けない)
    triggers: ROUTES.map((pattern) => triggers.fetch({ pattern, zone: 'kinamoci.app' })),
    workersDev: false,
    previewUrls: false,
    // 新しい Worker は、書かないとアクセスの記録(IP アドレスも入る)が残るので、必ず切っておく
    observability: { enabled: false, logs: { enabled: false, invocationLogs: false }, traces: { enabled: false } },
    logpush: false,
    env: {
      // 急ぎ打ちの記録に触れないように、サイトとは別のデータベースにする(id がないと check-deploy.ts が公開を止める)
      DOWNLOADS: bindings.d1({ id: '9e9220ad-e830-47a2-82f6-bb6c3c0f2826', name: 'kinamoci-pkg' }),
      // 数えるか。止めるときは 'off' にして、もう一度公開する
      COUNTING: bindings.text('on'),
    },
  },
})

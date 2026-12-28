import { bindings, defineConfig, triggers } from 'cf/config'
import * as entrypoint from './worker.ts' with { type: 'cf-worker' }

/** 本体のファイルがあるところだけ。一覧のファイル(InRelease、repomd.xml、index.json など)は R2 から直接出す */
const ROUTES = ['apt/pool', 'rpm/stable/x86_64/Packages', 'rpm/rc/x86_64/Packages', 'packs/files']

export default defineConfig({
  worker: {
    name: 'kinamoci-pkg',
    compatibilityDate: '2026-12-01',
    entrypoint,
    // 公開したら、ルートごとに管理画面で「Fail open」にする(ここには書けない)
    triggers: ROUTES.map((path) => triggers.fetch({ pattern: `pkg.kinamoci.app/${path}/*`, zone: 'kinamoci.app' })),
    workersDev: false,
    previewUrls: false,
    // 新しい Worker は、書かないとアクセスの記録(IP アドレスも入る)が残るので、必ず切っておく
    observability: { enabled: false, logs: { enabled: false, invocationLogs: false }, traces: { enabled: false } },
    logpush: false,
    env: {
      // 急ぎ打ちの記録に触れないように、サイトとは別のデータベースにする。作ったら id を足す(ないと check-deploy.ts が公開を止める)
      DOWNLOADS: bindings.d1({ name: 'kinamoci-pkg' }),
      // 数えるか。プライバシーポリシーの版 2.5 を公開するまでは 'off' にしておく
      COUNTING: bindings.text('off'),
    },
  },
})

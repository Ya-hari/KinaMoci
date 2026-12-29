// pkg の Worker を公開する。
//   bun run deploy:pkg            版を上げて切り替えるだけ。ルートに触らない
//   bun run deploy:pkg --routes   ルートとログの設定も書き換える。ルートは「失敗クローズ」に戻るので、管理画面で直す
//   どちらも --dry-run を付けると、公開しない
// cf deploy は、公開のたびにルートを設定の内容で置き換える。設定には「失敗オープン」を書けない
// (https://github.com/cloudflare/workers-sdk/issues/17151)
import { WORKER } from './routes.ts'

const unknown = process.argv.slice(2).filter((option) => option !== '--routes' && option !== '--dry-run')
if (unknown.length > 0) {
  console.error(`知らない引数です: ${unknown.join(' ')}`)
  process.exit(1)
}
const dryRun = process.argv.includes('--dry-run') ? ['--dry-run'] : []

/** web/pkg で動かし、出力を画面に出しながら返す。失敗したら、そこで止める */
async function run(...command: string[]): Promise<string> {
  const child = Bun.spawn(command, { cwd: import.meta.dirname, stdout: 'pipe', stderr: 'inherit' })
  let output = ''
  const decoder = new TextDecoder()
  for await (const chunk of child.stdout) {
    process.stdout.write(chunk)
    output += decoder.decode(chunk, { stream: true })
  }
  if ((await child.exited) !== 0) {
    console.error(`止まりました: ${command.slice(0, 5).join(' ')}`)
    process.exit(1)
  }
  return output
}

await run('bun', 'check-deploy.ts')
await run('bun', 'x', 'vite', 'build')

if (process.argv.includes('--routes')) {
  await run('bun', 'x', 'cf', 'deploy', '--prebuilt', ...dryRun)
} else {
  const uploaded = await run('bun', 'x', 'cf', 'workers', 'versions', 'create', '--prebuilt', ...dryRun)
  const version = dryRun.length > 0 ? '00000000-0000-0000-0000-000000000000' : /Version ID:\s*([0-9a-f-]{36})/.exec(uploaded)?.[1]
  if (!version) {
    console.error('版は上がりましたが、ID を読めませんでした。まだ切り替えていません')
    process.exit(1)
  }
  const versions = JSON.stringify([{ version_id: version, percentage: 100 }])
  await run('bun', 'x', 'cf', 'workers', 'deployments', 'create', '--worker', WORKER, '--strategy', 'percentage', '--versions', versions, ...dryRun)
}

if (dryRun.length === 0) {
  console.log('公開しました。続けて、ルートを確かめます')
  await run('bun', 'check-routes.ts')
}

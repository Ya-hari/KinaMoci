import { cloudflare } from '@cloudflare/vite-plugin'
import react from '@vitejs/plugin-react'
import { resolve } from 'node:path'
import { defineConfig } from 'vite'
import { fontsourceCss, staticFiles } from './build/assets.ts'
import { documents } from './build/documents.ts'
import { fonts } from './build/fonts.ts'
import { sitemap } from './build/sitemap.ts'

const page = (path: string) => resolve(import.meta.dirname, path)

export default defineConfig({
  plugins: [documents(), fonts(), fontsourceCss(), staticFiles(), sitemap(), react(), cloudflare()],
  build: {
    // フォントを CSS に埋め込まない(要る字の分だけ読み込ませる)
    assetsInlineLimit: 0,
  },
  // ロゴは、リポジトリの assets/brand を使う
  server: { fs: { allow: ['..'] } },
  environments: {
    client: {
      build: {
        license: { fileName: 'licenses/libraries.md' },
        rolldownOptions: {
          input: {
            top: page('index.html'),
            typing: page('typing.html'),
            result: page('typing/result.html'),
            withdraw: page('typing/withdraw.html'),
            guide: page('guide.html'),
            privacy: page('privacy.html'),
            notfound: page('404.html'),
          },
        },
      },
    },
  },
})

import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Plugin } from 'vite'

const WEB = resolve(import.meta.dirname, '..')
const FONTS = ['ibm-plex-sans-jp', 'ibm-plex-sans', 'ibm-plex-mono', 'rethink-sans']

/**
 * 今のブラウザはどれも woff2 を読めるので、同じ字の woff は配らない。
 * 読み込むまでの間は、代わりのフォントを出さない(あとで差し替わって、文字の形が変わって見えるため)
 */
export function fontsourceCss(): Plugin {
  return {
    name: 'kinamoci:fontsource-css',
    enforce: 'pre',
    transform: {
      filter: { id: /@fontsource[\\/].*\.css$/ },
      handler: (code) => ({
        code: code
          .replace(/,\s*url\([^)]*\.woff\)\s*format\(['"]woff['"]\)/g, '')
          .replaceAll('font-display: swap', 'font-display: block'),
        map: null,
      }),
    },
  }
}

/** 共有用の画像と、フォントのライセンス(OFL。フォントと一緒に配る決まり)を、決まった名前で置く */
export function staticFiles(): Plugin {
  return {
    name: 'kinamoci:static-files',
    apply: 'build',
    applyToEnvironment: (environment) => environment.name === 'client',
    generateBundle() {
      this.emitFile({
        type: 'asset',
        fileName: 'og.png',
        source: readFileSync(resolve(WEB, '../assets/brand/og.png')),
      })
      this.emitFile({
        type: 'asset',
        fileName: 'licenses/fonts.txt',
        source: FONTS.map((font) => {
          const license = readFileSync(resolve(WEB, `node_modules/@fontsource/${font}/LICENSE`), 'utf8')
          return `==== ${font} ====\n\n${license.trim()}\n`
        }).join('\n'),
      })
    },
  }
}

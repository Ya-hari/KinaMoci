import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Plugin } from 'vite'

const ROBOTS_PATH = resolve(import.meta.dirname, '../public/robots.txt')

/**
 * ページの HTML から sitemap.xml を作る。載せるのは canonical の URL で、noindex のページは載せない。
 * どちらもないページは、書き忘れなので止める。robots.txt で外したページを載せようとしたときも止める
 */
export function buildSitemap(pages: Record<string, string>, robots: string): string {
  const disallowed = [...robots.matchAll(/^Disallow:\s*(\S+)/gm)].map((match) => match[1]!)
  const urls: string[] = []
  for (const [file, html] of Object.entries(pages)) {
    if (/<meta name="robots" content="[^"]*noindex/.test(html)) continue
    const url = /<link rel="canonical" href="([^"]+)"/.exec(html)?.[1]
    if (!url) throw new Error(`${file} に canonical がありません。検索に出さないページなら、noindex を付けてください`)
    const { pathname } = new URL(url)
    if (disallowed.some((path) => pathname.startsWith(path))) throw new Error(`${file} は、robots.txt で外してあります`)
    urls.push(url)
  }
  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
    ...urls.sort().map((url) => `  <url><loc>${url}</loc></url>`),
    '</urlset>',
    '',
  ].join('\n')
}

export function sitemap(): Plugin {
  return {
    name: 'kinamoci:sitemap',
    apply: 'build',
    applyToEnvironment: (environment) => environment.name === 'client',
    generateBundle: {
      // HTML ができたあとに動かす
      order: 'post',
      handler(_, bundle) {
        const pages: Record<string, string> = {}
        for (const file of Object.values(bundle)) {
          if (file.type === 'asset' && file.fileName.endsWith('.html')) pages[file.fileName] = String(file.source)
        }
        if (Object.keys(pages).length === 0) throw new Error('sitemap.xml に載せるページが見つかりません')
        this.emitFile({ type: 'asset', fileName: 'sitemap.xml', source: buildSitemap(pages, readFileSync(ROBOTS_PATH, 'utf8')) })
      },
    },
  }
}

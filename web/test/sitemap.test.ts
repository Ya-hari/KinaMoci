import { describe, expect, test } from 'bun:test'
import { buildSitemap } from '../build/sitemap'

const page = (path: string) => `<link rel="canonical" href="https://kinamoci.app${path}" />`
const robots = 'User-agent: *\nAllow: /\nDisallow: /api/\n'

describe('sitemap.xml', () => {
  test('canonical の URL を載せ、noindex のページは載せない', () => {
    const xml = buildSitemap(
      { 'index.html': page('/'), 'guide.html': page('/guide'), '404.html': '<meta name="robots" content="noindex" />' },
      robots,
    )
    expect([...xml.matchAll(/<loc>(.*?)<\/loc>/g)].map((match) => match[1])).toEqual([
      'https://kinamoci.app/',
      'https://kinamoci.app/guide',
    ])
  })

  test('canonical も noindex もないページと、robots.txt で外したページは、止める', () => {
    expect(() => buildSitemap({ 'new.html': '<title>新しいページ</title>' }, robots)).toThrow('new.html')
    expect(() => buildSitemap({ 'api.html': page('/api/x') }, robots)).toThrow('robots.txt')
  })
})

import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Token, Tokens } from 'marked'
import type { Plugin } from 'vite'
import { createMarkdown, plainText } from '../shared/markdown.ts'
import { REPOSITORY_URL } from '../shared/releases.ts'
import type { GuideContent, PrivacyContent } from '../src/virtual.ts'

const ROOT = resolve(import.meta.dirname, '../..')
export const PRIVACY_PATH = resolve(ROOT, 'PRIVACY.md')

/**
 * 「使い方」に載せる文書(この順に並ぶ)。docs/ の多くは作る人向けの設計や計画なので、使う人向けのものだけを選ぶ。
 * 足すときは、ここに 1 行足す
 */
const GUIDE_DOCUMENTS = [
  // 2 つ目からは、1.0.0 までの場所
  { id: 'install', paths: ['docs/guide/windows.md', 'docs/install.md'] },
  { id: 'recovery', paths: ['docs/guide/recovery.md', 'docs/recovery.md'] },
  // Linux 版の配布物に入っている説明(README-linux.md)
  { id: 'linux', paths: ['packaging/linux/README.md'] },
]

function git(...args: string[]): string {
  return execFileSync('git', args, { cwd: ROOT, encoding: 'utf8' })
}

/** いちばん新しい正式な版のタグ。まだ出ていない機能を載せないように、文書はこの版のものを読む */
function latestTag(): string {
  // Cloudflare の自動の公開(Workers Builds)では、タグが手元にあるとは限らないので、取ってくる
  if (process.env['WORKERS_CI']) git('fetch', '--depth=1', `${REPOSITORY_URL}.git`, '+refs/tags/v*:refs/tags/v*')
  const tag = git('tag', '--list', 'v*', '--sort=-v:refname')
    .split(/\r?\n/)
    .find((name) => /^v\d+\.\d+\.\d+$/.test(name))
  if (!tag) throw new Error('版のタグがありません。git fetch --tags をしてから、もう一度作ってください')
  return tag
}

/** GitHub の見出しのリンクと同じ付け方 */
function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\p{M}\s_-]/gu, '')
    .trim()
    .replace(/\s/g, '-')
}

function takeTitle(tokens: Token[]): string {
  const index = tokens.findIndex((token) => token.type === 'heading' && token['depth'] === 1)
  if (index === -1) throw new Error('題(# )のない文書です')
  const [title] = tokens.splice(index, 1) as [Tokens.Heading]
  return plainText(title.tokens)
}

function loadGuide(): GuideContent {
  const tag = latestTag()
  const files = git('ls-tree', '-r', '--name-only', tag, '--', ...GUIDE_DOCUMENTS.flatMap((item) => item.paths)).split(/\r?\n/)
  const found = GUIDE_DOCUMENTS.map(({ id, paths }) => {
    const path = paths.find((candidate) => files.includes(candidate))
    if (!path) throw new Error(`${tag} に文書がありません: ${paths.join('、')}`)
    return { id, path }
  })
  const documents = found.map(({ id, path }) => {
    const prefix = `${id}-`
    const marked = createMarkdown({
      headingShift: 1,
      headingId: (text) => prefix + slug(text),
      resolveLink: (href) => {
        if (/^[a-z]+:/i.test(href)) return href
        if (href.startsWith('#')) return `#${prefix}${decodeURIComponent(href.slice(1))}`
        const target = new URL(href, `https://repository.invalid/${path}`)
        const document = found.find((item) => `/${item.path}` === target.pathname)
        if (document) return target.hash ? `#${document.id}-${decodeURIComponent(target.hash.slice(1))}` : `#${document.id}`
        return `${REPOSITORY_URL}/blob/${tag}${target.pathname}${target.hash}`
      },
    })
    const tokens = marked.lexer(git('show', `${tag}:${path}`))
    const title = takeTitle(tokens)
    const sections = tokens
      .filter((token): token is Tokens.Heading => token.type === 'heading' && token['depth'] === 2)
      .map((token) => plainText(token.tokens))
      .map((text) => ({ id: prefix + slug(text), title: text }))
    return { id, title, sections, html: marked.parser(tokens) }
  })
  return { version: tag.slice(1), documents }
}

function loadPrivacy(): PrivacyContent | null {
  if (!existsSync(PRIVACY_PATH)) return null
  const marked = createMarkdown({
    headingShift: 0,
    resolveLink: (href) =>
      /^([a-z]+:|#)/i.test(href) ? href : `${REPOSITORY_URL}/blob/main/${href.replace(/^\.?\//, '')}`,
  })
  const tokens = marked.lexer(readFileSync(PRIVACY_PATH, 'utf8'))
  takeTitle(tokens)

  // 「## 」ごとに分ける。最初の節より前(版と制定日)は、題の下の 1 行にする
  const blocks: Token[][] = [[]]
  for (const token of tokens) {
    if (token.type === 'heading' && token['depth'] === 2) blocks.push([])
    blocks.at(-1)!.push(token)
  }
  const [lead, ...sections] = blocks as [Token[], ...Token[][]]
  return {
    lead: lead
      .filter((token): token is Tokens.Paragraph => token.type === 'paragraph')
      .map((token) => plainText(token.tokens))
      .join(' ・ '),
    sections: sections.map((section) => ({
      summary: plainText((section[0] as Tokens.Heading).tokens) === 'まとめ',
      html: marked.parser(section),
    })),
  }
}

/** 文書のページと、更新情報に出てきそうな字。フォントを絞るときに使う */
export function documentCharacters(): string {
  return JSON.stringify([loadGuide(), loadPrivacy()]) + readFileSync(resolve(ROOT, 'CHANGELOG.md'), 'utf8')
}

/** virtual:guide と virtual:privacy で、リポジトリの Markdown をページに渡す */
export function documents(): Plugin {
  const loaders: Record<string, () => unknown> = {
    'virtual:guide': loadGuide,
    'virtual:privacy': loadPrivacy,
  }
  return {
    name: 'kinamoci:documents',
    resolveId: (id) => (id in loaders ? `\0${id}` : undefined),
    load(id) {
      const load = loaders[id.slice(1)]
      if (!id.startsWith('\0') || !load) return
      if (id === '\0virtual:privacy') this.addWatchFile(PRIVACY_PATH)
      const content = load()
      if (content === null) this.warn('PRIVACY.md がまだないので、プライバシーポリシーのページは空です。この状態では公開しないでください')
      return `export default ${JSON.stringify(content)}`
    },
  }
}

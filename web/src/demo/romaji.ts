/** ローマ字を、IME と同じようにかなにする。見せる動きのための小さなもので、急ぎ打ちの判定(typing/romaji.ts)とは別 */

const VOWELS = ['a', 'i', 'u', 'e', 'o']
const ROWS: Record<string, string> = {
  '': 'あいうえお', k: 'かきくけこ', s: 'さしすせそ', t: 'たちつてと', n: 'なにぬねの', h: 'はひふへほ',
  m: 'まみむめも', y: 'や ゆ よ', r: 'らりるれろ', w: 'わ   を', g: 'がぎぐげご', z: 'ざじずぜぞ',
  d: 'だぢづでど', b: 'ばびぶべぼ', p: 'ぱぴぷぺぽ',
}
const CONTRACTED: Record<string, string> = {
  ky: 'き', sy: 'し', sh: 'し', ty: 'ち', ch: 'ち', ny: 'に', hy: 'ひ', my: 'み', ry: 'り',
  gy: 'ぎ', zy: 'じ', jy: 'じ', j: 'じ', by: 'び', py: 'ぴ',
}

const TABLE = new Map<string, string>([
  ['shi', 'し'], ['chi', 'ち'], ['tsu', 'つ'], ['fu', 'ふ'], ['ji', 'じ'], ['nn', 'ん'], [',', '、'], ['.', '。'], ['-', 'ー'],
])
for (const [consonant, row] of Object.entries(ROWS)) {
  VOWELS.forEach((vowel, i) => row[i] !== ' ' && TABLE.set(consonant + vowel, row[i]!))
}
for (const [consonant, kana] of Object.entries(CONTRACTED)) {
  TABLE.set(`${consonant}a`, `${kana}ゃ`).set(`${consonant}u`, `${kana}ゅ`).set(`${consonant}o`, `${kana}ょ`)
}

/** 打っている途中で、まだかなにならない文字は、ローマ字のまま残す(chantos → ちゃんとs) */
export function toKana(romaji: string): string {
  let kana = ''
  let rest = romaji
  while (rest) {
    const length = [3, 2, 1].find((n) => rest.length >= n && TABLE.has(rest.slice(0, n)))
    if (length) {
      kana += TABLE.get(rest.slice(0, length))!
      rest = rest.slice(length)
    } else if (/^n[^aiueony]/.test(rest)) {
      kana += 'ん'
      rest = rest.slice(1)
    } else if (/^([b-df-hj-mp-tv-z])\1/.test(rest)) {
      kana += 'っ'
      rest = rest.slice(1)
    } else if (/^\d/.test(rest)) {
      kana += rest[0]
      rest = rest.slice(1)
    } else {
      return kana + rest
    }
  }
  return kana
}

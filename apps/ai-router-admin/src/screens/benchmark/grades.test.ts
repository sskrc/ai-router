import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { GRADES, GRADE_SCALES, HEAVY_SERVICES, gradeOf, limitNumber, limitOf, scaleOf } from './grades'

/**
 * The screen's table of what each step means is held to the router's: `router/src/benchmark/grades.rs` is the one
 * place the limits are decided, and section 6.3 of `docs/api/admin-api.md` is the table people read. Each is read
 * from its file here, so a limit changed in one of the three fails until the others follow.
 */
const read = (path: string): string => readFileSync(new URL(`../../../../../${path}`, import.meta.url), 'utf8')

const RUST_NAMES: Record<string, string> = { LLM: 'llm', EMBEDDING: 'embedding', OCR: 'ocr', FACES: 'faces', CLIP: 'clip', WHISPER: 'whisper' }

/** The limits of `grades.rs`: `pub const NAME: Scale = Scale { better: Better::X, a: .., b: .., c: .. }`, a limit being a number or the old whisper sample over one. */
const rustScales = (): Map<string, { better: string; limits: number[] }> => {
  const source = read('apps/backend-rs/router/src/benchmark/grades.rs')
  const sample = Number(/const WHISPER_OLD_SAMPLE_SECONDS: f64 = ([\d.]+);/.exec(source)?.[1])
  expect(sample).toBeGreaterThan(0)
  const number = (text: string): number => {
    const parts = text.split('/').map((part) => part.trim())
    const value = (part: string): number => (part === 'WHISPER_OLD_SAMPLE_SECONDS' ? sample : Number(part.replace(/_/g, '')))
    return parts.length === 2 ? value(parts[0]) / value(parts[1]) : value(parts[0])
  }
  const found = new Map<string, { better: string; limits: number[] }>()
  for (const match of source.matchAll(/pub const ([A-Z]+): Scale =\s*Scale \{ better: Better::(Higher|Lower), a: ([^,]+), b: ([^,]+), c: ([^}]+?) \};/g)) {
    found.set(RUST_NAMES[match[1]], { better: match[2].toLowerCase(), limits: [match[3], match[4], match[5]].map(number) })
  }
  return found
}

describe('the steps of each kind', () => {
  it('are the limits of the router', () => {
    const rust = rustScales()
    expect([...rust.keys()].sort()).toEqual(GRADE_SCALES.map((scale) => scale.kind).sort())
    for (const scale of GRADE_SCALES) {
      const theirs = rust.get(scale.kind)
      expect(theirs?.better, scale.kind).toBe(scale.better)
      theirs?.limits.forEach((limit, index) => expect(scale.limits[index], `${scale.kind} ${GRADES[index]}`).toBeCloseTo(limit, 9))
    }
  })

  it('are the table of the API document, which writes whisper to three figures', () => {
    const section = read('docs/api/admin-api.md')
    const table = section.slice(section.indexOf('**段 (`grade`)。**'))
    const rows = new Map<string, string[]>()
    const NAMES: Record<string, string> = { LLM: 'llm', embedding: 'embedding', OCR: 'ocr', 顔: 'faces', CLIP: 'clip', whisper: 'whisper' }
    for (const line of table.split('\n')) {
      const cells = line.split('|').map((cell) => cell.trim())
      if (cells.length >= 7 && NAMES[cells[1]] && !rows.has(NAMES[cells[1]])) rows.set(NAMES[cells[1]], cells.slice(3, 7))
    }
    expect([...rows.keys()].sort()).toEqual(GRADE_SCALES.map((scale) => scale.kind).sort())
    const word = { atLeast: '以上', atMost: '以下', under: '未満', over: '超' }
    for (const scale of GRADE_SCALES) {
      const written = GRADES.map((grade) => {
        const { limit, relation } = limitOf(scale, grade)
        return `${limitNumber(limit).replace(/,/g, '')} ${word[relation]}`
      })
      expect(rows.get(scale.kind), scale.kind).toEqual(written)
    }
  })

  it('call a value on a limit the better step, in both directions, and one step past it the next', () => {
    for (const scale of GRADE_SCALES) {
      const [a, b, c] = scale.limits
      expect(gradeOf(scale, a), scale.kind).toBe('A')
      expect(gradeOf(scale, b), scale.kind).toBe('B')
      expect(gradeOf(scale, c), scale.kind).toBe('C')
      const worse = scale.better === 'higher' ? -0.001 : 0.001
      expect(gradeOf(scale, a + worse)).toBe('B')
      expect(gradeOf(scale, b + worse)).toBe('C')
      expect(gradeOf(scale, c + worse)).toBe('D')
    }
  })

  it('grade the first metric of the kind, the one the router puts first', () => {
    expect(scaleOf('llm')?.metric).toBe('tokens_per_second')
    expect(scaleOf('whisper')?.metric).toBe('real_time_ratio')
    expect(scaleOf('tts')).toBeUndefined()
  })

  it('write a limit the way the router does', () => {
    expect(limitNumber(100)).toBe('100')
    expect(limitNumber(10000)).toBe('10,000')
    expect(limitNumber(32.879 / 15)).toBe('2.19')
    expect(limitNumber(32.879 / 30)).toBe('1.10')
    expect(limitNumber(32.879 / 90)).toBe('0.365')
  })
})

describe('the heavy kinds', () => {
  it('are the ones the router leaves out of a default run', () => {
    const source = read('apps/backend-rs/router/src/benchmark.rs')
    const listed = /pub const HEAVY_SERVICES: \[&str; \d+\] = \[([^\]]+)\];/.exec(source)?.[1].match(/"([^"]+)"/g)?.map((name) => name.slice(1, -1))
    expect(listed).toBeDefined()
    expect([...HEAVY_SERVICES].sort()).toEqual([...(listed ?? [])].sort())
  })
})

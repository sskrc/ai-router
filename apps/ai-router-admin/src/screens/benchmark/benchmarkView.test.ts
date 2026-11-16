import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { BenchGrade, BenchResult, RowStatus } from '../../api/types'
import { allTargets, arrange, benchRowsOf, categoriesOf, costlyOf, defaultTargets, errorWordsKey, fits, hasCost, idsOf, measuringRow, NO_FILTER, prune, serversOf, slowRows, tallyOf, urlText, BENCH_ERROR_CODES } from './benchmarkView'
import type { BenchRow, Filter, Order } from './benchmarkView'

const row = (id: string, service: string, url: string, model?: string, extra: Partial<AiEndpoint> = {}): AiEndpoint => ({ id, service, url, group: 'gpu1', ...(model ? { model } : {}), ...extra }) as AiEndpoint

const status = (id: string, reach: RowStatus['reach'], liveness: RowStatus['liveness'] = 'up'): RowStatus => ({ id, liveness, reach }) as RowStatus

const result = (rowId: string, service: string, model: string | undefined, grade: BenchGrade | undefined, measuredAt = 1000, extra: Partial<BenchResult> = {}): BenchResult => ({
  row_id: rowId,
  service,
  ...(model ? { model } : {}),
  kind: service === 'ollama' ? 'llm' : service,
  status: 'ok',
  summary: '',
  metrics: [{ key: 'tokens_per_second', value: 10, unit: 'tokens/s' }],
  ...(grade ? { grade } : {}),
  took_ms: 1000,
  measured_at: measuredAt,
  ...extra,
})

const failed = (rowId: string, service: string, model?: string): BenchResult => result(rowId, service, model, undefined, 2000, { status: 'failed', metrics: [], error: { code: 'timeout', message: 'slow' } })

const label = (service: string) => service.toUpperCase()

/** The table the checks share: a server with three models, a hosted one, an OCR, and a heavy image engine. */
const TABLE: AiEndpoint[] = [
  row('a', 'ollama', 'http://127.0.0.1:11434', 'fast'),
  row('b', 'ollama', 'http://127.0.0.1:11434/', 'slow'),
  row('c', 'ollama', 'http://127.0.0.1:11434', 'broken'),
  row('h', 'openai', 'https://api.openai.com/v1', 'gpt', { group: 'cloud' }),
  row('o', 'yomitoku', 'http://127.0.0.1:8001'),
  row('g', 'image-gen', 'http://10.0.0.5:9000'),
]
const STATUSES: RowStatus[] = [status('a', 'this_machine'), status('b', 'this_machine'), status('c', 'this_machine', 'down'), status('h', 'hosted_api'), status('o', 'this_machine'), status('g', 'other_node')]
const RESULTS: BenchResult[] = [result('a', 'ollama', 'fast', 'A', 1000), result('b', 'ollama', 'slow', 'D', 3000), failed('c', 'ollama', 'broken'), result('o', 'yomitoku', undefined, 'B', 500)]

const rows = (results: BenchResult[] = RESULTS, progress?: Parameters<typeof benchRowsOf>[3]) => benchRowsOf(TABLE, STATUSES, results, progress, label)

describe('the rows with their results', () => {
  it('have the state of each: measured, failed, or not yet', () => {
    expect(rows().map((r) => [r.id, r.state])).toEqual([['a', 'ok'], ['b', 'ok'], ['c', 'failed'], ['h', 'unmeasured'], ['o', 'ok'], ['g', 'unmeasured']])
  })

  it('name a row by its label, else its model, else its kind', () => {
    const named = benchRowsOf([row('x', 'whisper', 'http://x'), row('y', 'ollama', 'http://y', 'gemma'), row('z', 'ollama', 'http://z', 'gemma', { label: 'Mine' })], [], [], undefined, label)
    expect(named.map((r) => r.name)).toEqual(['WHISPER', 'gemma', 'Mine'])
  })

  it('count a result that no longer fits its row as not measured, and say so', () => {
    const changed = rows([result('a', 'ollama', 'an-older-model', 'A'), ...RESULTS.slice(1)])
    expect(changed[0]).toMatchObject({ state: 'unmeasured', result: null, stale: true })
    expect(changed[1].stale).toBe(false)
    expect(fits(TABLE[0], result('a', 'ollama', 'fast', 'A'))).toBe(true)
    expect(fits(TABLE[0], result('a', 'openai', 'fast', 'A'))).toBe(false)
    // A row of no model has a result of no model.
    expect(fits(TABLE[4], result('o', 'yomitoku', undefined, 'B'))).toBe(true)
  })

  it('leave out a result for a row the table no longer has', () => {
    expect(rows([result('gone', 'ollama', 'x', 'A')]).every((r) => r.state === 'unmeasured' && !r.stale)).toBe(true)
  })

  it('know which one the run is measuring now, and none when the run names none', () => {
    const progress = { run_id: 'bench_1', total: 4, done: 1, current_row_id: 'b' }
    expect(rows(RESULTS, progress).filter((r) => r.measuring).map((r) => r.id)).toEqual(['b'])
    expect(measuringRow(rows(RESULTS, progress), progress)?.id).toBe('b')
    const none = { run_id: 'bench_1', total: 4, done: 1 }
    expect(rows(RESULTS, none).some((r) => r.measuring)).toBe(false)
    // A row without an id is not the one a progress without an id names.
    expect(benchRowsOf([{ service: 'whisper', url: 'http://x', group: 'g' } as AiEndpoint], [], [], none, label)[0].measuring).toBe(false)
  })

  it('are hosted by what the router found of the address, and heavy by the kind', () => {
    const [a, , , h, , g] = rows()
    expect([a.hosted, h.hosted, g.hosted]).toEqual([false, true, false])
    expect([a.heavy, h.heavy, g.heavy]).toEqual([false, false, true])
  })
})

describe('the servers', () => {
  it('group the rows of one kind at one address, however the address ends, in the order of the table', () => {
    const servers = serversOf(rows())
    expect(servers.map((s) => [s.service, s.rows.map((r) => r.id)])).toEqual([['ollama', ['a', 'b', 'c']], ['openai', ['h']], ['yomitoku', ['o']], ['image-gen', ['g']]])
  })

  it('keep two kinds at one address apart, and the same kind at two addresses', () => {
    const servers = serversOf(benchRowsOf([row('1', 'ollama', 'http://x:1', 'm'), row('2', 'openai', 'http://x:1', 'm'), row('3', 'ollama', 'http://x:2', 'm')], [], [], undefined, label))
    expect(servers.map((s) => s.rows.length)).toEqual([1, 1, 1])
  })

  it('write an address without a name, a password or a query', () => {
    expect(urlText('https://user:pw@api.example.com/v1/?key=secret')).toBe('https://api.example.com/v1')
    expect(urlText('http://127.0.0.1:11434/')).toBe('http://127.0.0.1:11434')
    expect(urlText('not a url')).toBe('not a url')
  })
})

describe('what a run measures', () => {
  it('is, by default, the rows that are not hosted and not heavy', () => {
    expect(idsOf(defaultTargets(rows()))).toEqual(['a', 'b', 'c', 'o'])
  })

  it('is every row that can be named when the billed and the heavy are included', () => {
    expect(idsOf(allTargets(rows()))).toEqual(['a', 'b', 'c', 'h', 'o', 'g'])
    const unnamed = benchRowsOf([{ service: 'whisper', url: 'http://x', group: 'g' } as AiEndpoint], [], [], undefined, label)
    expect(allTargets(unnamed)).toEqual([])
    expect(defaultTargets(unnamed)).toEqual([])
  })

  it('asks before a row that costs: a hosted one, a heavy one, or both', () => {
    const all = rows()
    expect(hasCost(costlyOf(defaultTargets(all)))).toBe(false)
    const costly = costlyOf(allTargets(all))
    expect(costly.hosted.map((r) => r.id)).toEqual(['h'])
    expect(costly.heavy.map((r) => r.id)).toEqual(['g'])
    expect(hasCost(costlyOf([all[3]]))).toBe(true)
    expect(hasCost(costlyOf([all[5]]))).toBe(true)
    expect(hasCost(costlyOf([all[0]]))).toBe(false)
  })

  it('forgets a ticked row the table no longer has', () => {
    expect([...prune(new Set(['a', 'gone', 'o']), rows())].sort()).toEqual(['a', 'o'])
  })
})

describe('the filter and the order', () => {
  const ids = (filter: Filter, order: Order = 'table', results?: BenchResult[]) => arrange(serversOf(rows(results)), filter, order).map((s) => s.rows.map((r) => r.id))

  it('shows everything with no filter, in the table order', () => {
    expect(ids(NO_FILTER)).toEqual([['a', 'b', 'c'], ['h'], ['o'], ['g']])
  })

  it('narrows by purpose, dropping a server that has no row left', () => {
    expect(ids({ ...NO_FILTER, category: 'text' })).toEqual([['a', 'b', 'c'], ['h']])
    expect(ids({ ...NO_FILTER, category: 'vision' })).toEqual([['o']])
    expect(ids({ ...NO_FILTER, category: 'music' })).toEqual([])
  })

  it('narrows by step, and "no step" is a measured number the kind has none for', () => {
    expect(ids({ ...NO_FILTER, grade: 'D' })).toEqual([['b']])
    expect(ids({ ...NO_FILTER, grade: 'A' })).toEqual([['a']])
    expect(ids({ ...NO_FILTER, grade: 'none' })).toEqual([])
    expect(ids({ ...NO_FILTER, grade: 'none' }, 'table', [result('o', 'yomitoku', undefined, undefined)])).toEqual([['o']])
  })

  it('shows only the failed, or only the not measured', () => {
    expect(ids({ ...NO_FILTER, show: 'failed' })).toEqual([['c']])
    expect(ids({ ...NO_FILTER, show: 'unmeasured' })).toEqual([['h'], ['g']])
  })

  it('puts the failed first and then the slowest, with the not measured last, when asked for problems first', () => {
    // Inside the server: failed, then D, then A. The servers follow by their first row.
    expect(ids(NO_FILTER, 'problems')).toEqual([['c', 'b', 'a'], ['o'], ['h'], ['g']])
  })

  it('puts the fastest first, then the failed, then the not measured, when asked for the fastest', () => {
    expect(ids(NO_FILTER, 'fastest')).toEqual([['a', 'b', 'c'], ['o'], ['h'], ['g']])
  })

  it('puts the newest measurement first, and a row never measured last, in table order among ties', () => {
    expect(ids(NO_FILTER, 'recent')).toEqual([['b', 'c', 'a'], ['o'], ['h'], ['g']])
  })

  it('stands a server where its first row of the order stands', () => {
    // Without the text server's results, the OCR (B) leads in both orders; with a D on the OCR it is the one that needs a look first.
    const ocrSlow = [result('o', 'yomitoku', undefined, 'D'), result('a', 'ollama', 'fast', 'A')]
    expect(arrange(serversOf(rows(ocrSlow)), NO_FILTER, 'problems').map((s) => s.service)).toEqual(['yomitoku', 'ollama', 'openai', 'image-gen'])
    expect(arrange(serversOf(rows(ocrSlow)), NO_FILTER, 'fastest').map((s) => s.service)).toEqual(['ollama', 'yomitoku', 'openai', 'image-gen'])
  })

  it('lists the purposes of the rows in the order of the headings', () => {
    expect(categoriesOf(rows())).toEqual(['text', 'vision', 'image'])
  })
})

describe('the tally', () => {
  it('counts by step, failed, not measured and skipped, and finds the last time', () => {
    const tally = tallyOf(rows([...RESULTS, result('h', 'openai', 'gpt', undefined, 9000, { status: 'skipped' })]))
    expect(tally).toMatchObject({ total: 6, grades: { A: 1, B: 1, C: 0, D: 1 }, ungraded: 0, failed: 1, skipped: 1, unmeasured: 1, lastAt: 9000 })
  })

  it('counts a number with no step as measured, and has no last time when nothing was measured', () => {
    expect(tallyOf(rows([result('o', 'yomitoku', undefined, undefined)]))).toMatchObject({ ungraded: 1, unmeasured: 5, lastAt: 1000 })
    expect(tallyOf(rows([]))).toMatchObject({ unmeasured: 6, lastAt: null })
  })

  it('does not count a result that no longer fits, nor takes its time as the last', () => {
    const tally = tallyOf(rows([result('a', 'ollama', 'old', 'A', 99999)]))
    expect(tally.grades.A).toBe(0)
    expect(tally.lastAt).toBeNull()
  })

  it('names the slow ones: those measured in the last step', () => {
    expect(slowRows(rows()).map((r) => r.id)).toEqual(['b'])
  })
})

describe('the words of a failure', () => {
  it('are the code when the screen knows it, else the plain one', () => {
    expect(errorWordsKey('timeout')).toBe('timeout')
    expect(errorWordsKey('something_new')).toBe('unknown')
    expect(errorWordsKey('')).toBe('unknown')
    expect(new Set(BENCH_ERROR_CODES).size).toBe(BENCH_ERROR_CODES.length)
  })
})

describe('a row as the screen holds it', () => {
  it('is a plain object a test can read', () => {
    const one: BenchRow = rows()[0]
    expect(one.liveness).toBe('up')
    expect(one.category).toBe('text')
  })
})

import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { BenchGrade, BenchProgress, BenchResult, RowStatus } from '../../api/types'
import { CATEGORY_IDS, OTHER_CATEGORY, categoryOf, placeOf } from '../../kinds/catalog'
import type { CategoryKey, Reach } from '../../kinds/catalog'
import { rowName } from '../endpoints/editor/endpointRows'
import { statusesById } from '../endpoints/endpointsDraft'
import { isHeavy } from './grades'

/**
 * What the benchmark screen and the dashboard's card say, worked out of the backend table and the router's
 * results: the rows grouped by server, which of them are measured, which a run would measure, and the counts.
 * Plain functions, so each rule can be tested without a page.
 */

/** Where a row stands: measured with a number, measured and failed, not measured because it cannot be, or not measured yet. */
export type RowState = 'ok' | 'failed' | 'skipped' | 'unmeasured'

export interface BenchRow {
  /** The row's id; a row without one cannot be named to the router, so it cannot be measured on its own. */
  id: string | null
  service: string
  category: CategoryKey
  /** What the screen calls the row: its label, else its model, else the name of its kind. */
  name: string
  model: string | null
  url: string
  reach: Reach
  /** A public service: every call is billed, and the time includes the line. */
  hosted: boolean
  /** An image, music, video or 3D engine: a run is minutes of the GPU. */
  heavy: boolean
  liveness: RowStatus['liveness']
  state: RowState
  /** The router's latest result for this row, only when it still fits the row. */
  result: BenchResult | null
  /** A result is held for the row that no longer fits it (the model or the kind changed), so the row is not measured. */
  stale: boolean
  /** The run that runs is measuring it now. */
  measuring: boolean
}

/** A server: the rows of one kind at one address, each a model. */
export interface BenchServer {
  key: string
  service: string
  category: CategoryKey
  url: string
  reach: Reach
  rows: BenchRow[]
}

/** The address as one string whatever its trailing slashes (what the router signs a result by). */
export const normalUrl = (url: string): string => url.trim().replace(/\/+$/, '')

/** An address for the screen: scheme, host and path, with no user name, password or query (a key may sit in one). */
export const urlText = (url: string): string => {
  try {
    const parsed = new URL(url.trim())
    const path = parsed.pathname === '/' ? '' : parsed.pathname.replace(/\/+$/, '')
    return `${parsed.protocol}//${parsed.host}${path}`
  } catch {
    return url.trim()
  }
}

/**
 * Whether a result is of this row as the table has it now. The router signs a result by kind, address and model and
 * deletes the ones that stopped fitting at its next answer; the address is not in a result, so the screen holds the
 * rest, which covers a table saved after the results were read.
 */
export const fits = (row: Pick<AiEndpoint, 'service' | 'model'>, result: BenchResult): boolean =>
  result.service === row.service && (result.model ?? '').trim() === (row.model ?? '').trim()

/** The rows with their results and state. `labelOf` is the screen's name for a kind. */
export const benchRowsOf = (
  rows: readonly AiEndpoint[],
  statuses: readonly RowStatus[],
  results: readonly BenchResult[],
  progress: BenchProgress | undefined,
  labelOf: (service: string) => string,
): BenchRow[] => {
  const byStatus = statusesById(statuses)
  const byResult = new Map(results.map((result) => [result.row_id, result]))
  return rows.map((row) => {
    const status = row.id ? byStatus.get(row.id) : undefined
    const held = row.id ? byResult.get(row.id) : undefined
    const result = held && fits(row, held) ? held : null
    const reach = placeOf(row.service, status?.reach)
    return {
      id: row.id ?? null,
      service: row.service,
      category: categoryOf(row.service),
      name: rowName(row, labelOf(row.service)),
      model: row.model?.trim() || null,
      url: row.url,
      reach,
      hosted: reach === 'hosted_api',
      heavy: isHeavy(row.service),
      liveness: status?.liveness ?? 'unknown',
      state: result ? result.status : 'unmeasured',
      result,
      stale: held !== undefined && result === null,
      measuring: progress?.current_row_id !== undefined && row.id !== undefined && progress.current_row_id === row.id,
    }
  })
}

/** The rows grouped by server (kind and address), in the order their first row appears in the table. */
export const serversOf = (rows: readonly BenchRow[]): BenchServer[] => {
  const servers: BenchServer[] = []
  for (const row of rows) {
    const key = `${row.service}|${normalUrl(row.url)}`
    const home = servers.find((server) => server.key === key)
    if (home) home.rows.push(row)
    else servers.push({ key, service: row.service, category: row.category, url: row.url, reach: row.reach, rows: [row] })
  }
  return servers
}

/**
 * The rows a run measures when nothing is named: the ones that are not a public service and not heavy. The router
 * decides for itself when no ids are sent; these are the ones the screen names, a subset of its choice (a row the
 * router would count a public service is also a public service here, whose reach is the router's own).
 */
export const defaultTargets = (rows: readonly BenchRow[]): BenchRow[] => rows.filter((row) => row.id !== null && !row.hosted && !row.heavy)

/** Every row that can be named: what the "include the billed and the heavy" choice adds to the default. */
export const allTargets = (rows: readonly BenchRow[]): BenchRow[] => rows.filter((row) => row.id !== null)

/** Of the rows to be measured, the ones that cost something: a public service is billed, a heavy engine takes minutes. */
export interface Costly {
  hosted: BenchRow[]
  heavy: BenchRow[]
}

export const costlyOf = (rows: readonly BenchRow[]): Costly => ({
  hosted: rows.filter((row) => row.hosted),
  heavy: rows.filter((row) => row.heavy),
})

export const hasCost = (costly: Costly): boolean => costly.hosted.length > 0 || costly.heavy.length > 0

/** The ids of the rows, those a router would be asked for. */
export const idsOf = (rows: readonly BenchRow[]): string[] => rows.flatMap((row) => (row.id === null ? [] : [row.id]))

/** The selection with the rows the table no longer has taken out. */
export const prune = (selected: ReadonlySet<string>, rows: readonly BenchRow[]): Set<string> => {
  const present = new Set(idsOf(rows))
  return new Set([...selected].filter((id) => present.has(id)))
}

export type CategoryFilter = CategoryKey | 'all'
export type GradeFilter = BenchGrade | 'none' | 'all'
/** Which rows to show by how they stand: all, only the ones that failed, only the ones not yet measured. */
export type ShowFilter = 'all' | 'failed' | 'unmeasured'

export interface Filter {
  category: CategoryFilter
  grade: GradeFilter
  show: ShowFilter
}

export const NO_FILTER: Filter = { category: 'all', grade: 'all', show: 'all' }

export const isFiltering = (filter: Filter): boolean => filter.category !== 'all' || filter.grade !== 'all' || filter.show !== 'all'

const matches = (row: BenchRow, filter: Filter): boolean => {
  if (filter.category !== 'all' && row.category !== filter.category) return false
  if (filter.show === 'failed' && row.state !== 'failed') return false
  if (filter.show === 'unmeasured' && row.state !== 'unmeasured') return false
  if (filter.grade === 'all') return true
  if (row.state !== 'ok') return false
  const grade = row.result?.grade
  return filter.grade === 'none' ? grade === undefined : grade === filter.grade
}

export type Order = 'table' | 'problems' | 'fastest' | 'recent'

export const ORDERS: readonly Order[] = ['table', 'problems', 'fastest', 'recent']

const GRADE_RANK: Record<BenchGrade, number> = { A: 0, B: 1, C: 2, D: 3 }

/** How far a row is from "needs a look": failed first, then the slowest step down to the fastest, a number with no step, skipped, not measured. */
const problemRank = (row: BenchRow): number => {
  if (row.state === 'failed') return 0
  if (row.state === 'ok') return row.result?.grade ? 4 - GRADE_RANK[row.result.grade] : 5
  return row.state === 'skipped' ? 6 : 7
}

/** From the fastest step down; a number with no step after the steps, then failed, skipped, not measured. */
const speedRank = (row: BenchRow): number => {
  if (row.state === 'ok') return row.result?.grade ? GRADE_RANK[row.result.grade] : 4
  return row.state === 'failed' ? 5 : row.state === 'skipped' ? 6 : 7
}

const rankOf = (row: BenchRow, order: Order): number => {
  if (order === 'problems') return problemRank(row)
  if (order === 'fastest') return speedRank(row)
  if (order === 'recent') return row.result ? -row.result.measured_at : Number.MAX_SAFE_INTEGER
  return 0
}

/**
 * The servers that still have a row after the filter, with those rows in the order asked. In every order but the
 * table's, a server stands where its first row of the order stands, and ties keep the table's order.
 */
export const arrange = (servers: readonly BenchServer[], filter: Filter, order: Order): BenchServer[] => {
  const kept = servers
    .map((server) => ({ ...server, rows: server.rows.filter((row) => matches(row, filter)) }))
    .filter((server) => server.rows.length > 0)
  if (order === 'table') return kept
  const sorted = kept.map((server) => ({
    ...server,
    rows: server.rows.map((row, index) => ({ row, index })).sort((a, b) => rankOf(a.row, order) - rankOf(b.row, order) || a.index - b.index).map(({ row }) => row),
  }))
  return sorted
    .map((server, index) => ({ server, index }))
    .sort((a, b) => rankOf(a.server.rows[0], order) - rankOf(b.server.rows[0], order) || a.index - b.index)
    .map(({ server }) => server)
}

/** The purposes the rows are in, in the order of the headings, for the filter's choices. */
export const categoriesOf = (rows: readonly BenchRow[]): CategoryKey[] => {
  const present = new Set(rows.map((row) => row.category))
  return [...CATEGORY_IDS, OTHER_CATEGORY].filter((category) => present.has(category as CategoryKey)) as CategoryKey[]
}

export interface Tally {
  total: number
  /** Measured, by step. */
  grades: Record<BenchGrade, number>
  /** Measured with a number the kind has no steps for (speech, separation, generation). */
  ungraded: number
  failed: number
  skipped: number
  unmeasured: number
  /** The latest time any row was measured (seconds), or null when none was. */
  lastAt: number | null
}

export const tallyOf = (rows: readonly BenchRow[]): Tally => {
  const tally: Tally = { total: rows.length, grades: { A: 0, B: 0, C: 0, D: 0 }, ungraded: 0, failed: 0, skipped: 0, unmeasured: 0, lastAt: null }
  for (const row of rows) {
    if (row.state === 'unmeasured') tally.unmeasured += 1
    else if (row.state === 'failed') tally.failed += 1
    else if (row.state === 'skipped') tally.skipped += 1
    else if (row.result?.grade) tally.grades[row.result.grade] += 1
    else tally.ungraded += 1
    const at = row.result?.measured_at
    if (at !== undefined && (tally.lastAt === null || at > tally.lastAt)) tally.lastAt = at
  }
  return tally
}

/** The measured rows of the slowest step. */
export const slowRows = (rows: readonly BenchRow[]): BenchRow[] => rows.filter((row) => row.state === 'ok' && row.result?.grade === 'D')

/** The row a progress names, for "now measuring". */
export const measuringRow = (rows: readonly BenchRow[], progress: BenchProgress | undefined): BenchRow | undefined =>
  progress?.current_row_id === undefined ? undefined : rows.find((row) => row.id === progress.current_row_id)

/** The codes of a failure the screen has words for (`error.code` of a result, section 6.3 of `docs/api/admin-api.md`). */
export const BENCH_ERROR_CODES = [
  'model_down',
  'model_busy',
  'rows_busy',
  'timeout',
  'upstream_error',
  'load_failed',
  'empty_reply',
  'no_voice',
  'no_model',
  'no_output',
  'unreadable_audio',
  'unsupported',
  'out_of_memory',
  'invalid_row',
  'internal',
] as const

const KNOWN_ERROR_CODES: ReadonlySet<string> = new Set(BENCH_ERROR_CODES)

/** The locale key of what a failure's code means: its own words, else the plain "failed for a reason the screen does not know". */
export const errorWordsKey = (code: string): string => (KNOWN_ERROR_CODES.has(code) ? code : 'unknown')

import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ActivityEntry, Problem, RowStatus } from '../../api/types'
import { problemOfStatus } from '../../components/problem'
import { CATEGORY_IDS, OTHER_CATEGORY, categoryOf } from '../../kinds/catalog'
import type { CategoryKey } from '../../kinds/catalog'
import { hostOf, rowName } from '../endpoints/editor/endpointRows'
import { statusesById } from '../endpoints/endpointsDraft'
import { normalUrl } from '../endpoints/editor/serverModel'

/**
 * What the models screen says of the table: a line for each model (a row), filed by what it is for, with its state and
 * its latest failure. Plain functions, so each rule is tested apart from the drawing.
 */

export type ModelState = 'loaded' | 'standby' | 'down' | 'unknown'

export interface ModelLine {
  /** The row's id (every saved row has one). */
  id: string
  name: string
  service: string
  /** `Ollama · 127.0.0.1:11434`: which server runs it. */
  server: string
  group: string
  host: string
  state: ModelState
  problem: Problem | null
}

export interface ModelBlock {
  category: CategoryKey
  lines: ModelLine[]
}

/** A model's state as the person reads it: on the GPU, waiting, not answering, not yet known. */
export const stateOf = (status: RowStatus | undefined): ModelState => {
  if (!status || status.liveness === 'unknown') return 'unknown'
  if (status.liveness === 'down') return 'down'
  return status.loaded === true ? 'loaded' : 'standby'
}

export const blocksOf = (rows: readonly AiEndpoint[], statuses: readonly RowStatus[], labelOf: (service: string) => string): ModelBlock[] => {
  const byId = statusesById(statuses)
  const order: CategoryKey[] = [...CATEGORY_IDS, OTHER_CATEGORY]
  const lines = rows.flatMap((row): ModelLine[] => {
    if (!row.id) return []
    const status = byId.get(row.id)
    const host = hostOf(row.url)
    return [{ id: row.id, name: rowName(row, labelOf(row.service)), service: row.service, server: `${labelOf(row.service)} · ${host || '-'}`, group: row.group, host, state: stateOf(status), problem: problemOfStatus(status) }]
  })
  return order
    .map((category) => ({ category, lines: lines.filter((line) => categoryOf(line.service) === category) }))
    .filter((block) => block.lines.length > 0)
}

/** The latest failed call of each row, by the row's id (the entries come newest first; a call that went well is not one even if asked for). */
export const lastFailures = (entries: readonly ActivityEntry[]): Map<string, ActivityEntry> => {
  const found = new Map<string, ActivityEntry>()
  for (const entry of entries) if (entry.row_id && !found.has(entry.row_id) && (entry.error !== null || entry.status >= 400)) found.set(entry.row_id, entry)
  return found
}

/**
 * Whether taking `removed` out of the table loses a key the router holds: a saved key (`""`) is kept only for a row
 * of the same address, so a server whose every row goes takes its key with it, and so does it to an undo.
 */
export const losesKey = (removed: readonly AiEndpoint[], next: readonly AiEndpoint[]): boolean =>
  removed.some((row) => row.api_key === '' && !next.some((other) => other.api_key === '' && other.service === row.service && normalUrl(other.url) === normalUrl(row.url)))

/** Whether the removal can be taken back by saving the old table: not when a key was in it (the router holds it by the row). */
export const undoable = (removed: readonly AiEndpoint[]): boolean => !removed.some((row) => row.api_key === '')

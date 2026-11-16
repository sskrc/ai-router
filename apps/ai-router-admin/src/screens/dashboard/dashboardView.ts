import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ArbiterAnswer, RowStatus, TokenRow } from '../../api/types'
import { CATEGORY_IDS, OTHER_CATEGORY, categoryOf, placeOf } from '../../kinds/catalog'
import type { CategoryKey, Reach } from '../../kinds/catalog'
import { rowName } from '../endpoints/editor/endpointRows'
import { statusesById } from '../endpoints/endpointsDraft'
import { tokenNameOf } from './format'

/**
 * What the dashboard says, worked out of the three answers it has (the backends and their state, the GPU's
 * arbiter, the tokens) and kept apart from the drawing so each rule can be tested as a plain function.
 */

export type Liveness = RowStatus['liveness']

/** One backend: a row of the table with what the router's last round found of it. */
export interface BackendItem {
  id: string
  name: string
  service: string
  group: string
  liveness: Liveness
  reach: Reach
  latencyMs: number | null
  error: string | null
  loaded: boolean | null
}

/** The backends as the dashboard lists them. `labelOf` is the screen's name for a kind. */
export const itemsOf = (rows: readonly AiEndpoint[], statuses: readonly RowStatus[], labelOf: (service: string) => string): BackendItem[] => {
  const byId = statusesById(statuses)
  return rows.map((row, index) => {
    const id = row.id ?? `${row.service}|${row.url}|${index}`
    const status = row.id ? byId.get(row.id) : undefined
    return {
      id,
      name: rowName(row, labelOf(row.service)),
      service: row.service,
      group: row.group,
      liveness: status?.liveness ?? 'unknown',
      reach: placeOf(row.service, status?.reach),
      latencyMs: status?.latency_ms ?? null,
      error: status?.error ?? null,
      loaded: status?.loaded ?? null,
    }
  })
}

export interface Counts {
  total: number
  up: number
  down: number
  unknown: number
}

export const countsOf = (items: readonly BackendItem[]): Counts => ({
  total: items.length,
  up: items.filter((item) => item.liveness === 'up').length,
  down: items.filter((item) => item.liveness === 'down').length,
  unknown: items.filter((item) => item.liveness === 'unknown').length,
})

/** How the whole stands: nothing yet, not checked yet, all well, some down, all down. */
export type Health = 'empty' | 'checking' | 'ok' | 'some_down' | 'all_down'

export const healthOf = ({ total, down, unknown }: Counts): Health => {
  if (total === 0) return 'empty'
  if (down === total) return 'all_down'
  if (down > 0) return 'some_down'
  if (unknown === total) return 'checking'
  return 'ok'
}

const ORDER: Record<Liveness, number> = { down: 0, unknown: 1, up: 2 }

/** The ones that are down first, then those not yet checked, then the rest; each kept in the table's order. */
export const troubleFirst = <T extends { liveness: Liveness }>(items: readonly T[]): T[] =>
  items.map((item, index) => ({ item, index })).sort((a, b) => ORDER[a.item.liveness] - ORDER[b.item.liveness] || a.index - b.index).map(({ item }) => item)

export interface CategoryBlock {
  category: CategoryKey
  items: BackendItem[]
  counts: Counts
}

/**
 * The backends by what they are for: a block for each purpose that has one, those with a backend down first
 * (then the order of the picker), a service the screen does not know last. Inside a block the ones down come first.
 */
export const blocksOf = (items: readonly BackendItem[]): CategoryBlock[] => {
  const order: CategoryKey[] = [...CATEGORY_IDS, OTHER_CATEGORY]
  const blocks = order
    .map((category) => {
      const own = items.filter((item) => categoryOf(item.service) === category)
      return { category, items: troubleFirst(own), counts: countsOf(own) }
    })
    .filter((block) => block.items.length > 0)
  return blocks.map((block, index) => ({ block, index })).sort((a, b) => Number(b.block.counts.down > 0) - Number(a.block.counts.down > 0) || a.index - b.index).map(({ block }) => block)
}

export type ModelState = 'yielding' | 'in_use' | 'idle'

export interface GpuModel {
  name: string
  users: number
  size: number | null
  idleSeconds: number | null
  state: ModelState
}

/** A background job a token may send now: the "permit" of the API's window. */
export interface Permit {
  id: string
  tokenName: string
  backend: string
  pending: number
  inFlight: number
  maxInFlight: number
  ageSeconds: number
  yielding: 'urgent' | 'drained' | 'other_model' | null
  expiresInSeconds: number
}

/** A background job that waits for a permit. */
export interface PermitWait {
  tokenName: string
  backend: string
  pending: number
  oldestSeconds: number
  seenSecondsAgo: number
}

export interface GpuView {
  group: string
  /** What the models may take of the device, when known. */
  budget: number | null
  /** What the loaded models take, of those that say their size. */
  taken: number
  models: GpuModel[]
  /** Requests that wait for a model to be loaded here. */
  waitingForModel: number
  permits: Permit[]
  permitWaits: PermitWait[]
}

/**
 * The GPUs with what is on them, who uses it and what waits. A group the arbiter lists comes first; a group only a
 * permit or a wait names (its models were let go) is still shown, with no model.
 */
export const gpuViewsOf = (
  arbiter: ArbiterAnswer,
  tokens: readonly TokenRow[] | undefined,
  rows: readonly AiEndpoint[],
  labelOf: (service: string) => string,
): GpuView[] => {
  const nameOfRow = (id: string) => {
    const row = rows.find((one) => one.id === id)
    return row ? rowName(row, labelOf(row.service)) : id
  }
  const nameOfModel = (group: string, service: string, model: string) => {
    const row = rows.find((one) => one.group === group && one.service === service && (one.model ?? '') === model)
    return row ? rowName(row, labelOf(service)) : model ? `${labelOf(service)} · ${model}` : labelOf(service)
  }
  const names = [...arbiter.gpu.map((gpu) => gpu.group)]
  for (const name of [...arbiter.windows.map((window) => window.model.group), ...arbiter.demands.map((demand) => demand.model.group)]) {
    if (!names.includes(name)) names.push(name)
  }
  return names.map((group) => {
    const gpu = arbiter.gpu.find((one) => one.group === group)
    const models: GpuModel[] = (gpu?.models ?? []).map((model) => ({
      name: nameOfModel(group, model.service, model.model),
      users: model.users,
      size: model.size,
      idleSeconds: model.idle_seconds,
      state: model.yield_requested ? 'yielding' : model.users > 0 ? 'in_use' : 'idle',
    }))
    return {
      group,
      budget: gpu?.budget ?? null,
      taken: models.reduce((sum, model) => sum + (model.size ?? 0), 0),
      models,
      waitingForModel: gpu?.model_waiting ?? 0,
      permits: arbiter.windows
        .filter((window) => window.model.group === group)
        .map((window) => ({
          id: window.id,
          tokenName: tokenNameOf(tokens, window.token),
          backend: nameOfRow(window.row),
          pending: window.pending,
          inFlight: window.in_flight,
          maxInFlight: window.max_in_flight,
          ageSeconds: window.age_seconds,
          yielding: window.yielding,
          expiresInSeconds: window.expires_in_seconds,
        })),
      permitWaits: arbiter.demands
        .filter((demand) => demand.model.group === group)
        .map((demand) => ({
          tokenName: tokenNameOf(tokens, demand.token),
          backend: nameOfRow(demand.row),
          pending: demand.pending,
          oldestSeconds: demand.oldest_age_seconds,
          seenSecondsAgo: demand.seen_seconds_ago,
        })),
    }
  })
}

export interface GpuTotals {
  loaded: number
  inUse: number
  /** Everything that waits: requests for a model, and background jobs for a permit. */
  waiting: number
}

export const gpuTotalsOf = (views: readonly GpuView[]): GpuTotals => ({
  loaded: views.reduce((sum, view) => sum + view.models.length, 0),
  inUse: views.reduce((sum, view) => sum + view.models.filter((model) => model.state !== 'idle').length, 0),
  waiting: views.reduce((sum, view) => sum + view.waitingForModel + view.permitWaits.reduce((pending, wait) => pending + wait.pending, 0), 0),
})

/** How much of the room the models take, 0 to 1; none when the room is not known. */
export const takenShare = (view: Pick<GpuView, 'budget' | 'taken'>): number | null =>
  view.budget === null || view.budget <= 0 ? null : Math.min(1, view.taken / view.budget)

export interface TokenCounts {
  active: number
  revoked: number
  admin: number
}

export const tokenCountsOf = (tokens: readonly TokenRow[]): TokenCounts => {
  const active = tokens.filter((token) => token.revoked_at === null)
  return { active: active.length, revoked: tokens.length - active.length, admin: active.filter((token) => token.policy.admin).length }
}

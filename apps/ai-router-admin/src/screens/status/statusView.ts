import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ArbiterAnswer, GpusAnswer, Problem, RowStatus } from '../../api/types'
import { problemOfStatus } from '../../components/problem'
import { placeOf } from '../../kinds/catalog'
import { hostOf, rowName } from '../endpoints/editor/endpointRows'
import { statusesById } from '../endpoints/endpointsDraft'

/**
 * What the status screen says, worked out of the answers it asks (the servers' state, the GPUs, the arbiter) and kept
 * apart from the drawing. A value the router does not know is null and the screen says "not known": it is never 0.
 */

/** A model on a GPU. */
export interface LoadedModel {
  key: string
  /** The row that serves it, for "unload"; none when the arbiter's model matches no row. */
  rowId: string | null
  name: string
  /** When it was loaded (ms); null when not known. */
  since: number | null
  inUse: boolean
  yielding: boolean
  vram: number | null
  /** Whether the router has a way to unload it; a router that does not say is taken to have one. */
  unloadable: boolean
}

export interface GpuCard {
  id: string
  name: string
  /** The GPU's own id, shown under the name when it says more than the name does. */
  group: string
  vramTotal: number | null
  vramUsed: number | null
  loaded: LoadedModel[]
  waiting: number
}

/** A server that does not answer, with the reason. */
export interface Trouble {
  id: string
  name: string
  service: string
  host: string
  model: string
  problem: Problem
}

type Label = (service: string) => string

/** `since` as the router may write it: milliseconds, or seconds. */
export const sinceMs = (since: number | null | undefined): number | null => (since === null || since === undefined ? null : since > 1e11 ? since : since * 1000)

export const troublesOf = (rows: readonly AiEndpoint[], statuses: readonly RowStatus[], labelOf: Label): Trouble[] => {
  const byId = statusesById(statuses)
  return rows.flatMap((row) => {
    const problem = problemOfStatus(row.id ? byId.get(row.id) : undefined)
    return problem ? [{ id: row.id as string, name: rowName(row, labelOf(row.service)), service: row.service, host: hostOf(row.url), model: row.model ?? '', problem }] : []
  })
}

/** Whether the router has not yet looked at any row (a state is still to come). */
export const unchecked = (rows: readonly AiEndpoint[], statuses: readonly RowStatus[]): boolean =>
  rows.length > 0 && statuses.filter((status) => status.liveness !== 'unknown').length === 0

/**
 * The GPUs. From `GET /admin/gpus` when the router has it; otherwise from the arbiter (a group's budget is what it knows of
 * the memory, the models' sizes what they take) and from the groups the rows name, so that a GPU with nothing loaded is
 * still a card. A row that runs on a hosted API is no GPU.
 */
export const gpuCardsOf = (gpus: GpusAnswer | null | undefined, arbiter: ArbiterAnswer | undefined, rows: readonly AiEndpoint[], statuses: readonly RowStatus[], labelOf: Label): GpuCard[] => {
  const byId = statusesById(statuses)
  const nameOfRow = (row: AiEndpoint) => rowName(row, labelOf(row.service))
  const rowById = (id: string) => rows.find((row) => row.id === id)
  const waitingOf = (group: string): number => {
    const own = arbiter?.gpu.find((gpu) => gpu.group === group)
    const demanded = (arbiter?.demands ?? []).filter((demand) => demand.model.group === group).reduce((sum, demand) => sum + demand.pending, 0)
    return (own?.model_waiting ?? 0) + demanded
  }
  if (gpus) {
    return gpus.gpus.map((gpu) => ({
      id: gpu.id,
      name: gpu.name || gpu.id,
      group: gpu.id,
      vramTotal: gpu.vram_total,
      vramUsed: gpu.vram_used,
      waiting: waitingOf(gpu.id),
      loaded: gpu.loaded.map((model) => {
        const row = rowById(model.row_id)
        return { key: `${model.row_id}|${model.model}`, rowId: row ? model.row_id : null, name: row ? nameOfRow(row) : model.model || model.row_id, since: sinceMs(model.since), inUse: model.in_use, yielding: false, vram: model.vram, unloadable: model.unloadable ?? true }
      }),
    }))
  }
  const names: string[] = []
  const add = (name: string) => {
    if (name && !names.includes(name)) names.push(name)
  }
  for (const gpu of arbiter?.gpu ?? []) add(gpu.group)
  for (const row of rows) if (placeOf(row.service, row.id ? byId.get(row.id)?.reach : undefined) !== 'hosted_api') add(row.group.trim())
  for (const demand of arbiter?.demands ?? []) add(demand.model.group)
  return names.map((group) => {
    const own = arbiter?.gpu.find((gpu) => gpu.group === group)
    const loaded: LoadedModel[] = (own?.models ?? []).map((model, index) => {
      const row = rows.find((one) => one.group.trim() === group && one.service === model.service && (one.model ?? '') === model.model)
      return {
        key: `${model.service}|${model.model}|${index}`,
        rowId: row?.id ?? null,
        name: row ? nameOfRow(row) : model.model || labelOf(model.service),
        since: null,
        inUse: model.users > 0,
        yielding: model.yield_requested,
        vram: model.size,
        unloadable: true,
      }
    })
    const sizesKnown = own !== undefined && loaded.every((model) => model.vram !== null)
    return {
      id: group,
      name: group,
      group,
      vramTotal: own?.budget ?? null,
      vramUsed: sizesKnown ? loaded.reduce((sum, model) => sum + (model.vram ?? 0), 0) : null,
      loaded,
      waiting: waitingOf(group),
    }
  })
}

/** How much of the memory is used, 0 to 1; null when either number is not known. */
export const usedShare = (card: Pick<GpuCard, 'vramTotal' | 'vramUsed'>): number | null =>
  card.vramTotal === null || card.vramUsed === null || card.vramTotal <= 0 ? null : Math.min(1, card.vramUsed / card.vramTotal)

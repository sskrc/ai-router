import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ActivityEntry, Bundle, RowStatus } from '../../api/types'
import { hostOf } from '../endpoints/editor/endpointRows'
import { serversOf, statusOfServer } from '../endpoints/editor/serverModel'
import type { Server } from '../endpoints/editor/serverModel'

/**
 * The models screen's tree (admin-tree-2026-11-22.md): GPU group > server (kind at an address) > model (row).
 * `serversOf` runs on the whole table so a server's indices point into it (the editors patch by them); the
 * group is then read per row, so a server whose rows sit in two groups is under both (T2). A server of a kind
 * with no model list is a leaf: its one row's settings are the server's (T3). The bundles are the last node: each
 * bundle, and under it the models it sends to (admin-tree-bundles-2026-11-22.md).
 */

export type ModelState = 'loaded' | 'standby' | 'down' | 'unknown'

export interface TreeModel {
  /** Index into the table. */
  index: number
  id: string
  name: string
  state: ModelState
}

export interface TreeServer {
  /** `<group>/<server key>`: one server can be under two groups. */
  node: string
  server: Server
  service: string
  host: string
  state: ModelState
  /** The server's rows in this group; empty for a server of a kind with no model list (a leaf). */
  models: TreeModel[]
}

export interface TreeGroup {
  name: string
  servers: TreeServer[]
}

/** One model a bundle sends to: a row of the table, or the id of one that is gone. */
export interface TreeMember {
  id: string
  name: string
  /** Where it runs: the same model on two servers reads apart by it. */
  host: string
  state: ModelState
  /** The table has no such row (removed since): drawn, not picked. */
  missing: boolean
}

export interface TreeBundle {
  id: string
  name: string
  members: TreeMember[]
}

/** What is selected: a group, a server under a group, one row, the bundles, or one bundle. */
export type Selection =
  | { kind: 'group'; group: string }
  | { kind: 'server'; group: string; server: string }
  | { kind: 'model'; id: string }
  | { kind: 'bundles' }
  | { kind: 'bundle'; id: string }

/** The bundles as the tree draws them: each by its label (else its name), with the models it sends to. */
export function bundleTreeOf(bundles: readonly Bundle[], rows: readonly AiEndpoint[], statuses: ReadonlyMap<string, RowStatus>, labelOf: (service: string) => string): TreeBundle[] {
  return bundles.map((bundle) => ({
    id: bundle.id,
    name: bundle.label || bundle.id,
    members: bundle.members.map((id) => {
      const row = rows.find((one) => one.id === id)
      if (!row) return { id, name: id, host: '', state: 'unknown' as const, missing: true }
      return { id, name: row.label || row.model || labelOf(row.service), host: hostOf(row.url), state: stateOf(statuses.get(id)), missing: false }
    }),
  }))
}

/** A row's state as the tree marks it: on the GPU, answering but not loaded, not answering, not known. */
export const stateOf = (status: RowStatus | undefined): ModelState => {
  if (!status || status.liveness === 'unknown') return 'unknown'
  if (status.liveness === 'down') return 'down'
  return status.loaded === true ? 'loaded' : 'standby'
}

/** A server's state is its address's: up or down. `loaded` belongs to a model. */
const serverStateOf = (status: RowStatus | undefined): ModelState => {
  const state = stateOf(status)
  return state === 'loaded' ? 'standby' : state
}

const groupOf = (row: AiEndpoint): string => row.group.trim()

export const nodeOf = (group: string, server: Server): string => `${group}/${server.key}`

export function treeOf(rows: readonly AiEndpoint[], statuses: ReadonlyMap<string, RowStatus>, labelOf: (service: string) => string): TreeGroup[] {
  const groups: TreeGroup[] = []
  const groupNamed = (name: string): TreeGroup => {
    let found = groups.find((group) => group.name === name)
    if (!found) {
      found = { name, servers: [] }
      groups.push(found)
    }
    return found
  }
  for (const server of serversOf(rows)) {
    const names = [...new Set(server.indices.map((index) => groupOf(rows[index])))]
    for (const name of names) {
      const indices = server.indices.filter((index) => groupOf(rows[index]) === name)
      const models: TreeModel[] = server.llm
        ? indices.map((index) => {
            const row = rows[index]
            return { index, id: row.id ?? '', name: row.label || row.model || labelOf(row.service), state: stateOf(row.id ? statuses.get(row.id) : undefined) }
          })
        : []
      groupNamed(name).servers.push({
        node: nodeOf(name, server),
        server,
        service: server.service,
        host: hostOf(rows[server.indices[0]].url),
        state: serverStateOf(statusOfServer(rows, server, statuses)),
        models,
      })
    }
  }
  return groups
}

/** The tree node a selection names, so the tree can open its parents and mark it; nothing when it is gone. */
export function locate(tree: readonly TreeGroup[], selection: Selection | undefined): { group?: TreeGroup; server?: TreeServer; model?: TreeModel } | undefined {
  if (!selection || selection.kind === 'bundles') return undefined
  for (const group of tree) {
    if (selection.kind === 'group' && group.name === selection.group) return { group }
    for (const server of group.servers) {
      if (selection.kind === 'server' && group.name === selection.group && server.server.key === selection.server) return { group, server }
      if (selection.kind === 'model') {
        const model = server.models.find((one) => one.id === selection.id)
        if (model) return { group, server, model }
      }
    }
  }
  return undefined
}

/** The table with every row of `from` moved to the group `to` (a group renamed). */
export const renameGroup = (rows: readonly AiEndpoint[], from: string, to: string): AiEndpoint[] =>
  rows.map((row) => (groupOf(row) === from ? { ...row, group: to } : row))

/** The latest failed call of each row, by the row's id (the entries come newest first). */
export const lastFailures = (entries: readonly ActivityEntry[]): Map<string, ActivityEntry> => {
  const found = new Map<string, ActivityEntry>()
  for (const entry of entries) if (entry.row_id && !found.has(entry.row_id) && (entry.error !== null || entry.status >= 400)) found.set(entry.row_id, entry)
  return found
}

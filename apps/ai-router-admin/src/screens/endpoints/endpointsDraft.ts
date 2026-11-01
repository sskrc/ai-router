import { SERVICE_KINDS } from './editor/kinds'
import type { AiServiceKind, BackendRow } from './editor/kinds'
import type { RowStatus } from '../../api/types'

/**
 * What the endpoint screen decides about the rows, apart from drawing them
 * (the row editor is `./editor`).
 */

/**
 * The kinds of service the row editor offers. The dashboard benchmark is the
 * web app's (the router measures nothing at start-up), so its switch is not
 * offered on a row: a switch the router does not read would only mislead.
 */
export const ROUTER_KINDS: readonly AiServiceKind[] = SERVICE_KINDS.map((kind) => ({ ...kind, fields: kind.fields.filter((field) => field !== 'benchmark') }))

/** The statuses by the row's id. */
export const statusesById = (statuses: readonly RowStatus[]): Map<string, RowStatus> => new Map(statuses.map((status) => [status.id, status] as const))

/** Whether the rows differ from what the router has. */
export const isChanged = (rows: readonly BackendRow[], saved: readonly BackendRow[]): boolean => JSON.stringify(rows) !== JSON.stringify(saved)

import type { BackendRow } from './editor/kinds'
import type { RowStatus } from '../../api/types'

/**
 * What the endpoint screen decides about the rows, apart from drawing them
 * (the row editor is `./editor`).
 */

/** The statuses by the row's id. */
export const statusesById = (statuses: readonly RowStatus[]): Map<string, RowStatus> => new Map(statuses.map((status) => [status.id, status] as const))

/** Whether the rows differ from what the router has. */
export const isChanged = (rows: readonly BackendRow[], saved: readonly BackendRow[]): boolean => JSON.stringify(rows) !== JSON.stringify(saved)

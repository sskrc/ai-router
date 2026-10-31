import { SERVICE_KINDS as RAG_SERVICE_KINDS } from '@rag-web/components/Config/AiBackends/kinds'
import type { AiServiceKind, BackendRow } from '@rag-web/components/Config/AiBackends/kinds'
import type { AiBackendRowStatus } from '@rag-web/components/Config/AiBackends/rowStatus'
import type { RowStatus } from '../../api/types'

/**
 * What the endpoint screen decides about the rows, apart from drawing them.
 * The row editor is the web app's (`@rag-web/components/Config/AiBackends`,
 * until step C5 takes it out of that app); what is the router's own is here.
 */

/**
 * The kinds of service the row editor offers. The dashboard benchmark is the
 * web app's (the router measures nothing at start-up), so its switch is not
 * offered on a row: a switch the router does not read would only mislead.
 */
export const ROUTER_KINDS: readonly AiServiceKind[] = RAG_SERVICE_KINDS.map((kind) => ({ ...kind, fields: kind.fields.filter((field) => field !== 'benchmark') }))

/** The row editor's own idea of a row's status, from what the router found of it. */
export const statusOf = (status: RowStatus): AiBackendRowStatus => ({
  id: status.id,
  service: status.service,
  reach: status.reach,
  liveness: status.liveness,
  latency_ms: status.latency_ms ?? undefined,
  error: status.error ?? undefined,
  busy: status.busy ?? undefined,
  loaded: status.loaded ?? undefined,
  benchmark_default: false,
})

/** The statuses by the row's id. */
export const statusesById = (statuses: readonly RowStatus[]): Map<string, AiBackendRowStatus> => new Map(statuses.map((status) => [status.id, statusOf(status)] as const))

/** Whether the rows differ from what the router has. */
export const isChanged = (rows: readonly BackendRow[], saved: readonly BackendRow[]): boolean => JSON.stringify(rows) !== JSON.stringify(saved)

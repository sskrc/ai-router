import { adminRoutes } from './routes'
import type { ActivityAnswer, ActivityQuery, ArbiterAnswer, BenchmarksAnswer, BundlesAnswer, CancelledBenchmark, DisabledAnswer, DisabledKind, DiscoverAnswer, DiscoverRequest, DocsAnswer, EndpointsAnswer, GpusAnswer, MadeToken, ModelCheckAnswer, ModelCheckPart, Policy, SavedEndpoints, StartedBenchmark, TokenAnswer, TokensAnswer, UnloadAnswer } from './types'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'

/**
 * A call the router refused: the status, the code a screen words it by
 * (`invalid_policy`, `admin_required`), and for a policy, a table or a bundle
 * list that was not usable, the reasons the router gives in English
 * (`detail`).
 */
export class AdminApiError extends Error {
  readonly status: number
  readonly code: string
  readonly detail?: string

  constructor(status: number, code: string, detail?: string) {
    super(code)
    this.name = 'AdminApiError'
    this.status = status
    this.code = code
    this.detail = detail
  }
}

/** The answer's own error, or what a proxy or a dropped connection left of one. */
const errorOf = async (response: Response): Promise<AdminApiError> => {
  try {
    const body = (await response.json()) as { error?: { code?: unknown; detail?: unknown } }
    const code = typeof body.error?.code === 'string' ? body.error.code : 'unexpected_answer'
    const detail = typeof body.error?.detail === 'string' ? body.error.detail : undefined
    return new AdminApiError(response.status, code, detail)
  } catch {
    return new AdminApiError(response.status, 'unexpected_answer')
  }
}

/** The order the kinds are tried in when the router does not tell them apart: the ones that list models the most commonly first. */
const DISCOVER_ORDER = ['openai', 'ollama', 'anthropic', 'strata'] as const

/** The calls the screen makes, as the token in `token` makes them. */
export interface AdminApi {
  tokens: (signal?: AbortSignal) => Promise<TokensAnswer>
  createToken: (name: string, policy: Policy) => Promise<MadeToken>
  setTokenPolicy: (id: string, policy: Policy) => Promise<TokenAnswer>
  revokeToken: (id: string) => Promise<TokenAnswer>
  /** Turn a live token off for a time, or on again; its secret stays. */
  setTokenDisabled: (id: string, disabled: boolean) => Promise<TokenAnswer>
  /** What is turned off for a time; null where the router has no such call yet (the switches are not shown). */
  disabled: (signal?: AbortSignal) => Promise<DisabledAnswer | null>
  /** Turn a GPU group, a row (by id) or a bundle off for a time, or on again. What is off after it. */
  setDisabled: (kind: DisabledKind, name: string, disabled: boolean) => Promise<DisabledAnswer>
  endpoints: (signal?: AbortSignal) => Promise<EndpointsAnswer>
  saveEndpoints: (rows: AiEndpoint[]) => Promise<SavedEndpoints>
  discoverModels: (request: DiscoverRequest) => Promise<DiscoverAnswer>
  /** Try a saved row's model by calling it (its thinking, an image, its window once loaded); the router keeps what was found. */
  checkModel: (rowId: string, part: ModelCheckPart) => Promise<ModelCheckAnswer>
  unloadEndpoint: (rowId: string) => Promise<UnloadAnswer>
  /** Give a row another id (its name in the API); the bundles and policies that name it follow. The table after it. */
  renameEndpoint: (from: string, to: string) => Promise<EndpointsAnswer>
  bundles: (signal?: AbortSignal) => Promise<BundlesAnswer>
  saveBundles: (bundles: { id: string; label?: string; members: string[] }[]) => Promise<BundlesAnswer>
  arbiter: (signal?: AbortSignal) => Promise<ArbiterAnswer>
  /** The latest result of each row, and how far the run that runs is. */
  benchmarks: (signal?: AbortSignal) => Promise<BenchmarksAnswer>
  /** Start a run over the rows named; none named is every row that is measured by default (not a hosted API, not a heavy generator). */
  startBenchmark: (rowIds?: string[]) => Promise<StartedBenchmark>
  /** Stop the run that runs. */
  cancelBenchmark: () => Promise<CancelledBenchmark>
  /** The latest calls (newest first); null where the router has no such call yet. */
  activity: (query?: ActivityQuery, signal?: AbortSignal) => Promise<ActivityAnswer | null>
  /** The GPUs with the models on them; null where the router has no such call yet (the screen then works from `arbiter`). */
  gpus: (signal?: AbortSignal) => Promise<GpusAnswer | null>
  /** The documents (about 600 KB): read once and kept by the caller; the router answers `no-store`. */
  docs: (signal?: AbortSignal) => Promise<DocsAnswer>
}

export const adminApi = (token: string, fetcher: typeof fetch = (...args) => fetch(...args)): AdminApi => {
  const call = async <T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> => {
    let response: Response
    try {
      response = await fetcher(path, {
        method,
        signal,
        headers: { authorization: `Bearer ${token}`, ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
        body: body === undefined ? undefined : JSON.stringify(body),
        cache: 'no-store',
        credentials: 'omit',
      })
    } catch (error) {
      if (error instanceof DOMException && error.name === 'AbortError') throw error
      throw new AdminApiError(0, 'unreachable')
    }
    if (!response.ok) throw await errorOf(response)
    return (await response.json()) as T
  }
  /** A call a router may not have yet: not found is "not known" (null), anything else is an error. */
  const optional = async <T>(path: string, signal?: AbortSignal): Promise<T | null> => {
    try {
      return await call<T>('GET', path, undefined, signal)
    } catch (error) {
      if (error instanceof AdminApiError && error.status === 404) return null
      throw error
    }
  }
  return {
    tokens: (signal) => call('GET', adminRoutes.tokens, undefined, signal),
    createToken: (name, policy) => call('POST', adminRoutes.tokens, { name, policy }),
    setTokenPolicy: (id, policy) => call('PUT', adminRoutes.tokenPolicy(id), { policy }),
    revokeToken: (id) => call('DELETE', adminRoutes.token(id)),
    setTokenDisabled: (id, disabled) => call('PUT', adminRoutes.tokenDisabled(id), { disabled }),
    disabled: (signal) => optional<DisabledAnswer>(adminRoutes.disabled, signal),
    setDisabled: (kind, name, disabled) => call('PUT', adminRoutes.disabled, { kind, name, disabled }),
    endpoints: (signal) => call('GET', adminRoutes.endpoints, undefined, signal),
    saveEndpoints: (rows) => call('PUT', adminRoutes.endpoints, { rows }),
    discoverModels: async (request) => {
      if (request.service !== undefined) return call('POST', adminRoutes.discoverModels, request)
      try {
        return await call<DiscoverAnswer>('POST', adminRoutes.discoverModels, request)
      } catch (error) {
        // A router that cannot tell the kind itself (it wants `service`): try the kinds in turn here, the same way.
        if (!(error instanceof AdminApiError) || (error.status !== 400 && error.status !== 422)) throw error
        let last: unknown = error
        for (const service of DISCOVER_ORDER) {
          try {
            return { ...(await call<DiscoverAnswer>('POST', adminRoutes.discoverModels, { ...request, service })), service }
          } catch (again) {
            last = again
          }
        }
        throw last
      }
    },
    checkModel: (rowId, part) => call('POST', adminRoutes.checkModel, { row_id: rowId, part }),
    unloadEndpoint: (rowId) => call('POST', adminRoutes.unloadEndpoint, { row_id: rowId }),
    renameEndpoint: (from, to) => call('POST', adminRoutes.renameEndpoint, { from, to }),
    bundles: (signal) => call('GET', adminRoutes.bundles, undefined, signal),
    saveBundles: (bundles) => call('PUT', adminRoutes.bundles, { bundles }),
    arbiter: (signal) => call('GET', adminRoutes.arbiter, undefined, signal),
    benchmarks: (signal) => call('GET', adminRoutes.benchmarks, undefined, signal),
    startBenchmark: (rowIds) => call('POST', adminRoutes.benchmarks, rowIds === undefined ? {} : { row_ids: rowIds }),
    cancelBenchmark: () => call('DELETE', adminRoutes.benchmarks),
    activity: (query, signal) => {
      const params = new URLSearchParams()
      if (query?.limit !== undefined) params.set('limit', String(query.limit))
      if (query?.failed) params.set('failed', 'true')
      if (query?.row_id) params.set('row_id', query.row_id)
      if (query?.token) params.set('token', query.token)
      const text = params.toString()
      return optional<ActivityAnswer>(text ? `${adminRoutes.activity}?${text}` : adminRoutes.activity, signal)
    },
    gpus: (signal) => optional<GpusAnswer>(adminRoutes.gpus, signal),
    docs: (signal) => call('GET', adminRoutes.docs, undefined, signal),
  }
}

export const isAbort = (error: unknown): boolean => error instanceof DOMException && error.name === 'AbortError'

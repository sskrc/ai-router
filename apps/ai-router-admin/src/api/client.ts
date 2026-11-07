import { adminRoutes } from './routes'
import type { ArbiterAnswer, BundlesAnswer, EndpointsAnswer, MadeToken, Policy, SavedEndpoints, TokenAnswer, TokensAnswer } from './types'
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

/** The calls the screen makes, as the token in `token` makes them. */
export interface AdminApi {
  tokens: (signal?: AbortSignal) => Promise<TokensAnswer>
  createToken: (name: string, policy: Policy) => Promise<MadeToken>
  setTokenPolicy: (id: string, policy: Policy) => Promise<TokenAnswer>
  revokeToken: (id: string) => Promise<TokenAnswer>
  /** A new key for the short tokens: every one made before is refused. */
  rotateSessionKey: () => Promise<{ generation: number }>
  endpoints: (signal?: AbortSignal) => Promise<EndpointsAnswer>
  saveEndpoints: (rows: AiEndpoint[]) => Promise<SavedEndpoints>
  bundles: (signal?: AbortSignal) => Promise<BundlesAnswer>
  saveBundles: (bundles: { id: string; label?: string; members: string[] }[]) => Promise<BundlesAnswer>
  arbiter: (signal?: AbortSignal) => Promise<ArbiterAnswer>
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
  return {
    tokens: (signal) => call('GET', adminRoutes.tokens, undefined, signal),
    createToken: (name, policy) => call('POST', adminRoutes.tokens, { name, policy }),
    setTokenPolicy: (id, policy) => call('PUT', adminRoutes.tokenPolicy(id), { policy }),
    revokeToken: (id) => call('DELETE', adminRoutes.token(id)),
    rotateSessionKey: () => call('POST', adminRoutes.rotateSessionKey, {}),
    endpoints: (signal) => call('GET', adminRoutes.endpoints, undefined, signal),
    saveEndpoints: (rows) => call('PUT', adminRoutes.endpoints, { rows }),
    bundles: (signal) => call('GET', adminRoutes.bundles, undefined, signal),
    saveBundles: (bundles) => call('PUT', adminRoutes.bundles, { bundles }),
    arbiter: (signal) => call('GET', adminRoutes.arbiter, undefined, signal),
  }
}

export const isAbort = (error: unknown): boolean => error instanceof DOMException && error.name === 'AbortError'

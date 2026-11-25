import type { AdminApiError } from '../api/client'

/** The codes the router answers with that the screen has words for. */
export const ERROR_CODES = [
  'invalid_token',
  'admin_required',
  'invalid_policy',
  'invalid_token_request',
  'invalid_endpoints',
  'invalid_bundles',
  'invalid_json',
  'own_token',
  'invalid_disabled',
  'not_found',
  'invalid_id',
  'id_taken',
  'benchmark_running',
  'no_rows',
  'unknown_row',
  'internal',
  'unreachable',
] as const

const KNOWN: ReadonlySet<string> = new Set(ERROR_CODES)

/** The translation key of what an error says: its code if the screen knows it, else the plain "unexpected". */
export const errorKey = (error: AdminApiError): string => `admin.errors.${KNOWN.has(error.code) ? error.code : 'unexpected'}`

/**
 * The reasons of a refused table the screen has words for, by the code the router
 * puts in its English detail (`{"field":"ai_endpoints.2.url","code":"needs_private_address"}`,
 * `Invalid` of `core/src/settings.rs`). The detail stays under the sentence for the
 * ones the screen does not know.
 */
export const REASON_CODES = ['needs_private_address'] as const

const KNOWN_REASONS: ReadonlySet<string> = new Set(REASON_CODES)

export interface Reason {
  key: string
  field: string
}

/** The known reasons the detail names, each with the field it was found at. */
export const reasonsOf = (error: AdminApiError): Reason[] => {
  const found: Reason[] = []
  for (const match of (error.detail ?? '').matchAll(/\{"field":"([^"]*)","code":"([a-z_]+)"[^}]*\}/g)) {
    if (KNOWN_REASONS.has(match[2])) found.push({ key: `admin.reasons.${match[2]}`, field: match[1] })
  }
  return found
}
